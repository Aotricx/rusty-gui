#!/usr/bin/env bash
# Build the window_chrome example first. Requires Xvfb, xauth, xprop, xrdb and xdotool.
# Run only on a fresh display. The top 30 pixels belong to a desktop panel.
set -eu
home=$(mktemp -d)
trap 'rm -rf -- "$home"' EXIT
env -i PATH="$PATH" HOME="$home" TMPDIR="$home" LANG=C.UTF-8 \
  xvfb-run -a -s '-screen 0 880x360x24 -noreset' \
  timeout 60 bash -eu -s -- "${1:-target/debug/examples/window_chrome}" <<'CHECK'
xprop -root -f _NET_WORKAREA 32c -set _NET_WORKAREA '0, 30, 880, 330'
"$1" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
id=$(xdotool search --sync --onlyvisible --name '^Symbiotes$' | head -1)
xdotool windowmove --sync "$id" 240 120
echo 'Xft.dpi: 192' | xrdb -merge
while :; do
  eval "$(xdotool getwindowgeometry --shell "$id")"
  if (( WIDTH != 520 )); then break; fi
done
echo "After changing the scale: ${WIDTH}x${HEIGHT} at $X,$Y"
(( X >= 0 && Y >= 30 && X + WIDTH <= 880 && Y + HEIGHT <= 360 ))
CHECK
