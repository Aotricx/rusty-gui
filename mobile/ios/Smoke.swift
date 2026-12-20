#if SMOKE
import UIKit

extension Surface {
    func testHost() {
        do {
            prepare()
            let nodes = try Node.read()
            precondition(!nodes.isEmpty && rg_size() > 96)
            updateElements(nodes)
            precondition(accessibilityElements?.isEmpty == false)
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
                    fatalError("Missing theme button")
                }
                let png = image.pngData { surface in
                    precondition(renderer.draw(surface.cgContext, in: bounds))
                }
                try png.write(to: dir.appendingPathComponent("ios-\(i).png"))
                tap(mode)
                let changed = try Node.read()
                precondition(!changed.contains { $0.label == mode.label })
            }
            precondition(rg_frame() & 2 == 0, "Idle host re-drew")
            guard let search = nodes.first(where: { $0.role == "SearchBox" || $0.role == "TextBox" }) else {
                fatalError("No editor")
            }
            let point = CGPoint(x: search.rect.midX, y: search.rect.midY)
            beginInteraction(point, type: .direct, time: 0, taps: 1)
            prepare()
            precondition(!editor.isFirstResponder && rg_caret(1) < 0)
            let pan = CGPoint(x: point.x, y: point.y - 32)
            moveInteraction(pan, time: 0.03)
            endInteraction(pan, type: .direct, time: 0.5)
            prepare()
            precondition(!editor.isFirstResponder && rg_caret(1) < 0)
            let shifted = try Node.read().first { $0.id == search.id }!
            precondition(shifted.y < search.y)
            let target = CGPoint(x: shifted.rect.midX, y: shifted.rect.midY)
            beginInteraction(target, type: .direct, time: 1, taps: 1)
            endInteraction(target, type: .direct, time: 1.05)
            prepare()
            precondition(rg_frame() & 8 != 0 && editor.isFirstResponder)
            editor.insertText("test")
            editor.deleteBackward()
            editor.setMarkedText("あ", selectedRange: NSRange(location: 1, length: 0))
            editor.insertText("愛")
            prepare()
            let values = try Node.read().compactMap(\.value)
            precondition(values.contains(where: { $0.contains("tes愛") }), "IME failed: \(values)")
            send(.keyDown, mods: 8, text: "a")
            send(.text, text: "Replacement")
            prepare()
            let replaced = try Node.read().compactMap(\.value)
            precondition(replaced.contains("Replacement"))
            let oldSize = bounds
            bounds.size.height = search.y - 1
            layoutIfNeeded()
            prepare()
            bounds = oldSize
            layoutIfNeeded()
            prepare()
            tap(nodes.first(where: { $0.label == "Input" })!)
            let start = CGPoint(x: bounds.midX, y: bounds.midY)
            let samples = 60
            send(.beginScroll, start)
            let paint = CGContext(data: nil, width: Int(bounds.width*2), height: Int(bounds.height*2),
                                  bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
            paint.scaleBy(x: 2, y: 2)
            var times: [Double] = []
            for frame in 0..<samples {
                autoreleasepool {
                    let begin = CACurrentMediaTime()
                    send(.scroll, start, b: frame < samples/2 ? 12 : -12)
                    prepare()
                    precondition(renderer.draw(paint, in: bounds))
                    times.append((CACurrentMediaTime() - begin) * 1000)
                }
            }
            times.sort()
            print("2x scroll (\(samples) frames), p50 \(times[samples/2]) ms p95 \(times[57]) ms")
            send(.endScroll, start)
            for label in ["Mail", "Dates", "Files", "Chat", "Layers", "Data", "Cards", "Style", "Input"] {
                let tree = try Node.read()
                guard let node = tree.first(where: { $0.label == label && $0.role == "Tab" }) else {
                    fatalError("Missing tab \(label)")
                }
                tap(node)
                let next = try Node.read()
                precondition(next.contains { $0.label == label && $0.selected == true })
                precondition(renderer.draw(paint, in: bounds))
            }
            // Scroll the Controls page to the document strip's textured overflow fades.
            send(.scroll, start, b: 900)
            prepare()
            renderer.trim()
            let before = renderer.textureLoads
            precondition(renderer.draw(paint, in: bounds))
            let warmed = renderer.textureLoads
            precondition(warmed > before, "No out-of-line texture drawn")
            precondition(renderer.draw(paint, in: bounds))
            precondition(renderer.textureLoads == warmed, "Texture was copied twice")
            renderer.trim()
            precondition(renderer.draw(paint, in: bounds))
            precondition(renderer.textureLoads > warmed, "Evicted texture was not reloaded")
            for size in [CGSize(width: 810, height: 350), CGSize(width: 1024, height: 1150)] {
                bounds.size = size
                layoutIfNeeded()
                prepare()
                precondition(rg_size() > 96)
                let resized = try Node.read()
                precondition(resized.contains { $0.role == "Tab" && $0.selected == true })
                precondition(resized.contains { $0.w == size.width && $0.h == size.height })
                precondition(renderer.draw(paint, in: bounds))
            }
            send(.reduceMotion, a: 1)
            prepare()
            renderer.trim()
            pause()
            resume()
            prepare()
            precondition(rg_frame() & 2 == 0)
            stop()
            print("iOS checks passed")
            fflush(stdout)
            exit(0)
        } catch { fatalError("iOS smoke: \(error)") }
    }
}
#endif
