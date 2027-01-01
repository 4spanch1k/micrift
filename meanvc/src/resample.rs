//! Streaming 48 kHz <-> 16 kHz conversion: a windowed-sinc low-pass and a factor of three.

use std::f32::consts::PI;

pub const FACTOR: usize = 3;
const TAPS: usize = 97;
const CUTOFF: f32 = 7_600.0 / 48_000.0; // just under the 8 kHz limit of 16 kHz audio

pub struct LowPass {
    taps: [f32; TAPS],
    past: Vec<f32>,
    phase: usize,
}

impl Default for LowPass {
    fn default() -> Self {
        let middle = (TAPS / 2) as f32;
        let mut taps = [0.0; TAPS];
        for (i, tap) in taps.iter_mut().enumerate() {
            let x = i as f32 - middle;
            let sinc = if x == 0.0 {
                2.0 * CUTOFF
            } else {
                (2.0 * PI * CUTOFF * x).sin() / (PI * x)
            };
            let a = 2.0 * PI * i as f32 / (TAPS - 1) as f32;
            let blackman = 0.42 - 0.5 * a.cos() + 0.08 * (2.0 * a).cos();
            *tap = sinc * blackman;
        }
        let sum: f32 = taps.iter().sum();
        taps.iter_mut().for_each(|t| *t /= sum);
        Self {
            taps,
            past: vec![0.0; TAPS - 1],
            phase: 0,
        }
    }
}

impl LowPass {
    fn filter(&self, end: usize) -> f32 {
        self.past[end + 1 - TAPS..=end]
            .iter()
            .zip(&self.taps)
            .map(|(x, t)| x * t)
            .sum()
    }

    fn forget(&mut self) {
        let old = self.past.len() - (TAPS - 1);
        self.past.drain(..old);
    }

    /// 48 kHz in, 16 kHz out.
    pub fn down(&mut self, samples: &[f32]) -> Vec<f32> {
        let mut out = Vec::with_capacity(samples.len() / FACTOR + 1);
        for &sample in samples {
            self.past.push(sample);
            if self.phase == 0 {
                out.push(self.filter(self.past.len() - 1));
            }
            self.phase = (self.phase + 1) % FACTOR;
        }
        self.forget();
        out
    }

    /// 16 kHz in, 48 kHz out.
    pub fn up(&mut self, samples: &[f32]) -> Vec<f32> {
        let mut out = Vec::with_capacity(samples.len() * FACTOR);
        for &sample in samples {
            for i in 0..FACTOR {
                // Zeros between the samples; the gain makes up for them.
                self.past
                    .push(if i == 0 { sample * FACTOR as f32 } else { 0.0 });
                out.push(self.filter(self.past.len() - 1));
            }
        }
        self.forget();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, rate: f32, count: usize) -> Vec<f32> {
        (0..count)
            .map(|i| (2.0 * PI * hz * i as f32 / rate).sin())
            .collect()
    }

    fn level(x: &[f32]) -> f32 {
        let middle = &x[200..x.len() - 200];
        (2.0 * middle.iter().map(|v| v * v).sum::<f32>() / middle.len() as f32).sqrt()
    }

    #[test]
    fn keeps_speech_and_removes_what_would_fold_back() {
        let speech = LowPass::default().down(&tone(1_000.0, 48_000.0, 48_000));
        assert_eq!(speech.len(), 16_000);
        assert!((level(&speech) - 1.0).abs() < 0.01);
        assert!(level(&LowPass::default().down(&tone(12_000.0, 48_000.0, 48_000))) < 0.01);
        let up = LowPass::default().up(&tone(1_000.0, 16_000.0, 16_000));
        assert_eq!(up.len(), 48_000);
        assert!((level(&up) - 1.0).abs() < 0.01);
    }

    #[test]
    fn piece_size_does_not_change_the_result() {
        let input = tone(700.0, 48_000.0, 4_800);
        let whole = LowPass::default().down(&input);
        let mut filter = LowPass::default();
        let pieces: Vec<f32> = input.chunks(113).flat_map(|c| filter.down(c)).collect();
        assert_eq!(whole, pieces);
    }
}
