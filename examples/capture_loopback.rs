use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamInstant};
use std::error::Error;
use std::fs::OpenOptions;
use std::io::{BufWriter, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

const RATE: u32 = 48_000;
const CAPACITY: usize = 48_000 * 14;

#[derive(Clone, Copy)]
struct Sample {
    value: f32,
    time: StreamInstant,
}

fn stream(
    device: &cpal::Device,
    mut queue: rtrb::Producer<Sample>,
    missed: Arc<AtomicU64>,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream, Box<dyn Error>> {
    let config = device.default_input_config()?;
    if config.sample_format() != SampleFormat::F32 || config.sample_rate().0 != RATE {
        return Err("Both inputs must use 48 kHz f32".into());
    }
    let channels = config.channels() as usize;
    Ok(device.build_input_stream(
        &config.into(),
        move |data: &[f32], info: &cpal::InputCallbackInfo| {
            for (index, frame) in data.chunks_exact(channels).enumerate() {
                let offset = Duration::from_nanos(index as u64 * 1_000_000_000 / RATE as u64);
                if let Some(time) = info.timestamp().capture.add(offset) {
                    if queue
                        .push(Sample {
                            value: frame[0],
                            time,
                        })
                        .is_err()
                    {
                        missed.fetch_add(1, Ordering::Relaxed);
                    }
                } else {
                    missed.fetch_add(1, Ordering::Relaxed);
                }
            }
        },
        move |_| failed.store(true, Ordering::Relaxed),
        None,
    )?)
}

fn save(
    mut queue: rtrb::Consumer<Sample>,
    path: &str,
) -> Result<(StreamInstant, usize, u64), Box<dyn Error>> {
    let first = queue.pop().map_err(|_| "No captured audio")?;
    let audio = OpenOptions::new().write(true).create_new(true).open(path)?;
    let times = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(format!("{path}.ns"))?;
    let mut audio = BufWriter::new(audio);
    let mut times = BufWriter::new(times);
    audio.write_all(&first.value.to_le_bytes())?;
    times.write_all(&0_u64.to_le_bytes())?;
    let mut count = 1;
    let mut previous = 0_u64;
    let mut backwards = 0;
    while let Ok(sample) = queue.pop() {
        let ns = sample
            .time
            .duration_since(&first.time)
            .ok_or("Capture timestamp precedes start")?
            .as_nanos() as u64;
        if ns < previous {
            backwards += 1;
        }
        audio.write_all(&sample.value.to_le_bytes())?;
        times.write_all(&ns.to_le_bytes())?;
        previous = ns;
        count += 1;
    }
    audio.flush()?;
    times.flush()?;
    println!(
        "{path}: {count} frames, span {:.3} seconds, {backwards} backwards timestamps",
        previous as f64 / 1e9
    );
    Ok((first.time, count, backwards))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 3 || !["calibration", "loopback"].contains(&args[1].as_str()) {
        return Err("Usage: capture_loopback calibration|loopback OUTPUT_PREFIX".into());
    }
    let host = cpal::default_host();
    let mic = host.default_input_device().ok_or("No default input")?;
    let second = if args[1] == "calibration" {
        host.default_input_device().ok_or("No default input")?
    } else {
        host.input_devices()?
            .find(|device| device.name().is_ok_and(|name| name == "BlackHole 2ch"))
            .ok_or("BlackHole input not found")?
    };
    if mic.name()? == "BlackHole 2ch" {
        return Err("Select a physical default input".into());
    }
    let (a, read_a) = rtrb::RingBuffer::new(CAPACITY);
    let (b, read_b) = rtrb::RingBuffer::new(CAPACITY);
    let missed = Arc::new(AtomicU64::new(0));
    let failed = Arc::new(AtomicBool::new(false));
    let first = stream(&mic, a, Arc::clone(&missed), Arc::clone(&failed))?;
    let second = stream(&second, b, Arc::clone(&missed), Arc::clone(&failed))?;
    first.play()?;
    second.play()?;
    println!("Capturing for 12 seconds; play test audio now.");
    std::thread::sleep(Duration::from_secs(12));
    drop(first);
    drop(second);
    if failed.load(Ordering::Relaxed) {
        return Err("Capture stream failed".into());
    }
    if missed.load(Ordering::Relaxed) != 0 {
        return Err("Capture dropped samples; discard this measurement".into());
    }
    let (a_time, a_count, a_backwards) = save(read_a, &format!("{}-a.f32", args[2]))?;
    let (b_time, b_count, b_backwards) = save(read_b, &format!("{}-b.f32", args[2]))?;
    if a_backwards > 0 || b_backwards > 0 {
        return Err("Capture timestamps are not monotonic".into());
    }
    let offset_ns = if let Some(d) = b_time.duration_since(&a_time) {
        d.as_nanos() as i128
    } else {
        -(a_time
            .duration_since(&b_time)
            .ok_or("Invalid timestamps")?
            .as_nanos() as i128)
    };
    println!(
        "first B minus first A: {offset_ns} ns; frames: {a_count}/{b_count}; dropped: {}",
        missed.load(Ordering::Relaxed)
    );
    Ok(())
}
