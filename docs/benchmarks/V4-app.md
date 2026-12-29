# V4 — the macOS app with the engine in-process

Date: 2026-12-29. MacBook Air M4, macOS 27.2.1, built-in microphone → Micrift.app → BlackHole 2ch,
48 kHz. Balanced, +4 pitch / +2 formant semitones, noise removal on.

## Load

One 30 s sample per state (`ps` CPU-time delta, percent of one core; `footprint`). Ambient audio,
Stage Manager and other system load were not controlled. Treat as preliminary.

| State | App CPU | Footprint | WindowServer CPU |
|---|---:|---:|---:|
| Window open | 8.9% | 106 MB | 31.3% |
| Window closed, menu bar only | 4.8% | 60 MB | 24.0% |

WindowServer measured 28.5% over 20 s with Micrift not running, so its figures do not isolate
Micrift's share. The command-line engine in V3 used about 3.6% and 19 MB under different run
conditions; the difference is not a controlled measurement of interface overhead.

Redrawing the whole window 30 times a second cost 24% CPU. The waveform now redraws by itself
at 15 Hz and stops when no window is visible.

## Signal path check

A 440 Hz tone played through the speakers, noise removal off, captured with
`examples/capture_loopback.rs`; dominant frequency on BlackHole:

| State | Result |
|---|---|
| Voice on, +4 semitones | 557 Hz (expected 554 Hz) |
| Voice off | 440 Hz |
| Mic muted | silence |

This checks routing and controls, not speech quality or end-to-end latency.
The app reported 512 lost frames shortly after start; the count did not grow afterwards.
Long-run stability was not tested.

## V4.1 — queue latency and analysis window

**Queue build-up.** Drift correction watched only the input queue, while the worker processed
whenever the output queue had room. A simulation of the device callbacks showed 4517 frames
(94 ms) queued. The worker now runs only while less than 20 ms is waiting at the output; the
`worker_does_not_pile_up_latency` test covers ±0.1% clock drift.

**Window size.** A synthetic voice (30 harmonics, 1/k amplitude) shifted by +4 semitones; share
of 60–5000 Hz energy more than 4.5 Hz away from a shifted harmonic:

| Window, frames | 110 Hz voice | 210 Hz voice |
|---:|---:|---:|
| 960 | 99.2% | 91.9% |
| 1920 | 41.5% | 8.5% |
| 2880 | 0.9% | 1.0% |
| 4096 | 0.0% | 0.1% |
| 5760 | 0.0% | 0.0% |

The presets are now 2880/720, 4096/1024 and 5760/1440. This measures frequency accuracy of a
steady tone, not the naturalness of speech or consonants; it needs listening tests. CPU load
above was measured with the old windows.

Microphone → BlackHole delay, Balanced, noise removal off, onset of a 440 Hz tone, four runs:
145, 142, 144, 143 ms. It excludes the receiving app and the network. Other modes and noise
removal on were not measured, and there is no comparable measurement from before this change.

The pitch shift now uses an 8 kHz tonality limit, so the top of the spectrum is shifted less.
