#!/usr/bin/env bash
# Unified development driver for rusty-gui.
#
# Offloads compilation, clippy, formatting, tests, and headless PNG snapshots to a
# configured remote build host (when `.remote-dev.env` or `RUSTY_GUI_REMOTE_HOST` is set)
# while running interactive desktop previews locally.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

# Locate common git root so git worktrees inherit the main checkout's `.remote-dev.env`.
COMMON_GIT_PARENT=""
if command -v git >/dev/null 2>&1 && git -C "$REPO_ROOT" rev-parse --git-common-dir >/dev/null 2>&1; then
  COMMON_GIT_DIR="$(git -C "$REPO_ROOT" rev-parse --path-format=absolute --git-common-dir 2>/dev/null || true)"
  if [[ -n "$COMMON_GIT_DIR" ]]; then
    COMMON_GIT_PARENT="$(cd "$COMMON_GIT_DIR/.." && pwd)"
  fi
fi

# Load local (gitignored) remote-build configuration unless forced local.
if [[ "${RUSTY_GUI_LOCAL:-0}" != "1" && -z "${RUSTY_GUI_REMOTE_HOST:-}" ]]; then
  for cfg in \
    "$REPO_ROOT/.remote-dev.env" \
    "${COMMON_GIT_PARENT:+$COMMON_GIT_PARENT/.remote-dev.env}" \
    "$HOME/.config/rusty-gui/remote-dev.env"; do
    if [[ -n "$cfg" && -f "$cfg" ]]; then
      # shellcheck disable=SC1090
      source "$cfg"
      break
    fi
  done
fi

# A shell inside a host app carries SYMBIOTES_* variables that name a person's live data and
# tokens. Clear them here, so neither a local run nor the remote shell can receive them.
for name in ${!SYMBIOTES_@}; do unset "$name"; done

REMOTE_HOST="${RUSTY_GUI_REMOTE_HOST:-}"
if [[ "${RUSTY_GUI_LOCAL:-0}" == "1" ]]; then
  REMOTE_HOST=""
fi
REMOTE_BASE_DIR="${RUSTY_GUI_REMOTE_BASE_DIR:-rusty-gui-builds}"
# Strip any leading ~/ or $HOME/ so the remote path always resolves under the remote user's $HOME.
REMOTE_BASE_DIR="${REMOTE_BASE_DIR#\~/}"
REMOTE_BASE_DIR="${REMOTE_BASE_DIR#"$HOME/"}"
REMOTE_BASE_DIR="${REMOTE_BASE_DIR#/}"

worktree_hash() {
  if command -v shasum >/dev/null 2>&1; then
    printf '%s' "$REPO_ROOT" | shasum -a 256 | cut -c1-12
  else
    printf '%s' "$REPO_ROOT" | sha256sum | cut -c1-12
  fi
}

quote_args() {
  local out=""
  for arg in "$@"; do
    out+="$(printf '%q ' "$arg")"
  done
  printf '%s' "$out"
}

sync_to_remote() {
  local wt_id
  wt_id="$(worktree_hash)"
  local remote_rel="${REMOTE_BASE_DIR#\~/}/worktrees/${wt_id}"
  ssh -o BatchMode=yes -o ConnectTimeout=8 "$REMOTE_HOST" \
    "mkdir -p \"\$HOME/${remote_rel}\" \"\$HOME/${remote_rel}/.private/evidence\"" || return
  # A line that breaks halfway leaves files of two states there: half a copy is never built.
  # A changed file gets the time of its arrival. With the time it has here, which can be before the
  # last build there, Cargo would take it for the one it already compiled.
  rsync -az --no-times --checksum --delete \
    --exclude '/target/' \
    --exclude '/.git' \
    --exclude '/.private/' \
    --exclude '/.remote-dev.env' \
    "$REPO_ROOT/" "$REMOTE_HOST:${remote_rel}/" || return
  printf '%s' "$remote_rel"
}

set_jobs() {
  if [[ ! "$1" =~ ^(-?[1-9][0-9]*|default)$ ]]; then
    echo "Invalid job count: $1" >&2
    exit 2
  fi
  export CARGO_BUILD_JOBS="$1"
}

# Moves -j/--jobs before `--` into CARGO_BUILD_JOBS, which every nested Cargo call also obeys.
# The other arguments are left in ARGS.
take_jobs() {
  ARGS=()
  while [[ $# -gt 0 && "$1" != -- ]]; do
    case "$1" in
      -j|--jobs) set_jobs "${2:-}"; shift ;;
      --jobs=*)  set_jobs "${1#--jobs=}" ;;
      -j?*)      set_jobs "${1#-j}" ;;
      *)         ARGS+=("$1") ;;
    esac
    shift
  done
  ARGS+=("$@")
}

# Runs a command line in the workspace, away from the caller's home, settings and accounts.
# RUSTY_GUI_REAL_HOME=1 keeps the caller's HOME and TMPDIR.
run_local() {
  (
    cd "$REPO_ROOT"
    export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
    if [[ "${RUSTY_GUI_REAL_HOME:-0}" != "1" ]]; then
      export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
      # shellcheck source=scripts/run-folder.sh
      . scripts/run-folder.sh
      mkdir "$run_folder/home" "$run_folder/tmp"
      export HOME="$run_folder/home" TMPDIR="$run_folder/tmp"
      # These lead back to the real home.
      for name in ${!CLAUDE_@} ${!XDG_@} CODEX_HOME; do unset "$name"; done
    fi
    eval "$1"
  )
}

run_remote() {
  local remote_rel="$1"
  shift
  local cmd_str="$1"
  # ssh does not carry the job limit, and an unlimited build takes every core of a shared host.
  local jobs=""
  if [[ -n "${CARGO_BUILD_JOBS:-}" ]]; then
    set_jobs "$CARGO_BUILD_JOBS"
    jobs="export CARGO_BUILD_JOBS=$CARGO_BUILD_JOBS; "
  fi
  ssh -o BatchMode=yes -o ConnectTimeout=8 "$REMOTE_HOST" \
    "export PATH=\"\$HOME/.cargo/bin:\$PATH\"; ${jobs}cd \"\$HOME/${remote_rel}\" && run_far=1 && . scripts/run-folder.sh && export TMPDIR=\"\$run_folder\" && ${cmd_str}"
}

sync_evidence_from_remote() {
  local remote_rel="$1"
  mkdir -p "$REPO_ROOT/.private/evidence"
  rsync -az "$REMOTE_HOST:${remote_rel}/.private/evidence/" "$REPO_ROOT/.private/evidence/"
}

usage() {
  cat <<'EOF'
Usage: ./scripts/dev.sh <command> [args...]

Commands:
  info                      Show active build target (remote vs local) and toolchain versions
  cargo <args...>           Run Cargo with explicit arguments on the active build host
  check [cargo args...]     Run `cargo check --all-targets`
  test [cargo args...]      Run `cargo test`
  clippy [cargo args...]    Run Clippy on all targets, naming the faults of every one
  fmt [cargo args...]       Run `cargo fmt --check`
  build [cargo args...]     Run `cargo build --all-targets`
  check-all                 Run fmt, clippy, docs, Rust 1.85 and all tests side by side
  share HOST...             Let new worktrees on these hosts begin with this one's finished build
  snapshot <example> [...]  Compile & render headless PNGs (syncing `.private/evidence/` locally)
  preview <example> [...]   Compile & launch a live native interactive window locally

Local runs use a temporary HOME and TMPDIR and no SYMBIOTES_* variables.
Set RUSTY_GUI_REAL_HOME=1 to keep your own HOME and TMPDIR.
CARGO_BUILD_JOBS or -j N limits the build, locally and on the remote host.
EOF
}

if [[ $# -lt 1 ]]; then
  usage
  exit 2
fi

CMD="$1"
shift

case "$CMD" in
  info)
    echo "workspace: $REPO_ROOT"
    if [[ -n "$REMOTE_HOST" ]]; then
      echo "mode:      remote ($REMOTE_HOST)"
      ssh -o BatchMode=yes -o ConnectTimeout=8 "$REMOTE_HOST" \
        'export PATH="$HOME/.cargo/bin:$PATH"; echo "remote:    $(uname -srm) ($(nproc) threads)"; echo "rustc:     $(rustc --version)"'
    else
      echo "mode:      local"
    fi
    echo "local:     $(uname -srm)"
    echo "local-rs:  $(rustc --version 2>&1 || echo 'not installed')"
    ;;

  share)
    # Returns when each host has its copy of the sources. The compilers go on there.
    [[ $# -gt 0 ]] || { echo "usage: ./scripts/dev.sh share HOST..." >&2; exit 2; }
    for REMOTE_HOST in "$@"; do
      REMOTE_REL="$(sync_to_remote)" || exit 1
      ssh -o BatchMode=yes -o ConnectTimeout=8 "$REMOTE_HOST" \
        "cd \"\$HOME/$REMOTE_REL\" && export PATH=\"\$HOME/.cargo/bin:\$PATH\" && rm -f .private/share.log && { setsid nohup bash scripts/same-place.sh --share > .private/share.log 2>&1 < /dev/null & } ; for try in \$(seq 60); do if grep -q '^ready' .private/share.log 2>/dev/null; then exit 0; fi; sleep 1; done; cat .private/share.log; exit 1" ||
        { echo "[dev.sh] could not begin on $REMOTE_HOST" >&2; exit 1; }
      echo "[dev.sh] new worktrees on $REMOTE_HOST begin with this build in a few minutes"
    done
    ;;

  cargo|check|test|clippy|fmt|build|check-all)
    ARGS=("$@")
    case "$CMD" in
      check|test|clippy|build|check-all) take_jobs "$@" ;;
    esac
    set -- ${ARGS[@]+"${ARGS[@]}"}
    if [[ "$CMD" == check-all && -f "$SCRIPT_DIR/test-dev-env.sh" ]]; then
      bash "$SCRIPT_DIR/test-dev-env.sh"
    fi
    case "$CMD" in
      cargo)     CARGO_CMD="cargo $(quote_args "$@")" ;;
      check)     CARGO_CMD="cargo check --all-targets $(quote_args "$@")" ;;
      test)      CARGO_CMD="cargo test $(quote_args "$@")" ;;
      clippy)    CARGO_CMD="cargo clippy --all-targets --keep-going -- -D warnings $(quote_args "$@")" ;;
      fmt)       CARGO_CMD="cargo fmt --check $(quote_args "$@")" ;;
      build)     CARGO_CMD="cargo build --all-targets $(quote_args "$@")" ;;
      check-all) CARGO_CMD="bash ./scripts/check-all.sh" ;;
    esac

    if [[ -n "$REMOTE_HOST" ]]; then
      echo "[dev.sh] syncing to remote build host..."
      REMOTE_REL="$(sync_to_remote)" || exit 1
      echo "[dev.sh] running remotely: $CARGO_CMD"
      case "$CMD ${1:-}" in
        fmt*|check-all*) ;;
        *) CARGO_CMD="bash ./scripts/same-place.sh $(printf '%q' "$CARGO_CMD")" ;;
      esac
      run_remote "$REMOTE_REL" "$CARGO_CMD"
    else
      echo "[dev.sh] running locally: $CARGO_CMD"
      run_local "$CARGO_CMD"
    fi
    ;;

  snapshot)
    if [[ $# -lt 1 ]]; then
      echo "usage: ./scripts/dev.sh snapshot <example> [-- <example args...>]" >&2
      exit 2
    fi
    EXAMPLE="$1"
    shift
    if [[ "${1:-}" == "--" ]]; then
      shift
    fi
    CARGO_CMD="cargo run --example $(printf '%q' "$EXAMPLE") -- $(quote_args "$@")"
    if [[ -n "$REMOTE_HOST" ]]; then
      echo "[dev.sh] syncing to remote build host..."
      REMOTE_REL="$(sync_to_remote)" || exit 1
      echo "[dev.sh] rendering snapshot remotely: $CARGO_CMD"
      run_remote "$REMOTE_REL" "bash ./scripts/same-place.sh $(printf '%q' "$CARGO_CMD")"
      sync_evidence_from_remote "$REMOTE_REL"
      echo "[dev.sh] synced snapshots into $REPO_ROOT/.private/evidence/"
    else
      mkdir -p "$REPO_ROOT/.private/evidence"
      echo "[dev.sh] rendering snapshot locally: $CARGO_CMD"
      run_local "$CARGO_CMD"
    fi
    ;;

  preview)
    if [[ $# -lt 1 ]]; then
      echo "usage: ./scripts/dev.sh preview <example> [-- <example args...>]" >&2
      exit 2
    fi
    EXAMPLE="$1"
    shift
    if [[ "${1:-}" == "--" ]]; then
      shift
    fi
    echo "[dev.sh] launching local interactive preview (--release) for example '$EXAMPLE'..."
    run_local "cargo run --release --example $(printf '%q' "$EXAMPLE") -- $(quote_args "$@")"
    ;;

  -h|--help|help)
    usage
    ;;

  *)
    echo "Unknown command: $CMD" >&2
    usage >&2
    exit 2
    ;;
esac
