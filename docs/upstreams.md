# Upstream candidates and reuse policy

Date: 2026-12-29

Micrift will use existing permissively licensed components when possible. This is a research and integration plan, not a claim that any upstream has already been incorporated or benchmarked.

| Candidate | Role | License / caveat | Decision |
|---|---|---|---|
| [Hush AI](https://github.com/alshell7/hush-ai) | Speech enhancement, bounded queues, drift control, live meters and virtual microphones | Repository license Apache-2.0; verify individual files and third-party model terms | Primary architectural reference; evaluate selective reuse of DeepFilterNet worker and routing |
| [Lull](https://github.com/psanders/lull) | macOS microphone routing and speech cleanup | MIT app; driver derived from GPL-3.0 BlackHole | Reference app and driver integration. Do not assume the driver shares the app license |
| [Hatsumi](https://github.com/rohitdevsol/hatsumi) | Real-time pitch/formant shifting and presets | GPL-2.0; includes Rubber Band, which is dual GPL/commercial | Functional reference; avoid copying GPL code into the Apache-2.0 engine |
| [CPAL](https://github.com/RustAudio/cpal) | Cross-platform audio device I/O | Apache-2.0 | Candidate for capture/output |
| [DeepFilterNet](https://github.com/Rikorose/DeepFilterNet) | Local speech denoising | MIT or Apache-2.0; verify exact release and model archive | Evaluate for Studio mode |
| [nnnoiseless](https://github.com/jneem/nnnoiseless) | Pure Rust RNNoise-based denoising | BSD-3-Clause | Evaluate for Performance mode |
| [Signalsmith Stretch](https://github.com/Signalsmith-Audio/signalsmith-stretch) / [Rust wrapper](https://github.com/colinmarc/signalsmith-stretch-rs) | Pitch and formant shifting | MIT; wrapper and bundled C++ components retain their MIT notices | Experimental voice preset; measure quality and delay |
| [Rubato](https://github.com/HEnquist/rubato) | Sample-rate conversion | Verify pinned release license before adoption | Evaluate resampling and clock drift handling |
| [rtrb](https://github.com/mgeier/rtrb) | Bounded SPSC audio queues | Verify pinned release license before adoption | Candidate real-time queue |
| [BlackHole](https://github.com/ExistentialAudio/BlackHole) | Existing macOS loopback device | GPL-3.0; additional third-party binary/branding terms | Use separately installed development device for POC only; review distribution separately |
| [Apple virtual audio driver sample](https://developer.apple.com/documentation/coreaudio/creating-an-audio-server-driver-plug-in) | Native system-wide virtual audio endpoint | Apple's sample terms and signing requirements | Evaluate for independently implemented production endpoint |

## Important model limitation

Hush AI documents NVIDIA Real-time RE-USE weights under an NVIDIA One-Way Noncommercial license. They are not approved for Micrift's commercial distribution. Start with DeepFilterNet or RNNoise, subject to pinned-version license checks.

## Proposed proof of concept

1. Enumerate devices and establish input/output streams.
2. Pass mono audio at 48 kHz through a bounded queue with a transparent bypass mode.
3. Compare RNNoise and DeepFilterNet on matching voice and noise fixtures.
4. Integrate pitch/formant shifting and an output limiter.
5. Route the signal into a separately installed loopback device and verify it in a calling app.
6. Measure latency with an independent loopback correlation test; report p50/p95, CPU, process memory, and underrun counts. Include long-running stability and device reconnect tests.

The callback must not perform disk/network I/O, model loading, logging, or blocking operations. A control thread handles device management and a dedicated worker owns inference and DSP state. All third-party versions, license files, and notices must be checked before integration or publication.

No upstream source code has been copied into the project. See the local measurements below for the limited tests performed.

## Prototype component choices

The initial routing experiment uses CPAL for device streams and rtrb for a preallocated single-producer/single-consumer queue. Both upstream repositories declare Apache-2.0. BlackHole remains a separately installed device, not a bundled component. A fixed gain is the first DSP experiment; it does not implement pitch shifting or denoising. The remaining candidates and model licenses require a source-level and distribution review before adoption. No third-party source code has been copied into Micrift.

## Local smoke test (2026-12-29)

MacBook Air M4, macOS, Xcode 27.2, Rust 1.101.0; built-in microphone and separately installed BlackHole 2ch both reported 48 kHz. Release builds started in bypass for approximately 12 seconds and gain for approximately 10 seconds. The displayed counters reported zero dropped and zero missing frames during those short runs. This alone does not establish that the microphone delivered non-silent samples or that another application received the output. No listening, loopback correlation, reconnect, long-duration, or Discord/OBS test was completed. One `ps` sample during the gain run reported 0.0% CPU and RSS 17,600 KiB; it is a single snapshot, not a benchmark.

`cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (2 tests), and `cargo build --release` passed locally. GitHub Actions results remain to be checked after pushing.

An additional five-second FFmpeg capture from the BlackHole input while Micrift ran in bypass produced non-silent samples (mean -57.3 dBFS, peak -42.7 dBFS). The audio was analysed in memory and not saved. This checks that BlackHole receives a signal, but does not establish signal identity, audio quality, or latency.

## Clock drift and stream recovery

The prototype uses a preallocated SPSC queue and linear interpolation with a queue-occupancy controller, limited to a 0.5% rate change. It aims for 960 queued input frames at the output callback boundary; callback scheduling and hardware buffering add latency. Linear interpolation is inexpensive but changes the signal and has not been evaluated for voice quality. A deterministic test simulates two minutes at +1000 ppm and -1000 ppm without queue overflow or starvation; this does not establish performance for arbitrary clock drift or scheduling interruptions.

On a CPAL stream error, a five-second callback stall, or a change in default input, Micrift drops both streams and retries every two seconds. It also retries device discovery and stream creation failures. A local test temporarily changed the default input from the built-in microphone to BlackHole, then restored it. Micrift stopped routing, refused the feedback-prone selection, and resumed after restoration. The original system setting was restored. This is a default-device change test, not a physical unplug/replug test; identically named devices and other virtual feedback paths are not distinguished. CPAL's macOS backend itself uses a mutex in its error path, so its internals are not a proof that every library callback is lock-free.

The displayed latency estimate uses CPAL capture/playback timestamps for one frame per output callback, binned to whole milliseconds; values at or above 200 ms share the last bin. CPAL 0.15.3's macOS backend estimates capture and playback offsets using buffer duration. These percentiles are not independently measured acoustic or application-to-application latency.

## Ten-minute local run (2026-12-29)

Tested commit `83a6048` in release mode on a MacBook Air M4, macOS 27.2.1, with the built-in microphone as input and BlackHole 2ch as output, both at 48 kHz. The bypass-mode process ran for 601.4 seconds before the test stopped it. It logged 120 reports, no stream restarts, zero dropped input frames and zero output frames filled with silence. These are Micrift queue counters, not a count of all possible Core Audio or downstream application glitches. During the run, a five-second FFmpeg capture from BlackHole contained non-silent audio (mean -49.6 dBFS, peak -35.7 dBFS); no audio was saved. This does not verify signal identity or subjective quality.

The final cumulative CPAL timestamp estimate was p50 57 ms and p95 57 ms, in 1 ms bins. These figures depend on CPAL's approximated device-buffer timestamps and do not measure the complete microphone-to-listener path. They are not an independent loopback measurement.

Process CPU time and RSS were sampled at roughly five-second intervals over 541.2 seconds of the run (109 observations). CPU time divided by elapsed wall time averaged 0.486% of one core, with a maximum five-second interval of 0.599%; mean RSS was 17,920 KiB and peak RSS was 18,016 KiB. These figures cover Micrift's process only, not `coreaudiod`, BlackHole, or the FFmpeg observer. This is a single short soak on one machine, not a performance comparison or a guarantee of long-term stability. The virtual and physical devices used here do not establish behavior across independently drifting physical clocks; the ±1000 ppm checks above are simulated.

Local `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (5 tests), and `cargo build --release` passed. GitHub reported that an earlier CI job could not start because the account was locked due to a billing issue; the workflow itself has not been verified remotely.

## Signalsmith voice prototype

`signalsmith-stretch` 0.1.3 includes the MIT-licensed wrapper, Signalsmith Stretch and Signalsmith Linear; their notices are in `THIRD_PARTY_NOTICES`. `voice` processes fixed 256-frame mono blocks on a separate worker using the cheaper preset, pitch +4 semitones and formant +2 semitones with pitch compensation. The worker uses bounded queues. This is an experimental preset, not a claim of natural-sounding speech or low latency.

At 48 kHz, the upstream library reports input latency 2,400 frames and output latency 4,320 frames: 6,720 frames (140 ms) before routing and buffering overhead. The existing CPAL latency estimate cannot track this processed path, so `voice` reports no latency estimate. A synthetic 220 Hz tone shifted up 4 semitones produced 267–288 positive zero crossings in one second. This test does not validate formant quality or speech intelligibility. A short BlackHole capture contained non-silent signal; no subjective listening or independent loopback latency test has been completed.

Recovery tests simulate the health decision for callback error and stopped input/output progress and compare format changes, including 48 kHz to 44.1 kHz. They do not inject errors into Core Audio, disconnect hardware, or prove that streams recover after a real sample-rate change. The runtime polls device format and retries if it changes; unsupported rates keep retrying until restored to 48 kHz. The earlier default-input switch was a real system-device selection test.

## Experimental nnnoiseless integration

The voice worker can optionally run `nnnoiseless` 0.5.2 before Signalsmith using the embedded default model. Its 480-sample, 48 kHz input/output frames use the signed-16-bit amplitude scale; Micrift converts to and from normalized float on the worker. Both enabled and disabled voice modes now use 480-frame worker blocks to make paired comparisons use the same framing. This differs from V2's 256-frame worker. The model is stateful and introduces additional buffering and algorithmic delay; full end-to-end latency is not yet established. `THIRD_PARTY_NOTICES` includes the upstream BSD-3-Clause copyright and license text. Default Cargo features are disabled; no external model is loaded. Quality, artifact behavior, and actual noise reduction still require evaluation on labelled noisy speech.
