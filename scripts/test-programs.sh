#!/usr/bin/env bash
# Runs every test program several at a time. `cargo test` runs them one after another, which
# leaves most of a large build host idle for the longest part of the full check.
#
#   test-programs.sh all [cargo test arguments]   what the full check calls
#   test-programs.sh note PROGRAM [ARGS]          Cargo's runner: writes down the program to run
#   test-programs.sh one FILE                     runs one noted program, for ten minutes at most
#   test-programs.sh go FILE                      becomes that program
#
# Cargo still builds everything and decides what runs, with which arguments, folder and
# variables. Documentation tests run in Cargo as usual. A program that fails beside others runs
# again alone, as it would have before. It passes the check only if it then passes, and the
# summary names it, because it usually points at a test that depends on time or a shared path.
set -euo pipefail
self="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
action="$1"
shift

if [[ "$action" == note ]]; then
  # Only what this build made. Programs of documentation tests live elsewhere and just run.
  case "$1" in "${CARGO_TARGET_DIR:?}"/*) ;; *) exec "$@" ;; esac
  name="$(basename "$1")"
  file="$(printf '%s/%04d-%s' "$GATE_PROGRAMS" "$(find "$GATE_PROGRAMS" -name '*.run' | wc -l)" "${name%-*}")"
  export -p > "$file.env"
  {
    printf 'unset GATE_PROGRAMS %s\ncd %q\nexec' "$GATE_RUNNER_VARIABLE" "$PWD"
    printf ' %q' "$@"
    printf '\n'
  } > "$file.run"
  exit 0
fi

if [[ "$action" == go ]]; then
  own="$TMPDIR" threads="${GATE_THREADS:-}"
  # shellcheck disable=SC1090,SC1091
  source "$1.env"
  export TMPDIR="$own"
  if [[ -n "$threads" ]]; then export RUST_TEST_THREADS="$threads"; fi
  unset GATE_THREADS GATE_LIMIT own threads
  # shellcheck disable=SC1090,SC1091
  source "$1.run"
fi

if [[ "$action" == one ]]; then
  base="${1%.run}"
  began="$(date +%s)"
  # A folder of its own, short because tests put Unix sockets below it.
  own="$(mktemp -d "${TMPDIR:-/tmp}/XXXXXX")"
  trap 'rm -rf -- "$own"' EXIT
  rc=0
  # A program that hangs would hold up the whole check. The slowest takes about a minute.
  limit=()
  if command -v timeout >/dev/null; then limit=(timeout -k 10 "${GATE_LIMIT:-600}"); fi
  TMPDIR="$own" ${limit[@]+"${limit[@]}"} bash "$self" go "$base" > "$base.log" 2>&1 || rc=$?
  if [[ "$rc" == 124 || "$rc" == 137 ]]; then
    echo "test-programs: stopped after ${GATE_LIMIT:-600} s without an end" >> "$base.log"
  fi
  echo "$rc" > "$base.rc"
  echo "$(($(date +%s) - began)) $(basename "$base" | cut -c6-)" > "$base.time"
  exit 0
fi

[[ "$action" == all ]] || { echo "test-programs: unknown action $action" >&2; exit 2; }
cores="${CARGO_BUILD_JOBS:-$(getconf _NPROCESSORS_ONLN)}"
[[ "$cores" =~ ^[0-9]+$ ]] || cores=4
threads=4
together=$((cores / threads))
((together > 0)) || together=1

GATE_PROGRAMS="$(mktemp -d "${CARGO_TARGET_DIR:?}/programs.XXXXXXXX")"
host="$(rustc -vV | sed -n 's/^host: //p')"
GATE_RUNNER_VARIABLE="CARGO_TARGET_$(printf '%s' "$host" | tr 'a-z.-' 'A-Z__')_RUNNER"
export GATE_PROGRAMS GATE_RUNNER_VARIABLE
trap 'rm -rf -- "$GATE_PROGRAMS"' EXIT
# Cargo splits this variable at spaces, so the runner gets a path without any.
runner="$(mktemp -d "${TMPDIR:-/tmp}/run.XXXXXX")"
trap 'rm -rf -- "$GATE_PROGRAMS" "$runner"' EXIT
printf '#!/bin/sh\nexec bash "%s" note "$@"\n' "$self" > "$runner/note"
chmod +x "$runner/note"

rc=0
began="$(date +%s)"
env "$GATE_RUNNER_VARIABLE=$runner/note" cargo test --no-fail-fast "$@" || rc=$?
count="$(find "$GATE_PROGRAMS" -name '*.run' | wc -l | tr -d ' ')"
echo "Built $count test programs in $(($(date +%s) - began)) s. Running $together at a time."
if [[ "$count" == 0 ]]; then
  echo "Cargo named no test program to run." >&2
  exit "$((rc == 0 ? 1 : rc))"
fi
began="$(date +%s)"
export GATE_THREADS="$threads"
find "$GATE_PROGRAMS" -name '*.run' -print0 | sort -z | xargs -0 -n 1 -P "$together" bash "$self" one
unset GATE_THREADS
spent=$(($(date +%s) - began))

again=()
failed=()
for run in "$GATE_PROGRAMS"/*.run; do
  base="${run%.run}"
  printf '\n     Running %s\n' "$(basename "$base" | cut -c6-)"
  cat "$base.log"
  # A program whose exit code is missing did not finish, which is a failure too.
  if [[ "$(cat "$base.rc" 2>/dev/null || echo 1)" != 0 ]]; then again+=("$base"); fi
done
alone=()
for base in ${again[@]+"${again[@]}"}; do
  name="$(basename "$base" | cut -c6-)"
  printf '\n     Again, alone: %s\n' "$name"
  rm -f -- "$base.rc"
  mv "$base.log" "$base.first"
  bash "$self" one "$base.run"
  cat "$base.log"
  if [[ "$(cat "$base.rc" 2>/dev/null || echo 1)" == 0 ]]; then
    alone+=("$name: $(grep -aoE '^test .* \.\.\. FAILED' "$base.first" | sed 's/^test //;s/ \.\.\. FAILED//' | tr '\n' ' ')")
  else
    failed+=("$name")
  fi
done

echo
echo "== test programs: $count in $spent s, $together at a time. Slowest:"
cat "$GATE_PROGRAMS"/*.time | sort -rn | sed 's/^\([0-9]*\) /   \1 s  /;8q'
cat "$GATE_PROGRAMS"/*.log | awk '/^test result:/ {p += $4; f += $6; i += $8} END {printf "== tests: %d passed, %d failed, %d ignored\n", p, f, i}'
if ((${#alone[@]})); then
  printf '== failed beside other programs and passed alone, look at why:\n'
  printf '   %s\n' "${alone[@]}"
fi
if ((${#failed[@]})); then
  printf '== FAILED:\n'
  printf '   %s\n' "${failed[@]}"
  exit 101
fi
exit "$rc"
