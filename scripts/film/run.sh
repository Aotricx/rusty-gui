#!/usr/bin/env bash
# Build just the selected demo. No upload or account access.
set -euo pipefail
cd "$(dirname "$0")/../.."
for tool in python3 ffmpeg ffprobe; do
  command -v "$tool" >/dev/null || { echo "Install $tool first." >&2; exit 1; }
done
envdir=.private/film-env
if [[ ! -x $envdir/bin/python ]]; then
  python3 -m venv "$envdir"
fi
if ! cmp -s scripts/film/requirements.txt "$envdir/installed.txt"; then
  "$envdir/bin/python" -m pip install -r scripts/film/requirements.txt
  cp scripts/film/requirements.txt "$envdir/installed.txt"
fi
plan=${1:-launch}
if [[ $# -gt 0 ]]; then shift; fi
exec "$envdir/bin/python" -B scripts/film/render.py "scripts/film/$plan.json" "$@"
