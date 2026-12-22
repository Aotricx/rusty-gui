#!/usr/bin/env bash
# Proves on macOS that an update of an app without an Apple team identifier keeps its secrets
# readable: an old and a new build, signed with a throwaway certificate, share a throwaway
# keychain. Nothing touches your keychains, and nothing can show a prompt.
set -euo pipefail
[[ "$(uname)" == Darwin ]] || { echo "This check needs macOS."; exit 0; }
cd "$(dirname "$0")/.."
unset "${!SYMBIOTES_@}" 2>/dev/null || true

root="$(mktemp -d "${TMPDIR:-/tmp}/keystore-update.XXXXXXXX")"
# macOS applies its per-build rule only to keychains below a Library/Keychains folder. The name
# must not be login.keychain, which the system links to the session of the real user.
home="$root/home"
keychain="$home/Library/Keychains/proof.keychain-db"
signing="$root/signing.keychain-db"
mkdir -p "$home/Library/Keychains" "$home/Library/Preferences" "$root/tmp"
apart() { env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin HOME="$home" TMPDIR="$root/tmp" "$@"; }
cleanup() {
  apart security delete-keychain "$keychain" 2>/dev/null || true
  apart security delete-keychain "$signing" 2>/dev/null || true
  rm -rf -- "$root"
}
trap cleanup EXIT

for name in old new; do
  KEYSTORE_BUILD="$name" cargo build -q --example keystore_update
  cp "${CARGO_TARGET_DIR:-target}/debug/examples/keystore_update" "$root/$name"
done

apart security create-keychain -p signing "$signing"
apart security unlock-keychain -p signing "$signing"
cat > "$root/cert.cnf" <<'CNF'
[req]
distinguished_name=dn
x509_extensions=v3
prompt=no
[dn]
CN=Throwaway Keystore Check
[v3]
keyUsage=critical,digitalSignature
extendedKeyUsage=critical,codeSigning
CNF
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 2 -config "$root/cert.cnf" \
  -keyout "$root/key.pem" -out "$root/cert.pem" 2>/dev/null
/usr/bin/openssl pkcs12 -export -inkey "$root/key.pem" -in "$root/cert.pem" \
  -out "$root/id.p12" -passout pass:signing
apart security import "$root/id.p12" -k "$signing" -P signing -A >/dev/null
for name in old new; do
  apart codesign --force --sign "Throwaway Keystore Check" --keychain "$signing" \
    --identifier dev.example.keystore-update "$root/$name" 2>/dev/null
done
requirement() { codesign -d -r- "$1" 2>/dev/null; }
hash_of() { codesign -dvvv "$1" 2>&1 | sed -n 's/^CDHash=//p'; }
[[ "$(requirement "$root/old")" == "$(requirement "$root/new")" ]]
[[ "$(hash_of "$root/old")" != "$(hash_of "$root/new")" ]]

apart security create-keychain -p 'pass "wörd €\' "$keychain"
apart security set-keychain-settings "$keychain"
apart security unlock-keychain -p 'pass "wörd €\' "$keychain"
# These two write to the preferences below the temporary home.
apart security list-keychains -d user -s "$keychain"
apart security default-keychain -d user -s "$keychain"
[[ -f "$home/Library/Preferences/com.apple.security.plist" ]]

failures=0
expect() { # description, expected text, build, arguments
  local what="$1" wanted="$2" build="$3" got
  shift 3
  got="$(apart "$root/$build" "$@" 2>&1)"
  if [[ "$got" == "$build: $wanted"* ]]; then
    echo "ok    $what   [$got]"
  else
    echo "FAIL  $what   wanted: $wanted   got: $got"
    failures=$((failures + 1))
  fi
}
dir="$root/secrets"
big="$(head -c 9000 /dev/zero | tr '\0' x)"
{
echo "-- one Keychain item per secret"
expect "the old build saves" saved old item save example.mail one "first secret"
expect "the old build reads" "first secret" old item read example.mail one
expect "the new build would need a prompt" REFUSED new item read example.mail one
echo "-- AppSecrets, a person without earlier items"
expect "the old build saves" saved old "$dir" save example.fresh a "fresh secret"
expect "the new build reads" "fresh secret" new "$dir" read example.fresh a
expect "the new build replaces it, longer than a command line" saved new "$dir" save example.fresh a "$big"
expect "the old build reads that too" "$big" old "$dir" read example.fresh a
expect "the new build deletes" deleted new "$dir" delete example.fresh a
expect "it is gone" "(none)" old "$dir" read example.fresh a
echo "-- AppSecrets, earlier items"
expect "a second earlier item" saved old item save example.vault "two words" 'sec"ond\ ü'
expect "an item of another app" saved old item save other.app one "not ours"
expect "both are waiting" 2 new "$dir" waiting
expect "a read says so" "REFUSED (an earlier version" new "$dir" read example.mail one
}
move() { printf '%s' "$1" | apart "$root/$2" "$dir" move; }
step() { # description, expected, actual
  if [[ "$3" == "$2" ]]; then echo "ok    $1   [$3]"; else
    echo "FAIL  $1   wanted: $2   got: $3"; failures=$((failures + 1)); fi
}
step "nothing moves without the password" "new: moved 0 left 2" "$(move '' new)"
step "a wrong password changes nothing" \
  "new: REFUSED (access to the credential store was denied: the password is not right)" "$(move nope new)"
step "one password moves everything" "new: moved 2 left 0" "$(move 'pass "wörd €\' new)"
expect "nothing is waiting" 0 new "$dir" waiting
expect "the new build reads the first" "first secret" new "$dir" read example.mail one
expect "and the second" 'sec"ond\ ü' new "$dir" read example.vault "two words"
expect "so does any other build" "first secret" old "$dir" read example.mail one
expect "a deleted secret does not come back" deleted new "$dir" delete example.mail one
expect "a deleted secret stays away" "(none)" new "$dir" read example.mail one
expect "the other app's item is untouched" "not ours" old item read other.app one
echo "-- an update that is taken back, then made again"
sleep 2 # The keychain counts whole seconds.
expect "the old build saves again" saved old item save example.vault "two words" "saved since"
expect "the newer item is waiting" 1 new "$dir" waiting
step "and moves with the password" "new: moved 1 left 0" "$(move 'pass "wörd €\' new)"
expect "the newest one counts" "saved since" new "$dir" read example.vault "two words"
expect "nothing is waiting again" 0 new "$dir" waiting
echo "-- another default keychain for a while"
apart security create-keychain -p other "$home/Library/Keychains/other.keychain-db"
use() { apart security list-keychains -d user -s "$1"; apart security default-keychain -d user -s "$1"; }
use "$home/Library/Keychains/other.keychain-db"
expect "what is not readable is not called missing" "REFUSED" new "$dir" read example.vault "two words"
expect "saving works" saved new "$dir" save example.vault "two words" "while away"
apart security delete-keychain "$home/Library/Keychains/other.keychain-db"
use "$keychain"
expect "the first key still opens its secret" "saved since" new "$dir" read example.vault "two words"
if grep -rqa "first secret\|sec\"ond" "$dir"; then
  echo "FAIL  a secret is in a file in clear text"; failures=$((failures + 1))
fi
[[ -z "$(find "$dir" -type f ! -perm 600)" && "$(stat -f %Lp "$dir"/* "$dir" | sort -u)" == 700 ]] ||
  { echo "FAIL  other users can open the files"; failures=$((failures + 1)); }
(( failures == 0 )) && echo "All steps passed without a prompt."
exit "$failures"
