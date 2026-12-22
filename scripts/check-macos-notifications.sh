#!/usr/bin/env bash
# Checks notifications from a real macOS application bundle.
#
# Builds a throwaway app around examples/notification_check.rs, signs it with a self-signed
# certificate and the hardened runtime, runs it in the background and removes it again. It asks
# for quiet permission, so no prompt, banner or window appears. macOS keeps an entry for the
# app's identifier in its notification settings.
set -euo pipefail

[[ "$(uname)" == Darwin ]] || { echo "This check needs macOS." >&2; exit 2; }
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
id="${CHECK_BUNDLE_ID:-com.example.rusty-gui.notification-check}"
# macOS does not let an app in a temporary folder notify, so this one is built under target/.
mkdir -p "$root/target"
work="$(mktemp -d "$root/target/notify.XXXXXXXX")"
app="$work/Notification Check.app"
keychain="$work/check.keychain-db"
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

cleanup() {
  "$lsregister" -u "$app" >/dev/null 2>&1 || true
  security delete-keychain "$keychain" >/dev/null 2>&1 || true
  rm -rf -- "$work"
}
trap cleanup EXIT

RUSTY_GUI_LOCAL=1 "$root/scripts/dev.sh" cargo build --example notification_check
mkdir -p "$app/Contents/MacOS"
cp "${CARGO_TARGET_DIR:-$root/target}/debug/examples/notification_check" "$app/Contents/MacOS/check"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>$id</string>
<key>CFBundleName</key><string>Notification Check</string>
<key>CFBundleExecutable</key><string>check</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>LSUIElement</key><true/>
</dict></plist>
PLIST

# A certificate and keychain of its own: nothing is added to the person's keychains.
cat > "$work/cert.cnf" <<'CNF'
[req]
distinguished_name = name
x509_extensions = signing
prompt = no
[name]
CN = Notification Check (temporary)
[signing]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
CNF
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 2 -config "$work/cert.cnf" \
  -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null
/usr/bin/openssl pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" \
  -passout pass:check -out "$work/cert.p12"
security create-keychain -p check "$keychain"
security unlock-keychain -p check "$keychain"
security import "$work/cert.p12" -k "$keychain" -P check -T /usr/bin/codesign >/dev/null
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k check "$keychain" >/dev/null
print="$(/usr/bin/openssl x509 -in "$work/cert.pem" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')"
/usr/bin/codesign --force --options runtime --keychain "$keychain" --sign "$print" "$app"
/usr/bin/codesign --verify --strict "$app"
/usr/bin/codesign --display --verbose=2 "$app" 2>&1 | grep -E '^(Identifier|CodeDirectory|Authority)'

status=0
echo "== a helper process of the bundle"
"$app/Contents/MacOS/check" helper || status=1
# macOS refuses to ask for an application that LaunchServices does not know yet.
"$lsregister" "$app"
# Started by its path, as an updater does.
echo "== the application, started directly"
"$app/Contents/MacOS/check" || status=1
echo "== the application, opened"
/usr/bin/open -g -W -n --stdout "$work/out" --stderr "$work/err" "$app" || status=1
cat "$work/out" "$work/err"
grep -q '^RESULT ok$' "$work/out" || status=1
exit "$status"
