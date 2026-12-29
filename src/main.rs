use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig, StreamInstant};
use std::error::Error;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

const SAMPLE_RATE: u32 = 48_000;
const QUEUE_FRAMES: usize = 4_800;
const TARGET_FRAMES: usize = 960;
const VOICE_BLOCK: usize = 480;

#[derive(Clone, Copy)]
enum Mode {
    Bypass,
    Gain,
    Voice(Option<(usize, usize)>, bool),
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let effect = parse_mode(&args)?;
    loop {
        if let Err(error) = run_streams(effect) {
            eprintln!("{error}; retrying in 2 seconds");
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn parse_mode(args: &[String]) -> Result<Mode, Box<dyn Error>> {
    let denoise = args.last().is_some_and(|arg| arg == "--denoise");
    let args = if denoise {
        &args[..args.len() - 1]
    } else {
        args
    };
    match args {
        [] if !denoise => Ok(Mode::Bypass),
        [mode] if mode == "bypass" && !denoise => Ok(Mode::Bypass),
        [mode] if mode == "gain" && !denoise => Ok(Mode::Gain),
        [mode] if mode == "voice" => Ok(Mode::Voice(None, denoise)),
        [mode, preset] if mode == "voice" => {
            let config = match preset.as_str() {
                "performance" => (960, 240),
                "balanced" => (1920, 480),
                "quality" => (2880, 720),
                _ => return Err("Unknown voice preset".into()),
            };
            Ok(Mode::Voice(Some(config), denoise))
        }
        [mode, window, interval] if mode == "voice" => {
            let window: usize = window.parse()?;
            let interval: usize = interval.parse()?;
            if !(256..=8192).contains(&window) || interval < 64 || interval > window / 2 {
                return Err("Window must be 256–8192 frames; interval must be 64–window/2 frames".into());
            }
            Ok(Mode::Voice(Some((window, interval)), denoise))
        }
        _ => Err("Usage: micrift [bypass|gain|voice [performance|balanced|quality|window interval] [--denoise]]".into()),
    }
}

fn run_streams(effect: Mode) -> Result<(), Box<dyn Error>> {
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
    let original_input = (
        input_config.sample_rate().0,
        input_config.channels(),
        input_config.sample_format(),
    );
    let original_output = (
        output_config.sample_rate().0,
        output_config.channels(),
        output_config.sample_format(),
    );
    let input_channels = input_config.channels() as usize;
    let output_channels = output_config.channels() as usize;
    let (mut producer, consumer) = rtrb::RingBuffer::<AudioSample>::new(QUEUE_FRAMES);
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
    let mut voice_worker = None;
    let mut consumer = if let Mode::Voice(config, denoise) = effect {
        let (producer, output) = rtrb::RingBuffer::new(QUEUE_FRAMES);
        let running = Arc::new(AtomicBool::new(true));
        let worker_running = Arc::clone(&running);
        let handle = std::thread::spawn(move || {
            voice_processing(consumer, producer, worker_running, config, denoise)
        });
        voice_worker = Some(VoiceWorker {
            running,
            handle: Some(handle),
        });
        output
    } else {
        consumer
    };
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
                let sample = if matches!(effect, Mode::Voice(..)) {
                    consumer.pop().ok()
                } else {
                    resampler.next(&mut consumer, step)
                };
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
                frame.fill(process(value, matches!(effect, Mode::Gain)));
            }
        },
        move |_| output_failed.store(true, Ordering::Relaxed),
        None,
    )?;
    let voice_worker = voice_worker;
    input_stream.play()?;
    output_stream.play()?;
    println!(
        "Input: {input_name} -> BlackHole 2ch; mode: {}",
        match effect {
            Mode::Bypass => "bypass",
            Mode::Gain => "gain",
            Mode::Voice(_, true) => "voice + denoise",
            Mode::Voice(_, false) => "voice",
        }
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
        if voice_worker.as_ref().is_some_and(|worker| {
            worker
                .handle
                .as_ref()
                .is_some_and(|handle| handle.is_finished())
        }) {
            return Err("Voice processing stopped".into());
        }
        if stream_stopped(
            failed.load(Ordering::Relaxed),
            input_count,
            previous_input,
            output_count,
            previous_output,
        ) {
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
        let current_input = input.default_input_config()?;
        let current_output = output.default_output_config()?;
        if format_changed(
            original_input,
            (
                current_input.sample_rate().0,
                current_input.channels(),
                current_input.sample_format(),
            ),
        ) || format_changed(
            original_output,
            (
                current_output.sample_rate().0,
                current_output.channels(),
                current_output.sample_format(),
            ),
        ) {
            return Err("Audio device format changed".into());
        }
        previous_input = input_count;
        previous_output = output_count;
    }
}

fn format_changed(original: (u32, u16, SampleFormat), current: (u32, u16, SampleFormat)) -> bool {
    original != current
}

fn stream_stopped(
    error: bool,
    input: u64,
    previous_input: u64,
    output: u64,
    previous_output: u64,
) -> bool {
    error || input == previous_input || output == previous_output
}

struct VoiceWorker {
    running: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for VoiceWorker {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            if handle.join().is_err() {
                eprintln!("Voice processing thread panicked");
            }
        }
    }
}

fn voice_processing(
    mut input: rtrb::Consumer<AudioSample>,
    mut output: rtrb::Producer<AudioSample>,
    running: Arc<AtomicBool>,
    config: Option<(usize, usize)>,
    denoise: bool,
) {
    let mut stretch = match config {
        Some((window, interval)) => signalsmith_stretch::Stretch::new(1, window, interval),
        None => signalsmith_stretch::Stretch::preset_cheaper(1, SAMPLE_RATE),
    };
    println!(
        "Signalsmith input/output latency: {}/{} frames",
        stretch.input_latency(),
        stretch.output_latency()
    );
    stretch.set_transpose_factor_semitones(4.0, None);
    stretch.set_formant_factor_semitones(2.0, true);
    let mut noise = denoise.then(nnnoiseless::DenoiseState::new);
    let mut noise_input = [0.0_f32; VOICE_BLOCK];
    let mut noise_output = [0.0_f32; VOICE_BLOCK];
    let mut resampler = DriftResampler::default();
    let mut source = [0.0_f32; VOICE_BLOCK];
    let mut processed = [0.0_f32; VOICE_BLOCK];
    while running.load(Ordering::Relaxed) {
        if output.slots() < VOICE_BLOCK || input.slots() < VOICE_BLOCK + 2 {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        let step = drift_step(input.slots());
        let mut ready = true;
        for sample in &mut source {
            if let Some(value) = resampler.next(&mut input, step) {
                *sample = value.value;
            } else {
                ready = false;
                break;
            }
        }
        if !ready {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        if let Some(state) = noise.as_mut() {
            for (dst, sample) in noise_input.iter_mut().zip(source) {
                *dst = sample.clamp(-1.0, 32767.0 / 32768.0) * 32768.0;
            }
            state.process_frame(&mut noise_output, &noise_input);
            for (sample, denoised) in source.iter_mut().zip(noise_output) {
                *sample = denoised / 32768.0;
            }
        }
        stretch.process(source, &mut processed);
        for value in processed {
            if output
                .push(AudioSample {
                    value,
                    captured: None,
                })
                .is_err()
            {
                break;
            }
        }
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
    #[test]
    fn stalled_or_failed_stream_needs_restart() {
        assert!(!stream_stopped(false, 2, 1, 2, 1));
        assert!(stream_stopped(true, 2, 1, 2, 1));
        assert!(stream_stopped(false, 1, 1, 2, 1));
        assert!(stream_stopped(false, 2, 1, 1, 1));
        assert!(!stream_stopped(false, 3, 2, 3, 2));
    }

    #[test]
    fn signalsmith_shifts_a_tone() {
        let mut stretch = signalsmith_stretch::Stretch::new(1, 1920, 480);
        stretch.set_transpose_factor_semitones(4.0, None);
        stretch.set_formant_factor_semitones(2.0, true);
        let mut output = Vec::new();
        for block in 0..375 {
            let mut input = [0.0; VOICE_BLOCK];
            for (i, sample) in input.iter_mut().enumerate() {
                let frame = block * VOICE_BLOCK + i;
                *sample = (2.0 * std::f32::consts::PI * 220.0 * frame as f32 / SAMPLE_RATE as f32)
                    .sin()
                    * 0.2;
            }
            let mut shifted = [0.0; VOICE_BLOCK];
            stretch.process(input, &mut shifted);
            output.extend(shifted);
        }
        let tail = &output[48_000..96_000];
        let crossings = tail
            .windows(2)
            .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
            .count();
        assert!(
            (267..=288).contains(&crossings),
            "unexpected pitch: {crossings} Hz"
        );
    }
    #[test]
    fn changed_rate_requires_rebuilding_streams() {
        let initial = (48_000, 1, SampleFormat::F32);
        assert!(!format_changed(initial, initial));
        assert!(format_changed(initial, (44_100, 1, SampleFormat::F32)));
        assert!(format_changed(initial, (48_000, 2, SampleFormat::F32)));
    }
    #[test]
    fn voice_configuration_rejects_invalid_values() {
        let args =
            |window: &str, interval: &str| vec!["voice".into(), window.into(), interval.into()];
        assert!(parse_mode(&args("1920", "480")).is_ok());
        assert!(parse_mode(&args("0", "0")).is_err());
        assert!(parse_mode(&args("1920", "1920")).is_err());
        assert!(parse_mode(&args("abc", "480")).is_err());
        assert!(matches!(
            parse_mode(&["voice".into(), "balanced".into(), "--denoise".into()]),
            Ok(Mode::Voice(Some((1920, 480)), true))
        ));
    }
    #[test]
    fn voice_worker_outputs_audio_with_and_without_denoising() {
        let mut outputs = Vec::new();
        for denoise in [false, true] {
            let (mut input, consumer) = rtrb::RingBuffer::new(QUEUE_FRAMES);
            let (producer, mut output) = rtrb::RingBuffer::new(QUEUE_FRAMES);
            for frame in 0..4000 {
                let sample =
                    (std::f32::consts::TAU * 220.0 * frame as f32 / SAMPLE_RATE as f32).sin() * 0.2;
                input
                    .push(AudioSample {
                        value: sample,
                        captured: None,
                    })
                    .unwrap();
            }
            let running = Arc::new(AtomicBool::new(true));
            let worker_running = Arc::clone(&running);
            let worker = std::thread::spawn(move || {
                voice_processing(
                    consumer,
                    producer,
                    worker_running,
                    Some((960, 240)),
                    denoise,
                )
            });
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while output.slots() < 2400 && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            running.store(false, Ordering::Relaxed);
            worker.join().unwrap();
            let mut samples = Vec::new();
            while let Ok(sample) = output.pop() {
                samples.push(sample.value);
            }
            assert!(samples.len() >= 2400);
            assert!(samples.iter().all(|sample| sample.is_finite()));
            assert!(samples.iter().any(|sample| sample.abs() > 0.001));
            outputs.push(samples);
        }
        assert!(outputs[0]
            .iter()
            .zip(&outputs[1])
            .any(|(a, b)| (a - b).abs() > 0.001));
    }
}
