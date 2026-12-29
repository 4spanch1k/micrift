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
