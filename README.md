# Micrift

**Shape your voice. Stay in real time.**

Micrift is an independent, local-first voice processing project for macOS, built around a Rust audio engine. We aim to combine creative voice effects, speech enhancement, and a virtual microphone in one lightweight desktop application.

> **Status:** Early research and prototyping. No working release or verified performance claims yet.

## Planned features

- Real-time pitch and formant shifting, plus original voice presets
- Local speech enhancement and noise suppression
- Equalization, compression, and output limiting
- Soundboard and microphone mixing
- System-wide virtual microphone for games, calls, and streaming
- A/B monitoring and live latency, CPU, and audio-drop metrics
- Native macOS interface and Apple Silicon support

## Engineering approach

- Reuse and improve proven open-source components rather than write every audio algorithm from scratch.
- Keep the audio callback path bounded, allocation-free, and non-blocking.
- Keep signal processing local by default; do not require a cloud account for the core workflow.
- Measure end-to-end latency and audio quality on the same hardware, with the same audio format and settings, before making performance claims.

## macOS app (experimental)

A SwiftUI app in [`app/macos`](app/macos/README.md) runs this engine with live controls.
It needs BlackHole 2ch; there is no own virtual microphone yet.
[First measurements](docs/benchmarks/V4-app.md).

## Upstream research

See [upstream candidates and licensing](docs/upstreams.md) for the projects being evaluated, where we intend to reuse code, and where we need an independent implementation.

## Initial milestone

The first proof of concept will capture 48 kHz mono PCM, apply a selectable local DSP chain, and send processed audio to an existing virtual output. It must demonstrate stable audio, measurable latency, and clean bypass before UI work begins.

## License

Micrift is licensed under [Apache-2.0](LICENSE). Third-party components and model weights retain their own licenses; their notices and distribution conditions must be preserved. Micrift is not affiliated with Voicemod, NVIDIA, or the upstream projects.

## Audio prototype

On macOS, install Rust and BlackHole 2ch separately. In Audio MIDI Setup, set the default physical input and BlackHole to 48 kHz. Grant microphone access to the terminal or application running Micrift. In Discord or OBS, select **BlackHole 2ch** as the microphone.

```sh
cargo run --release -- bypass
# Or reduce the level by 6 dB (multiply by 0.5):
cargo run --release -- gain
# Experimental pitch +4 semitones, formant +2 semitones:
cargo run --release -- voice
# Experimental window and interval, in frames at 48 kHz:
cargo run --release -- voice 1920 480
# Experimental named settings, with optional local noise suppression:
cargo run --release -- voice balanced --denoise
```

Stop with Ctrl+C. The mode is selected at startup; there is no live switching. The program copies the first input channel to all output channels. Both default device configurations must be 48 kHz, 32-bit floating-point PCM. Every five seconds it reports dropped input frames, output frames filled with silence, and estimated latency percentiles. In voice mode, latency is not measured and the percentiles show `None`. These counters reset when streams are rebuilt. It retries after a device or stream error, a stalled callback, a change of default input, or a change in device format; it refuses to use BlackHole as the default input to avoid a feedback loop.

This is an experimental routing prototype. A bounded linear resampler adjusts its rate based on queue occupancy to compensate for independent device clocks. Therefore bypass means no gain effect, not bit-transparent audio. The latency percentiles are estimates based on CPAL capture and playback timestamps, sampled once per output callback in 1 ms bins (200 ms includes higher values). CPAL's macOS backend approximates hardware buffering, so these are not independent end-to-end measurements. Automatic physical device reconnection and long-duration audio quality still need further testing. The experimental voice mode runs Signalsmith on a separate worker in 480-frame blocks. `performance` (2880/720), `balanced` (4096/1024) and `quality` (5760/1440) are provisional configuration names, not verified quality rankings. Append `--denoise` to enable nnnoiseless before voice processing; omit it to disable noise suppression. The flag is selected at startup. With no parameters, its cheaper preset reports 6,720 frames (140 ms at 48 kHz) of algorithmic latency, in addition to routing. A custom window must be 256–8192 frames and the interval 64–half the window; the wrapper disables split computation for custom settings. The process prints the latency reported by Signalsmith for the selected configuration. Subjective quality and full latency have not been verified. Live effect switching is not implemented. Noise suppression and these presets have not yet been validated for speech quality. See [third-party notices](THIRD_PARTY_NOTICES).
