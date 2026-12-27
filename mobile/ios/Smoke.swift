#if SMOKE
import AVFoundation
import UIKit

// simctl may lose the last lines of stdout on a fast exit. Each smoke run
// uses a new simulator, so this file belongs only to the current launch.
private let resultURL = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
    .appendingPathComponent("ios-smoke-result.txt")

private func record(_ message: String) throws {
    try (message + "\n").write(to: resultURL, atomically: true, encoding: .utf8)
}

// Optimized simulator builds can trap on a failed precondition without emitting
// its message. Flush the exact failing step before simctl detaches the console.
private func fail(_ message: String, file: StaticString = #fileID, line: UInt = #line) -> Never {
    let detail = "\(file):\(line): iOS smoke failed: \(message)"
    try? record(detail)
    print(detail)
    fflush(stdout)
    exit(1)
}

private func check(_ passed: Bool, _ message: @autoclosure () -> String,
                   file: StaticString = #fileID, line: UInt = #line) {
    if !passed { fail(message(), file: file, line: line) }
}

// The last part waits for the system, and the scene may become active again meanwhile.
private var began = false

extension Surface {
    func testHost() {
        if began { return }
        began = true
        do {
            try record("Starting the first frame")
            check(!defersToTextSystem(editing: true, key: "c", flags: .control), "Ctrl+C kept from Rust")
            check(!defersToTextSystem(editing: true, key: "b", flags: .alternate), "Alt kept from Rust")
            check(defersToTextSystem(editing: true, key: "c", flags: .shift), "Typing bypassed the IME")
            prepare()
            let nodes = try Node.read()
            check(!nodes.isEmpty && rg_size() > 96, "Missing initial scene at \(bounds)")
            updateElements(nodes)
            check(accessibilityElements?.isEmpty == false, "No accessibility elements")
            let labels = nodes.map(\.label)
            print("Controls:", labels)
            func tap(_ node: Node) {
                let point = CGPoint(x: node.rect.midX, y: node.rect.midY)
                send(.down, point)
                send(.up, point)
                prepare()
            }
            let format = UIGraphicsImageRendererFormat()
            format.scale = 2
            let image = UIGraphicsImageRenderer(size: bounds.size, format: format)
            let dir = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
            for i in 0...1 {
                let current = try Node.read()
                guard let mode = current.first(where: { $0.label.lowercased().hasSuffix(" mode") }) else {
                    fail("Missing theme button")
                }
                let png = image.pngData { surface in
                    check(renderer.draw(surface.cgContext, in: bounds), "Theme render failed")
                }
                try png.write(to: dir.appendingPathComponent("ios-\(i).png"))
                tap(mode)
                let changed = try Node.read()
                check(!changed.contains { $0.label == mode.label }, "Theme toggle did not change the label")
            }
            check(rg_frame() & 2 == 0, "Idle host re-drew")
            guard let search = nodes.first(where: { $0.role == "SearchBox" || $0.role == "TextBox" }) else {
                fail("No editor")
            }
            let point = CGPoint(x: search.rect.midX, y: search.rect.midY)
            touch(1, 0, point, 0)
            prepare()
            check(!editor.isFirstResponder && rg_caret(1) < 0, "Pan focused the editor")
            let pan = CGPoint(x: point.x, y: point.y - 32)
            touch(1, 1, pan, 0.03)
            touch(1, 2, pan, 0.5)
            wantKeyboard()
            // A tap shows as a press for a moment.
            send(.tick, a: 100)
            prepare()
            check(!editor.isFirstResponder && rg_caret(1) < 0, "Pan focused the editor")
            guard let shifted = try Node.read().first(where: { $0.id == search.id }) else {
                fail("Editor vanished after pan")
            }
            check(shifted.y < search.y, "Pan did not scroll the editor")
            let target = CGPoint(x: shifted.rect.midX, y: shifted.rect.midY)
            touch(1, 0, target, 1)
            touch(1, 2, target, 1.05)
            wantKeyboard()
            // A tap shows as a press for a moment.
            send(.tick, a: 100)
            prepare()
            check(rg_frame() & 8 != 0 && editor.isFirstResponder, "Tap failed to focus editor")
            check(editor.autocorrectionType == .no, "A search would be corrected")
            editor.insertText("tset")
            // As the keyboard does when it corrects a word.
            if let word = editor.textRange(from: editor.beginningOfDocument, to: editor.endOfDocument) {
                editor.replace(word, withText: "test")
            }
            check(editor.text == "test", "The keyboard lost the text: \(editor.text ?? "")")
            editor.deleteBackward()
            editor.setMarkedText("あ", selectedRange: NSRange(location: 1, length: 0))
            editor.insertText("愛")
            prepare()
            let values = try Node.read().compactMap(\.value)
            check(values.contains(where: { $0.contains("tes愛") }), "IME failed: \(values)")
            send(.keyDown, mods: 8, text: "a")
            send(.text, text: "Replacement")
            prepare()
            let replaced = try Node.read().compactMap(\.value)
            check(replaced.contains("Replacement"), "Select-all replacement failed")
            let oldSize = bounds
            bounds.size.height = search.y - 1
            layoutIfNeeded()
            prepare()
            bounds = oldSize
            layoutIfNeeded()
            prepare()
            guard let input = try Node.read().first(where: { $0.label == "Controls" && $0.role == "Tab" }) else {
                fail("Missing Controls tab")
            }
            tap(input)
            let start = CGPoint(x: bounds.midX, y: bounds.midY)
            let samples = 60
            send(.beginScroll, start)
            guard let paint = CGContext(data: nil, width: Int(bounds.width*2), height: Int(bounds.height*2),
                                  bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
                fail("Cannot create the rendering context at \(bounds)")
            }
            paint.scaleBy(x: 2, y: 2)
            var times: [Double] = []
            for frame in 0..<samples {
                autoreleasepool {
                    let begin = CACurrentMediaTime()
                    send(.scroll, start, b: frame < samples/2 ? 12 : -12)
                    prepare()
                    check(renderer.draw(paint, in: bounds), "Scene render failed at \(bounds)")
                    times.append((CACurrentMediaTime() - begin) * 1000)
                }
            }
            times.sort()
            print("2x scroll (\(samples) frames), p50 \(times[samples/2]) ms p95 \(times[57]) ms")
            send(.endScroll, start)
            fflush(stdout)
            for label in ["Browser", "Runs", "Code", "Desktop", "Email", "Calendar", "Files", "Composers", "Overlays", "Activity", "Surfaces", "Themes", "Controls"] {
                try record("Testing gallery tab " + label)
                print("Testing gallery tab", label)
                fflush(stdout)
                send(.scroll, start, b: -20000)
                prepare()
                let tree = try Node.read()
                guard let node = tree.first(where: { $0.label == label && $0.role == "Tab" }) else {
                    fail("Missing tab \(label)")
                }
                guard let tab = (accessibilityElements as? [Element])?.first(where: {
                    $0.accessibilityIdentifier == "rg-\(node.id)"
                }) else { fail("Missing accessible tab \(label)") }
                tab.accessibilityElementDidBecomeFocused()
                check(bounds.intersects(tab.accessibilityFrameInContainerSpace), "Tab did not slide into view: \(label)")
                check(tab.accessibilityActivate(), "Could not activate \(label)")
                prepare()
                let next = try Node.read()
                check(next.contains { $0.label == label && $0.selected == true }, "Tab did not select \(label)")
                check(renderer.draw(paint, in: bounds), "Scene render failed at \(bounds)")
                if label == "Desktop" { try testDesktopControls(paint) }
                if label == "Browser" {
                    guard let list = next.first(where: { $0.label == "List view" }) else {
                        fail("Missing browser modes")
                    }
                    tap(list)
                    let files = try Node.read()
                    guard let photo = files.first(where: {
                        $0.label == "Lagoon.png" && $0.role == "ListBoxOption"
                    }) else { fail("Missing file option") }
                    tap(photo)
                    send(.keyDown, text: "Enter")
                    prepare()
                    // The ABI only exports visible nodes. On short phones reveal
                    // the lower toolbar by scrolling from outside the image viewer.
                    var preview = try Node.read()
                    if !preview.contains(where: { $0.label == "Image zoom" }) {
                        send(.scroll, CGPoint(x: list.rect.midX, y: list.rect.midY), b: bounds.height)
                        prepare()
                        preview = try Node.read()
                    }
                    check(preview.contains { $0.label == "Image zoom" },
                          "No preview toolbar at \(bounds). Visible labels: \(preview.map(\.label))")
                    check(renderer.draw(paint, in: bounds), "Scene render failed at \(bounds)")
                    send(.keyDown, text: "Escape")
                    prepare()
                    let restored = try Node.read()
                    check(restored.contains { $0.label == "Lagoon.png" && $0.selected == true },
                          "Closing preview lost the selected file")
                    print("File preview passed")
                }
            }
            try record("Checking texture reuse, resize, and idle behavior")
            // Scroll the Controls page until something with a texture shows, such as the fades
            // of a strip that overflows. Where it stands changes with what the page holds.
            var before = renderer.textureLoads
            var warmed = before
            for _ in 0..<60 where warmed == before {
                send(.scroll, start, b: 300)
                prepare()
                renderer.trim()
                before = renderer.textureLoads
                check(renderer.draw(paint, in: bounds), "Scene render failed at \(bounds)")
                warmed = renderer.textureLoads
            }
            check(warmed > before, "No out-of-line texture drawn")
            check(renderer.draw(paint, in: bounds), "Scene render failed at \(bounds)")
            check(renderer.textureLoads == warmed, "Texture was copied twice")
            renderer.trim()
            check(renderer.draw(paint, in: bounds), "Scene render failed at \(bounds)")
            check(renderer.textureLoads > warmed, "Evicted texture was not reloaded")
            // The tabs stand at the top of the page.
            send(.scroll, start, b: -20000)
            prepare()
            for size in [CGSize(width: 810, height: 350), CGSize(width: 1024, height: 1150)] {
                bounds.size = size
                layoutIfNeeded()
                prepare()
                check(rg_size() > 96, "Missing scene after resize to \(size)")
                let resized = try Node.read()
                check(resized.contains { $0.role == "Tab" && $0.selected == true }, "Lost selected tab on resize")
                check(resized.contains { $0.w == size.width && $0.h == size.height }, "No root at \(size)")
                check(renderer.draw(paint, in: bounds), "Scene render failed at \(bounds)")
            }
            send(.reduceMotion, a: 1)
            prepare()
            renderer.trim()
            pause()
            resume()
            prepare()
            check(rg_frame() & 2 == 0, "Suspended host did not return to idle")
            stop()
            try record("iOS checks passed")
            print("iOS checks passed")
            testCalls {
                fflush(stdout)
                exit(0)
            }
        } catch { fail("iOS smoke: \(error)") }
    }

    // A sound of pure silence, a call that comes in and ends, and headphones that come out.
    private func testCalls(then done: @escaping () -> Void) {
        let rate: UInt32 = 8000, bytes = rate * 2 * 20
        var wav = Data("RIFF".utf8)
        func add<T: FixedWidthInteger>(_ value: T) { withUnsafeBytes(of: value.littleEndian) { wav.append(contentsOf: $0) } }
        add(36 + bytes)
        wav.append(Data("WAVEfmt ".utf8))
        add(UInt32(16)); add(UInt16(1)); add(UInt16(1)); add(rate); add(rate * 2); add(UInt16(2)); add(UInt16(16))
        wav.append(Data("data".utf8))
        add(bytes)
        wav.append(Data(count: Int(bytes)))
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("silence.wav")
        do { try wav.write(to: url) } catch { fail("Silence: \(error)") }

        let id: UInt32 = 4_000_000
        let audio = AVAudioSession.sharedInstance()
        func call(_ type: AVAudioSession.InterruptionType) {
            var info: [String: Any] = [AVAudioSessionInterruptionTypeKey: type.rawValue]
            if type == .ended { info[AVAudioSessionInterruptionOptionKey] = AVAudioSession.InterruptionOptions.shouldResume.rawValue }
            NotificationCenter.default.post(name: AVAudioSession.interruptionNotification, object: audio, userInfo: info)
        }
        var steps: [(String, Bool, () -> Void)] = [
            ("a press on play", true, { _ = self.films.act(id, 1, 0) }),
            ("a call", false, { call(.began) }),
            ("the end of the call", true, { call(.ended) }),
            ("a call that stops the player first", false, { self.films.halt(id); DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { call(.began) } }),
            ("the end of that call", true, { DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { call(.ended) } }),
            ("headphones that come out", false, {
                let reason = AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue
                NotificationCenter.default.post(name: AVAudioSession.routeChangeNotification, object: audio,
                                                userInfo: [AVAudioSessionRouteChangeReasonKey: reason])
            }),
            ("a call after a pause", false, { call(.began); call(.ended) })
        ]
        func next() {
            guard !steps.isEmpty else {
                films.close(id)
                try? FileManager.default.removeItem(at: url)
                print("Calls passed")
                return done()
            }
            let (name, plays, act) = steps.removeFirst()
            act()
            wait(for: name, plays: plays, tries: 50)
        }
        func wait(for name: String, plays: Bool, tries: Int) {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [self] in
                let flags = Int(films.act(id, 10, 0))
                if (flags & 6 == 2) == plays, plays || flags & 2 == 0 { return next() }
                check(tries > 0, "After \(name) the sound \(plays ? "stands" : "plays"): \(flags)")
                wait(for: name, plays: plays, tries: tries - 1)
            }
        }
        films.open(id, url) { why in
            check(why == nil, "The silence does not open: \(why ?? "")")
            next()
        }
    }

    private func testDesktopControls(_ paint: CGContext) throws {
        // Keep the toolbar and the final action on screen on shorter phones.
        // The compact bar changes height and replaces its controls after each action.
        let center = CGPoint(x: bounds.midX, y: bounds.midY)
        let transitions = [
            ("Pause", "Agent paused"),
            ("Resume", "Agent working"),
            ("Take control", "You have control"),
            ("Hand back", "Agent working"),
            ("Stop", "Session ended"),
            ("Restart", "Agent working")
        ]
        for (command, expected) in transitions {
            send(.scroll, center, b: bounds.height)
            prepare()
            let nodes = try Node.read()
            guard let button = nodes.first(where: { $0.role == "Button" && $0.label == command }) else {
                fail("Missing desktop action \(command) in \(nodes.map(\.label))")
            }
            check(button.interactive && !button.disabled && button.w >= 44 && button.h >= 44,
                         "Unusable desktop action \(command)")
            if command == "Take control" {
                updateElements(nodes)
                guard let element = (accessibilityElements as? [Element])?.first(where: {
                    $0.accessibilityLabel == command
                }) else { fail("Missing accessible takeover action") }
                check(element.accessibilityActivate(), "Takeover activation failed")
            } else {
                let point = CGPoint(x: button.rect.midX, y: button.rect.midY)
                touch(1, 0, point, 0)
                touch(1, 2, point, 0.05)
            wantKeyboard()
            // A tap shows as a press for a moment.
            send(.tick, a: 100)
            }
            prepare()
            let changed = try Node.read()
            let status = changed.first { $0.role == "Toolbar" && $0.label == "Session controls" }
            check(status?.value == expected,
                         "After \(command) expected \(expected), got \(status?.value ?? "missing")")
            check(renderer.draw(paint, in: bounds), "Scene render failed at \(bounds)")
        }
        print("Desktop controls passed")
    }
}
#endif
