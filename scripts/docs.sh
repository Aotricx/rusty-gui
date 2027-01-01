#!/usr/bin/env bash
# Build the documentation and demo site into a directory any static host can serve.
#
#   ./scripts/docs.sh [out] [--base /path/] [--url https://example.org/path/]
#
# Needs what scripts/web.sh needs (the wasm32-unknown-unknown target and Node), plus cwebp
# and ffmpeg to compress screenshots and recordings. Set DOCS_SKIP_API=1 to leave out the
# rustdoc reference while iterating on pages.
set -euo pipefail
cd "$(dirname "$0")/.."
export RUSTY_GUI_LOCAL=1
out="${1:-.private/site}"
[ $# -gt 0 ] && shift
for tool in cwebp ffmpeg node; do
  command -v "$tool" >/dev/null || { echo "docs.sh: $tool is required" >&2; exit 1; }
done
mkdir -p "$out/assets/rt" "$out/assets/shots" "$out/assets/media"
out="$(cd "$out" && pwd)"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
jobs="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)"

echo "docs.sh: building the WebAssembly gallery"
./scripts/web.sh "$stage/web" --parts
cp "$stage/web/"gallery-*.wasm web/host.mjs web/scene.mjs web/scene3d.mjs web/access.mjs web/files.mjs web/media.mjs "$out/assets/rt/"

echo "docs.sh: building individual widget previews"
CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=fat \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_STRIP=true \
  ./scripts/dev.sh cargo rustc --example finder --release --target wasm32-unknown-unknown --crate-type cdylib
cp "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/examples/finder.wasm" "$out/assets/rt/"

echo "docs.sh: building Workplace"
CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=fat \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_STRIP=true \
  ./scripts/dev.sh cargo build --example workplace_web --release --target wasm32-unknown-unknown
cp "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/examples/workplace_web.wasm" "$out/assets/rt/"
node web/check.mjs "$out/assets/rt/workplace_web.wasm" workplace

echo "docs.sh: rendering screenshots"
./scripts/dev.sh cargo run --release --example docs -- --out "$stage" --shots
./scripts/dev.sh cargo run --release --example hello -- --snapshot "$stage/assets/shots/hello-dark.png"
./scripts/dev.sh cargo run --release --example hello -- --snapshot "$stage/assets/shots/hello-light.png" --light
# A whole app, wide and as on a phone.
./scripts/dev.sh cargo run --release --example workplace -- \
  --snapshot home,chat,mail,calendar "$stage/assets/shots"
# The built-in PNG encoder stores pixels uncompressed. Lossless WebP is a hundredth the size.
find "$stage/assets/shots" -name '*.png' -print0 | xargs -0 -P "$jobs" -I{} \
  sh -c 'cwebp -quiet -lossless -z 6 "$1" -o "$2/$(basename "${1%.png}").webp"' _ {} "$out/assets/shots"
# The picture shown when a link to the site is shared.
ffmpeg -loglevel error -y -i "$out/assets/shots/gallery-data-dark.webp" \
  -vf "scale=1200:-1,crop=1200:630:0:0" -frames:v 1 "$out/assets/card.png"

echo "docs.sh: encoding recordings"
for gif in docs/assets/demos/*.gif; do
  name="$(basename "${gif%.gif}")"
  ffmpeg -loglevel error -y -i "$gif" -an -c:v libx264 -preset slow -crf 20 -pix_fmt yuv420p \
    -vf "scale=trunc(iw/2)*2:trunc(ih/2)*2" -movflags +faststart "$out/assets/media/$name.mp4"
  ffmpeg -loglevel error -y -i "$gif" -frames:v 1 "$stage/$name.png"
  cwebp -quiet -q 88 "$stage/$name.png" -o "$out/assets/media/$name.webp"
done
for film in docs/assets/demos/*.mp4; do
  name="$(basename "${film%.mp4}")"
  ffmpeg -loglevel error -y -i "$film" -c:v libx264 -preset slow -crf 23 -pix_fmt yuv420p \
    -vf "scale=900:-2" -c:a aac -b:a 128k -movflags +faststart "$out/assets/media/$name.mp4"
  ffmpeg -loglevel error -y -ss 1.5 -i "$film" -frames:v 1 -vf "scale=900:-2" "$stage/$name.png"
  cwebp -quiet -q 86 "$stage/$name.png" -o "$out/assets/media/$name.webp"
done

if [ -z "${DOCS_SKIP_API:-}" ]; then
  echo "docs.sh: generating the API reference"
  ./scripts/dev.sh cargo doc --no-deps
  rm -rf "$out/api"
  cp -R "${CARGO_TARGET_DIR:-target}/doc" "$out/api"
  rm -f "$out/api/.lock"
fi

echo "docs.sh: writing pages"
./scripts/dev.sh cargo run --release --example docs -- --out "$out" "$@"
if [ -z "${DOCS_SKIP_API:-}" ]; then
  SITE="$out" node --test tests/finder.test.mjs
fi
printf 'Documentation site ready in %s\n' "$out"
