use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig, StreamInstant};
use std::error::Error;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

const SAMPLE_RATE: u32 = 48_000;
const QUEUE_FRAMES: usize = 4_800;
const TARGET_FRAMES: usize = 960;

fn main() -> Result<(), Box<dyn Error>> {
    let effect = match std::env::args().nth(1).as_deref() {
        None | Some("bypass") => false,
        Some("gain") => true,
        _ => return Err("Usage: micrift [bypass|gain]".into()),
    };
    loop {
        if let Err(error) = run_streams(effect) {
            eprintln!("{error}; retrying in 2 seconds");
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn run_streams(effect: bool) -> Result<(), Box<dyn Error>> {
    let host = cpal::default_host();
    let input = host
        .default_input_device()
        .ok_or("No default input device")?;
    let input_name = input.name()?;
    if input_name == "BlackHole 2ch" {
        return Err(
            "Default input is BlackHole; select a physical microphone to avoid feedback".into(),
        );
    }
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
    let (mut producer, mut consumer) = rtrb::RingBuffer::<AudioSample>::new(QUEUE_FRAMES);
    let dropped = Arc::new(AtomicU64::new(0));
    let missing = Arc::new(AtomicU64::new(0));
    let input_ticks = Arc::new(AtomicU64::new(0));
    let output_ticks = Arc::new(AtomicU64::new(0));
    let failed = Arc::new(AtomicBool::new(false));
    let latency = Arc::new(std::array::from_fn::<_, 201, _>(|_| AtomicU64::new(0)));
    let input_dropped = Arc::clone(&dropped);
    let input_progress = Arc::clone(&input_ticks);
    let input_failed = Arc::clone(&failed);
    let input_stream = input.build_input_stream(
        &StreamConfig::from(input_config),
        move |data: &[f32], info: &cpal::InputCallbackInfo| {
            input_progress.fetch_add(1, Ordering::Relaxed);
            for (index, frame) in data.chunks_exact(input_channels).enumerate() {
                let Some(captured) = info.timestamp().capture.add(frame_duration(index)) else {
                    continue;
                };
                if producer
                    .push(AudioSample {
                        value: frame[0],
                        captured: Some(captured),
                    })
                    .is_err()
                {
                    input_dropped.fetch_add(1, Ordering::Relaxed);
                }
            }
        },
        move |_| input_failed.store(true, Ordering::Relaxed),
        None,
    )?;
    let output_missing = Arc::clone(&missing);
    let output_progress = Arc::clone(&output_ticks);
    let output_failed = Arc::clone(&failed);
    let output_latency = Arc::clone(&latency);
    let mut resampler = DriftResampler::default();
    let output_stream = output.build_output_stream(
        &StreamConfig::from(output_config),
        move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
            output_progress.fetch_add(1, Ordering::Relaxed);
            let step = drift_step(consumer.slots());
            let mut measured = false;
            for (index, frame) in data.chunks_exact_mut(output_channels).enumerate() {
                let sample = resampler.next(&mut consumer, step);
                let value = match sample {
                    Some(sample) => {
                        if !measured {
                            if let Some(delay) = info
                                .timestamp()
                                .playback
                                .add(frame_duration(index))
                                .and_then(|playback| playback.duration_since(&sample.captured?))
                            {
                                let bin = (delay.as_millis() as usize).min(200);
                                output_latency[bin].fetch_add(1, Ordering::Relaxed);
                                measured = true;
                            }
                        }
                        sample.value
                    }
                    None => {
                        output_missing.fetch_add(1, Ordering::Relaxed);
                        0.0
                    }
                };
                frame.fill(process(value, effect));
            }
        },
        move |_| output_failed.store(true, Ordering::Relaxed),
        None,
    )?;
    input_stream.play()?;
    output_stream.play()?;
    println!(
        "Input: {input_name} -> BlackHole 2ch; mode: {}",
        if effect { "gain" } else { "bypass" }
    );
    println!("Press Ctrl+C to stop. Counters reset after reconnect.");
    let mut previous_input = 0;
    let mut previous_output = 0;
    loop {
        std::thread::sleep(Duration::from_secs(5));
        let input_count = input_ticks.load(Ordering::Relaxed);
        let output_count = output_ticks.load(Ordering::Relaxed);
        println!(
            "Dropped input: {}, missing output: {}, estimated latency p50/p95: {:?}/{:?} ms",
            dropped.load(Ordering::Relaxed),
            missing.load(Ordering::Relaxed),
            percentile(&latency, 50),
            percentile(&latency, 95)
        );
        if failed.load(Ordering::Relaxed)
            || input_count == previous_input
            || output_count == previous_output
        {
            return Err("Audio stream stopped".into());
        }
        if host
            .default_input_device()
            .and_then(|device| device.name().ok())
            .as_deref()
            != Some(&input_name)
        {
            return Err("Default input changed".into());
        }
        previous_input = input_count;
        previous_output = output_count;
    }
}

fn frame_duration(frames: usize) -> Duration {
    Duration::from_nanos(frames as u64 * 1_000_000_000 / SAMPLE_RATE as u64)
}

fn percentile(histogram: &[AtomicU64; 201], percent: u64) -> Option<usize> {
    let counts = histogram
        .each_ref()
        .map(|count| count.load(Ordering::Relaxed));
    let total: u64 = counts.iter().sum();
    if total == 0 {
        return None;
    }
    let threshold = (total * percent).div_ceil(100);
    let mut cumulative = 0;
    counts.iter().position(|count| {
        cumulative += count;
        cumulative >= threshold
    })
}

#[derive(Clone, Copy)]
struct AudioSample {
    value: f32,
    captured: Option<StreamInstant>,
}

fn drift_step(queued: usize) -> f64 {
    (1.0 + (queued as f64 - TARGET_FRAMES as f64) * 0.000_01).clamp(0.995, 1.005)
}

#[derive(Default)]
struct DriftResampler {
    previous: Option<AudioSample>,
    next: Option<AudioSample>,
    phase: f64,
    started: bool,
}

impl DriftResampler {
    fn next(&mut self, queue: &mut rtrb::Consumer<AudioSample>, step: f64) -> Option<AudioSample> {
        if !self.started {
            if queue.slots() < TARGET_FRAMES {
                return None;
            }
            self.started = true;
        }
        if self.previous.is_none() {
            self.previous = queue.pop().ok();
        }
        if self.next.is_none() {
            self.next = queue.pop().ok();
        }
        while self.phase >= 1.0 {
            self.previous = self.next.take();
            self.next = queue.pop().ok();
            self.phase -= 1.0;
        }
        match (self.previous, self.next) {
            (Some(previous), Some(next)) => {
                let sample = AudioSample {
                    value: previous.value + (next.value - previous.value) * self.phase as f32,
                    captured: previous.captured,
                };
                self.phase += step;
                Some(sample)
            }
            _ => {
                *self = Self::default();
                None
            }
        }
    }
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
    use super::*;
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
    #[test]
    fn drift_correction_tracks_queue() {
        assert!(drift_step(0) < 1.0);
        assert_eq!(drift_step(TARGET_FRAMES), 1.0);
        assert!(drift_step(QUEUE_FRAMES) > 1.0);
        assert!(drift_step(usize::MAX) <= 1.005);
    }
    #[test]
    fn resampler_keeps_constant_signal() {
        let (mut producer, mut consumer) = rtrb::RingBuffer::new(QUEUE_FRAMES);
        for _ in 0..TARGET_FRAMES + 20 {
            producer
                .push(AudioSample {
                    value: 0.5,
                    captured: None,
                })
                .unwrap();
        }
        let mut resampler = DriftResampler::default();
        for _ in 0..100 {
            assert_eq!(
                resampler
                    .next(&mut consumer, 1.001)
                    .map(|sample| sample.value),
                Some(0.5)
            );
        }
    }
    #[test]
    fn correction_keeps_queue_bounded_with_clock_drift() {
        for input_frames_per_block in [479.52, 480.48] {
            let (mut producer, mut consumer) = rtrb::RingBuffer::new(QUEUE_FRAMES);
            let sample = AudioSample {
                value: 0.5,
                captured: None,
            };
            for _ in 0..TARGET_FRAMES {
                producer.push(sample).unwrap();
            }
            let mut resampler = DriftResampler::default();
            let mut fraction: f64 = 0.0;
            for _ in 0..12_000 {
                fraction += input_frames_per_block;
                let incoming = fraction as usize;
                fraction -= incoming as f64;
                for _ in 0..incoming {
                    assert!(producer.push(sample).is_ok());
                }
                let step = drift_step(consumer.slots());
                for _ in 0..480 {
                    assert!(resampler.next(&mut consumer, step).is_some());
                }
            }
            assert!((100..2_000).contains(&consumer.slots()));
        }
    }
}
