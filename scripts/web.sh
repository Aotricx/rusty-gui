#!/usr/bin/env bash
# Build static hosting files locally so binaries never depend on a remote filesystem.
set -euo pipefail
cd "$(dirname "$0")/.."
export RUSTY_GUI_LOCAL=1
out="${1:-.private/www}"
mkdir -p "$out"
# Every visitor downloads the module, so it is built for size: a quarter smaller than the default
# release build after compression, for about a millisecond more on the busiest page.
CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=fat \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_STRIP=true \
  ./scripts/dev.sh cargo rustc --example portable --release --target wasm32-unknown-unknown --crate-type cdylib
cp "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/examples/portable.wasm" "$out/"
cp web/index.html web/_headers web/gallery.css web/{host,gallery,scene,access,files,media}.mjs "$out/"
./scripts/dev.sh cargo run --example site -- "$out/site.html"
node web/check.mjs "$out/portable.wasm"
printf 'Site, interactive gallery and runtime ready in %s\n' "$out"
