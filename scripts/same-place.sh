#!/usr/bin/env bash
# Internal to dev.sh, on a Linux build host: runs a command in this worktree under a path that is the
# same for every worktree, so that the build folder of one can go on in another. A worktree without a
# build folder starts with the newest finished one, which costs no space until it changes. Folders
# made before keep their own path, because Cargo would start over.
#
#   same-place.sh COMMAND LINE
#   same-place.sh --share       makes this worktree's sources the finished build for new ones
set -euo pipefail
place="/var/tmp/rusty-gui-$(id -u)"
store="$HOME/.cache/rusty-gui-warm"
mark=target/.same-place
old=@1500000000 # Before every build.

# Cargo compares times. What is the same as in the finished build is as old as there.
as_old() {
  sha256sum --check --ignore-missing "$1" 2>/dev/null | sed -n 's/: OK$//p' | tr '\n' '\0' |
    xargs -0 -r touch -d "$old" --
}

if [[ "$1" == --share ]]; then
  mkdir -p "$store"
  exec 9> "$store/making"
  flock 9
  new="$(mktemp -d "$store/build.XXXXXX")"
  trap 'rm -rf -- "$new"' EXIT
  tar cf - --exclude=./target --exclude=./.git --exclude=./.private . | tar xf - -C "$new"
  echo "ready"
  self="$PWD/scripts/same-place.sh"
  cd "$new"
  find . -type f -print0 | xargs -0 sha256sum > "$new.files"
  as_old "$new.files"
  mkdir target
  touch "$mark"
  # What a worktree asks for first: one test, and the lint of everything.
  bash "$self" "cargo test --no-run --test zero_deps && cargo clippy --all-targets --keep-going -- -D warnings"
  mv "$new.files" files
  trap - EXIT
  before="$(readlink "$store/ready" || true)"
  ln -sfn "$new" "$store/next"
  mv -T "$store/next" "$store/ready"
  # The one before stays, because a worktree can be copying it.
  for folder in "$store"/build.*; do
    if [[ "$folder" != "$new" && "$folder" != "$before" ]]; then rm -rf -- "$folder"; fi
  done
  echo "finished"
  exit
fi

plain() { exec bash -c "$1"; }
[[ "$(uname -s)" == Linux && -z "${CARGO_TARGET_DIR:-}" ]] || plain "$1"
if [[ ! -e "$mark" ]]; then
  [[ ! -e target/debug && -f "$store/ready/files" ]] || plain "$1"
  mkdir -p "$place"
  unshare -Um --map-current-user --keep-caps mount --bind "$PWD" "$place" 2>/dev/null || plain "$1"
  from="$(readlink -f "$store/ready")"
  mkdir -p target
  rm -rf target/new
  if ! cp -a --reflink=auto "$from/target/debug" target/new || ! as_old "$from/files"; then
    rm -rf target/new
    plain "$1"
  fi
  mv target/new target/debug
  touch "$mark"
  echo "[dev.sh] this worktree goes on from a finished build" >&2
fi
mkdir -p "$place"
# The rights to mount end before the command starts, or tests could open what they must not.
export same_place="$place" same_command="$1"
exec unshare -Um --map-current-user --keep-caps bash -c \
  'mount --bind "$PWD" "$same_place" && cd "$same_place" && line="$same_command" && unset same_place same_command &&
   exec setpriv --ambient-caps=-all --inh-caps=-all bash -c "$line"'
