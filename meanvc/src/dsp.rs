//! Filter bank features and inverse STFT, matching the model's `pipeline.py`.

use rustfft::{num_complex::Complex, FftPlanner};
use std::f64::consts::PI;

pub const HOP: usize = 160;
pub const FBANK_WINDOW: usize = 400;
pub const MEL_BINS: usize = 80;
pub const N_FFT: usize = 640;
pub const SPEC_BINS: usize = N_FFT / 2 + 1;

/// Kaldi filter bank of 16 kHz audio in -1..1: one row of [`MEL_BINS`] per 10 ms.
pub fn fbank(wave: &[f32]) -> Vec<f32> {
    const NFFT: usize = 512;
    if wave.len() < FBANK_WINDOW {
        return Vec::new();
    }
    let count = 1 + (wave.len() - FBANK_WINDOW) / HOP;
    // The official scripts divide 16-bit samples by 32767, then scale back by 32768.
    let scale = (32768.0_f32 / 32767.0, 32768.0_f64);
    let window: Vec<f64> = (0..FBANK_WINDOW)
        .map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / (FBANK_WINDOW - 1) as f64).cos()).powf(0.85))
        .collect();
    let mel = |hz: f64| 1127.0 * (1.0 + hz / 700.0).ln();
    let (low, high) = (mel(20.0), mel(8000.0));
    let center = |i: usize| low + (high - low) * i as f64 / (MEL_BINS + 1) as f64;
    let mut bank = vec![0.0_f64; MEL_BINS * (NFFT / 2)];
    for m in 0..MEL_BINS {
        let (l, c, r) = (center(m), center(m + 1), center(m + 2));
        for k in 0..NFFT / 2 {
            let f = mel(k as f64 * 16000.0 / NFFT as f64);
            bank[m * (NFFT / 2) + k] = ((f - l) / (c - l)).min((r - f) / (r - c)).max(0.0);
        }
    }
    let fft = FftPlanner::<f64>::new().plan_fft_forward(NFFT);
    let mut out = Vec::with_capacity(count * MEL_BINS);
    let mut frame = [0.0_f64; FBANK_WINDOW];
    let mut spectrum = vec![Complex::new(0.0, 0.0); NFFT];
    for n in 0..count {
        for (to, from) in frame.iter_mut().zip(&wave[n * HOP..]) {
            *to = f64::from(from * scale.0) * scale.1;
        }
        let mean = frame.iter().sum::<f64>() / FBANK_WINDOW as f64;
        frame.iter_mut().for_each(|x| *x -= mean);
        for i in (1..FBANK_WINDOW).rev() {
            frame[i] -= 0.97 * frame[i - 1];
        }
        frame[0] -= 0.97 * frame[0];
        spectrum.fill(Complex::new(0.0, 0.0));
        for i in 0..FBANK_WINDOW {
            spectrum[i].re = frame[i] * window[i];
        }
        fft.process(&mut spectrum);
        for m in 0..MEL_BINS {
            let energy: f64 = (0..NFFT / 2)
                .map(|k| spectrum[k].norm_sqr() * bank[m * (NFFT / 2) + k])
                .sum();
            out.push(energy.max(f64::from(f32::EPSILON)).ln() as f32);
        }
    }
    out
}

/// Centered inverse STFT. `re` and `im` are `[SPEC_BINS][frames]`, as the vocoder returns them.
pub fn istft(re: &[f32], im: &[f32]) -> Vec<f32> {
    let frames = re.len() / SPEC_BINS;
    if frames < 2 {
        return Vec::new();
    }
    let window: Vec<f64> = (0..N_FFT)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / N_FFT as f64).cos())
        .collect();
    let fft = FftPlanner::<f64>::new().plan_fft_inverse(N_FFT);
    let size = (frames - 1) * HOP + N_FFT;
    let (mut y, mut envelope) = (vec![0.0_f64; size], vec![0.0_f64; size]);
    let mut buffer = vec![Complex::new(0.0, 0.0); N_FFT];
    for t in 0..frames {
        for k in 0..SPEC_BINS {
            let i = k * frames + t;
            buffer[k] = Complex::new(f64::from(re[i]), f64::from(im[i]));
        }
        // A real signal ignores the imaginary part of the first and last bins.
        buffer[0].im = 0.0;
        buffer[N_FFT / 2].im = 0.0;
        for k in 1..N_FFT / 2 {
            buffer[N_FFT - k] = buffer[k].conj();
        }
        fft.process(&mut buffer);
        for i in 0..N_FFT {
            y[t * HOP + i] += buffer[i].re / N_FFT as f64 * window[i];
            envelope[t * HOP + i] += window[i] * window[i];
        }
    }
    (N_FFT / 2..size - N_FFT / 2)
        .map(|i| (y[i] / envelope[i]) as f32)
        .collect()
}
