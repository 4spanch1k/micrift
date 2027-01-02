#!/bin/sh
# Builds build/Micrift.app. The bundle is needed for the microphone permission prompt.
set -eu
cd "$(dirname "$0")/.."

export MACOSX_DEPLOYMENT_TARGET=26.0
cargo build --release --lib --manifest-path ../../Cargo.toml
# SwiftPM does not notice a changed static library, so force a relink.
rm -f "$(swift build -c release --show-bin-path)/Micrift"
swift build -c release
app=build/Micrift.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp "$(swift build -c release --show-bin-path)/Micrift" "$app/Contents/MacOS/"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key><string>Micrift</string>
    <key>CFBundleIdentifier</key><string>io.github.4spanch1k.micrift</string>
    <key>CFBundleName</key><string>Micrift</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>0.1.0</string>
    <key>LSMinimumSystemVersion</key><string>26.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSMicrophoneUsageDescription</key><string>Micrift uses your microphone to change and clean up your voice on this Mac.</string>
</dict>
</plist>
PLIST
# The AI voice goes in when its files are on this Mac. It is not in git: see voice-test.
voice="$(cd ../.. && pwd)/voice-test"
runtime=$(find "$voice/.venv/lib" -name 'libonnxruntime*.dylib' 2>/dev/null | head -1)
sample="$voice/reference_mac/voice.wav"
[ -f "$sample" ] || sample="$voice/reference/voice.opus"
models="$voice/models/meanvc2-onnx"
if [ -n "$runtime" ] && [ -f "$sample" ] && [ -f "$models/int8/vocoder.onnx" ]; then
    ai="$app/Contents/Resources/ai"
    mkdir -p "$ai"
    cp "$runtime" "$ai/libonnxruntime.dylib"
    for name in content_160ms dit_120ms vocoder; do cp "$models/int8/$name.onnx" "$ai/"; done
    cp "$models"/LICENSE* "$models/NOTICE" "$ai/"
    # The app gets only the print of the voice: not the recording, nor the large network that reads it.
    work=$(mktemp -d)
    ffmpeg -v error -y -i "$sample" -ac 1 -ar 16000 -f f32le "$work/voice.f32"
    cargo run --release -q --manifest-path ../../meanvc/Cargo.toml --example voice_print -- \
        "$runtime" "$models/int8/speaker.onnx" "$work/voice.f32" "$ai/spk.f32"
    rm -rf "$work"
    codesign --force --sign - "$ai/libonnxruntime.dylib"
    echo "Included the AI voice"
else
    echo "Built without the AI voice (files in voice-test not found)"
fi

codesign --force --sign - "$app"
echo "Built $PWD/$app"
