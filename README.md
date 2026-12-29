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

## Upstream research

See [upstream candidates and licensing](docs/upstreams.md) for the projects being evaluated, where we intend to reuse code, and where we need an independent implementation.

## Initial milestone

The first proof of concept will capture 48 kHz mono PCM, apply a selectable local DSP chain, and send processed audio to an existing virtual output. It must demonstrate stable audio, measurable latency, and clean bypass before UI work begins.

## License

Micrift is licensed under [Apache-2.0](LICENSE). Third-party components and model weights retain their own licenses; their notices and distribution conditions must be preserved. Micrift is not affiliated with Voicemod, NVIDIA, or the upstream projects.
