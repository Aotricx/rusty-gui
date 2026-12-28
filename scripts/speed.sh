#!/usr/bin/env bash
# Measure what every widget costs in a browser on a phone, in about a minute.
#
#   PLAYWRIGHT_CORE=… ./scripts/speed.sh [out] [chromium|webkit]… [--only name,name] [--json file] [--same | --pages]
#
# What the numbers mean stands at the top of tests/browser-speed.mjs. `--pages` measures the sections
# of the gallery and needs the files of ./scripts/web.sh in the same folder.
set -euo pipefail
cd "$(dirname "$0")/.."
export RUSTY_GUI_LOCAL=1
out="${1:-.private/speed}"
[ $# -gt 0 ] && shift
mkdir -p "$out"
CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=thin \
  ./scripts/dev.sh cargo build --example one_widget --release --target wasm32-unknown-unknown
cp "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/examples/one_widget.wasm" web/{host,scene}.mjs "$out/"
node tests/browser-speed.mjs "$out" "$@"
