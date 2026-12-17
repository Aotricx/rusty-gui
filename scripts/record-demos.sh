#!/usr/bin/env bash
# Rebuild all 16 demo GIFs using the macOS CoreText renderer and Homebrew FFmpeg.
set -euo pipefail
cd "$(dirname "$0")/.."
ffmpeg=$(command -v ffmpeg || echo /opt/homebrew/bin/ffmpeg)
ffprobe=$(command -v ffprobe || echo /opt/homebrew/bin/ffprobe)
if [[ $(uname -s) != Darwin || ! -x $ffmpeg || ! -x $ffprobe ]]; then
  echo "Recording requires macOS and ffmpeg/ffprobe (for color emoji and encoding)." >&2
  exit 1
fi

export RUSTY_GUI_LOCAL=1
unset RUSTY_GUI_REMOTE_HOST
./scripts/dev.sh test --release --test record_demos_a -- --ignored --nocapture
./scripts/dev.sh test --release --test record_demos_b -- --ignored --nocapture

out=docs/assets/demos
mkdir -p "$out"
for name in animations dashboard gallery-themes gallery-controls gallery-overlays hello composable-workspace desktop-features markdown terminal image reactive canvas rich-text native-input scene; do
  dir=".private/evidence/gif-frames/$name"
  gif="$dir/$name.gif"
  "$ffmpeg" -nostdin -loglevel error -y -framerate 20 -i "$dir/frame_%04d.png" \
    -vf "scale='min(960,iw)':-1:flags=lanczos,split[s0][s1];[s0]palettegen=max_colors=192:stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle" \
    -loop 0 "$gif"
  count=$("$ffprobe" -v error -select_streams v:0 -count_frames -show_entries stream=nb_read_frames -of csv=p=0 "$gif")
  frames=("$dir"/frame_*.png)
  if (( count <= 40 || count != ${#frames[@]} )); then
    echo "$name is missing frames" >&2
    exit 1
  fi
  mv "$gif" "$out/$name.gif"
  echo "$name: $count frames, $(wc -c < "$out/$name.gif") bytes"
done
