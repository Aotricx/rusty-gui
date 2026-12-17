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
    "mkdir -p \"\$HOME/${remote_rel}\" \"\$HOME/${remote_rel}/.private/evidence\""
  rsync -az --delete \
    --exclude '/target/' \
    --exclude '/.git' \
    --exclude '/.private/' \
    --exclude '/.remote-dev.env' \
    "$REPO_ROOT/" "$REMOTE_HOST:${remote_rel}/"
  printf '%s' "$remote_rel"
}

run_remote() {
  local remote_rel="$1"
  shift
  local cmd_str="$1"
  ssh -o BatchMode=yes -o ConnectTimeout=8 "$REMOTE_HOST" \
    "export PATH=\"\$HOME/.cargo/bin:\$PATH\"; cd \"\$HOME/${remote_rel}\" && ${cmd_str}"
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
  clippy [cargo args...]    Run `cargo clippy --all-targets -- -D warnings`
  fmt [cargo args...]       Run `cargo fmt --check`
  build [cargo args...]     Run `cargo build --all-targets`
  check-all                 Run fmt, clippy, and test in order (stop at first failure)
  snapshot <example> [...]  Compile & render headless PNGs (syncing `.private/evidence/` locally)
  preview <example> [...]   Compile & launch a live native interactive window locally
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

  cargo|check|test|clippy|fmt|build|check-all)
    case "$CMD" in
      cargo)     CARGO_CMD="cargo $(quote_args "$@")" ;;
      check)     CARGO_CMD="cargo check --all-targets $(quote_args "$@")" ;;
      test)      CARGO_CMD="cargo test $(quote_args "$@")" ;;
      clippy)    CARGO_CMD="cargo clippy --all-targets -- -D warnings $(quote_args "$@")" ;;
      fmt)       CARGO_CMD="cargo fmt --check $(quote_args "$@")" ;;
      build)     CARGO_CMD="cargo build --all-targets $(quote_args "$@")" ;;
      check-all) CARGO_CMD="cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test" ;;
    esac

    if [[ -n "$REMOTE_HOST" ]]; then
      echo "[dev.sh] syncing to remote build host..."
      REMOTE_REL="$(sync_to_remote)"
      echo "[dev.sh] running remotely: $CARGO_CMD"
      run_remote "$REMOTE_REL" "$CARGO_CMD"
    else
      echo "[dev.sh] running locally: $CARGO_CMD"
      (cd "$REPO_ROOT" && eval "$CARGO_CMD")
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
      REMOTE_REL="$(sync_to_remote)"
      echo "[dev.sh] rendering snapshot remotely: $CARGO_CMD"
      run_remote "$REMOTE_REL" "$CARGO_CMD"
      sync_evidence_from_remote "$REMOTE_REL"
      echo "[dev.sh] synced snapshots into $REPO_ROOT/.private/evidence/"
    else
      mkdir -p "$REPO_ROOT/.private/evidence"
      echo "[dev.sh] rendering snapshot locally: $CARGO_CMD"
      (cd "$REPO_ROOT" && eval "$CARGO_CMD")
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
    (cd "$REPO_ROOT" && cargo run --release --example "$EXAMPLE" -- "$@")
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
