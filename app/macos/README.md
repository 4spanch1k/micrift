# Micrift for macOS

SwiftUI interface: the voice map window, a menu bar panel and first-run setup.
Requires macOS 26 or later (Liquid Glass).

**The Rust engine is not connected yet.** Controls change UI state only; no audio is processed.
The setup screen does read the real microphone permission and device list.

```sh
./scripts/bundle.sh && open build/Micrift.app
swift test
```

To see first-run setup again:

```sh
defaults delete io.github.4spanch1k.micrift setupDone
```
