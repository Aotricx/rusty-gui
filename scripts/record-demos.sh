#!/usr/bin/env bash
# Rebuild the demo GIFs using the macOS CoreText renderer and Homebrew FFmpeg.
#
#   ./scripts/record-demos.sh                      all of them
#   ./scripts/record-demos.sh companion reactions  only these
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
# The names by the file that records them. A test has the clip's name with underscores.
a=(animations dashboard gallery-themes gallery-controls gallery-overlays hello composable-workspace desktop-features)
b=(markdown terminal image reactive canvas rich-text native-input scene)
c=(companion companion-eyes companion-crew companion-peek companion-bubble reactions celebration image-generation handoff-graph computer-steps response-compare memory-list thermostat home-energy door-lock now-playing device-batteries)
all=("${a[@]}" "${b[@]}" "${c[@]}")
names=("$@")
[[ $# -gt 0 ]] || names=("${all[@]}")
for name in "${names[@]}"; do
  [[ " ${all[*]} " == *" $name "* ]] || { echo "Unknown demo: $name" >&2; exit 2; }
done
record() {
  local file=$1 prefix=$2 tests=() name
  shift 2
  for name in "${names[@]}"; do
    [[ " $* " == *" $name "* ]] && tests+=("$prefix${name//-/_}")
  done
  [[ ${#tests[@]} -gt 0 ]] || return 0
  ./scripts/dev.sh test --release --test "$file" -- --ignored --nocapture --exact "${tests[@]}"
}
record record_demos_a "" "${a[@]}"
record record_demos_b record_ "${b[@]}"
record record_demos_c "" "${c[@]}"

out=docs/assets/demos
mkdir -p "$out"
for name in "${names[@]}"; do
  # The second file encodes and checks its own recordings.
  [[ " ${b[*]} " == *" $name "* ]] && continue
  dir=".private/evidence/gif-frames/$name"
  gif="$dir/$name.gif"
  colors=192 bayer=3
  # Painted pictures have more colors than an interface. A coarser pattern compresses them.
  [[ $name == image-generation ]] && colors=256 bayer=5
  "$ffmpeg" -nostdin -loglevel error -y -framerate 20 -i "$dir/frame_%04d.png" \
    -vf "scale='min(960,iw)':-1:flags=lanczos,split[s0][s1];[s0]palettegen=max_colors=$colors:stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=$bayer:diff_mode=rectangle" \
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
