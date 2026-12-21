#!/usr/bin/env bash
# Build static hosting files locally so binaries never depend on a remote filesystem.
set -euo pipefail
cd "$(dirname "$0")/.."
export RUSTY_GUI_LOCAL=1
out="${1:-.private/www}"
mkdir -p "$out"
./scripts/dev.sh cargo rustc --example portable --release --target wasm32-unknown-unknown --crate-type cdylib
cp "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/examples/portable.wasm" "$out/"
cp web/index.html web/_headers web/gallery.css web/{host,gallery,scene,access}.mjs "$out/"
./scripts/dev.sh cargo run --example site -- "$out/site.html"
node web/check.mjs "$out/portable.wasm"
printf 'Site, interactive gallery and runtime ready in %s\n' "$out"
