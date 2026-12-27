#!/usr/bin/env bash
# Internal to dev.sh. Independent checks run side by side and all of them finish, so one run
# names every fault.
set -euo pipefail
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
mkdir -p "$CARGO_TARGET_DIR"
step_logs="$(mktemp -d "${TMPDIR:-/tmp}/steps.XXXXXX")"
# shellcheck source=scripts/check-steps.sh
source scripts/check-steps.sh
trap 'stop_steps; rm -rf -- "$step_logs"' EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

# Each step has a build folder of its own, because Cargo locks one while it builds. A small
# machine, or a small job limit, takes the steps one at a time.
cores="${CARGO_BUILD_JOBS:-$(getconf _NPROCESSORS_ONLN)}"
if [[ "$cores" =~ ^[0-9]+$ ]] && ((cores < 16)); then side_by_side=0; fi
in_folder() {
  local folder="$CARGO_TARGET_DIR/$1"
  shift
  CARGO_TARGET_DIR="$folder" exec "$@"
}
step format cargo fmt --check
step lint in_folder lint cargo clippy --all-targets --keep-going -- -D warnings
# A link in a comment that leads nowhere is found only here.
step guides in_folder guides env RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
# Newer compilers accept code the oldest supported one refuses. Build with it where installed.
msrv="$(sed -n 's/^rust-version = "\(.*\)"/\1/p' Cargo.toml).0"
if cargo "+$msrv" --version >/dev/null 2>&1; then
  step "rust-$msrv" in_folder oldest cargo "+$msrv" check --all-targets --keep-going
else
  echo "Rust $msrv is not installed, so nothing here checked that the code builds with it." >&2
fi
rc=0
bash scripts/test-programs.sh all || rc=$?
steps_done || rc=$?
if [[ "$rc" == 0 ]]; then echo "== full check passed"; else echo "== full check FAILED"; fi
exit "$rc"
