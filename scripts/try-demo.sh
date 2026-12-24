#!/bin/sh
# Builds a separate "Beads Tasks Demo" app and opens it on fictional projects,
# for trying features or recording them without touching real data.
set -eu
cd "$(dirname "$0")/.."

id=io.github.rzepeckim.beads-tasks.demo
app="target/demo-app/Beads Tasks Demo.app"
demo=/tmp/beads-tasks-demo

if pgrep -f "Beads Tasks Demo.app/Contents/MacOS" >/dev/null; then
    echo "Quit Beads Tasks Demo first." >&2
    exit 1
fi

scripts/bundle.sh
rm -rf "$app" "$demo"
mkdir -p "$(dirname "$app")"
cp -R "dist/Beads Tasks.app" "$app"
plutil -replace CFBundleIdentifier -string "$id" "$app/Contents/Info.plist"
plutil -replace CFBundleName -string "Beads Tasks Demo" "$app/Contents/Info.plist"
codesign --force --sign - "$app"

python3 scripts/demo.py "$demo" >/dev/null 2>&1
# Start from a clean state, so the welcome guide shows up again.
defaults delete "$id" >/dev/null 2>&1 || true

projects="$(cd "$demo" && pwd -P)/projects"
open -n "$app" --env BEADS_SUPPORT_DIR="$demo/support" --env BEADS_ACTOR="Maya Chen" \
    --args "$projects/harbor-app" "$projects/harbor-api" "$projects/harbor-web"
