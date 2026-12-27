import UIKit

// Fingers go to Rust as they are, which knows what is under them. It answers what the system draws for
// it: the menu for selected text, the magnifier and the taps of the device.
final class Fingers: NSObject, UIEditMenuInteractionDelegate {
    unowned let surface: Surface
    private var numbers = [ObjectIdentifier: UInt32]()
    private var last: UInt32 = 0
    private var starts = [ObjectIdentifier: CGPoint]()
    private lazy var menu = UIEditMenuInteraction(delegate: self)
    private var shown = false
    private var place = CGRect.zero
    private var closing = false
    private var loupe: AnyObject?
    private let taps = UISelectionFeedbackGenerator()

    init(_ surface: Surface) {
        self.surface = surface
        super.init()
        surface.addInteraction(menu)
    }

    // The clock is the one of touches and of the display link.
    func pass(_ touches: Set<UITouch>, _ phase: Int32) {
        for touch in touches {
            let key = ObjectIdentifier(touch), at = touch.location(in: surface)
            if touch.type == .indirectPointer {
                point(touch, at, phase)
                continue
            }
            if phase == 0 {
                last &+= 1
                numbers[key] = last
                starts[key] = at
                surface.files.touched = at
            }
            guard let number = numbers[key] else { continue }
            // Only a pencil says how hard it presses in a way that a hand means.
            let most = touch.maximumPossibleForce
            rg_pen(touch.type == .pencil && most > 0 ? Float(touch.force / most) : -1)
            surface.touch(number, phase, at, touch.timestamp)
            if phase >= 2 {
                starts[key] = nil
                numbers[key] = nil
                // Only a tap on text asks for the keyboard. Scrolling must not bring it back.
                if phase == 2 && Int(rg_touch_info(0)) & 16 != 0 { surface.wantKeyboard() }
            } else if phase == 1, at.y > surface.keyboardTop, starts[key].map({ $0.y < surface.keyboardTop }) == true {
                // Pulled down into the keyboard, which goes away as in any chat.
                surface.hideKeyboard()
            }
        }
    }

    // A mouse or trackpad works as on a computer.
    private func point(_ touch: UITouch, _ at: CGPoint, _ phase: Int32) {
        switch phase {
        case 0:
            surface.files.touched = at
            surface.send(.down, at, a: secondary ? 2 : 0)
            if touch.tapCount > 1 { surface.send(.multiClick, at, b: CGFloat(touch.tapCount)) }
        case 1: surface.send(.move, at)
        case 2: surface.send(.up, at, a: secondary ? 2 : 0)
        default: surface.send(.up, CGPoint(x: -1, y: -1))
        }
    }
    var secondary = false

    // After every change: the menu and the magnifier follow what Rust says.
    func follow() {
        let state = Int(rg_touch_info(0))
        let rect = CGRect(x: CGFloat(rg_touch_info(1)), y: CGFloat(rg_touch_info(2)),
                          width: CGFloat(rg_touch_info(3)), height: CGFloat(rg_touch_info(4)))
        let wanted = state & 1 != 0
        if wanted && (!shown || rect != place) {
            if shown { menu.updateVisibleMenuPosition(animated: true) }
            place = rect
            if !shown {
                shown = true
                let at = CGPoint(x: rect.midX, y: rect.minY)
                menu.presentEditMenu(with: UIEditMenuConfiguration(identifier: nil, sourcePoint: at))
            }
        } else if !wanted && shown {
            shown = false
            closing = true
            menu.dismissMenu()
            closing = false
        }
        magnify(state & 2 != 0)
    }

    private func magnify(_ on: Bool) {
        guard #available(iOS 17, *) else { return }
        let session = loupe as? UITextLoupeSession
        guard on else {
            session?.invalidate()
            loupe = nil
            return
        }
        let at = CGPoint(x: CGFloat(rg_touch_info(5)), y: CGFloat(rg_touch_info(6)))
        let caret = CGRect(x: CGFloat(rg_caret(0)), y: CGFloat(rg_caret(1)), width: 2, height: 20)
        if let session { session.move(to: at, withCaretRect: caret.minX >= 0 ? caret : .null, trackingCaret: true) }
        else { loupe = UITextLoupeSession.begin(at: at, fromSelectionWidgetView: nil, in: surface) }
    }

    func haptic(_ kind: UInt32) {
        switch kind {
        case 0:
            taps.selectionChanged()
            taps.prepare()
        case 1: UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        default:
            let kinds: [UINotificationFeedbackGenerator.FeedbackType] = [.success, .warning, .error]
            UINotificationFeedbackGenerator().notificationOccurred(kinds[min(Int(kind) - 2, 2)])
        }
    }

    func editMenuInteraction(_ interaction: UIEditMenuInteraction, targetRectFor configuration: UIEditMenuConfiguration) -> CGRect {
        // Clear of the handles.
        place.insetBy(dx: 0, dy: -10)
    }
    func editMenuInteraction(_ interaction: UIEditMenuInteraction, willDismissMenuFor configuration: UIEditMenuConfiguration,
                             animator: any UIEditMenuInteractionAnimating) {
        guard !closing, shown else { return }
        shown = false
        DispatchQueue.main.async { [surface] in surface.touch(0, 4, .zero, 0) }
    }
}

// The menu of the system asks whoever has the keyboard, which is the text input for a field and the
// surface for text that can only be read. Its own Paste needs no permission each time.
extension Surface {
    func offers(_ action: Selector) -> Bool {
        let state = Int(rg_touch_info(0))
        let typed = state & 4 != 0, selected = state & 8 != 0
        switch action {
        case #selector(copy(_:)): return selected
        case #selector(cut(_:)): return typed && selected
        case #selector(paste(_:)): return typed && UIPasteboard.general.hasStrings
        case #selector(select(_:)): return typed && !selected && rg_document_size() > 0
        case #selector(selectAll(_:)): return !typed || rg_editor_id() == 0 || rg_document_size() > 0
        default: return false
        }
    }
    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool { offers(action) }
    override func copy(_ sender: Any?) { clipboard(.copy) }
    override func cut(_ sender: Any?) { clipboard(.cut) }
    override func paste(_ sender: Any?) { clipboard(.paste) }
    // The word at the caret.
    override func select(_ sender: Any?) {
        let at = CGPoint(x: CGFloat(rg_caret(0)), y: CGFloat(rg_caret(1) + rg_caret(2) / 2))
        send(.down, at)
        send(.multiClick, at, b: 2)
        send(.up, at)
        touch(0, 6, .zero, 0)
    }
    override func selectAll(_ sender: Any?) {
        send(.keyDown, mods: 8, text: "a")
        send(.keyUp, mods: 8, text: "a")
        touch(0, 6, .zero, 0)
    }
}
