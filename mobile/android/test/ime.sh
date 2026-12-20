#!/usr/bin/env bash
# Use a private API 31+ emulator with the debug APK already installed.
set -euo pipefail
cd "$(dirname "$0")/../../.."
src="$PWD/mobile/android/test"
out="${ANDROID_OUTPUT:-$PWD/.private/android}"
tools="$ANDROID_HOME/build-tools/${ANDROID_BUILD_TOOLS:-36.0.0}"
android="$ANDROID_HOME/platforms/android-36/android.jar"
adb="$ANDROID_HOME/platform-tools/adb"
serial="${1:?Specify emulator serial and AVD name}"
[[ "$serial" == emulator-* && "$("$adb" -s "$serial" emu avd name | tr -d '\r' | head -n 1)" == "${2:?Specify AVD name}" ]]
work=$(mktemp -d "$out/.test.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/classes"
javac -encoding UTF-8 -source 8 -target 8 -Xlint:-options -bootclasspath "$android:$tools/core-lambda-stubs.jar" -d "$work/classes" "$src"/InputTest.java
"$tools/d8" --release --min-api 31 --lib "$android" --output "$work" "$work"/classes/org/rustygui/imecheck/*.class
"$tools/aapt2" link --manifest "$src/AndroidManifest.xml" -I "$android" -o "$work/test.apk"
(cd "$work" && zip -q test.apk classes.dex)
"$tools/apksigner" sign --ks "$out/debug.jks" --ks-pass pass:android "$work/test.apk"
"$adb" -s "$serial" install -r "$work/test.apk"
"$adb" -s "$serial" shell am instrument -w org.rustygui.imecheck/.InputTest | tee "$out/input-test.log"
grep -q 'status=ime-passed' "$out/input-test.log"
