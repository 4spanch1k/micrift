//! The neural voice inside a session: microphone samples in, converted samples out.

use std::error::Error;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use micrift_meanvc::{onnx::Onnx, resample::LowPass, stream::Stream};

use crate::control::Shared;
use crate::AudioSample;

/// The model produces up to a quarter second at once, so the queues are a second long.
pub(crate) const QUEUE_FRAMES: usize = 48_000;
/// Silence put ahead of the first converted audio to ride out uneven computing (60 ms).
const SLACK: usize = 2_880;
const LEVEL_BLOCK: usize = 480;
const GAIN: f32 = 1.2; // the model's output is a little quiet

/// `folder` holds `libonnxruntime.dylib`, the models and `spk.f32`, the print of the target voice.
pub(crate) fn load(folder: &Path) -> Result<Stream<Onnx>, Box<dyn Error>> {
    let library = folder.join("libonnxruntime.dylib");
    if !library.is_file() {
        return Err("AI voice files are missing; rebuild the app".into());
    }
    let voice: Vec<f32> = std::fs::read(folder.join("spk.f32"))?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let describe = |error| format!("AI voice: {error}");
    let model = Onnx::load(&library, folder, voice).map_err(describe)?;
    let mut stream = Stream::new(model);
    stream.feed(&[0.0; 16_000]).map_err(describe)?; // the first run of each model is slow
    stream.reset();
    Ok(stream)
}

/// Keeps old sound from piling up in front of the output device.
pub(crate) fn drop_backlog(queue: &mut rtrb::Consumer<AudioSample>) {
    if queue.slots() > QUEUE_FRAMES / 2 {
        while queue.slots() > QUEUE_FRAMES / 8 && queue.pop().is_ok() {}
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, x| peak.max(x.abs()))
}

fn send(queue: &mut rtrb::Producer<AudioSample>, samples: impl IntoIterator<Item = f32>) {
    for value in samples {
        // A full queue means the output stopped; the session notices that by itself.
        let _ = queue.push(AudioSample {
            value,
            captured: None,
        });
    }
}

pub(crate) fn processing(
    mut stream: Stream<Onnx>,
    mut input: rtrb::Consumer<AudioSample>,
    mut output: rtrb::Producer<AudioSample>,
    running: Arc<AtomicBool>,
    shared: Arc<Shared>,
) {
    let (mut down, mut up) = (LowPass::default(), LowPass::default());
    let mut levels = (Vec::new(), Vec::new());
    let mut started = false;
    // What piled up while the streams were opening is already late.
    while input.pop().is_ok() {}
    while running.load(Ordering::Relaxed) {
        let heard: Vec<f32> = std::iter::from_fn(|| input.pop().ok().map(|s| s.value)).collect();
        if heard.is_empty() {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        let converted = match stream.feed(&down.down(&heard)) {
            Ok(converted) => converted,
            Err(error) => {
                eprintln!("AI voice: {error}");
                return; // the session sees the finished thread and restarts
            }
        };
        let louder: Vec<f32> = converted
            .iter()
            .map(|x| (x * GAIN).clamp(-1.0, 1.0))
            .collect();
        let converted = up.up(&louder);
        // The model keeps running while the voice is off, so switching back is quick.
        let chosen = if shared.params().voice {
            if !converted.is_empty() && !started {
                started = true;
                send(&mut output, std::iter::repeat_n(0.0, SLACK));
            }
            converted
        } else {
            started = true;
            heard.clone()
        };
        levels.0.extend_from_slice(&heard);
        levels.1.extend_from_slice(&chosen);
        send(&mut output, chosen);
        // One pair of levels per 10 ms of microphone audio.
        while levels.0.len() >= LEVEL_BLOCK {
            let out = levels.1.len().min(LEVEL_BLOCK);
            shared.push_levels(peak(&levels.0[..LEVEL_BLOCK]), peak(&levels.1[..out]));
            levels.0.drain(..LEVEL_BLOCK);
            levels.1.drain(..out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the worker on the files bundled into the app:
    /// `MICRIFT_AI=<app>/Contents/Resources/ai cargo test --release -- --ignored`
    #[test]
    #[ignore = "needs the model files"]
    fn worker_turns_microphone_audio_into_output() {
        let folder = std::env::var("MICRIFT_AI").expect("MICRIFT_AI");
        let stream = load(Path::new(&folder)).expect("AI voice loads");
        let (mut mic, input) = rtrb::RingBuffer::new(QUEUE_FRAMES);
        let (output, mut speaker) = rtrb::RingBuffer::new(QUEUE_FRAMES * 10);
        let running = Arc::new(AtomicBool::new(true));
        let shared = Arc::new(Shared::default());
        let flag = running.clone();
        let worker = std::thread::spawn(move || processing(stream, input, output, flag, shared));
        std::thread::sleep(Duration::from_millis(50));
        for i in 0..500 {
            for n in 0..480 {
                let value = (((i * 480 + n) as f32) * 0.03).sin() * 0.2;
                let _ = mic.push(AudioSample {
                    value,
                    captured: None,
                });
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(200));
        running.store(false, Ordering::Relaxed);
        worker.join().expect("worker");
        // 5 s in; all but the part still inside the model comes out.
        let produced = speaker.slots();
        assert!((200_000..=243_000).contains(&produced), "{produced}");
        assert!(std::iter::from_fn(|| speaker.pop().ok()).any(|s| s.value.abs() > 0.001));
    }
}
