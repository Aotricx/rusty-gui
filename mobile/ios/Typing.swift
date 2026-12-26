import UIKit

// UITextView supplies what a person knows from every other field: corrections, suggestions,
// dictation, input methods and the caret that the space bar steers. It holds a copy of the text Rust
// shares, draws nothing, and passes on every change. Rust has the last word: after each frame the
// copy is made the same again.
final class TextInput: UITextView, UITextViewDelegate {
    weak var owner: Surface?
    private var kind: Int32 = -1
    // The text and selection both sides know.
    private var known = "", place = NSRange()
    private var revision: UInt32?
    private var editorID: UInt32 = 0
    private var shares = false
    // Rust heard of this change before the copy made it.
    private var told = false
    private var composing = false, adopting = false
    private let history = Undo()

    init() {
        // Of any width, so that long text costs no layout in the narrow view at the caret.
        let container = NSTextContainer(size: CGSize(width: 4096, height: CGFloat.greatestFiniteMagnitude))
        container.lineFragmentPadding = 0
        let layout = NSTextLayoutManager(), content = NSTextContentStorage()
        layout.textContainer = container
        content.addTextLayoutManager(layout)
        super.init(frame: .zero, textContainer: container)
        storage = content
        delegate = self
        tintColor = .clear
        backgroundColor = .clear
        textColor = .clear
        alpha = 0.01
        isScrollEnabled = false
        textContainerInset = .zero
        accessibilityElementsHidden = true
        // Nothing may rewrite a flag or a quoted command.
        smartQuotesType = .no
        smartDashesType = .no
        smartInsertDeleteType = .no
        if #available(iOS 17, *) { inlinePredictionType = .no }
        history.input = self
    }
    required init?(coder: NSCoder) { nil }
    private var storage: NSTextContentStorage?

    // Backspace works in an empty field too, where it may remove what stands before it.
    override var hasText: Bool { true }
    override var undoManager: UndoManager? { history }
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool { false }
    // Input methods put their words beside the caret.
    override func caretRect(for position: UITextPosition) -> CGRect { bounds }
    // A word that will be corrected would be marked there too, away from where it stands.
    override func firstRect(for range: UITextRange) -> CGRect { markedTextRange == nil ? .zero : bounds }
    override func selectionRects(for range: UITextRange) -> [UITextSelectionRect] { [] }

    // Takes over what Rust shows since the last frame.
    func adopt() {
        let now = rg_editor_kind(), id = rg_editor_id()
        if now != kind || id != editorID {
            // Rust kept what was shown, where it was typed.
            if composing { finish(nil) }
            kind = now
            editorID = id
            revision = nil
            choose()
        }
        shares = id != 0
        guard !composing else { return }
        guard shares else {
            // What was typed last stays here while it is one line, for dictation that changes its mind.
            if known.utf16.count > 2000 || kind != 3 { empty() }
            return
        }
        let current = rg_document_revision()
        guard current != revision else { return }
        revision = current
        let size = Int(rg_document_size())
        var text = ""
        if size > 0, let bytes = rg_document() {
            text = String(decoding: UnsafeBufferPointer(start: bytes, count: size), as: UTF8.self)
        }
        let from = Int(rg_selection(0)), to = Int(rg_selection(1))
        guard from >= 0, to >= from else { return }
        set(text, NSRange(location: from, length: to - from))
    }

    private func set(_ text: String, _ range: NSRange) {
        adopting = true
        if self.text != text { self.text = text }
        if selectedRange != range { selectedRange = range }
        known = text
        place = range
        adopting = false
    }
    // Something else than the keyboard went to a field without a text of its own.
    func empty() {
        if !known.isEmpty || !text.isEmpty { set("", NSRange()) }
    }

    private func choose() {
        let words = kind == 1 || kind == 2
        autocorrectionType = words ? .default : .no
        spellCheckingType = .no
        autocapitalizationType = words ? .sentences : .none
        isSecureTextEntry = kind == 4
        switch kind {
        case 5: keyboardType = .emailAddress
        case 6: keyboardType = .URL
        case 7: keyboardType = .numbersAndPunctuation
        case 8: keyboardType = .numberPad
        default: keyboardType = .default
        }
        textContentType = kind == 8 ? .oneTimeCode : kind == 4 ? .password : kind == 5 ? .emailAddress : nil
        if isFirstResponder { reloadInputViews() }
    }

    // Before the copy changes: keys that mean something to Rust, and plain typing.
    func textView(_ view: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool {
        guard markedTextRange == nil, !composing, !adopting else { return true }
        if text == "\n" {
            // Where Enter sends, the key for a new line has to be one.
            press("Enter", mods: kind == 2 ? 1 : 0)
            if !shares { empty() }
            return false
        }
        let selected = selectedRange
        if text.isEmpty {
            let before = selected.length == 0 && NSMaxRange(range) == selected.location
            if range == selected && range.length > 0 || before && oneCharacter(range) {
                told = true
                press("Backspace")
            }
        } else if range == selected {
            told = true
            owner?.send(.text, text: text)
        }
        return true
    }
    override func deleteBackward() {
        guard self.text.isEmpty else { return super.deleteBackward() }
        press("Backspace")
    }
    private func press(_ key: String, mods: Int32 = 0) {
        owner?.send(.keyDown, mods: mods, text: key)
        owner?.send(.keyUp, mods: mods, text: key)
    }
    private func oneCharacter(_ range: NSRange) -> Bool {
        range.length > 0 && (text as NSString).rangeOfComposedCharacterSequence(at: NSMaxRange(range) - 1) == range
    }

    func textViewDidChange(_ view: UITextView) {
        guard !adopting else { return }
        if let marked = markedTextRange {
            if !composing {
                composing = true
                owner?.send(.imeStart)
            }
            owner?.send(.preedit, text: self.text(in: marked) ?? "")
        } else if composing {
            finish(text)
        } else {
            if !told { replace() }
            settle()
        }
    }
    override func setMarkedText(_ marked: String?, selectedRange range: NSRange) {
        super.setMarkedText(marked, selectedRange: range)
        textViewDidChange(self)
    }
    override func unmarkText() {
        super.unmarkText()
        if composing { finish(text) }
    }

    private func settle() {
        told = false
        known = text
        place = selectedRange
    }

    // The words of an input method are accepted, or go if there is no `text`.
    private func finish(_ text: String?) {
        composing = false
        if text == nil {
            adopting = true
            super.unmarkText()
            self.text = known
            adopting = false
        }
        let (range, new) = difference()
        if text != nil, range == place, !new.isEmpty { owner?.send(.commit, text: new) }
        else {
            owner?.send(.cancel)
            if text != nil { replace() }
        }
        settle()
    }

    // What differs between the text both know and the copy as it is now.
    private func difference() -> (NSRange, String) {
        let old = known as NSString, new = text as NSString
        // A word typed again is no difference, so look around the selection first.
        let tail = old.length - NSMaxRange(place)
        if new.length >= place.location + tail,
           old.substring(to: place.location) == new.substring(to: place.location),
           old.substring(from: NSMaxRange(place)) == new.substring(from: new.length - tail) {
            return (place, new.substring(with: NSRange(location: place.location, length: new.length - tail - place.location)))
        }
        var head = 0
        let most = min(old.length, new.length)
        while head < most, old.character(at: head) == new.character(at: head) { head += 1 }
        if head > 0, UTF16.isLeadSurrogate(old.character(at: head - 1)) { head -= 1 }
        var end = 0
        while end < most - head, old.character(at: old.length - 1 - end) == new.character(at: new.length - 1 - end) { end += 1 }
        if end > 0, UTF16.isTrailSurrogate(old.character(at: old.length - end)) { end -= 1 }
        return (NSRange(location: head, length: old.length - head - end),
                new.substring(with: NSRange(location: head, length: new.length - head - end)))
    }

    private func replace() {
        let (range, new) = difference()
        guard range.length > 0 || !new.isEmpty else { return }
        if shares {
            owner?.send(.commit, CGPoint(x: range.location, y: NSMaxRange(range)), a: 1, text: new)
            // Only what differs was sent, and the caret stands after the whole word.
            let now = selectedRange
            if now != NSRange(location: range.location + (new as NSString).length, length: 0) {
                owner?.send(.select, CGPoint(x: now.location, y: NSMaxRange(now)))
            }
        } else {
            // A terminal knows only keys: back to where it differs, and forward again.
            let old = known as NSString
            let rest = old.substring(from: NSMaxRange(range))
            let back = old.substring(from: range.location).count
            for _ in 0..<back { press("Backspace") }
            if !(new + rest).isEmpty { owner?.send(.text, text: new + rest) }
        }
    }

    // The keyboard moved the caret or selected a word.
    func textViewDidChangeSelection(_ view: UITextView) {
        guard !adopting, !composing, !told, shares, markedTextRange == nil,
              selectedRange != place, text == known else { return }
        place = selectedRange
        owner?.send(.select, CGPoint(x: place.location, y: NSMaxRange(place)))
    }

    // A finger that holds the space bar steers the caret.
    private var steered = CGPoint.zero, from = CGPoint.zero
    override func beginFloatingCursor(at point: CGPoint) {
        steered = CGPoint(x: CGFloat(rg_caret(0)), y: CGFloat(rg_caret(1) + rg_caret(2) / 2))
        from = point
    }
    override func updateFloatingCursor(at point: CGPoint) {
        owner?.touch(0, 7, CGPoint(x: steered.x + point.x - from.x, y: steered.y + point.y - from.y), 0)
    }
    override func endFloatingCursor() {}

    override func resignFirstResponder() -> Bool {
        // Who goes elsewhere in the middle of a word keeps it.
        if composing { unmarkText() }
        return super.resignFirstResponder()
    }

    // The menu of the system asks here while there is a keyboard.
    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool { owner?.offers(action) ?? false }
    override func select(_ sender: Any?) { owner?.select(sender) }
    override func selectAll(_ sender: Any?) { owner?.selectAll(sender) }
    override func copy(_ sender: Any?) { owner?.clipboard(.copy) }
    override func paste(_ sender: Any?) { owner?.clipboard(.paste) }
    override func cut(_ sender: Any?) { owner?.clipboard(.cut) }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if composing || owner?.hardware(presses, down: true, editing: true) != true {
            super.pressesBegan(presses, with: event)
        }
    }
    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if composing || owner?.hardware(presses, down: false, editing: true) != true {
            super.pressesEnded(presses, with: event)
        }
    }
}

// Three fingers and shaking undo what was typed, which Rust remembers.
private final class Undo: UndoManager {
    weak var input: TextInput?
    override var canUndo: Bool { true }
    override var canRedo: Bool { true }
    override func registerUndo(withTarget target: Any, selector: Selector, object: Any?) {}
    override func undo() { key(8) }
    override func redo() { key(9) }
    private func key(_ mods: Int32) {
        input?.owner?.send(.keyDown, mods: mods, text: "z")
        input?.owner?.send(.keyUp, mods: mods, text: "z")
    }
}
