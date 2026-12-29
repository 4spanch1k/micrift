//! Settings and status shared between the caller, the worker and the audio callbacks.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::Mutex;

/// Number of blocks kept for the waveform: 200 blocks of 10 ms.
pub const HISTORY: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// Signalsmith window and interval in frames; a zero window is the cheaper preset.
    pub window: (usize, usize),
    pub pitch: f32,
    pub formant: f32,
    /// When false the voice is not shifted; noise removal still applies.
    pub voice: bool,
    pub denoise: bool,
    pub muted: bool,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            window: (4096, 1024),
            pitch: 4.0,
            formant: 2.0,
            voice: true,
            denoise: false,
            muted: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum State {
    #[default]
    Stopped = 0,
    Starting = 1,
    Running = 2,
    Failed = 3,
}

#[derive(Clone, Copy, Debug)]
pub struct Snapshot {
    pub state: State,
    pub dropped: u64,
    pub missing: u64,
    /// Signalsmith-reported processing latency, not end-to-end latency.
    pub latency_frames: usize,
}

/// Only atomics are read from the audio callbacks; the mutex guards the error text.
pub(crate) struct Shared {
    window: AtomicU64,
    pitch: AtomicU32,
    formant: AtomicU32,
    voice: AtomicBool,
    pub(crate) denoise: AtomicBool,
    pub(crate) muted: AtomicBool,
    state: AtomicU8,
    pub(crate) dropped: AtomicU64,
    pub(crate) missing: AtomicU64,
    latency: AtomicUsize,
    error: Mutex<String>,
    input_levels: [AtomicU32; HISTORY],
    output_levels: [AtomicU32; HISTORY],
    blocks: AtomicUsize,
}

impl Default for Shared {
    fn default() -> Self {
        let shared = Self {
            window: AtomicU64::new(0),
            pitch: AtomicU32::new(0),
            formant: AtomicU32::new(0),
            voice: AtomicBool::new(false),
            denoise: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            state: AtomicU8::new(State::Stopped as u8),
            dropped: AtomicU64::new(0),
            missing: AtomicU64::new(0),
            latency: AtomicUsize::new(0),
            error: Mutex::new(String::new()),
            input_levels: std::array::from_fn(|_| AtomicU32::new(0)),
            output_levels: std::array::from_fn(|_| AtomicU32::new(0)),
            blocks: AtomicUsize::new(0),
        };
        shared.set_params(Params::default());
        shared
    }
}

impl Shared {
    pub(crate) fn set_params(&self, params: Params) {
        // One atomic keeps window and interval consistent with each other.
        let window = (params.window.0 as u64) << 32 | params.window.1 as u64;
        self.window.store(window, Ordering::Relaxed);
        let finite = |value: f32| if value.is_finite() { value } else { 0.0 };
        let pitch = finite(params.pitch).clamp(-24.0, 24.0);
        let formant = finite(params.formant).clamp(-24.0, 24.0);
        self.pitch.store(pitch.to_bits(), Ordering::Relaxed);
        self.formant.store(formant.to_bits(), Ordering::Relaxed);
        self.voice.store(params.voice, Ordering::Relaxed);
        self.denoise.store(params.denoise, Ordering::Relaxed);
        self.muted.store(params.muted, Ordering::Relaxed);
    }

    pub(crate) fn params(&self) -> Params {
        let window = self.window.load(Ordering::Relaxed);
        Params {
            window: ((window >> 32) as usize, window as u32 as usize),
            pitch: f32::from_bits(self.pitch.load(Ordering::Relaxed)),
            formant: f32::from_bits(self.formant.load(Ordering::Relaxed)),
            voice: self.voice.load(Ordering::Relaxed),
            denoise: self.denoise.load(Ordering::Relaxed),
            muted: self.muted.load(Ordering::Relaxed),
        }
    }

    pub(crate) fn set_state(&self, state: State) {
        self.state.store(state as u8, Ordering::Relaxed);
    }

    pub(crate) fn set_running(&self) {
        self.error_slot().clear();
        self.set_state(State::Running);
    }

    pub(crate) fn set_error(&self, error: String) {
        *self.error_slot() = error;
        self.set_state(State::Failed);
    }

    pub(crate) fn error(&self) -> String {
        self.error_slot().clone()
    }

    fn error_slot(&self) -> std::sync::MutexGuard<'_, String> {
        self.error
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn set_latency(&self, frames: usize) {
        self.latency.store(frames, Ordering::Relaxed);
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        Snapshot {
            state: match self.state.load(Ordering::Relaxed) {
                1 => State::Starting,
                2 => State::Running,
                3 => State::Failed,
                _ => State::Stopped,
            },
            dropped: self.dropped.load(Ordering::Relaxed),
            missing: self.missing.load(Ordering::Relaxed),
            latency_frames: self.latency.load(Ordering::Relaxed),
        }
    }

    pub(crate) fn push_levels(&self, input: f32, output: f32) {
        let block = self.blocks.load(Ordering::Relaxed);
        self.input_levels[block % HISTORY].store(input.to_bits(), Ordering::Relaxed);
        self.output_levels[block % HISTORY].store(output.to_bits(), Ordering::Relaxed);
        self.blocks.store(block.wrapping_add(1), Ordering::Release);
    }

    /// Copies the newest levels, oldest first, and returns how many were written.
    pub(crate) fn waveform(&self, input: &mut [f32], output: &mut [f32]) -> usize {
        let end = self.blocks.load(Ordering::Acquire);
        let count = input.len().min(output.len()).min(HISTORY).min(end);
        for (index, block) in (end - count..end).enumerate() {
            let slot = block % HISTORY;
            input[index] = f32::from_bits(self.input_levels[slot].load(Ordering::Relaxed));
            output[index] = f32::from_bits(self.output_levels[slot].load(Ordering::Relaxed));
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_round_trip_and_reject_bad_shifts() {
        let shared = Shared::default();
        let params = Params {
            window: (2880, 720),
            pitch: -3.5,
            formant: 1.0,
            voice: false,
            denoise: true,
            muted: true,
        };
        shared.set_params(params);
        assert_eq!(shared.params(), params);
        shared.set_params(Params {
            pitch: f32::NAN,
            formant: 99.0,
            ..params
        });
        assert_eq!(shared.params().pitch, 0.0);
        assert_eq!(shared.params().formant, 24.0);
    }

    #[test]
    fn waveform_returns_newest_blocks_oldest_first() {
        let shared = Shared::default();
        let (mut input, mut output) = ([0.0; 3], [0.0; 3]);
        assert_eq!(shared.waveform(&mut input, &mut output), 0);
        for block in 0..HISTORY + 5 {
            shared.push_levels(block as f32, -(block as f32));
        }
        assert_eq!(shared.waveform(&mut input, &mut output), 3);
        assert_eq!(input, [202.0, 203.0, 204.0]);
        assert_eq!(output, [-202.0, -203.0, -204.0]);
    }
}
