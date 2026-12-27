import UIKit

enum Input: Int32 {
    case tick, move, down, up, scroll, beginScroll, endScroll
    case keyDown, keyUp, text, imeStart, preedit, commit, cancel
    case blur, focus, activate, setText, context, multiClick, reduceMotion
    case focusNode, magnify, paste, copy, cut, increment, decrement
    case wake = 28, pastePiece, answer
    case hold = 32, appearance, select, back, restore, route
}

// Whether a hardware key press belongs to the text system rather than to Rust first. Control
// and Option chords must reach Rust, which leaves unhandled ones to the text system.
func defersToTextSystem(editing: Bool, key: String, flags: UIKeyModifierFlags) -> Bool {
    editing && key.count == 1 && flags.isDisjoint(with: [.command, .control, .alternate])
}

extension UIKey {
    var domKey: String {
        switch keyCode {
        case .keyboardTab: return "Tab"
        case .keyboardReturnOrEnter, .keypadEnter: return "Enter"
        case .keyboardDeleteOrBackspace: return "Backspace"
        case .keyboardDeleteForward: return "Delete"
        case .keyboardEscape: return "Escape"
        case .keyboardUpArrow: return "ArrowUp"
        case .keyboardDownArrow: return "ArrowDown"
        case .keyboardLeftArrow: return "ArrowLeft"
        case .keyboardRightArrow: return "ArrowRight"
        case .keyboardHome: return "Home"
        case .keyboardEnd: return "End"
        case .keyboardPageUp: return "PageUp"
        case .keyboardPageDown: return "PageDown"
        default: return charactersIgnoringModifiers
        }
    }

    var modifiers: Int32 {
        (modifierFlags.contains(.shift) ? 1 : 0) | (modifierFlags.contains(.control) ? 2 : 0)
        | (modifierFlags.contains(.alternate) ? 4 : 0) | (modifierFlags.contains(.command) ? 8 : 0)
        | (modifierFlags.contains(.numericPad) ? 16 : 0)
    }
}

extension Surface {
    func hardware(_ presses: Set<UIPress>, down: Bool, editing: Bool) -> Bool {
        guard let key = presses.first?.key, !key.domKey.isEmpty else { return false }
        let command = key.modifierFlags.contains(.command)
        if command, let action = ["c": Input.copy, "v": .paste, "x": .cut][key.domKey.lowercased()] {
            if down { clipboard(action) }
            return true
        }
        if defersToTextSystem(editing: editing, key: key.domKey, flags: key.modifierFlags) {
            return false
        }
        let handled = send(down ? .keyDown : .keyUp, mods: key.modifiers, text: key.domKey)
        if down && !editing && !command && !handled && key.domKey.count == 1 {
            return send(.text, text: key.characters)
        }
        return handled
    }

    func clipboard(_ action: Input) {
        if action == .paste {
            if let value = UIPasteboard.general.string { send(.paste, text: value) }
        } else if send(action) {
            publishCopy()
        }
    }

    func publishCopy() {
        if rg_clip_size() > 0, let ptr = rg_clip() {
            let bytes = UnsafeBufferPointer(start: ptr, count: Int(rg_clip_size()))
            UIPasteboard.general.string = String(decoding: bytes, as: UTF8.self)
        }
    }
}

// Rust sends true, false or "mixed".
enum Toggle: Decodable {
    case on, off, mixed
    init(from decoder: Decoder) throws {
        let value = try decoder.singleValueContainer()
        if let flag = try? value.decode(Bool.self) { self = flag ? .on : .off } else { self = .mixed }
    }
}

struct Node: Decodable {
    let id: Int
    let x, y, w, h: CGFloat
    let label, role: String
    let value, description: String?
    let interactive, disabled, focused: Bool
    let checked, pressed: Toggle?
    let selected, expanded: Bool?
    // Would be heard twice, because it only holds or repeats something else.
    let hush: Bool?
    let off: Bool?
    var offscreenTab: Bool { role == "Tab" && off == true }
    // What it says by itself when it changes, and whether that may interrupt.
    let live, news: String?

    var rect: CGRect { CGRect(x: x, y: y, width: w, height: h) }
    var editor: Bool { ["TextBox", "MultilineTextBox", "SearchBox", "ComboBox"].contains(role) }
    static func read() throws -> [Node] {
        guard rg_access_size() > 0, let bytes = rg_access() else { return [] }
        return try JSONDecoder().decode([Node].self, from: Data(bytes: bytes, count: Int(rg_access_size())))
    }
}

final class Element: UIAccessibilityElement {
    weak var owner: Surface?
    private var id = 0
    private var disabled = false
    private var offscreenTab = false
    func update(_ node: Node, owner: Surface) {
        self.owner = owner
        id = node.id
        disabled = node.disabled
        accessibilityIdentifier = "rg-\(id)"
        offscreenTab = node.offscreenTab
        accessibilityFrameInContainerSpace = offscreenTab ? node.rect : node.rect.intersection(owner.bounds)
        accessibilityLabel = node.label
        var values = [String]()
        if let value = node.value, !value.isEmpty, value != node.label { values.append(value) }
        if let state = node.checked ?? node.pressed {
            values.append(state == .on ? "On" : state == .off ? "Off" : "Mixed")
        }
        if let expanded = node.expanded { values.append(expanded ? "Expanded" : "Collapsed") }
        accessibilityValue = values.isEmpty ? nil : values.joined(separator: ", ")
        switch node.role {
        case "Slider": accessibilityTraits = .adjustable
        case "Image": accessibilityTraits = .image
        case "Link": accessibilityTraits = .link
        case let role where role.hasPrefix("Heading"): accessibilityTraits = .header
        default: accessibilityTraits = node.interactive ? .button : .staticText
        }
        let hints = [node.description, node.editor ? "Double tap to edit" : nil].compactMap { $0 }
        accessibilityHint = hints.isEmpty ? nil : hints.joined(separator: ". ")
        if node.selected == true { accessibilityTraits.insert(.selected) }
        if node.disabled { accessibilityTraits.insert(.notEnabled) }
    }

    override func accessibilityElementDidBecomeFocused() {
        super.accessibilityElementDidBecomeFocused()
        guard offscreenTab, let owner, owner.send(.focusNode, a: CGFloat(id)) else { return }
        owner.prepare()
        // Refresh this same element's frame before the focus ring is drawn.
        _ = owner.accessibilityElements
    }

    override func accessibilityActivate() -> Bool {
        guard let owner, !disabled else { return false }
        let point = CGPoint(x: accessibilityFrameInContainerSpace.midX, y: accessibilityFrameInContainerSpace.midY)
        if !owner.send(.activate, a: CGFloat(id)) {
            owner.send(.down, point)
            owner.send(.up, point)
        }
        return true
    }

    override func accessibilityPerformEscape() -> Bool { owner?.accessibilityPerformEscape() ?? false }
    override func accessibilityScroll(_ direction: UIAccessibilityScrollDirection) -> Bool {
        let frame = accessibilityFrameInContainerSpace
        return owner?.scrollPage(direction, at: CGPoint(x: frame.midX, y: frame.midY)) ?? false
    }

    private func adjust(_ key: String) {
        if owner?.send(key == "ArrowRight" ? .increment : .decrement, a: CGFloat(id)) == true { return }
        owner?.send(.focusNode, a: CGFloat(id))
        owner?.send(.keyDown, text: key)
        owner?.send(.keyUp, text: key)
    }
    override func accessibilityIncrement() { adjust("ArrowRight") }
    override func accessibilityDecrement() { adjust("ArrowLeft") }
}
