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
if ! grep -q '^iOS checks passed' .private/evidence/ios-smoke.log; then
    echo 'Gallery exited before reporting smoke success. See the simulator output above.' >&2
    exit 1
fi
documents="$(xcrun simctl get_app_container "$device" org.rusty-gui.Gallery data)/Documents"
cp "$documents/ios-0.png" "$documents/ios-1.png" .private/evidence/
