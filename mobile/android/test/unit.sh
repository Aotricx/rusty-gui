#!/usr/bin/env bash
# Tests the parts of the Android host that need no Android. Takes any Java from version 11 on.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
javac -encoding UTF-8 -d "$work" Copying.java test/CopyingTest.java
java -cp "$work" org.rustygui.gallery.CopyingTest
