#!/bin/sh
# Builds "dist/Beads Tasks.app" (release, ad-hoc signed).
# TARGETS="aarch64-apple-darwin x86_64-apple-darwin" makes a universal binary.
set -eu
cd "$(dirname "$0")/.."

app="dist/Beads Tasks.app"
rm -rf "$app" target/icon.iconset
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
export MACOSX_DEPLOYMENT_TARGET=14.0

if [ -n "${TARGETS:-}" ]; then
    built=""
    for target in $TARGETS; do
        cargo build --release --locked --target "$target"
        built="$built target/$target/release/beads-tasks"
    done
    # shellcheck disable=SC2086 # one path per target
    lipo -create $built -output "$app/Contents/MacOS/beads-tasks"
else
    cargo build --release --locked
    cp target/release/beads-tasks "$app/Contents/MacOS/"
fi

swift scripts/icon.swift target/icon.iconset
iconutil -c icns target/icon.iconset -o "$app/Contents/Resources/AppIcon.icns"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Beads Tasks</string>
    <key>CFBundleIdentifier</key><string>io.github.rzepeckim.beads-tasks</string>
    <key>CFBundleExecutable</key><string>beads-tasks</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>LSMinimumSystemVersion</key><string>14.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSPrincipalClass</key><string>NSApplication</string>
    <key>NSDocumentsFolderUsageDescription</key>
    <string>Reads tasks of Beads projects.</string>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
echo "$app"
