#!/bin/sh
# Installs the latest release of Beads Tasks into /Applications.
set -eu

base=https://github.com/rzepeckim/beads-tasks/releases/latest/download
target="${BEADS_TASKS_DIR:-/Applications}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

curl -fsSL "$base/Beads-Tasks.zip" -o "$work/Beads-Tasks.zip"
curl -fsSL "$base/Beads-Tasks.zip.sha256" -o "$work/Beads-Tasks.zip.sha256"
(cd "$work" && shasum -a 256 -c Beads-Tasks.zip.sha256 >/dev/null)

if pgrep -x beads-tasks >/dev/null; then
    echo "Quit Beads Tasks and run this again." >&2
    exit 1
fi
ditto -x -k "$work/Beads-Tasks.zip" "$work/unpacked"
rm -rf "$target/Beads Tasks.app"
mv "$work/unpacked/Beads Tasks.app" "$target/"
echo "Installed $target/Beads Tasks.app"
command -v bd >/dev/null || echo "bd is missing: brew install beads"
