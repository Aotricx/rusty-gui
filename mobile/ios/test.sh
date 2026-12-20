#!/usr/bin/env bash
# Runs only on a newly allocated device. Never boots, erases or installs onto an existing one.
set -euo pipefail
cd "$(dirname "$0")/../.."
mobile/ios/build.sh smoke
device=$(xcrun simctl create 'Rusty GUI QA' "${IOS_DEVICE_TYPE:-com.apple.CoreSimulator.SimDeviceType.iPhone-16-Pro}")
trap 'xcrun simctl delete "$device"' EXIT
xcrun simctl boot "$device"
xcrun simctl bootstatus "$device" -b
xcrun simctl install "$device" target/ios/smoke/Gallery.app
mkdir -p .private/evidence
xcrun simctl launch --console "$device" org.rusty-gui.Gallery 2>&1 | tee .private/evidence/ios-smoke.log
documents="$(xcrun simctl get_app_container "$device" org.rusty-gui.Gallery data)/Documents"
# Console forwarding can stop before the last print. Only accept a complete
# result written by the freshly installed app after its final assertion.
result="$documents/ios-smoke-result.txt"
if [[ ! -f "$result" ]]; then
    echo 'The simulator exited before the smoke test could write a result.' >&2
    exit 1
fi
cp "$result" .private/evidence/
cat "$result"
if [[ "$(cat "$result")" != "iOS checks passed" ]]; then
    echo 'Simulator smoke did not complete. The last recorded step is above.' >&2
    exit 1
fi
cp "$documents/ios-0.png" "$documents/ios-1.png" .private/evidence/
