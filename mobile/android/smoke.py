"""Device-level regression checks, scoped to the named disposable AVD."""
from pathlib import Path
import os
import re
import statistics
import subprocess
import sys
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[2]
OUTPUT = Path(os.getenv("ANDROID_OUTPUT", ROOT / ".private" / "android"))
PACKAGE = "org.rustygui.gallery"
serial, name = sys.argv[1:]


def adb(*args):
    return subprocess.check_output(["adb", "-s", serial, *args], text=True).strip()


if not serial.startswith("emulator-") or adb("emu", "avd", "name").splitlines()[0] != name:
    sys.exit("Specify a disposable test emulator by serial and AVD name")
print(adb("install", "-r", str(OUTPUT / "gallery.apk")))
print(adb("shell", "am", "start", "-W", "-S", "-n", PACKAGE + "/.GalleryActivity"))


def nodes():
    raw = adb("exec-out", "uiautomator", "dump", "/dev/tty")
    xml = ET.fromstring(raw[:raw.rindex("</hierarchy>") + len("</hierarchy>")])
    return [n for n in xml.iter("node") if n.get("package") == PACKAGE]


def find(label, controls=None):
    if controls is None:
        controls = nodes()
    for n in controls:
        if label in [n.get("content-desc"), n.get("text")]:
            return n
    raise AssertionError((label, [(n.get("content-desc"), n.get("text")) for n in controls]))


def bounds(node):
    x, y, right, bottom = map(int, re.findall(r"\d+", node.attrib["bounds"]))
    assert right > x and bottom > y
    return x, y, right, bottom


def height(node):
    _, top, _, bottom = bounds(node)
    return bottom - top


def tap(node):
    x, y, right, bottom = bounds(node)
    adb("shell", "input", "tap", str((x + right) // 2), str((y + bottom) // 2))


def activate(label, controls):
    node = find(label, controls)
    assert node.get("enabled") == "true", f"{label} is disabled"
    tap(node)
    return nodes()


def section(label, controls):
    # The page takes its tabs along.
    for _ in range(4):
        if any(label == n.get("content-desc") for n in controls):
            break
        adb("shell", "input", "swipe", "540", "700", "540", "2000", "120")
        controls = nodes()
    controls = activate(label, controls)
    assert find(label, controls).get("selected") == "true", label
    return controls


def check_desktop(controls):
    controls = section("Desk", controls)
    find("Nova pointer", controls)
    for action, state in (("Pause", "Agent paused"), ("Resume", "Agent working"),
                          ("Take control", "You have control"), ("Hand back", "Agent working")):
        controls = activate(action, controls)
        assert find("Session controls", controls).get("text") == state, action
        if action == "Take control":
            find("You pointer", controls)
            controls = activate("Local demo desktop", controls)
            # A tap at the center is between the folders and the dock.
            assert any("% × " in n.get("content-desc", "") for n in controls)
        else:
            find("Nova pointer", controls)
    controls = activate("Next target", controls)
    find("Target · Exports", controls)
    capture("desktop")
    return controls


def check_threads(controls):
    controls = section("Code", controls)
    title = "Atlas, Review saved places,"
    def row():
        return next(n for n in controls if n.get("content-desc", "").startswith(title))
    assert "Unread" in row().get("content-desc")
    tap(row())
    controls = nodes()
    assert row().get("selected") == "true" and "Unread" not in row().get("content-desc")
    return controls


def file_item(label, controls):
    # The footer repeats the selection as static text before the file rows.
    return find(label, [n for n in controls if n.get("clickable") == "true"])


def check_browser(controls):
    controls = section("Tree", controls)
    controls = activate("Folders", controls)
    find("Archive", controls)
    controls = activate("Folders", controls)
    controls = activate("List view", controls)
    controls = activate("Lagoon.png", controls)
    item = file_item("Lagoon.png", controls)
    assert item.get("selected") == "true"
    # The footer may be below the fold. Enter opens the selected file, then
    # Page Down reveals all preview controls without scrolling over the image.
    adb("shell", "input", "keyevent", "KEYCODE_ENTER")
    adb("shell", "input", "keyevent", "KEYCODE_PAGE_DOWN")
    controls = nodes()
    find("Close preview", controls)
    controls = activate("Zoom in", controls)
    assert find("Image zoom", controls).get("text") != "1.0×"
    controls = activate("Fit image", controls)
    assert find("Image zoom", controls).get("text") == "1.0×"
    capture("file-preview")
    controls = activate("Close preview", controls)
    controls = activate("Grid view", controls)
    assert height(file_item("Lagoon.png", controls)) > height(item)
    return controls


def capture(name):
    path = OUTPUT / (name + ".png")
    path.write_bytes(subprocess.check_output(["adb", "-s", serial, "exec-out", "screencap", "-p"]))
    assert path.read_bytes()[:8] == b"\x89PNG\r\n\x1a\n"


controls = nodes()
label = next(t for t in ("Light mode", "Dark mode") if any(
    t in [n.get("content-desc"), n.get("text")] for n in controls))
before = find(label, controls)
capture("before")
tap(before)
controls = nodes()
find("Light mode" if label == "Dark mode" else "Dark mode", controls)
capture("after")
controls = check_desktop(controls)
controls = check_threads(controls)
controls = check_browser(controls)
for tab in ("Style", "Cards", "Data", "Float", "Chat", "Files", "Dates", "Mail", "Runs", "Input"):
    controls = section(tab, controls)
search = next(n for n in controls if n.get("class") == "android.widget.EditText")
tap(search)
adb("shell", "input", "text", "Rust")
edited = next(n for n in nodes() if "Rust" in n.get("text", "") and n.get("class") == "android.widget.EditText")
capture("keyboard")
assert height(edited) >= height(search) - 1, "Keyboard covered the focused field"
adb("shell", "input", "keyevent", "KEYCODE_BACK")
# Start on the editor itself. A scroll must not reopen the IME.
controls = nodes()
current = next(n for n in controls if n.get("class") == "android.widget.EditText")
left, top, right, bottom = bounds(current)
x, y = str((left+right)//2), str((top+bottom)//2)
end = str(max(300, top - 4*height(current)))
adb("shell", "input", "swipe", x, y, x, end, "380")
after = nodes()
assert all(n.get("bounds") != current.get("bounds") for n in after), "Scroll had no effect"
assert "mInputShown=true" not in adb("shell", "dumpsys", "input_method")
capture("scrolled")
print("Passed native launch, themes, handoff, thread selection, previews, navigation, editing and scrolling")

# Measure warm presentation separately from recording the Android display list.
adb("shell", "dumpsys", "gfxinfo", PACKAGE, "reset")
for _ in range(3):
    adb("shell", "input", "swipe", x, end, x, y, "650")
    adb("shell", "input", "swipe", x, y, x, end, "650")
report = adb("shell", "dumpsys", "gfxinfo", PACKAGE, "framestats")
(OUTPUT / "framestats.txt").write_text(report)
fields = next(line for line in report.splitlines() if line.startswith("Flags,")).split(",")
frames = [dict(zip(fields, line.split(","))) for line in report.splitlines() if line.startswith("0,")]
assert len(frames) > 1
for start, stop in (("DrawStart", "SyncQueued"), ("Vsync", "FrameCompleted")):
    times = [(int(f[stop])-int(f[start]))/1e6 for f in frames if int(f[stop]) >= int(f[start])]
    print(f"{start} to {stop}, {len(times)} frames, "
          f"p50 {statistics.median(times):.2f} ms, p95 {statistics.quantiles(times,n=100)[94]:.2f} ms")
print(next(line for line in report.splitlines() if line.startswith("Janky frames:")))
