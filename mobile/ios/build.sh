#!/usr/bin/env bash
# Build a self-contained native iOS host without modifying machine signing settings.
set -euo pipefail
cd "$(dirname "$0")/../.."
mode=${1:-simulator}
flags=()
case "$mode" in
    device) sdk=iphoneos; triple=arm64-apple-ios16.0; rust=aarch64-apple-ios ;;
    simulator|smoke)
        sdk=iphonesimulator
        case "$(uname -m)" in
            arm64) triple=arm64-apple-ios16.0-simulator; rust=aarch64-apple-ios-sim ;;
            x86_64) triple=x86_64-apple-ios16.0-simulator; rust=x86_64-apple-ios ;;
            *) echo "Unsupported simulator architecture" >&2; exit 2 ;;
        esac
        if [[ "$mode" == smoke ]]; then flags+=(-D SMOKE); fi ;;
    *) echo "usage: $0 [simulator|smoke|device]" >&2; exit 2 ;;
esac
# Which example becomes the app: the gallery of all widgets, or the app made for a phone.
case "${RUSTY_GUI_APP:-gallery}" in
    gallery) example=portable; name=Gallery; shown="Rusty GUI"; icon=gallery ;;
    phone) example=portable_phone; name=Pocket; shown=Pocket; icon=phone ;;
    *) echo "Unknown app $RUSTY_GUI_APP. Select gallery or phone." >&2; exit 2 ;;
esac
export IPHONEOS_DEPLOYMENT_TARGET=16.0 RUSTY_GUI_LOCAL=1
lib="${CARGO_TARGET_DIR:-target}/$rust/release/examples/lib$example.a"
if [[ -z "${IOS_RUST_LIBRARY:-}" ]]; then
    ./scripts/dev.sh cargo rustc --release --target "$rust" --example "$example" --crate-type staticlib
else
    lib="$IOS_RUST_LIBRARY"
fi
app="target/ios/$mode/$name.app"
mkdir -p "$app"
plutil -convert binary1 -o "$app/Info.plist" mobile/ios/Info.plist
plutil -replace CFBundleIdentifier -string "org.rusty-gui.$name" "$app/Info.plist"
plutil -replace CFBundleName -string "$name" "$app/Info.plist"
plutil -replace CFBundleDisplayName -string "$shown" "$app/Info.plist"
if [[ "$name" == Pocket ]]; then
    plutil -insert CFBundleURLTypes -json \
        '[{"CFBundleURLName":"org.rusty-gui.Pocket","CFBundleURLSchemes":["pocket"]}]' "$app/Info.plist"
fi
for size in 120 180 152 167; do
    sips -z $size $size "mobile/icons/$icon.png" --out "$app/Icon-$size.png" >/dev/null
done
xcrun --sdk "$sdk" swiftc -sdk "$(xcrun --sdk "$sdk" --show-sdk-path)" \
    -target "$triple" -module-name Gallery -parse-as-library -whole-module-optimization -O \
    -import-objc-header mobile/ios/Bridge.h -Xlinker -dead_strip -framework VideoToolbox \
    ${flags[@]+"${flags[@]}"} mobile/ios/*.swift "$lib" -o "$app/Gallery"
if [[ "$sdk" == iphonesimulator ]]; then
    codesign --force --sign - "$app"
fi
echo "$app"
