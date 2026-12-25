#!/usr/bin/env bash
# Every cut of one film, ready to upload: ./scripts/film/film.sh <episode> [folder] [-- more options]
#   ./scripts/film/film.sh friends
#   LOOKS="x wide" ./scripts/film/film.sh takes .private/film/out -- --plan scripts/film/takes.example.json
# Writes files only. Nothing is uploaded.
set -euo pipefail
cd "$(dirname "$0")/../.."
for tool in cargo ffmpeg ffprobe; do
  command -v "$tool" >/dev/null || { echo "Install $tool first." >&2; exit 1; }
done
name=${1:?name an episode, such as friends}
shift
out=.private/film/out
if [[ $# -gt 0 && $1 != -- ]]; then out=$1; shift; fi
if [[ ${1:-} == -- ]]; then shift; fi
more=("$@")
cover=${COVER:-0.3}
mkdir -p "$out"
[[ -n ${FILM:-} ]] || cargo build --release --example film
film=${FILM:-target/release/examples/film}

made=()
make() { # file look frames-a-second quality
  "$film" "$name" --look "$2" --fps "$3" --crf "$4" --out "$out/$name-$1.mp4" ${more[@]+"${more[@]}"}
  "$film" "$name" --look "$2" --still "$cover" --out "$out/$name-$1.png" ${more[@]+"${more[@]}"} >/dev/null
  ffmpeg -v error -y -i "$out/$name-$1.png" -q:v 2 "$out/$name-$1.jpg"
  rm "$out/$name-$1.png"
  made+=("$out/$name-$1.mp4")
}
for look in ${LOOKS:-x linkedin square wide}; do
  case $look in
    x) make x 4x5 60 16 ;;
    # LinkedIn plays 30 frames a second, so the blur is made for 30.
    linkedin) make linkedin 4x5 30 15 ;;
    square) make square 1x1 60 16 ;;
    wide) make wide 16x9 60 18 ;;
    tall) make tall 9x16 60 17 ;;
    *) echo "LOOKS takes x, linkedin, square, wide and tall, not $look" >&2; exit 1 ;;
  esac
done
"$film" "$name" --out "$out/$name.srt" ${more[@]+"${more[@]}"} >/dev/null

# What a feed would refuse or make quieter is told here.
for f in "${made[@]}"; do
  size=$(ffprobe -v error -select_streams v -show_entries stream=width,height,avg_frame_rate -of csv=p=0 "$f")
  long=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$f")
  loud=$(ffmpeg -hide_banner -nostats -i "$f" -vn -af ebur128=peak=true -f null - 2>&1 |
    awk '/Integrated/{i=1} /^ *I:/&&i{l=$2} /^ *Peak:/{p=$2} END{print l" LUFS, peak "p" dBFS"}')
  printf '%s  %s  %.1f s  %s MB  %s\n' "$f" "$size" "$long" "$(($(wc -c <"$f") / 1000000))" "$loud"
done
