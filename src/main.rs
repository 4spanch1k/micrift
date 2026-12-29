use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::error::Error;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

const SAMPLE_RATE: u32 = 48_000;
const QUEUE_FRAMES: usize = 4_800;

fn main() -> Result<(), Box<dyn Error>> {
    let effect = match std::env::args().nth(1).as_deref() {
        None | Some("bypass") => false,
        Some("gain") => true,
        _ => return Err("Usage: micrift [bypass|gain]".into()),
    };
    let host = cpal::default_host();
    let input = host
        .default_input_device()
        .ok_or("No default input device")?;
    let output = host
        .output_devices()?
        .find(|device| device.name().is_ok_and(|name| name == "BlackHole 2ch"))
        .ok_or("BlackHole 2ch output device not found")?;
    let input_config = input.default_input_config()?;
    let output_config = output.default_output_config()?;
    if input_config.sample_format() != SampleFormat::F32
        || output_config.sample_format() != SampleFormat::F32
        || input_config.sample_rate().0 != SAMPLE_RATE
        || output_config.sample_rate().0 != SAMPLE_RATE
    {
        return Err(
            "Both devices must use 48 kHz f32 audio; set sample rate in Audio MIDI Setup".into(),
        );
    }
    let input_channels = input_config.channels() as usize;
    let output_channels = output_config.channels() as usize;
    let (mut producer, mut consumer) = rtrb::RingBuffer::<f32>::new(QUEUE_FRAMES);
    let dropped = Arc::new(AtomicU64::new(0));
    let missing = Arc::new(AtomicU64::new(0));
    let failed = Arc::new(AtomicBool::new(false));
    let input_dropped = Arc::clone(&dropped);
    let input_failed = Arc::clone(&failed);
    let input_stream = input.build_input_stream(
        &StreamConfig::from(input_config),
        move |data: &[f32], _| {
            for frame in data.chunks_exact(input_channels) {
                if producer.push(frame[0]).is_err() {
                    input_dropped.fetch_add(1, Ordering::Relaxed);
                }
            }
        },
        move |_| input_failed.store(true, Ordering::Relaxed),
        None,
    )?;
    let output_missing = Arc::clone(&missing);
    let output_failed = Arc::clone(&failed);
    let output_stream = output.build_output_stream(
        &StreamConfig::from(output_config),
        move |data: &mut [f32], _| {
            for frame in data.chunks_exact_mut(output_channels) {
                let sample = consumer.pop().unwrap_or_else(|_| {
                    output_missing.fetch_add(1, Ordering::Relaxed);
                    0.0
                });
                frame.fill(process(sample, effect));
            }
        },
        move |_| output_failed.store(true, Ordering::Relaxed),
        None,
    )?;
    input_stream.play()?;
    output_stream.play()?;
    println!(
        "Input: {} -> BlackHole 2ch; mode: {}",
        input.name()?,
        if effect { "gain" } else { "bypass" }
    );
    println!("Press Ctrl+C to stop. Counters are cumulative audio frames.");
    while !failed.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_secs(5));
        println!(
            "Dropped input: {}, missing output: {}",
            dropped.load(Ordering::Relaxed),
            missing.load(Ordering::Relaxed)
        );
    }
    Err("Audio stream failed; reconnect the device and restart Micrift".into())
}

fn process(sample: f32, effect: bool) -> f32 {
    if effect {
        sample * 0.5
    } else {
        sample
    }
}

#[cfg(test)]
mod tests {
    use super::process;

    #[test]
    fn bypass_preserves_samples() {
        for sample in [-1.0, -0.2, 0.0, 0.3, 1.0] {
            assert_eq!(process(sample, false), sample);
        }
    }

    #[test]
    fn gain_reduces_signal_by_half() {
        assert_eq!(process(0.8, true), 0.4);
        assert_eq!(process(-0.8, true), -0.4);
    }
}
