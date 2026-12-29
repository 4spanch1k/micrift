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
codesign --force --sign - "$app"
echo "Built $PWD/$app"
