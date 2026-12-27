import UIKit

@main
final class GalleryApp: UIResponder, UIApplicationDelegate {}

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    private var surface: Surface? { (window?.rootViewController as? Controller)?.surface }

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: scene)
        let controller = Controller()
        let before = session.stateRestorationActivity?.userInfo?["open"] as? String
        controller.surface.saved = before
        controller.surface.link = options.urlContexts.first.map { route(of: $0.url) }
        window.rootViewController = controller
        self.window = window
        window.makeKeyAndVisible()
    }

    // A link to this app, or a notification that carries one, while it is open.
    func scene(_ scene: UIScene, openURLContexts contexts: Set<UIOpenURLContext>) {
        if let link = contexts.first { surface?.send(.route, text: route(of: link.url)) }
    }
    private func route(of link: URL) -> String {
        link.absoluteString.replacingOccurrences(of: "^[^:]*:(//)?", with: "", options: .regularExpression)
    }

    // The system ends an app it needs the memory of. A person comes back to the page they left.
    func stateRestorationActivity(for scene: UIScene) -> NSUserActivity? {
        guard let open = surface?.save() else { return nil }
        let activity = NSUserActivity(activityType: "\(Bundle.main.bundleIdentifier ?? "app").open")
        activity.addUserInfoEntries(from: ["open": open])
        return activity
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
    // A film takes the whole screen: 1 a wide one, 2 another, 0 when it is over. A phone turns for a
    // wide one, also while turning is locked.
    private var film: UInt32 = 0
    func whole(film: UInt32) {
        self.film = film
        setNeedsStatusBarAppearanceUpdate()
        setNeedsUpdateOfHomeIndicatorAutoHidden()
        setNeedsUpdateOfSupportedInterfaceOrientations()
        guard traitCollection.userInterfaceIdiom == .phone, let scene = view.window?.windowScene else { return }
        scene.requestGeometryUpdate(.iOS(interfaceOrientations: supportedInterfaceOrientations))
    }
    override var prefersStatusBarHidden: Bool { film != 0 }
    override var prefersHomeIndicatorAutoHidden: Bool { film != 0 }
    override var supportedInterfaceOrientations: UIInterfaceOrientationMask {
        guard traitCollection.userInterfaceIdiom == .phone else { return .all }
        return film == 1 ? .landscape : .allButUpsideDown
    }
    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        // The pictures of films lie under the surface, which has holes for them.
        view.addSubview(surface.films)
        view.addSubview(surface)
        surface.translatesAutoresizingMaskIntoConstraints = false
        // All of the screen. Rust hears how much of it the bars and the keyboard take.
        NSLayoutConstraint.activate([
            surface.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            surface.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            surface.topAnchor.constraint(equalTo: view.topAnchor),
            surface.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    override func viewSafeAreaInsetsDidChange() {
        super.viewSafeAreaInsetsDidChange()
        surface.setNeedsLayout()
    }

    override func didReceiveMemoryWarning() {
        super.didReceiveMemoryWarning()
        surface.renderer.trim()
    }
}

// A line that says when it was moved.
private final class Line: UIView {
    var moved: (() -> Void)?
    override var center: CGPoint { didSet { if center != oldValue { moved?() } } }
}

// UIKit coalesces paints. The display link exists only for active animations
// and inertial scrolling, never for idle or suspended windows.
final class Surface: UIView {
    let renderer = Renderer()
    let editor = TextInput()
    let films = Films()
    let files = Files()
    private var display: CADisplayLink?
    private var later: Timer?
    private var lastTime: CFTimeInterval?
    private var initialized = false
    private var active = false
    private var tick = false
    private var viewport = CGSize.zero
    private var scale: CGFloat = 0
    private var flags: Int32 = 0
    private var dirty = true
    private var elements = [Int: Element]()
    private var ordered = [Element]()
    private var said: [Int: String]?
    private var nodeRevision, elementsRevision: UInt32?
    private var cachedNodes: [Node] = []
    private lazy var fingers = Fingers(self)
    // How far the keyboard and the bars of the system reach in, and until when that is moving.
    private let keyboardLine = Line()
    private var keyboardThere = false
    private var insets = [Float]()
    private var movingUntil: CFTimeInterval = 0
    private var armedEditor = false
    private var lookChanged = false
    private var editorRequested = false

    override var canBecomeFirstResponder: Bool { true }

    override init(frame: CGRect) {
        super.init(frame: frame)
        contentMode = .redraw
        isOpaque = true
        isAccessibilityElement = false
        editor.owner = self
        files.surface = self
        films.changed = { [weak self] in self?.send(.wake) }
        addSubview(editor)
        isMultipleTouchEnabled = true
        // Fingers pinch in Rust. This is for a trackpad.
        let pinch = UIPinchGestureRecognizer(target: self, action: #selector(pinch))
        pinch.allowedTouchTypes = []
        addGestureRecognizer(pinch)
        addGestureRecognizer(UIHoverGestureRecognizer(target: self, action: #selector(hover)))
        let wheel = UIPanGestureRecognizer(target: self, action: #selector(wheelPan))
        wheel.allowedScrollTypesMask = .all
        wheel.allowedTouchTypes = []
        addGestureRecognizer(wheel)
        NotificationCenter.default.addObserver(self, selector: #selector(motionChanged),
            name: UIAccessibility.reduceMotionStatusDidChangeNotification, object: nil)
    }
    required init?(coder: NSCoder) { nil }

    /// The link that started the app.
    var link: String?
    /// What was open when the system ended the app.
    var saved: String?
    func save() -> String? {
        guard initialized else { return nil }
        let size = Int(rg_save())
        guard size > 0, let data = rg_saved() else { return nil }
        return String(decoding: UnsafeBufferPointer(start: data, count: size), as: UTF8.self)
    }

    func resume() {
        active = true
        if !initialized {
            connect()
            let start = link ?? UserDefaults.standard.string(forKey: "route") ?? ""
            begin(at: start)
            rg_init(traitCollection.userInterfaceStyle == .dark ? 1 : 0,
                    UIAccessibility.isReduceMotionEnabled ? 1 : 0)
            rg_touch_feel(0)
            initialized = true
            if let saved { send(.restore, text: saved) }
            watchKeyboard()
            appear()
            resize()
            surround()
            // A link goes to its page, also when the app was somewhere else before.
            if saved != nil, !start.isEmpty { send(.route, text: start) }
            saved = nil
        } else if lookChanged {
            appear()
        }
        lookChanged = false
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
        touch(0, 5, .zero, 0)
        send(.blur)
        schedule()
    }

    func stop() {
        guard initialized else { return }
        pause()
        initialized = false
        rg_destroy()
        films.clear()
        files.clear()
        renderer.trim()
        cachedNodes.removeAll()
        nodeRevision = nil
        elementsRevision = nil
        elements.removeAll()
        ordered.removeAll()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        resize()
        surround()
    }

    // Where the application starts: the page of a link, or for a test a launch argument.
    private func begin(at route: String) {
        let bytes = Array(route.utf8)
        if !bytes.isEmpty, let to = rg_route(UInt32(bytes.count)) {
            bytes.withUnsafeBufferPointer { from in
                if let data = from.baseAddress { to.update(from: data, count: from.count) }
            }
        }
    }

    // Only a view with holes costs the blending of every pixel.
    private func showFilms() {
        films.frame = frame
        films.place(renderer.films)
        let whole = renderer.films.isEmpty
        guard whole != isOpaque else { return }
        DispatchQueue.main.async { [self] in
            isOpaque = whole
            setNeedsDisplay()
        }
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

    // Built when somebody asks: VoiceOver, Voice Control, a keyboard for the whole screen or a test.
    // Until then they cost nothing.
    override var accessibilityElements: [Any]? {
        get {
            guard initialized else { return nil }
            if elementsRevision != rg_access_revision() {
                updateElements(visibleNodes())
                elementsRevision = nodeRevision
            }
            return ordered
        }
        set {}
    }

    // Tells the one that listens that something came or went.
    private func announceElements() {
        guard UIAccessibility.isVoiceOverRunning || UIAccessibility.isSwitchControlRunning else { return }
        // What stands there from the start is no news.
        let now = Dictionary(visibleNodes().compactMap { n in n.news.map { (n.id, ($0, n.live)) } }, uniquingKeysWith: { $1 })
        if let said {
            for (id, (words, how)) in now where !words.isEmpty && said[id] != words {
                UIAccessibility.post(notification: .announcement, argument: NSAttributedString(
                    string: words, attributes: [.accessibilitySpeechQueueAnnouncement: how != "assertive"]))
            }
        }
        said = now.mapValues(\.0)
        let before = ordered.map(ObjectIdentifier.init)
        _ = accessibilityElements
        if before != ordered.map(ObjectIdentifier.init) { UIAccessibility.post(notification: .layoutChanged, argument: nil) }
    }

    // Two fingers drawn as a Z leave whatever is open.
    override func accessibilityPerformEscape() -> Bool {
        send(.back, a: 3)
    }

    // Three fingers move by most of a screen.
    override func accessibilityScroll(_ direction: UIAccessibilityScrollDirection) -> Bool {
        scrollPage(direction, at: CGPoint(x: bounds.midX, y: bounds.midY))
    }
    func scrollPage(_ direction: UIAccessibilityScrollDirection, at point: CGPoint) -> Bool {
        let by: CGVector
        switch direction {
        case .up, .previous: by = CGVector(dx: 0, dy: -0.8 * bounds.height)
        case .down, .next: by = CGVector(dx: 0, dy: 0.8 * bounds.height)
        case .right: by = CGVector(dx: 0.8 * bounds.width, dy: 0)
        case .left: by = CGVector(dx: -0.8 * bounds.width, dy: 0)
        @unknown default: return false
        }
        send(.beginScroll, point)
        let moved = send(.scroll, point, a: by.dx, b: by.dy)
        send(.endScroll, point)
        if moved { UIAccessibility.post(notification: .pageScrolled, argument: nil) }
        return moved
    }

    @objc private func motionChanged() {
        send(.reduceMotion, a: UIAccessibility.isReduceMotionEnabled ? 1 : 0)
    }

    @discardableResult
    func send(_ input: Input, _ point: CGPoint = .zero, a: CGFloat = 0, b: CGFloat = 0,
              mods: Int32 = 0, text: String? = nil) -> Bool {
        guard initialized else { return false }
        if input == .activate {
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

    func send(_ input: Input, _ number: UInt32, _ done: Bool, _ data: Data) {
        guard initialized, fill(ArraySlice(data)) else { return }
        receive(rg_event(input.rawValue, done ? 1 : 0, 0, Float(number), 0, 0))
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
        let moving = CACurrentMediaTime() <= movingUntil
        // While something only waits, such as a caret between two blinks, a timer looks after
        // it now and then: the processor and the screen rest in between.
        let slow = active && tick && !moving && flags & 32 != 0
        if later != nil, !slow {
            later?.invalidate()
            later = nil
            lastTime = nil
        }
        if slow || !active || !(tick || moving) {
            display?.invalidate()
            display = nil
            if !slow { lastTime = nil }
            else if later == nil {
                let timer = Timer(timeInterval: 0.08, repeats: false) { [weak self] _ in
                    guard let self else { return }
                    self.later = nil
                    let now = CACurrentMediaTime()
                    let dt = min(0.1, max(0, now - (self.lastTime ?? now)))
                    self.lastTime = now
                    self.send(.tick, a: dt * 1000)
                }
                timer.tolerance = 0.01
                RunLoop.main.add(timer, forMode: .common)
                later = timer
            }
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
        if CACurrentMediaTime() < movingUntil + 0.1 { surround() }
        if tick { send(.tick, a: dt * 1000) }
        else { schedule() }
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
        announceElements()
        if editing {
            editor.frame = CGRect(x: CGFloat(rg_caret(0)), y: CGFloat(rg_caret(1)),
                                  width: 2, height: max(1, CGFloat(rg_caret(2))))
            editor.adopt()
            if (!armedEditor || editorRequested) && active && !editor.isFirstResponder {
                editor.becomeFirstResponder()
            }
        } else if editor.isFirstResponder {
            becomeFirstResponder()
        }
        armedEditor = editing
        editorRequested = false
        fingers.follow()
    }

    override func draw(_ rect: CGRect) {
        guard initialized, let ctx = UIGraphicsGetCurrentContext() else { return }
        prepare()
        defer { showFilms() }
        if !renderer.draw(ctx, in: rect) {
            let message = "The app received an invalid drawing command."
            UIColor.systemBackground.setFill()
            ctx.fill(bounds)
            (message as NSString).draw(in: bounds, withAttributes: [.foregroundColor: UIColor.label])
        }
    }

    func updateElements(_ nodes: [Node]) {
        var next = [Int: Element]()
        ordered.removeAll(keepingCapacity: true)
        for node in nodes where !node.label.isEmpty && node.hush != true
            && (node.rect.intersects(bounds) || node.offscreenTab) {
            let element = elements[node.id] ?? Element(accessibilityContainer: self)
            element.update(node, owner: self)
            next[node.id] = element
            ordered.append(element)
        }
        elements = next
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

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        fingers.secondary = event?.buttonMask.contains(.secondary) == true
        fingers.pass(touches, 0)
    }
    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) { fingers.pass(touches, 1) }
    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) { fingers.pass(touches, 2) }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) { fingers.pass(touches, 3) }

    // Phases 0 down, 1 moved, 2 up, 3 taken away. The others are in mobile/ABI.md.
    func touch(_ finger: UInt32, _ phase: Int32, _ at: CGPoint, _ time: TimeInterval) {
        guard initialized else { return }
        let result = rg_touch(finger, phase, Float(at.x), Float(at.y), time * 1000)
        if result & 16 != 0 { publishCopy() }
        receive(result)
    }
    func haptic(_ kind: UInt32) { fingers.haptic(kind) }

    // Set by a tap, for the next frame that has a caret.
    func wantKeyboard() {
        editorRequested = true
        if flags & 8 != 0 {
            dirty = true
            setNeedsDisplay()
        }
    }
    func hideKeyboard() {
        if editor.isFirstResponder { becomeFirstResponder() }
    }
    var keyboardTop: CGFloat { keyboardLine.frame.minY }

    // The keyboard slides, and what is above it goes along. UIKit moves a line with it.
    func watchKeyboard() {
        guard let view = superview, keyboardLine.superview == nil else { return }
        keyboardLine.isUserInteractionEnabled = false
        keyboardLine.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(keyboardLine)
        keyboardLine.moved = { [weak self] in self?.surround() }
        NSLayoutConstraint.activate([
            keyboardLine.topAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor),
            keyboardLine.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            keyboardLine.widthAnchor.constraint(equalToConstant: 1),
            keyboardLine.heightAnchor.constraint(equalToConstant: 1)
        ])
        NotificationCenter.default.addObserver(forName: UIResponder.keyboardWillChangeFrameNotification, object: nil,
                                               queue: .main) { [weak self] note in
            let time = note.userInfo?[UIResponder.keyboardAnimationDurationUserInfoKey] as? Double ?? 0
            guard let self, let view = self.superview else { return }
            if let end = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect {
                self.keyboardThere = view.convert(end, from: nil).intersection(view.bounds).height > 0
            }
            self.movingUntil = CACurrentMediaTime() + time + 0.05
            self.schedule()
        }
    }

    private func surround() {
        guard initialized, let view = superview else { return }
        let moving = CACurrentMediaTime() < movingUntil
        let line = moving ? keyboardLine.layer.presentation()?.frame.minY ?? keyboardLine.frame.minY : keyboardLine.frame.minY
        let safe = view.safeAreaInsets
        // Without a keyboard the line rests near the lower edge, after a turn not always at the safe area.
        // Until it has its place there is no keyboard.
        let covered = !(keyboardThere || moving) || keyboardLine.frame.minY <= 0 ? 0 : max(0, view.bounds.maxY - line)
        let next = [safe.top, safe.right, safe.bottom, safe.left, covered > safe.bottom + 1 ? covered : 0].map { Float($0) }
        guard next != insets else { return }
        insets = next
        receive(rg_insets(next[0], next[1], next[2], next[3], next[4]))
    }

    private func appear() {
        let body = UIFontMetrics(forTextStyle: .body).scaledValue(for: 17, compatibleWith: traitCollection) / 17
        send(.appearance, CGPoint(x: traitCollection.accessibilityContrast == .high ? 1 : 0, y: 0),
             a: traitCollection.userInterfaceStyle == .dark ? 1 : 0, b: body)
    }
    override func traitCollectionDidChange(_ before: UITraitCollection?) {
        super.traitCollectionDidChange(before)
        guard initialized, before?.userInterfaceStyle != traitCollection.userInterfaceStyle
            || before?.preferredContentSizeCategory != traitCollection.preferredContentSizeCategory
            || before?.accessibilityContrast != traitCollection.accessibilityContrast else { return }
        // The system takes pictures of both looks when the app is left. Those are not the choice of a person.
        guard UIApplication.shared.applicationState != .background else {
            lookChanged = true
            return
        }
        appear()
    }
}
