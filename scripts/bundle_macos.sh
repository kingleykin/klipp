#!/bin/sh
# Builds target/release/Klipp.app for trying Klipp on macOS.
#
# Ad-hoc signed only: macOS asks for the Accessibility permission again after each
# rebuild, because the signature changes. Proper signed bundles come with milestone 5.
set -eu
cd "$(dirname "$0")/.."

cargo build --release -p klipp-app -p klipp-cli

APP=target/release/Klipp.app
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/klipp-app "$APP/Contents/MacOS/klipp-app"
cp target/release/klipp "$APP/Contents/MacOS/klipp"
cp app/icons/icon.icns "$APP/Contents/Resources/icon.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Klipp</string>
  <key>CFBundleDisplayName</key><string>Klipp</string>
  <key>CFBundleIdentifier</key><string>io.github.kingleykin.klipp</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleExecutable</key><string>klipp-app</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
codesign --force --deep --sign - --identifier io.github.kingleykin.klipp "$APP"
echo "built $APP"
