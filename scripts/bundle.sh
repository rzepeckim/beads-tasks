#!/bin/sh
# Builds "dist/Beads Viewer.app" (release, ad-hoc signed).
set -eu
cd "$(dirname "$0")/.."

cargo build --release

app="dist/Beads Viewer.app"
rm -rf "$app" target/icon.iconset
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/beads-viewer "$app/Contents/MacOS/"
swift scripts/icon.swift target/icon.iconset
iconutil -c icns target/icon.iconset -o "$app/Contents/Resources/AppIcon.icns"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Beads Viewer</string>
    <key>CFBundleIdentifier</key><string>local.beads-viewer</string>
    <key>CFBundleExecutable</key><string>beads-viewer</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>LSMinimumSystemVersion</key><string>14.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSPrincipalClass</key><string>NSApplication</string>
    <key>NSDocumentsFolderUsageDescription</key>
    <string>Reads tasks of beads projects.</string>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
echo "$app"
