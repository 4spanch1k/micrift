//! Live voice change: microphone -> MeanVC 2 -> headphones or BlackHole. Ctrl+C stops it.
//!
//!     cargo run --release --example live -- [--input NAME] [--output NAME] [--seconds N]
//!
//! NAME is part of a device name, for example `--output BlackHole`. The models, the voice sample and
//! ONNX Runtime are taken from `../voice-test`; `ffmpeg` reads the sample.

use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    BufferSize, Device, SampleRate, StreamConfig,
};
use micrift_meanvc::{
    onnx::{voice_print, Onnx},
    resample::LowPass,
    stream::{Error, Stream},
};
use rtrb::RingBuffer;

const RATE: u32 = 48_000;
const BLOCK: u32 = 480; // 10 ms
const GAIN: f32 = 1.2; // the model's output is a little quiet

fn library(venv: &Path) -> Option<PathBuf> {
    let entries = |dir: PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries(venv.join("lib"))
        .flat_map(|python| entries(python.path().join("site-packages/onnxruntime/capi")))
        .map(|file| file.path())
        .find(|path| path.to_string_lossy().ends_with(".dylib"))
}

fn voice_sample(root: &Path) -> Result<Vec<f32>, Error> {
    let file = ["reference_mac/voice.wav", "reference/voice.opus"]
        .map(|name| root.join(name))
        .into_iter()
        .find(|path| path.exists())
        .ok_or("no voice sample in voice-test/reference")?;
    let raw = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-ac", "1", "-ar", "16000", "-f", "f32le", "-"])
        .output()?;
    if !raw.status.success() {
        return Err("ffmpeg could not read the voice sample".into());
    }
    let bytes = raw.stdout.as_chunks::<4>().0;
    Ok(bytes.iter().map(|b| f32::from_le_bytes(*b)).collect())
}

fn find(devices: impl Iterator<Item = Device>, part: &str) -> Option<Device> {
    let mut devices = devices;
    devices.find(|device| device.name().is_ok_and(|name| name.contains(part)))
}

fn main() -> Result<(), Error> {
    let args: Vec<String> = env::args().skip(1).collect();
    let option = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
    };

    let host = cpal::default_host();
    let input = match option("--input") {
        Some(part) => find(host.input_devices()?, part).ok_or("input device not found")?,
        None => find(host.input_devices()?, "MacBook")
            .or_else(|| host.default_input_device())
            .ok_or("no microphone")?,
    };
    let output = match option("--output") {
        Some(part) => find(host.output_devices()?, part).ok_or("output device not found")?,
        None => host.default_output_device().ok_or("no output device")?,
    };
    let (input_name, output_name) = (input.name()?, output.name()?);
    if output_name.contains("Динамики") || output_name.contains("Speakers") {
        return Err("Звук идёт в динамики: будет свист. Подключите наушники.".into());
    }
    println!("Микрофон: {input_name}\nЗвук в:   {output_name}\nЗагружаю модель...");

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../voice-test");
    let library =
        library(&root.join(".venv")).ok_or("ONNX Runtime not found in voice-test/.venv")?;
    let models = root.join("models/meanvc2-onnx/int8");
    let print = voice_print(
        &library,
        &models.join("speaker.onnx"),
        &voice_sample(&root)?,
    )?;
    let model = Onnx::load(&library, &models, print)?;
    let mut stream = Stream::new(model);
    stream.feed(&[0.0; 16_000])?; // the first run of each model is slow
    stream.reset();

    let config = |channels| StreamConfig {
        channels,
        sample_rate: SampleRate(RATE),
        buffer_size: BufferSize::Fixed(BLOCK),
    };
    let inputs = input.default_input_config()?.channels();
    let outputs = output.default_output_config()?.channels();
    let (mut heard_in, mut heard) = RingBuffer::<f32>::new(RATE as usize * 2);
    let (mut played, mut played_out) = RingBuffer::<f32>::new(RATE as usize * 2);
    // 50 ms of slack for uneven computing.
    for _ in 0..RATE / 20 {
        let _ = played.push(0.0);
    }
    let gaps = Arc::new(AtomicUsize::new(0));
    let counter = gaps.clone();

    let record = input.build_input_stream(
        &config(inputs),
        move |data: &[f32], _| {
            for frame in data.chunks(usize::from(inputs)) {
                let _ = heard_in.push(frame[0]);
            }
        },
        |error| eprintln!("microphone: {error}"),
        None,
    )?;
    let play = output.build_output_stream(
        &config(outputs),
        move |data: &mut [f32], _| {
            // Never let old sound pile up.
            if played_out.slots() > RATE as usize / 2 {
                while played_out.slots() > RATE as usize / 8 {
                    let _ = played_out.pop();
                }
            }
            let mut missing = false;
            for frame in data.chunks_mut(usize::from(outputs)) {
                let sample = played_out.pop().unwrap_or_else(|_| {
                    missing = true;
                    0.0
                });
                frame.fill(sample);
            }
            if missing {
                counter.fetch_add(1, Ordering::Relaxed);
            }
        },
        |error| eprintln!("output: {error}"),
        None,
    )?;
    record.play()?;
    play.play()?;
    println!("Говорите. Остановить: Ctrl+C");

    let seconds = option("--seconds").map(|s| s.parse::<u64>()).transpose()?;
    let (mut down, mut up) = (LowPass::default(), LowPass::default());
    let (started, mut reported) = (Instant::now(), Instant::now());
    let (mut taken, mut given) = (0, 0);
    while seconds.is_none_or(|s| started.elapsed() < Duration::from_secs(s)) {
        let samples: Vec<f32> = std::iter::from_fn(|| heard.pop().ok()).collect();
        if samples.is_empty() {
            thread::sleep(Duration::from_millis(2));
        } else {
            taken += samples.len();
            let converted = stream.feed(&down.down(&samples))?;
            let louder: Vec<f32> = converted
                .iter()
                .map(|x| (x * GAIN).clamp(-1.0, 1.0))
                .collect();
            for sample in up.up(&louder) {
                given += usize::from(played.push(sample).is_ok());
            }
        }
        if reported.elapsed() >= Duration::from_secs(5) {
            reported = Instant::now();
            println!(
                "  принято {:.0} с, выдано {:.0} с, пропусков звука {}",
                taken as f32 / RATE as f32,
                given as f32 / RATE as f32,
                gaps.load(Ordering::Relaxed)
            );
        }
    }
    Ok(())
}
