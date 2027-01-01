//! Turns 16 kHz audio arriving in pieces of any size into converted audio, chunk by chunk.

use crate::dsp::{self, HOP, MEL_BINS};

pub type Error = Box<dyn std::error::Error + Send + Sync>;

pub const BN: usize = 256;
const WINDOW: usize = 19; // filter bank rows per content call
const STRIDE: usize = 16;
const OFFSET_INIT: i64 = 8;
const OFFSET_STEP: i64 = 4;
const CHUNK: usize = 12; // mel frames produced per step (120 ms)
const LOOK_AHEAD: usize = 4;
const HISTORY: usize = 64; // mel frames of context for the vocoder
const FADE: usize = 480;

/// The three networks. The implementation keeps the target voice and its own caches.
pub trait Model {
    /// `fbank` is 19 rows of [`MEL_BINS`]; returns 4 rows of [`BN`].
    fn content(&mut self, fbank: &[f32], offset: i64) -> Result<Vec<f32>, Error>;
    /// Turns noise `x` (rows of [`MEL_BINS`]) into mel frames in place; `cond` has as many rows of [`BN`].
    fn mel(&mut self, x: &mut [f32], cond: &[f32], offset: i64) -> Result<(), Error>;
    /// `mel` is row per frame; returns the real and imaginary parts, each `[SPEC_BINS][frames]`.
    fn vocode(&mut self, mel: &[f32]) -> Result<(Vec<f32>, Vec<f32>), Error>;
}

const SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// A model whose caches can be emptied.
pub trait Reset {
    fn reset(&mut self);
}

pub struct Stream<M> {
    model: M,
    audio: Vec<f32>,
    fbank: Vec<f32>,
    content_offset: i64,
    previous_bn: Vec<f32>,
    bn_seen: usize,
    cond: Vec<f32>,
    noise: Vec<f32>,
    random: u64,
    offset: i64,
    history: Vec<f32>,
    tail: Vec<f32>,
}

impl<M: Model> Stream<M> {
    pub fn new(model: M) -> Self {
        Self {
            model,
            audio: Vec::new(),
            fbank: Vec::new(),
            content_offset: OFFSET_INIT,
            previous_bn: Vec::new(),
            bn_seen: 0,
            cond: Vec::new(),
            noise: Vec::new(),
            random: SEED,
            offset: 0,
            history: Vec::new(),
            tail: Vec::new(),
        }
    }

    /// Forgets all audio heard so far; the model is kept.
    pub fn reset(&mut self)
    where
        M: Reset,
    {
        self.model.reset();
        self.audio.clear();
        self.fbank.clear();
        self.content_offset = OFFSET_INIT;
        self.previous_bn.clear();
        self.bn_seen = 0;
        self.cond.clear();
        self.noise.clear();
        self.random = SEED;
        self.offset = 0;
        self.history.clear();
        self.tail.clear();
    }

    /// Returns whatever became ready, often nothing.
    pub fn feed(&mut self, samples: &[f32]) -> Result<Vec<f32>, Error> {
        self.audio.extend_from_slice(samples);
        let rows = dsp::fbank(&self.audio);
        self.audio.drain(..rows.len() / MEL_BINS * HOP);
        self.fbank.extend(rows);
        while self.fbank.len() >= WINDOW * MEL_BINS {
            let bn = self
                .model
                .content(&self.fbank[..WINDOW * MEL_BINS], self.content_offset)?;
            self.fbank.drain(..STRIDE * MEL_BINS);
            self.content_offset += OFFSET_STEP;
            if self.content_offset > 4000 {
                self.content_offset = 100; // the encoder only knows 5000 positions (about 200 s)
            }
            self.upsample(&bn);
        }
        let mut out = Vec::new();
        while self.cond.len() >= (CHUNK + LOOK_AHEAD) * BN {
            self.chunk(&mut out)?;
        }
        Ok(out)
    }

    /// Four mel frames per content frame, linear; the newest ones hold the last value.
    fn upsample(&mut self, bn: &[f32]) {
        let mut known = std::mem::take(&mut self.previous_bn);
        let old = known.len() / BN;
        known.extend_from_slice(bn);
        let rows = known.len() / BN;
        let first = self.bn_seen - old;
        for j in 4 * self.bn_seen..4 * (self.bn_seen + rows - old) {
            let position = (j as f64 / 4.0 - first as f64).min((rows - 1) as f64);
            let low = (position as usize).min(rows.saturating_sub(2));
            let high = (low + 1).min(rows - 1);
            let weight = position - low as f64;
            for c in 0..BN {
                // Computed in f64 like numpy: the quantised model reacts to the last bit.
                let (a, b) = (known[low * BN + c], known[high * BN + c]);
                self.cond
                    .push(((1.0 - weight) * f64::from(a) + weight * f64::from(b)) as f32);
            }
        }
        self.bn_seen += rows - old;
        self.previous_bn = known.split_off((rows - 1) * BN);
    }

    fn chunk(&mut self, out: &mut Vec<f32>) -> Result<(), Error> {
        let size = CHUNK + LOOK_AHEAD;
        while self.noise.len() < size * MEL_BINS {
            let sample = self.gaussian();
            self.noise.push(sample);
        }
        let mut x = self.noise[..size * MEL_BINS].to_vec();
        self.model
            .mel(&mut x, &self.cond[..size * BN], self.offset)?;
        let past = self.history.len() / MEL_BINS;
        let mut window = self.history.clone();
        window.extend_from_slice(&x);
        let (re, im) = self.model.vocode(&window)?;
        let wave = dsp::istft(&re, &im);
        let (start, length) = (past * HOP, CHUNK * HOP);
        let mut piece = wave[start..start + length].to_vec();
        // Crossfade with what the previous chunk predicted for this spot.
        let fade = FADE.min(self.tail.len());
        for i in 0..fade {
            let w = 0.5 - 0.5 * (std::f32::consts::PI * (i as f32 + 0.5) / fade as f32).cos();
            piece[i] = self.tail[i] * (1.0 - w) + piece[i] * w;
        }
        out.extend(piece);
        self.tail = wave[start + length..].to_vec();
        self.history.extend_from_slice(&x[..CHUNK * MEL_BINS]);
        let excess = self.history.len().saturating_sub(HISTORY * MEL_BINS);
        self.history.drain(..excess);
        self.cond.drain(..CHUNK * BN);
        self.noise.drain(..CHUNK * MEL_BINS);
        self.offset += CHUNK as i64;
        Ok(())
    }

    /// Normal noise for the model (xorshift and Box-Muller; repeatable).
    fn gaussian(&mut self) -> f32 {
        let mut uniform = || {
            self.random ^= self.random << 13;
            self.random ^= self.random >> 7;
            self.random ^= self.random << 17;
            ((self.random >> 11) as f64 + 0.5) / (1u64 << 53) as f64
        };
        let (a, b) = (uniform(), uniform());
        ((-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::SPEC_BINS;

    struct Silent;

    impl Model for Silent {
        fn content(&mut self, _: &[f32], _: i64) -> Result<Vec<f32>, Error> {
            Ok(vec![0.0; 4 * BN])
        }
        fn mel(&mut self, x: &mut [f32], cond: &[f32], _: i64) -> Result<(), Error> {
            assert_eq!(x.len() / MEL_BINS, cond.len() / BN);
            Ok(())
        }
        fn vocode(&mut self, mel: &[f32]) -> Result<(Vec<f32>, Vec<f32>), Error> {
            let size = SPEC_BINS * (mel.len() / MEL_BINS);
            Ok((vec![0.0; size], vec![0.0; size]))
        }
    }

    #[test]
    fn output_keeps_pace_with_input() {
        let mut stream = Stream::new(Silent);
        let produced: usize = (0..1000)
            .map(|_| stream.feed(&[0.0; 160]).unwrap().len())
            .sum();
        // 10 s in; at most one content window and one chunk with its look-ahead are still inside.
        assert!((150_000..=160_000).contains(&produced), "{produced}");
    }

    #[test]
    fn piece_size_does_not_change_the_result() {
        let (mut a, mut b) = (Stream::new(Silent), Stream::new(Silent));
        let whole = a.feed(&[0.0; 32_000]).unwrap().len();
        let pieces: usize = (0..200).map(|_| b.feed(&[0.0; 160]).unwrap().len()).sum();
        assert_eq!(whole, pieces);
    }
}
