#!/bin/sh
# Builds dist/soundcore-desktop-<version>.dmg for Intel and Apple silicon. Runs on macOS only.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
targets="aarch64-apple-darwin x86_64-apple-darwin"
rustup target add $targets
for target in $targets; do cargo build --release --locked --target "$target"; done

stage=target/dmg
contents="$stage/Soundcore Desktop.app/Contents"
rm -rf "$stage"
mkdir -p "$contents/MacOS" "$contents/Resources" dist
lipo -create -output "$contents/MacOS/soundcore-desktop" \
    target/aarch64-apple-darwin/release/soundcore-desktop target/x86_64-apple-darwin/release/soundcore-desktop
sips -s format icns assets/icon.png --out "$contents/Resources/icon.icns"
cp assets/Barlow-OFL.txt "$contents/Resources/"
# Without the Bluetooth text, macOS stops the app the moment it touches Bluetooth.
cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Soundcore Desktop</string>
<key>CFBundleIdentifier</key><string>io.github.soundcore-desktop</string>
<key>CFBundleExecutable</key><string>soundcore-desktop</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSBluetoothAlwaysUsageDescription</key><string>Connects to your speaker to change its settings.</string>
<key>NSAppleEventsUsageDescription</key><string>Shows and controls what Spotify or Music is playing.</string>
</dict></plist>
PLIST
plutil -lint "$contents/Info.plist"
codesign --force --sign - "$stage/Soundcore Desktop.app"
ln -s /Applications "$stage/Applications"
hdiutil create -ov -volname "Soundcore Desktop" -srcfolder "$stage" -format UDZO "dist/soundcore-desktop-$version.dmg"
