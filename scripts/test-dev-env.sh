#!/usr/bin/env bash
# Check that dev.sh keeps a person's app data, home and tokens out of local and remote runs, and
# that it forwards the job limit. Cargo, ssh and rsync are stand-ins that record what they get.
set -euo pipefail
scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
root="$scratch/test workspace"
real="$scratch/real home"
mkdir -p "$root/scripts" "$scratch/bin" "$real"
cp "$(dirname "$0")"/{dev,check-all,check-steps,test-programs}.sh "$root/scripts/"
printf 'rust-version = "1.85"\n' > "$root/Cargo.toml"
cat > "$scratch/bin/cargo" <<'SH2'
#!/usr/bin/env bash
env > env
printf '%s\n' "$*" >> args
touch "$HOME/written" "$TMPDIR/written"
if [[ "$*" == "test --no-fail-fast" ]]; then
  cp /usr/bin/true "$CARGO_TARGET_DIR/true-0"
  "$(env | sed -n 's/^CARGO_TARGET_.*_RUNNER=//p')" "$CARGO_TARGET_DIR/true-0"
fi
exit "${FAIL_WITH:-0}"
SH2
cat > "$scratch/bin/ssh" <<'SH2'
#!/usr/bin/env bash
env > ssh-env
printf '%s\n' "$*" >> remote
SH2
cp "$scratch/bin/ssh" "$scratch/bin/rsync"
chmod +x "$scratch/bin/"*
cd "$root"

fail() { echo "test-dev-env: $*" >&2; exit 1; }
has() { grep -qxF -- "$2" "$1" || fail "$1 lacks: $2"; }
lacks() { if grep -nE -- "$2" "$1" >&2; then fail "$1 still has: $2"; fi; }
value() { sed -n "s/^$1=//p" "$2"; }

unset CARGO_HOME RUSTUP_HOME CARGO_BUILD_JOBS CARGO_TARGET_DIR RUSTY_GUI_REAL_HOME FAIL_WITH
unset "${!SYMBIOTES_@}" 2>/dev/null || true
export PATH="$scratch/bin:$PATH" HOME="$real" TMPDIR="$scratch"
export SYMBIOTES_HOME="$real/.symbiotes" SYMBIOTES_AGENT_TOKEN=secret-token SYMBIOTES_ADDED_LATER=1
export CLAUDE_CONFIG_DIR="$real/.claude" CODEX_HOME="$real/.codex"
export XDG_CONFIG_HOME="$real/.config" GIT_CONFIG_GLOBAL="$real/.gitconfig"

export RUSTY_GUI_LOCAL=1
for cmd in "cargo tree" check "test --test one" clippy fmt build check-all "snapshot gallery" "preview gallery"; do
  rm -f env
  # shellcheck disable=SC2086
  ./scripts/dev.sh $cmd >/dev/null
  lacks env '^SYMBIOTES_|secret-token|^(CLAUDE_|XDG_|CODEX_HOME)'
  has env "RUSTUP_HOME=$real/.rustup"
  has env "CARGO_HOME=$real/.cargo"
  has env GIT_CONFIG_GLOBAL=/dev/null
  has env GIT_CONFIG_NOSYSTEM=1
  home="$(value HOME env)" tmp="$(value TMPDIR env)"
  [[ "$home" == /tmp/rusty-gui-dev.*/home && "$tmp" == "${home%home}tmp" ]] || fail "$cmd used HOME=$home TMPDIR=$tmp"
  [[ ! -e "${home%/home}" ]] || fail "$cmd left ${home%/home}"
done
[[ -z "$(ls -A "$real")" ]] || fail "a run wrote to the real home"

# A failure keeps its exit code and still removes the temporary home.
rc=0
FAIL_WITH=42 ./scripts/dev.sh test >/dev/null || rc=$?
[[ "$rc" == 42 ]] || fail "exit code $rc instead of 42"
[[ ! -e "$(value HOME env)" ]] || fail "a failed run left its temporary home"

# Existing toolchain folders win, and the opt-out keeps only HOME and TMPDIR.
CARGO_HOME=/toolchain/cargo RUSTUP_HOME=/toolchain/rustup ./scripts/dev.sh test >/dev/null
has env CARGO_HOME=/toolchain/cargo
has env RUSTUP_HOME=/toolchain/rustup
RUSTY_GUI_REAL_HOME=1 ./scripts/dev.sh test >/dev/null
has env "HOME=$real"
has env "TMPDIR=$scratch"
has env GIT_CONFIG_GLOBAL=/dev/null
lacks env '^SYMBIOTES_'

# -j reaches Cargo as the environment limit, never as a rustc or test argument.
for form in "-j 3" -j3 "--jobs 3" --jobs=3; do
  : > args
  # shellcheck disable=SC2086
  ./scripts/dev.sh clippy $form >/dev/null
  has env CARGO_BUILD_JOBS=3
  has args 'clippy --all-targets --keep-going -- -D warnings'
done
: > args
./scripts/dev.sh test --test one -- -j 9 >/dev/null
has args 'test --test one -- -j 9'
lacks env '^CARGO_BUILD_JOBS='

export RUSTY_GUI_LOCAL=0 RUSTY_GUI_REMOTE_HOST=fixture
for run in "4 check-all" "4 cargo tree" "4 snapshot gallery" "4 test"; do
  : > remote
  # shellcheck disable=SC2086
  CARGO_BUILD_JOBS=${run%% *} ./scripts/dev.sh ${run#* } >/dev/null
  grep -q 'export CARGO_BUILD_JOBS=4; cd' remote || fail "$run did not forward the job limit"
  lacks remote 'SYMBIOTES_|secret-token'
  lacks ssh-env '^SYMBIOTES_|secret-token'
done
: > remote
./scripts/dev.sh check-all -j 5 >/dev/null
grep -q 'export CARGO_BUILD_JOBS=5; cd' remote || fail "check-all -j did not reach the remote host"
: > remote
if CARGO_BUILD_JOBS='2; touch injected' ./scripts/dev.sh test >/dev/null 2>&1; then fail "a bad job count was accepted"; fi
lacks remote injected
echo "dev.sh environment: ok"
