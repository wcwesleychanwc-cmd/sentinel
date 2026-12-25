#!/bin/sh
# Builds SENTINEL.app for macOS. `tauri build` adds `features = []` to src-tauri/Cargo.toml, so the file is
# restored on exit, even when the build fails. The bundle itself is configured in src-tauri/tauri.macos.conf.json.
set -eu
cd "$(dirname "$0")/.."
manifest=src-tauri/Cargo.toml
saved=$(mktemp)
cp "$manifest" "$saved"
trap 'cp "$saved" "$manifest"; rm -f "$saved"' EXIT
./node_modules/.bin/tauri build
