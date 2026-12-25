import UIKit

@main
final class GalleryApp: UIResponder, UIApplicationDelegate {}

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    private var surface: Surface? { (window?.rootViewController as? Controller)?.surface }

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: scene)
        window.rootViewController = Controller()
        self.window = window
        window.makeKeyAndVisible()
    }

    func sceneDidBecomeActive(_ scene: UIScene) { surface?.resume() }
    func sceneWillResignActive(_ scene: UIScene) { surface?.pause() }
    func sceneDidDisconnect(_ scene: UIScene) {
        surface?.stop()
        window = nil
    }
}

final class Controller: UIViewController {
    let surface = Surface()
    private var status: UIStatusBarStyle = .default
    override var preferredStatusBarStyle: UIStatusBarStyle { status }
    func setStatus(dark: Bool) {
        status = dark ? .lightContent : .darkContent
        setNeedsStatusBarAppearanceUpdate()
    }
    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        view.addSubview(surface)
        surface.translatesAutoresizingMaskIntoConstraints = false
        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            surface.leadingAnchor.constraint(equalTo: safe.leadingAnchor),
            surface.trailingAnchor.constraint(equalTo: safe.trailingAnchor),
            surface.topAnchor.constraint(equalTo: safe.topAnchor),
            surface.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor)
        ])
    }

    override func didReceiveMemoryWarning() {
        super.didReceiveMemoryWarning()
        surface.renderer.trim()
    }
}

// UIKit coalesces paints. The display link exists only for active animations
// and inertial scrolling, never for idle or suspended windows.
final class Surface: UIView {
    let renderer = Renderer()
    let editor = TextInput()
    private var display: CADisplayLink?
    private var lastTime: CFTimeInterval?
    private var initialized = false
    private var active = false
    private var tick = false
    private var viewport = CGSize.zero
    private var scale: CGFloat = 0
    private var flags: Int32 = 0
    private var dirty = true
    private var elements = [Int: Element]()
    private var nodeRevision, elementsRevision: UInt32?
    private var cachedNodes: [Node] = []
    private var pendingEditorTaps: Int?
    // A finger that stays still. Once a widget took it, that widget gets its moves and its release.
    private var holding: DispatchWorkItem?
    private var held = false
    private var carried = false
    // Its press has ended already, whether a widget took it or not.
    private var released = false
    private var touchStart = CGPoint.zero
    private var previous = CGPoint.zero
    private var scrolling = false
    private var drag = false
    private var previousTime: TimeInterval = 0
    private var velocity = CGPoint.zero
    private var stationary = true
    private var armedEditor = false
    private var editorRequested = false

    override var canBecomeFirstResponder: Bool { true }

    override init(frame: CGRect) {
        super.init(frame: frame)
        contentMode = .redraw
        isOpaque = true
        isAccessibilityElement = false
        editor.owner = self
        editor.tintColor = .clear
        editor.backgroundColor = .clear
        editor.textColor = .clear
        editor.alpha = 0.01
        editor.isScrollEnabled = false
        editor.textContainerInset = .zero
        editor.textContainer.lineFragmentPadding = 0
        editor.accessibilityElementsHidden = true
        editor.autocorrectionType = .no
        editor.spellCheckingType = .no
        // The editor is emptied after every character, so the keyboard would otherwise see a
        // new sentence each time. Nothing may rewrite a command or a key.
        editor.autocapitalizationType = .none
        editor.smartQuotesType = .no
        editor.smartDashesType = .no
        editor.smartInsertDeleteType = .no
        let toolbar = UIToolbar()
        toolbar.items = [UIBarButtonItem(systemItem: .flexibleSpace),
                         UIBarButtonItem(systemItem: .done, primaryAction: UIAction { [weak self] _ in
                             self?.becomeFirstResponder()
                         })]
        toolbar.sizeToFit()
        editor.inputAccessoryView = toolbar
        addSubview(editor)
        addGestureRecognizer(UIPinchGestureRecognizer(target: self, action: #selector(pinch)))
        addGestureRecognizer(UIHoverGestureRecognizer(target: self, action: #selector(hover)))
        let wheel = UIPanGestureRecognizer(target: self, action: #selector(wheelPan))
        wheel.allowedScrollTypesMask = .all
        wheel.allowedTouchTypes = []
        addGestureRecognizer(wheel)
        for event in [UIAccessibility.voiceOverStatusDidChangeNotification,
                      UIAccessibility.switchControlStatusDidChangeNotification] {
            NotificationCenter.default.addObserver(self, selector: #selector(accessChanged),
                                                  name: event, object: nil)
        }
        NotificationCenter.default.addObserver(self, selector: #selector(motionChanged),
            name: UIAccessibility.reduceMotionStatusDidChangeNotification, object: nil)
    }
    required init?(coder: NSCoder) { nil }

    func resume() {
        active = true
        if !initialized {
            rg_init(traitCollection.userInterfaceStyle == .dark ? 1 : 0,
                    UIAccessibility.isReduceMotionEnabled ? 1 : 0)
            initialized = true
            resize()
        }
        if !editor.isFirstResponder { becomeFirstResponder() }
        send(.focus)
        dirty = true
        setNeedsDisplay()
        #if SMOKE
        DispatchQueue.main.async { [weak self] in self?.testHost() }
        #endif
    }

    func pause() {
        active = false
        pendingEditorTaps = nil
        cancelScroll()
        send(.blur)
        schedule()
    }

    func stop() {
        guard initialized else { return }
        pause()
        initialized = false
        rg_destroy()
        renderer.trim()
        cachedNodes.removeAll()
        nodeRevision = nil
        elementsRevision = nil
        accessibilityElements = nil
        elements.removeAll()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        resize()
    }

    private func resize() {
        let size = bounds.size
        guard initialized, size.width > 0, size.height > 0,
              size != viewport || traitCollection.displayScale != scale else { return }
        viewport = size
        scale = traitCollection.displayScale
        receive(rg_resize(Float(size.width), Float(size.height), Float(scale), 1))
        dirty = true
        setNeedsDisplay()
    }

    private func visibleNodes() -> [Node] {
        let revision = rg_access_revision()
        if revision != nodeRevision {
            cachedNodes = (try? Node.read()) ?? []
            nodeRevision = revision
        }
        return cachedNodes
    }

    private func refreshElements() {
        guard elementsRevision != rg_access_revision() else { return }
        updateElements(visibleNodes())
        elementsRevision = nodeRevision
    }

    @objc private func accessChanged() {
        if UIAccessibility.isVoiceOverRunning || UIAccessibility.isSwitchControlRunning {
            refreshElements()
        } else {
            elementsRevision = nil
            elements.removeAll()
            accessibilityElements = nil
        }
    }

    @objc private func motionChanged() {
        send(.reduceMotion, a: UIAccessibility.isReduceMotionEnabled ? 1 : 0)
    }

    @discardableResult
    func send(_ input: Input, _ point: CGPoint = .zero, a: CGFloat = 0, b: CGFloat = 0,
              mods: Int32 = 0, text: String? = nil) -> Bool {
        guard initialized else { return false }
        if input == .down || input == .activate || (input == .up && bounds.contains(point)) {
            editorRequested = true
        } else if input == .blur {
            editorRequested = false
        }
        if let text {
            var bytes = ArraySlice(Array(text.utf8))
            // Larger pastes cross into Rust in pieces and are refused above the Rust host's limit.
            let piece = 1024 * 1024
            if input == .paste && bytes.count > piece {
                guard bytes.count <= 16 * piece else {
                    refusePaste()
                    return false
                }
                while bytes.count > piece {
                    guard fill(bytes.prefix(piece)) else { return false }
                    _ = rg_event(Input.pastePiece.rawValue, 0, 0, 0, 0, 0)
                    bytes = bytes.dropFirst(piece)
                }
            }
            guard bytes.count <= piece, fill(bytes) else { return false }
        }
        let result = rg_event(input.rawValue, Float(point.x), Float(point.y), Float(a), Float(b), mods)
        // A press or key made a widget copy.
        if result & 16 != 0 { publishCopy() }
        receive(result)
        return result & 1 != 0
    }

    private func fill(_ bytes: ArraySlice<UInt8>) -> Bool {
        let buffer = rg_buffer(Int32(bytes.count))
        if bytes.isEmpty { return true }
        guard let out = buffer else { return false }
        bytes.withUnsafeBufferPointer { source in
            if let data = source.baseAddress { out.update(from: data, count: source.count) }
        }
        return true
    }

    private func refusePaste() {
        let alert = UIAlertController(title: "The paste is too large.", message: nil,
                                      preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        window?.rootViewController?.present(alert, animated: true)
    }

    private func receive(_ result: Int32) {
        if flags & 8 != result & 8 || result & 2 != 0 {
            dirty = true
            setNeedsDisplay()
        }
        flags = result
        tick = result & 4 != 0
        schedule()
    }

    private func schedule() {
        if !active || (!tick && stationary) {
            display?.invalidate()
            display = nil
            lastTime = nil
        } else if display == nil {
            let link = CADisplayLink(target: self, selector: #selector(advance))
            if let maximum = window?.windowScene?.screen.maximumFramesPerSecond, maximum > 60 {
                link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: Float(maximum),
                                                               preferred: Float(maximum))
            }
            link.add(to: .main, forMode: .common)
            display = link
        }
    }

    @objc private func advance(_ link: CADisplayLink) {
        let dt = min(0.1, max(0, link.targetTimestamp - (lastTime ?? link.timestamp)))
        lastTime = link.targetTimestamp
        if !stationary {
            let consumed = send(.scroll, touchStart, a: velocity.x * dt, b: velocity.y * dt)
            let attenuation = pow(UIScrollView.DecelerationRate.normal.rawValue, dt * 1000)
            velocity.x *= attenuation
            velocity.y *= attenuation
            if !consumed || hypot(velocity.x, velocity.y) < 5 { cancelScroll() }
        }
        if tick { send(.tick, a: dt * 1000) }
    }

    func prepare() {
        guard initialized, dirty else { return }
        dirty = false
        flags = rg_frame()
        tick = flags & 4 != 0
        schedule()
        if let background = renderer.background, background != superview?.backgroundColor {
            superview?.backgroundColor = background
            var white: CGFloat = 0
            if background.getWhite(&white, alpha: nil) {
                (window?.rootViewController as? Controller)?.setStatus(dark: white < 0.5)
            } else {
                var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0
                if background.getRed(&r, green: &g, blue: &b, alpha: nil) {
                    (window?.rootViewController as? Controller)?.setStatus(dark: r+g+b < 1.5)
                }
            }
        }
        let editing = flags & 8 != 0
        let needsAccess = UIAccessibility.isVoiceOverRunning || UIAccessibility.isSwitchControlRunning
        if needsAccess { refreshElements() }
        if editing {
            // Fields without a shareable document, such as secrets, get secure entry.
            let secure = rg_editor_id() == 0
            if editor.isSecureTextEntry != secure {
                editor.isSecureTextEntry = secure
                editor.reloadInputViews()
            }
            editor.frame = CGRect(x: CGFloat(rg_caret(0)), y: CGFloat(rg_caret(1)),
                                  width: 1, height: editor.fontLineHeight)
            if (!armedEditor || editorRequested) && active && !editor.isFirstResponder {
                editor.becomeFirstResponder()
            }
        } else if editor.isFirstResponder {
            becomeFirstResponder()
        }
        armedEditor = editing
        editorRequested = false
    }

    override func draw(_ rect: CGRect) {
        guard initialized, let ctx = UIGraphicsGetCurrentContext() else { return }
        prepare()
        if !renderer.draw(ctx, in: rect) {
            let message = "The app received an invalid drawing command."
            UIColor.systemBackground.setFill()
            ctx.fill(bounds)
            (message as NSString).draw(in: bounds, withAttributes: [.foregroundColor: UIColor.label])
        }
    }

    func updateElements(_ nodes: [Node]) {
        var next = [Int: Element]()
        var ordered = [Element]()
        for node in nodes where node.rect.intersects(bounds) && !node.label.isEmpty {
            let element = elements[node.id] ?? Element(accessibilityContainer: self)
            element.update(node, owner: self)
            next[node.id] = element
            ordered.append(element)
        }
        elements = next
        accessibilityElements = ordered
    }

    override func accessibilityScroll(_ direction: UIAccessibilityScrollDirection) -> Bool {
        guard direction == .up || direction == .down else { return false }
        let delta = bounds.height * (direction == .down ? 0.5 : -0.5)
        let handled = send(.scroll, CGPoint(x: bounds.midX, y: bounds.midY), b: delta)
        if handled { UIAccessibility.post(notification: .pageScrolled, argument: nil) }
        return handled
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if !hardware(presses, down: true, editing: false) { super.pressesBegan(presses, with: event) }
    }
    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if !hardware(presses, down: false, editing: false) { super.pressesEnded(presses, with: event) }
    }

    @objc private func pinch(_ gesture: UIPinchGestureRecognizer) {
        send(.magnify, gesture.location(in: self), a: gesture.scale - 1)
        gesture.scale = 1
    }

    @objc private func hover(_ gesture: UIHoverGestureRecognizer) {
        send(.move, gesture.state == .ended ? outside : gesture.location(in: self))
    }

    @objc private func wheelPan(_ gesture: UIPanGestureRecognizer) {
        let point = gesture.location(in: self)
        switch gesture.state {
        case .began: send(.beginScroll, point)
        case .changed:
            let v = gesture.translation(in: self)
            gesture.setTranslation(.zero, in: self)
            send(.scroll, point, a: -v.x, b: -v.y)
        default: send(.endScroll, point)
        }
    }

    private var outside: CGPoint { CGPoint(x: -bounds.width, y: -bounds.height) }

    private func cancelScroll() {
        if scrolling || !stationary {
            scrolling = false
            stationary = true
            send(.endScroll, touchStart)
        }
        velocity = .zero
        schedule()
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let t = touches.first else { return }
        beginInteraction(t.location(in: self), type: t.type, time: t.timestamp, taps: t.tapCount)
    }

    func beginInteraction(_ point: CGPoint, type: UITouch.TouchType, time: TimeInterval, taps: Int) {
        cancelScroll()
        touchStart = point
        previousTime = time
        previous = point
        let hit = visibleNodes().last { $0.interactive && $0.rect.contains(point) }
        drag = hit?.role == "Slider" || type == .indirectPointer || type == .pencil
        // Editors focus on pointer-down. Delay only finger presses on editors
        // until UIKit resolves tap versus pan. Sliders and mouse drags remain live.
        pendingEditorTaps = !drag && hit?.editor == true ? taps : nil
        if pendingEditorTaps == nil { press(taps) }
        holding?.cancel()
        held = false
        released = false
        guard type == .direct, !drag else { return }
        let hold = DispatchWorkItem { [weak self] in self?.holdInteraction() }
        holding = hold
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5, execute: hold)
    }

    func holdInteraction() {
        holding?.cancel()
        holding = nil
        guard !scrolling else { return }
        if pendingEditorTaps == nil { send(.up, outside) }
        pendingEditorTaps = nil
        carried = false
        released = true
        held = send(.hold, touchStart)
    }

    private func press(_ taps: Int) {
        send(.down, touchStart)
        if taps > 1 { send(.multiClick, touchStart, b: CGFloat(taps)) }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let t = touches.first else { return }
        moveInteraction(t.location(in: self), time: t.timestamp)
    }

    func moveInteraction(_ point: CGPoint, time: TimeInterval) {
        if drag { send(.move, point); return }
        if released {
            guard held, carried || hypot(touchStart.x-point.x, touchStart.y-point.y) >= 8 else { return }
            carried = true
            send(.move, point)
            return
        }
        if !scrolling {
            guard hypot(touchStart.x-point.x, touchStart.y-point.y) >= 8 else { return }
            if pendingEditorTaps == nil { send(.up, outside) }
            pendingEditorTaps = nil
            holding?.cancel()
            scrolling = true
            send(.beginScroll, touchStart)
        }
        let dt = max(0.001, time - previousTime)
        let dx = previous.x - point.x, dy = previous.y - point.y
        send(.scroll, touchStart, a: dx, b: dy)
        velocity = CGPoint(x: 0.6 * velocity.x + 0.4 * dx/dt, y: 0.6 * velocity.y + 0.4 * dy/dt)
        previous = point
        previousTime = time
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let t = touches.first else { return }
        endInteraction(t.location(in: self), type: t.type, time: t.timestamp)
    }

    func endInteraction(_ point: CGPoint, type: UITouch.TouchType, time: TimeInterval) {
        holding?.cancel()
        if released {
            if held && carried { send(.up, point) }
            if type != .indirectPointer { send(.move, outside) }
            released = false
            held = false
            return
        }
        if scrolling {
            if !UIAccessibility.isReduceMotionEnabled && time-previousTime < 0.08 &&
                hypot(velocity.x, velocity.y) > 60 {
                stationary = false
                schedule()
            } else { cancelScroll() }
        } else {
            if let taps = pendingEditorTaps {
                pendingEditorTaps = nil
                guard hypot(touchStart.x-point.x, touchStart.y-point.y) < 8 else { return }
                press(taps)
            }
            send(.up, point)
            if type != .indirectPointer { send(.move, outside) }
        }
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        holding?.cancel()
        if released ? held : !scrolling && pendingEditorTaps == nil { send(.up, outside) }
        released = false
        held = false
        pendingEditorTaps = nil
        cancelScroll()
    }
}
