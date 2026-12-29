# Experimental voice run — 2026-12-29

Runtime code corresponds to `d1d3c09`; the release binary was built from the same production code before the final test-only assertion and documentation edits. Host, input, output and 48 kHz format match [V0](V0.md). Mode: `voice`, Signalsmith Stretch 0.1.3 cheaper preset, pitch +4 semitones and formant +2 semitones with pitch compensation, fixed 256-frame worker blocks. Separate runs and durations mean this is not a controlled comparison with V0.

| Measurement | Result | Method and limitation |
|---|---:|---|
| Duration | 120.4 s | One run; process alive until stopped by test |
| Input frames dropped / output frames filled with silence | 0 / 0 | Micrift queue counters; silence produced inside the DSP and system glitches are not counted |
| Process CPU mean | 2.055% of one core | Process CPU-time deltas sampled about every five seconds, 24 observations |
| Process RSS mean / maximum | 19,084 / 19,104 KiB | Same sampling; excludes audio services |
| Signalsmith input / output latency | 2,400 / 4,320 frames | Upstream reported values, total 140 ms at 48 kHz, excluding routing |
| End-to-end latency p50 / p95 | Not measured | The previous CPAL estimate does not cover the effect; no independent loopback test |

A short BlackHole capture during a separate voice-mode smoke test contained non-silent signal. A synthetic tone test checks pitch shifting with this preset; neither validates formant quality or intelligibility. No subjective listening, long-duration stability test, or audio quality comparison was performed. This is not evidence of a performance advantage over V0 or another product.
