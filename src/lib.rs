//! Micrift audio engine: microphone -> local DSP -> BlackHole 2ch.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig, StreamInstant};
use std::error::Error;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

mod ai;
mod control;
pub mod ffi;

use control::Shared;
pub use control::{Params, Snapshot, State, HISTORY};

/// What the session does besides the built-in effects, fixed until it is restarted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    /// Folder with the AI voice (ONNX Runtime, models, voice sample); replaces the voice effect.
    pub ai: Option<std::path::PathBuf>,
    /// Play into the default output device (headphones) instead of BlackHole.
    pub headphones: bool,
}

const SAMPLE_RATE: u32 = 48_000;
const QUEUE_FRAMES: usize = 4_800;
const TARGET_FRAMES: usize = 960;
const VOICE_BLOCK: usize = 480;
/// Above 8 kHz the pitch shift eases off, which keeps consonants from sounding metallic.
const TONALITY_LIMIT: f32 = 8_000.0 / SAMPLE_RATE as f32;
/// Processed audio kept ahead of the output device (20 ms).
const OUTPUT_TARGET: usize = 960;
const TICK: Duration = Duration::from_millis(50);
/// Stream health is checked every 5 s.
const HEALTH_TICKS: u32 = 100;
const RETRY_TICKS: u32 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Bypass,
    Gain,
    Voice,
}

/// A running (or stopped) audio session that can be adjusted while it plays.
#[derive(Default)]
pub struct Engine {
    shared: Arc<Shared>,
    session: Option<(Arc<AtomicBool>, std::thread::JoinHandle<()>)>,
    route: Route,
}

impl Engine {
    pub fn new(params: Params) -> Self {
        let engine = Self::default();
        engine.set_params(params);
        engine
    }

    pub fn set_params(&self, params: Params) {
        self.shared.set_params(params);
    }

    /// Takes effect at the next `start`.
    pub fn set_route(&mut self, route: Route) {
        self.route = route;
    }

    pub fn snapshot(&self) -> Snapshot {
        self.shared.snapshot()
    }

    pub fn error(&self) -> String {
        self.shared.error()
    }

    /// Peak levels of the last blocks of microphone and processed audio, oldest first.
    pub fn waveform(&self, input: &mut [f32], output: &mut [f32]) -> usize {
        self.shared.waveform(input, output)
    }

    /// Starts on a background thread, restarting after device errors until `stop`.
    /// `device` is an input device name; `None` follows the system default.
    pub fn start(&mut self, mode: Mode, device: Option<String>) {
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let shared = Arc::clone(&self.shared);
        let route = self.route.clone();
        shared.set_state(State::Starting);
        let handle = std::thread::spawn(move || {
            while !thread_stop.load(Ordering::Relaxed) {
                if let Err(error) =
                    run_streams(mode, &route, device.as_deref(), &shared, &thread_stop)
                {
                    eprintln!("{error}; retrying in 2 seconds");
                    shared.set_error(error.to_string());
                    for _ in 0..RETRY_TICKS {
                        if thread_stop.load(Ordering::Relaxed) {
                            break;
                        }
                        std::thread::sleep(TICK);
                    }
                }
            }
        });
        self.session = Some((stop, handle));
    }

    pub fn stop(&mut self) {
        if let Some((stop, handle)) = self.session.take() {
            stop.store(true, Ordering::Relaxed);
            if handle.join().is_err() {
                eprintln!("Audio session thread panicked");
            }
        }
        self.shared.set_state(State::Stopped);
    }

    /// Blocks while the session runs (used by the command-line tool).
    pub fn wait(mut self) {
        if let Some((_, handle)) = self.session.take() {
            if handle.join().is_err() {
                eprintln!("Audio session thread panicked");
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Names of the microphones that can be selected (BlackHole excluded).
pub fn input_device_names() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|devices| {
            devices
                .filter_map(|device| device.name().ok())
                .filter(|name| !name.starts_with("BlackHole"))
                .collect()
        })
        .unwrap_or_default()
}

pub fn has_blackhole() -> bool {
    cpal::default_host()
        .output_devices()
        .is_ok_and(|mut devices| {
            devices.any(|device| device.name().is_ok_and(|name| name == "BlackHole 2ch"))
        })
}

fn run_streams(
    effect: Mode,
    route: &Route,
    device: Option<&str>,
    shared: &Arc<Shared>,
    stop: &AtomicBool,
) -> Result<(), Box<dyn Error>> {
    let host = cpal::default_host();
    let input = match device {
        Some(wanted) => host
            .input_devices()?
            .find(|device| device.name().is_ok_and(|name| name == wanted))
            .ok_or("Selected microphone not found")?,
        None => host
            .default_input_device()
            .ok_or("No default input device")?,
    };
    let input_name = input.name()?;
    if input_name == "BlackHole 2ch" {
        return Err("Input is BlackHole; select a physical microphone to avoid feedback".into());
    }
    let output = if route.headphones {
        host.default_output_device()
            .ok_or("No default output device")?
    } else {
        host.output_devices()?
            .find(|device| device.name().is_ok_and(|name| name == "BlackHole 2ch"))
            .ok_or("BlackHole 2ch output device not found")?
    };
    let output_name = output.name()?;
    if route.headphones && is_loudspeaker(&output_name) {
        return Err("Connect headphones: speakers would feed back into the mic".into());
    }
    if route.headphones && output_name == "BlackHole 2ch" {
        return Err("Choose your headphones as the sound output in macOS".into());
    }
    // Loading takes a few seconds, so it happens before the microphone opens.
    let ai = route.ai.as_deref().map(ai::load).transpose()?;
    let queue_frames = if ai.is_some() {
        ai::QUEUE_FRAMES
    } else {
        QUEUE_FRAMES
    };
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
    let (mut producer, consumer) = rtrb::RingBuffer::<AudioSample>::new(queue_frames);
    let dropped = Arc::new(AtomicU64::new(0));
    let missing = Arc::new(AtomicU64::new(0));
    shared.dropped.store(0, Ordering::Relaxed);
    shared.missing.store(0, Ordering::Relaxed);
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
    let is_ai = ai.is_some();
    let mut consumer = if effect == Mode::Voice || is_ai {
        let (producer, output) = rtrb::RingBuffer::new(queue_frames);
        let running = Arc::new(AtomicBool::new(true));
        let worker_running = Arc::clone(&running);
        let worker_shared = Arc::clone(shared);
        let handle = std::thread::spawn(move || match ai {
            Some(stream) => {
                ai::processing(stream, consumer, producer, worker_running, worker_shared)
            }
            None => voice_processing(consumer, producer, worker_running, worker_shared),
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
    let output_shared = Arc::clone(shared);
    let mut resampler = DriftResampler::default();
    let mut started = false;
    let output_stream = output.build_output_stream(
        &StreamConfig::from(output_config),
        move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
            output_progress.fetch_add(1, Ordering::Relaxed);
            let step = drift_step(consumer.slots());
            let mut measured = false;
            if is_ai {
                ai::drop_backlog(&mut consumer);
            }
            for (index, frame) in data.chunks_exact_mut(output_channels).enumerate() {
                let sample = if effect == Mode::Voice || is_ai {
                    consumer.pop().ok()
                } else {
                    resampler.next(&mut consumer, step)
                };
                let value = match sample {
                    Some(sample) => {
                        started = true;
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
                        // Silence before the first sample is startup, not loss.
                        if started {
                            output_missing.fetch_add(1, Ordering::Relaxed);
                        }
                        0.0
                    }
                };
                let value = process(value, effect == Mode::Gain);
                let muted = output_shared.muted.load(Ordering::Relaxed);
                frame.fill(if muted { 0.0 } else { value });
            }
        },
        move |_| output_failed.store(true, Ordering::Relaxed),
        None,
    )?;
    let voice_worker = voice_worker;
    input_stream.play()?;
    output_stream.play()?;
    println!(
        "Input: {input_name} -> {output_name}; mode: {}",
        match effect {
            _ if is_ai => "AI voice",
            Mode::Bypass => "bypass",
            Mode::Gain => "gain",
            Mode::Voice if shared.denoise.load(Ordering::Relaxed) => "voice + denoise",
            Mode::Voice => "voice",
        }
    );
    shared.set_running();
    let mut previous_input = 0;
    let mut previous_output = 0;
    let mut ticks = 0_u32;
    loop {
        std::thread::sleep(TICK);
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        shared
            .dropped
            .store(dropped.load(Ordering::Relaxed), Ordering::Relaxed);
        shared
            .missing
            .store(missing.load(Ordering::Relaxed), Ordering::Relaxed);
        if voice_worker.as_ref().is_some_and(|worker| {
            worker
                .handle
                .as_ref()
                .is_some_and(|handle| handle.is_finished())
        }) {
            return Err("Voice processing stopped".into());
        }
        if failed.load(Ordering::Relaxed) {
            return Err("Audio stream stopped".into());
        }
        ticks += 1;
        if ticks < HEALTH_TICKS {
            continue;
        }
        ticks = 0;
        let input_count = input_ticks.load(Ordering::Relaxed);
        let output_count = output_ticks.load(Ordering::Relaxed);
        println!(
            "Dropped input: {}, missing output: {}, estimated latency p50/p95: {:?}/{:?} ms",
            dropped.load(Ordering::Relaxed),
            missing.load(Ordering::Relaxed),
            percentile(&latency, 50),
            percentile(&latency, 95)
        );
        if stream_stopped(
            failed.load(Ordering::Relaxed),
            input_count,
            previous_input,
            output_count,
            previous_output,
        ) {
            return Err("Audio stream stopped".into());
        }
        if device.is_none()
            && host
                .default_input_device()
                .and_then(|device| device.name().ok())
                .as_deref()
                != Some(&input_name)
        {
            return Err("Default input changed".into());
        }
        if route.headphones
            && host
                .default_output_device()
                .and_then(|device| device.name().ok())
                .as_deref()
                != Some(&output_name)
        {
            return Err("Default output changed".into());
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

/// Built-in speakers, by their English and Russian names.
fn is_loudspeaker(name: &str) -> bool {
    name.contains("Speakers") || name.contains("Динамики")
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

/// The stretcher for a window/interval pair; a zero window selects the cheaper preset.
fn new_stretch((window, interval): (usize, usize)) -> signalsmith_stretch::Stretch {
    let stretch = if window == 0 {
        signalsmith_stretch::Stretch::preset_cheaper(1, SAMPLE_RATE)
    } else {
        signalsmith_stretch::Stretch::new(1, window, interval)
    };
    println!(
        "Signalsmith input/output latency: {}/{} frames",
        stretch.input_latency(),
        stretch.output_latency()
    );
    stretch
}

/// Whether the worker should process another block, given the frames waiting on each side.
fn block_ready(input_queued: usize, output_queued: usize) -> bool {
    output_queued < OUTPUT_TARGET && input_queued >= VOICE_BLOCK + 2
}

fn voice_processing(
    mut input: rtrb::Consumer<AudioSample>,
    mut output: rtrb::Producer<AudioSample>,
    running: Arc<AtomicBool>,
    shared: Arc<Shared>,
) {
    let mut config = None;
    // 0 is the dry voice, 1 the shifted one.
    let mut wet = None;
    let mut stretch = None;
    let mut shift = None;
    let mut noise: Option<Box<nnnoiseless::DenoiseState>> = None;
    let mut noise_input = [0.0_f32; VOICE_BLOCK];
    let mut noise_output = [0.0_f32; VOICE_BLOCK];
    let mut resampler = DriftResampler::default();
    let mut source = [0.0_f32; VOICE_BLOCK];
    let mut processed = [0.0_f32; VOICE_BLOCK];
    while running.load(Ordering::Relaxed) {
        if !block_ready(input.slots(), QUEUE_FRAMES - output.slots()) {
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
        // Settings are picked up between blocks. Rebuilding allocates, which is
        // fine here: this is the worker thread, not an audio callback.
        let params = shared.params();
        if config != Some(params.window) {
            config = Some(params.window);
            let new = new_stretch(params.window);
            shared.set_latency(new.input_latency() + new.output_latency());
            stretch = Some(new);
            shift = None;
        }
        let Some(stretch) = stretch.as_mut() else {
            continue;
        };
        if shift != Some((params.pitch, params.formant)) {
            shift = Some((params.pitch, params.formant));
            stretch.set_transpose_factor_semitones(params.pitch, Some(TONALITY_LIMIT));
            stretch.set_formant_factor_semitones(params.formant, true);
        }
        let microphone_peak = peak(&source);
        if params.denoise {
            let state = noise.get_or_insert_with(nnnoiseless::DenoiseState::new);
            for (dst, sample) in noise_input.iter_mut().zip(source) {
                *dst = sample.clamp(-1.0, 32767.0 / 32768.0) * 32768.0;
            }
            state.process_frame(&mut noise_output, &noise_input);
            for (sample, denoised) in source.iter_mut().zip(noise_output) {
                *sample = denoised / 32768.0;
            }
        } else {
            noise = None;
        }
        // The stretcher keeps running while the voice is off, so that switching
        // it back on does not replay stale audio.
        stretch.process(source, &mut processed);
        let target = if params.voice { 1.0 } else { 0.0 };
        let from: f32 = *wet.get_or_insert(target);
        wet = Some(target);
        for (index, (out, dry)) in processed.iter_mut().zip(source).enumerate() {
            let mix = from + (target - from) * (index + 1) as f32 / VOICE_BLOCK as f32;
            *out = dry + (*out - dry) * mix;
        }
        let block = &processed;
        shared.push_levels(
            microphone_peak,
            if params.muted { 0.0 } else { peak(block) },
        );
        for &value in block {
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

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |max, sample| max.max(sample.abs()))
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
    fn worker_does_not_pile_up_latency() {
        const CALLBACK: usize = 512;
        // Microphone clock relative to the output clock.
        for drift in [0.999, 1.0, 1.001] {
            let (mut mic, mut input) = rtrb::RingBuffer::new(QUEUE_FRAMES);
            let mut resampler = DriftResampler::default();
            let sample = AudioSample {
                value: 0.5,
                captured: None,
            };
            let (mut output, mut fraction, mut underruns, mut worst) = (0_usize, 0.0_f64, 0, 0);
            // 60 s of device callbacks, the worker running whenever it is allowed to.
            for callback in 0..5_625 {
                fraction += CALLBACK as f64 * drift;
                for _ in 0..fraction as usize {
                    assert!(mic.push(sample).is_ok(), "input overflowed");
                }
                fraction -= fraction.floor();
                while block_ready(input.slots(), output) {
                    let step = drift_step(input.slots());
                    if (0..VOICE_BLOCK).any(|_| resampler.next(&mut input, step).is_none()) {
                        break;
                    }
                    output += VOICE_BLOCK;
                }
                if callback > 1_000 {
                    worst = worst.max(input.slots() + output);
                    underruns += usize::from(output < CALLBACK);
                }
                output = output.saturating_sub(CALLBACK);
            }
            assert_eq!(underruns, 0, "drift {drift}");
            assert!(worst <= 3_000, "drift {drift}: {worst} frames queued");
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
            let shared = Arc::new(Shared::default());
            shared.set_params(Params {
                window: (960, 240),
                denoise,
                ..Params::default()
            });
            let worker = std::thread::spawn(move || {
                voice_processing(consumer, producer, worker_running, shared)
            });
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            // Consume as the output device would: the worker only runs slightly ahead.
            let mut samples = Vec::new();
            while samples.len() < 2400 && std::time::Instant::now() < deadline {
                while let Ok(sample) = output.pop() {
                    samples.push(sample.value);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            running.store(false, Ordering::Relaxed);
            worker.join().unwrap();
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
