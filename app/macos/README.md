# Micrift for macOS

SwiftUI interface: the voice map window, a menu bar panel and first-run setup.
Requires macOS 26 or later (Liquid Glass).

The app runs the Rust engine from the repository root in-process, through the C interface in
`src/ffi.rs` and `Sources/CMicrift`. Audio goes from the chosen microphone to BlackHole 2ch.
Needs Rust, BlackHole 2ch and both devices at 48 kHz.

```sh
./scripts/bundle.sh && open build/Micrift.app
cargo build --release --lib --manifest-path ../../Cargo.toml && swift test
```

To see first-run setup again:

```sh
defaults delete io.github.4spanch1k.micrift setupDone
```
