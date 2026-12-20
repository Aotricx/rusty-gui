#!/usr/bin/env bash
# Android SDK + NDK build without Gradle or third-party packages.
set -euo pipefail
cd "$(dirname "$0")/../.."
src="$PWD/mobile/android"
abi="${ANDROID_ABI:-arm64-v8a}"
case "$abi" in
    arm64-v8a) triple=aarch64-linux-android ;;
    x86_64) triple=x86_64-linux-android ;;
    *) echo "Unsupported ABI $abi. Select arm64-v8a or x86_64." >&2; exit 2 ;;
esac
out="${ANDROID_OUTPUT:-$PWD/.private/android}"
sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
: "${sdk:?Set ANDROID_HOME to your Android SDK}"
ndk="${ANDROID_NDK_HOME:-$sdk/ndk/27.1.12297006}"
case "$(uname -s)" in
    Darwin) toolchain=darwin-x86_64 ;;
    Linux) toolchain=linux-x86_64 ;;
    *) echo 'Use macOS or Linux to build Android packages.' >&2; exit 2 ;;
esac
bin="$ndk/toolchains/llvm/prebuilt/$toolchain/bin"
tools="$sdk/build-tools/${ANDROID_BUILD_TOOLS:-36.0.0}"
android="$sdk/platforms/android-36/android.jar"
if [[ -n "${JAVA_HOME:-}" ]]; then export PATH="$JAVA_HOME/bin:$PATH"; fi
if [[ -z "${PORTABLE_ARCHIVE:-}" ]]; then
  RUSTY_GUI_LOCAL=1 ./scripts/dev.sh cargo rustc --example portable --target "$triple" --release --crate-type staticlib
  PORTABLE_ARCHIVE="$PWD/target/$triple/release/examples/libportable.a"
fi
mkdir -p "$out"
work=$(mktemp -d "$out/.pack.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/classes" "$work/lib/$abi"
"$bin/${triple}28-clang" -std=c11 -O2 -Wall -Wextra -Werror -shared -fPIC -fvisibility=hidden \
  -Wl,-z,max-page-size=16384,-z,relro,-z,now,--no-undefined,--gc-sections,--exclude-libs,ALL \
  "$src/bridge.c" "$PORTABLE_ARCHIVE" -ldl -lm -llog -landroid -ljnigraphics -o "$work/lib/$abi/libportable.so"
"$bin/llvm-strip" --strip-unneeded "$work/lib/$abi/libportable.so"
javac -encoding UTF-8 -source 8 -target 8 -Xlint:-options -bootclasspath "$android:$tools/core-lambda-stubs.jar" -d "$work/classes" "$src"/*.java
"$tools/d8" --release --min-api 28 --lib "$android" --output "$work" "$work"/classes/org/rustygui/gallery/*.class
"$tools/aapt2" link --manifest "$src/AndroidManifest.xml" -I "$android" -o "$work/app.apk"
(cd "$work" && zip -q -0 app.apk classes.dex "lib/$abi/libportable.so")
"$tools/zipalign" -P 16 -f 4 "$work/app.apk" "$work/aligned.apk"
if [[ -z "${KEYSTORE:-}" ]]; then
  KEYSTORE="$out/debug.jks"
  KEY_ALIAS=androiddebugkey
  export STORE_PASSWORD=android
  if [[ ! -f "$KEYSTORE" ]]; then
    keytool -genkeypair -keystore "$KEYSTORE" -storepass:env STORE_PASSWORD -keypass:env STORE_PASSWORD \
      -alias "$KEY_ALIAS" -keyalg RSA -keysize 2048 -validity 3650 -dname 'CN=Android Debug'
  fi
fi
"$tools/apksigner" sign --ks "$KEYSTORE" --ks-key-alias "${KEY_ALIAS:?Set KEY_ALIAS}" \
  --ks-pass env:STORE_PASSWORD --out "$work/gallery.apk" "$work/aligned.apk"
"$tools/apksigner" verify "$work/gallery.apk"
"$tools/zipalign" -c -P 16 4 "$work/gallery.apk"
mv "$work/gallery.apk" "$out/gallery.apk"
echo "$out/gallery.apk"
