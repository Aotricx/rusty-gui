import UIKit

// Measure and paint using the same shaping engine. One cache per UI thread,
// shared across layout, painting, and frames. No Rust-owned pointers escape.
private struct TextKey: Hashable {
    let string: String
    let size: CGFloat
    let face: Int
}

private struct ShapedText {
    let line: CTLine
    let width: CGFloat
    let center: CGFloat
}

private var textCache = [TextKey: ShapedText]()
private var textBytes = 0

// `face` is the weight, plus 1024 for monospaced and 2048 for italic text.
private func textFont(_ size: CGFloat, _ face: Int) -> UIFont {
    let weight = face & 1023
    let strength: UIFont.Weight = weight >= 700 ? .bold : weight >= 600 ? .semibold : weight >= 500 ? .medium : .regular
    let upright = face & 1024 != 0
        ? UIFont.monospacedSystemFont(ofSize: size, weight: strength)
        : UIFont.systemFont(ofSize: size, weight: strength)
    let traits = upright.fontDescriptor.symbolicTraits.union(.traitItalic)
    guard face & 2048 != 0, let slanted = upright.fontDescriptor.withSymbolicTraits(traits) else { return upright }
    return UIFont(descriptor: slanted, size: size)
}

private func shape(_ text: String, _ size: CGFloat, _ face: Int) -> ShapedText {
    let key = TextKey(string: text, size: size, face: face)
    if let hit = textCache[key] { return hit }
    let font = textFont(size, face)
    let attributed = NSAttributedString(string: text, attributes: [
        .font: font, NSAttributedString.Key(kCTForegroundColorFromContextAttributeName as String): true
    ])
    let line = CTLineCreateWithAttributedString(attributed)
    let value = ShapedText(line: line, width: CTLineGetTypographicBounds(line, nil, nil, nil),
                           center: (font.ascender + font.descender) * 0.5)
    if text.utf8.count < 2048 {
        if textCache.count >= 2048 || textBytes > 256 * 1024 { clearTextCache() }
        textBytes += text.utf8.count
        textCache[key] = value
    }
    return value
}

private func clearTextCache() {
    textCache.removeAll()
    textBytes = 0
}

@_cdecl("rg_measure")
func measure(_ ptr: UnsafePointer<UInt8>?, _ length: Int32, _ size: Float, _ face: Int32) -> Float {
    guard let ptr, length > 0 else { return 0 }
    let text = String(decoding: UnsafeBufferPointer(start: ptr, count: Int(length)), as: UTF8.self)
    return Float(shape(text, CGFloat(size), Int(face)).width)
}

private extension UIColor {
    convenience init(argb: UInt32) {
        self.init(red: CGFloat(argb >> 16 & 255) / 255, green: CGFloat(argb >> 8 & 255) / 255,
                  blue: CGFloat(argb & 255) / 255, alpha: CGFloat(argb >> 24) / 255)
    }
}

private struct Command {
    let bytes: UnsafeRawBufferPointer
    let start: Int

    func word(_ offset: Int) -> UInt32 {
        UInt32(littleEndian: bytes.loadUnaligned(fromByteOffset: start + offset * 4, as: UInt32.self))
    }

    func f(_ i: Int) -> CGFloat { CGFloat(Float(bitPattern: word(i))) }
    func point(_ i: Int) -> CGPoint { CGPoint(x: f(i), y: f(i+1)) }
    func rect(_ i: Int) -> CGRect { CGRect(x: f(i), y: f(i+1), width: f(i+2), height: f(i+3)) }

    // Border centrelines share corner centers with their outer fills.
    func path(_ inset: CGFloat = 0) -> CGPath {
        let r = rect(6).insetBy(dx: inset, dy: inset)
        let limit = max(0, min(r.width, r.height) * 0.5)
        func radius(_ i: Int) -> CGFloat { max(0, min(f(i) - inset, limit)) }
        let tl = radius(10), tr = radius(11), br = radius(12), bl = radius(13)
        if tl == tr, tr == br, br == bl {
            return CGPath(roundedRect: r, cornerWidth: tl, cornerHeight: tl, transform: nil)
        }
        let path = CGMutablePath()
        let a = CGPoint(x: r.minX, y: r.minY), b = CGPoint(x: r.maxX, y: r.minY)
        let c = CGPoint(x: r.maxX, y: r.maxY), d = CGPoint(x: r.minX, y: r.maxY)
        path.move(to: CGPoint(x: r.midX, y: r.minY))
        path.addArc(tangent1End: b, tangent2End: c, radius: tr)
        path.addArc(tangent1End: c, tangent2End: d, radius: br)
        path.addArc(tangent1End: d, tangent2End: a, radius: bl)
        path.addArc(tangent1End: a, tangent2End: b, radius: tl)
        path.closeSubpath()
        return path
    }

    func payload(_ length: Int) -> UnsafeRawBufferPointer? {
        guard length >= 0, length <= Int(word(1)) - 96 else { return nil }
        let i = start + 96
        return UnsafeRawBufferPointer(rebasing: bytes[i..<(i+length)])
    }
}

final class Renderer {
    #if SMOKE
    private(set) var textureLoads = 0
    #endif
    private let textures = NSCache<NSNumber, CGImage>()
    private let space = CGColorSpaceCreateDeviceRGB()
    private var colors = [UInt32: CGColor]()
    // The films of the last drawing and where their pictures belong.
    private(set) var films = [UInt32: CGRect]()

    init() {
        textures.totalCostLimit = 16 * 1024 * 1024
        textures.countLimit = 256
    }

    func trim() {
        textures.removeAllObjects()
        clearTextCache()
        colors.removeAll()
    }

    private func color(_ word: UInt32) -> CGColor {
        if let found = colors[word] { return found }
        let value = UIColor(argb: word).cgColor
        if colors.count >= 1024 { colors.removeAll(keepingCapacity: true) }
        colors[word] = value
        return value
    }

    private func image(_ cmd: Command) -> CGImage? {
        guard let key = UInt32(exactly: cmd.f(21)) else { return nil }
        let id = NSNumber(value: key)
        if key != 0, let old = textures.object(forKey: id) { return old }
        let w = Int(cmd.word(22)), h = Int(cmd.word(23))
        guard w > 0, h > 0, w <= 32768, h <= 32768 else { return nil }
        let pixels: UnsafeRawBufferPointer
        if cmd.word(1) > 96 {
            guard let inline = cmd.payload(w*h*4) else { return nil }
            pixels = inline
        } else {
            guard key != 0, Int(rg_texture_size(key)) == w*h*4, let ptr = rg_texture(key) else { return nil }
            pixels = UnsafeRawBufferPointer(start: ptr, count: w*h*4)
            #if SMOKE
            textureLoads += 1
            #endif
        }
        // Copy only on a cache miss. The Rust source expires at the next rg_frame.
        guard let source = CGDataProvider(data: Data(pixels) as CFData),
              let image = CGImage(width: w, height: h, bitsPerComponent: 8,
                                  bitsPerPixel: 32, bytesPerRow: w*4, space: space,
                                  bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue),
                                  provider: source, decode: nil, shouldInterpolate: true,
                                  intent: .defaultIntent) else { return nil }
        if key != 0 { textures.setObject(image, forKey: id, cost: pixels.count) }
        return image
    }

    var background: UIColor? {
        guard rg_size() >= 4, let data = rg_data() else { return nil }
        return UIColor(argb: UnsafeRawPointer(data).loadUnaligned(as: UInt32.self).littleEndian)
    }

    @discardableResult
    func draw(_ context: CGContext, in bounds: CGRect) -> Bool {
        guard let ptr = rg_data(), let background else { return false }
        let bytes = UnsafeRawBufferPointer(start: ptr, count: Int(rg_size()))
        films.removeAll(keepingCapacity: true)
        context.setFillColor(background.cgColor)
        context.fill(bounds)
        var i = 4
        while i < bytes.count {
            guard bytes.count - i >= 96 else { return false }
            let cmd = Command(bytes: bytes, start: i)
            let size = Int(cmd.word(1))
            guard size >= 96, size % 4 == 0, size <= bytes.count - i else { return false }
            i += size
            let clip = cmd.rect(2)
            if !bounds.intersects(clip) { continue }
            context.saveGState()
            defer { context.restoreGState() }
            if !clip.contains(bounds) { context.clip(to: clip) }
            let ink = color(cmd.word(14))
            context.setFillColor(ink)
            switch cmd.word(0) {
            case 1:
                if ink.alpha > 0 {
                    context.addPath(cmd.path())
                    context.fillPath()
                }
                let stroke = cmd.f(16)
                if stroke > 0, cmd.word(15) >> 24 != 0 {
                    context.setLineWidth(stroke)
                    context.setStrokeColor(color(cmd.word(15)))
                    context.addPath(cmd.path(stroke/2))
                    context.strokePath()
                }
            case 2:
                context.addRect(clip)
                context.addPath(cmd.path())
                context.clip(using: .evenOdd)
                context.setShadow(offset: CGSize(width: cmd.f(16), height: cmd.f(17)),
                                  blur: cmd.f(18), color: ink)
                context.setFillColor(UIColor.black.cgColor)
                context.addPath(cmd.path(-cmd.f(19)))
                context.fillPath()
            case 3:
                guard let text = cmd.payload(Int(cmd.word(22))) else { return false }
                let line = shape(String(decoding: text, as: UTF8.self), cmd.f(16), Int(cmd.f(17)))
                context.translateBy(x: cmd.f(6), y: cmd.f(7) + cmd.f(9)/2 + line.center)
                context.scaleBy(x: 1, y: -1)
                context.textMatrix = .identity
                context.textPosition = .zero
                CTLineDraw(line.line, context)
            case 4:
                context.setStrokeColor(ink)
                context.setLineCap(.round)
                context.setLineWidth(cmd.f(16))
                context.move(to: cmd.point(6))
                context.addLine(to: cmd.point(8))
                context.strokePath()
            case 5:
                let r = cmd.f(8)
                context.fillEllipse(in: CGRect(x: cmd.f(6)-r, y: cmd.f(7)-r, width: 2*r, height: 2*r))
            case 7:
                let count = Int(cmd.word(22))
                guard count >= 3, count <= (size - 96) / 8 else { return false }
                context.beginPath()
                context.move(to: cmd.point(24))
                for k in 1..<count { context.addLine(to: cmd.point(24 + 2*k)) }
                context.closePath()
                context.fillPath()
            case 6:
                guard let image = image(cmd) else { continue }
                context.addPath(cmd.path())
                context.clip()
                context.setAlpha(cmd.f(20))
                let dst = cmd.rect(16)
                context.translateBy(x: dst.minX, y: dst.maxY)
                context.scaleBy(x: 1, y: -1)
                context.draw(image, in: CGRect(origin: .zero, size: dst.size))
            case 8:
                // A hole. The picture of the film lies under this view.
                films[cmd.word(22)] = cmd.rect(16)
                context.addPath(cmd.path())
                context.clip()
                context.setBlendMode(.destinationOut)
                context.setFillColor(gray: 0, alpha: cmd.f(20))
                context.fill(cmd.rect(16))
            default: return false
            }
        }
        return true
    }
}
