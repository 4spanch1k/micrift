# V2 — Signalsmith latency investigation

Date: 2026-12-29. Runtime code: `90d793b`. Host: MacBook Air M4, macOS 27.2.1, 48 kHz built-in microphone → Micrift → BlackHole 2ch. Release build; mono, 256-frame worker blocks, pitch +4 semitones, formant +2 semitones with pitch compensation. The 960-frame routing queue target and 4,800-frame capacity were unchanged. No claim of an optimal configuration can be made until end-to-end latency and speech quality are evaluated.

## Configuration

The pinned Rust wrapper `signalsmith-stretch` 0.1.3 exposes `Stretch::new(1, window, interval)`. Its C++ wrapper calls `configure` without enabling split computation. The old cheaper preset uses a 4,800-frame window and 1,920-frame interval with split computation enabled; this adds an interval of output delay and spreads computation across time. Therefore these results do not isolate window length from split-computation behavior. Reported latency is the library's `input_latency + output_latency`, not full routing latency.

Run `cargo run --release -- voice 1920 480` to select a window and interval in frames; `cargo run --release -- voice` selects the old preset. The accepted window range is 256–8192 frames; interval is 64–half the window. The selected latency is printed at startup.

## Identical-duration live screening

Each configuration ran for approximately 45.1 seconds, sequentially, with the live microphone and BlackHole. CPU is process CPU-time delta divided by wall time between roughly five-second `ps` samples (9 observations); RSS is mean and maximum of those observations. These figures exclude `coreaudiod` and other processes. Ambient input and system load were not held constant. No full-device latency or subjective audio-quality results were available from these runs.

| Window / interval | Split | Input + output algorithmic latency | CPU mean, one core | RSS mean / max KiB | Input frames dropped / output frames filled with silence |
|---|---|---:|---:|---:|---:|
| Cheaper preset 4800 / 1920 | Yes | 6720 frames / 140 ms | 2.145% | 19024 / 19072 | 0 / 0 |
| 960 / 240 | No | 960 frames / 20 ms | 2.244% | 18457 / 18592 | 0 / 0 |
| 1920 / 480 | No | 1920 frames / 40 ms | 2.395% | 18780 / 18832 | 0 / 0 |
| 2880 / 720 | No | 2880 frames / 60 ms | 2.370% | 18814 / 18848 | 0 / 0 |

Counters cover Micrift's queues only; they do not detect all Core Audio or downstream glitches or zeros produced by DSP. A separate 300.7-second run of 1920/480 had no observed queue drops or missing frames (60 resource observations; process CPU mean 2.567%, RSS mean/max 17666/18736 KiB). Other compilation and offline analysis ran during this soak, so system load was not controlled. Five minutes is not evidence of indefinite stability.

## Synthetic and real speech checks

`cargo run --release --example measure_voice` processes a synthetic 220 Hz tone with the same pitch/formant settings. The expected fundamental for +4 semitones is approximately 277.18 Hz. Counting positive crossings in one second yielded 277 for the preset and 280 for each manual configuration. Crossings can count waveform harmonics and have 1 Hz resolution; these are coarse checks, not calibrated pitch-error or formant measurements.

A 7.06-second mono 16 kHz recording, `1688-142285-0007.wav`, from LibriSpeech test-other was downloaded from [PyTorch's tutorial asset](https://download.pytorch.org/torchaudio/tutorial-assets/ctc-decoding/1688-142285-0007.wav). PyTorch identifies it as LibriSpeech test-other; [OpenSLR](https://www.openslr.org/12/) identifies the corpus as CC BY 4.0, prepared by Vassil Panayotov and colleagues. The recording was resampled to 48 kHz and processed offline with each configuration. Outputs and attribution are stored outside the repository at `~/Documents/Codex/micrift-benchmarks/`; the original and transformed files are not distributed in the repo.

A coarse 5 ms RMS-envelope correlation of each offline output with its source peaked at 140/20/40/60 ms respectively, with correlations 0.947/0.972/0.961/0.934. This checks the offline processing delay on one sample; it does not include physical audio devices. A rough 8 kHz autocorrelation F0 tracker (40 ms frames, 10 ms hop, voiced threshold 0.6) estimated median shifts of 3.73/3.66/3.74/3.66 semitones, respectively. Estimated p10 values were 0 semitones for all four, showing the tracker or processing is unreliable on a substantial set of selected frames. These values are exploratory, not a validated pitch-accuracy score. Formant accuracy, intelligibility, artifacts, and perceptual quality are **not measured**; a single speaker and short clip are insufficient to select a winner. Listen to the retained outputs and evaluate multiple speakers with labelled measurements before choosing defaults.

To reproduce the offline analysis, resample the source to mono 48 kHz little-endian f32, run `cargo run --release --example render_voice -- INPUT.f32 OUTPUT.f32 WINDOW INTERVAL` for `0 0`, `960 240`, `1920 480`, and `2880 720`, then convert each result to mono 48 kHz signed 16-bit WAV named `speech-preset.wav`, `speech-960-240.wav`, `speech-1920-480.wav`, and `speech-2880-720.wav`. `python examples/analyze_voice.py DIRECTORY` requires NumPy and SciPy and expects the original filename in that directory. Outputs include DSP startup and tail padding.

## Independent loopback status

An exploratory simultaneous FFmpeg recording of the built-in microphone and BlackHole while playing the LibriSpeech clip through the speakers captured signal in both streams. The two input streams both reported zero start PTS; their relative capture-start offset and timestamp handling were not independently calibrated. Envelope offsets were therefore not accepted as end-to-end latency measurements. The temporary room-audio recordings were deleted. A calibrated common-clock capture or hardware loopback and repeated stimulus correlation are still needed for p50/p95. The voice-mode CPAL estimate remains disabled because it does not account for DSP latency.

## Remaining work

Measure calibrated loopback latency and dropouts; independently assess pitch and formant accuracy and speech quality across multiple speakers; then repeat longer, controlled tests before choosing a configuration. If those results are unacceptable, compare suitable low-latency alternatives and their licenses. No alternative has been ruled in or out by this experiment.
