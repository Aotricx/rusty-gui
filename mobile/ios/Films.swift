import AVFoundation
import MediaPlayer
import UIKit

// The films and sounds of one surface. Rust draws the controls and says where a picture belongs.
// The picture itself lies on a layer under the surface, which has a hole there, so a film needs no
// frame of the scene and no copy of its pixels.
final class Films: UIView {
    private var all = [UInt32: Film]()
    // The one that the lock screen and the headphones control: whatever was played last.
    private weak var current: Film?
    private var steered = false
    private let session = DispatchQueue(label: "org.rusty-gui.audio-session")
    private var sound = Sound.off
    private enum Sound { case off, quiet, loud }
    // Something of a film changed by itself.
    var changed: () -> Void = {}
    var isEmpty: Bool { all.isEmpty }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        accessibilityElementsHidden = true
        let center = NotificationCenter.default
        let audio = AVAudioSession.sharedInstance()
        center.addObserver(self, selector: #selector(interrupted), name: AVAudioSession.interruptionNotification, object: audio)
        center.addObserver(self, selector: #selector(rerouted), name: AVAudioSession.routeChangeNotification, object: audio)
        center.addObserver(self, selector: #selector(reset), name: AVAudioSession.mediaServicesWereResetNotification, object: audio)
        center.addObserver(self, selector: #selector(hidden), name: UIApplication.didEnterBackgroundNotification, object: nil)
        center.addObserver(self, selector: #selector(visible), name: UIApplication.willEnterForegroundNotification, object: nil)
    }
    required init?(coder: NSCoder) { nil }

    // `done` gets nil when it is ready to play, or what went wrong in words for a person.
    func open(_ id: UInt32, _ url: URL?, done: @escaping (String?) -> Void) {
        guard let url else { return done("The file is gone. Choose it again.") }
        let film = Film(url: url, owner: self, done: done)
        all[id] = film
        layer.addSublayer(film.layer)
        film.load()
    }

    func title(_ id: UInt32, _ title: String) {
        guard let film = all[id] else { return }
        film.title = title
        if film === current { publish() }
    }

    // The numbers are those of mobile/ABI.md. Runs inside Rust, so it calls nothing back.
    func act(_ id: UInt32, _ what: Int32, _ value: Double) -> Double {
        // A film that could not even begin to open has failed.
        guard let film = all[id] else { return what == 10 ? 16 : 0 }
        switch what {
        case 1: play(film)
        case 2: pause(film)
        case 3: film.seek(value)
        case 4:
            film.volume = Float(value)
            film.player.isMuted = value == 0
            if film.wanted { settle() }
        case 5:
            film.player.defaultRate = Float(value)
            if film.player.rate != 0 { film.player.rate = Float(value) }
        case 6: close(id)
        case 10: return Double(film.flags)
        case 11: return film.at
        case 12: return film.length ?? -1
        case 13: return film.size.width
        case 14: return film.size.height
        // Its picture moves on its own layer. The scene stays as it is.
        case 15: return 1
        default: break
        }
        return 0
    }

    func close(_ id: UInt32) {
        guard let film = all.removeValue(forKey: id) else { return }
        film.close()
        if film === current {
            current = nil
            publish()
        }
        settle()
    }

    func clear() {
        for id in Array(all.keys) { close(id) }
    }

    // Puts each picture where the frame that was just drawn has its hole.
    func place(_ shown: [UInt32: CGRect]) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for (id, film) in all {
            film.layer.isHidden = shown[id] == nil
            if let rect = shown[id], film.layer.frame != rect { film.layer.frame = rect }
        }
        CATransaction.commit()
    }

    private func play(_ film: Film) {
        current = film
        film.play(after: settleFor(film))
        steer()
        publish()
    }

    private func pause(_ film: Film) {
        film.pause()
        publish()
    }

    // A film without sound leaves the music of another app alone. One with sound stops it, and
    // gives the sound back when nothing plays any more.
    private func settleFor(_ film: Film?) -> Bool {
        let running = all.values.filter { $0.wanted || $0 === film }
        let next: Sound = running.isEmpty ? .off : running.contains { !$0.player.isMuted } ? .loud : .quiet
        guard next != sound else { return false }
        sound = next
        session.async {
            let audio = AVAudioSession.sharedInstance()
            switch next {
            case .off: try? audio.setActive(false, options: .notifyOthersOnDeactivation)
            case .quiet: try? audio.setCategory(.playback, options: .mixWithOthers)
            case .loud:
                try? audio.setCategory(.playback, mode: .default)
                try? audio.setActive(true)
            }
        }
        return next != .off
    }
    private func settle() { _ = settleFor(nil) }

    // A film calls this from the main thread after any change of its state.
    fileprivate func note(_ film: Film) {
        if film === current { publish() }
        changed()
    }
    // After the session is ready. Waiting for it here would stop the screen for a moment.
    fileprivate func soon(_ work: @escaping () -> Void) {
        session.async { DispatchQueue.main.async(execute: work) }
    }

    @objc private func interrupted(_ note: Notification) {
        let info = note.userInfo
        let raw = info?[AVAudioSessionInterruptionTypeKey] as? UInt ?? 0
        let options = AVAudioSession.InterruptionOptions(rawValue: info?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
        DispatchQueue.main.async { [self] in
            if raw == AVAudioSession.InterruptionType.began.rawValue {
                // A call or an alarm. The system has taken the session.
                // It may have stopped the player before it says so.
                for film in all.values where film.wanted || film.halted > CACurrentMediaTime() - 1 {
                    film.pause()
                    film.held = true
                }
                sound = .off
            } else {
                for film in all.values where film.held {
                    film.held = false
                    if options.contains(.shouldResume) { play(film) }
                }
            }
            publish()
            changed()
        }
    }

    // Headphones came out. Nobody wants the sound to go on through the speaker.
    @objc private func rerouted(_ note: Notification) {
        guard note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
                == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue else { return }
        DispatchQueue.main.async { [self] in
            for film in all.values where film.wanted && !film.player.isMuted { film.pause() }
            publish()
            changed()
        }
    }

    // The system's player crashed. Everything that belongs to it has to be made again.
    @objc private func reset() {
        DispatchQueue.main.async { [self] in
            sound = .off
            for film in all.values { film.load() }
            changed()
        }
    }

    // Sound goes on behind a locked screen if the app declares it. A film waits for the person, but
    // the buttons of the lock screen can still play its sound.
    @objc private func hidden() {
        for film in all.values {
            if film.pictured || !Films.background { film.pause() }
            film.layer.player = nil
        }
        publish()
        settle()
        changed()
    }
    @objc private func visible() {
        for film in all.values { film.layer.player = film.player }
    }
    private static let background =
        (Bundle.main.object(forInfoDictionaryKey: "UIBackgroundModes") as? [String])?.contains("audio") == true

    // The lock screen, Control Center, headphones and the watch.
    private func steer() {
        guard !steered else { return }
        steered = true
        let center = MPRemoteCommandCenter.shared()
        func on(_ command: MPRemoteCommand, _ act: @escaping (Films, Film, MPRemoteCommandEvent) -> Void) {
            command.addTarget { [weak self] event in
                guard let self, let film = current else { return .noActionableNowPlayingItem }
                act(self, film, event)
                changed()
                return .success
            }
        }
        on(center.playCommand) { me, film, _ in me.play(film) }
        on(center.pauseCommand) { me, film, _ in me.pause(film) }
        on(center.togglePlayPauseCommand) { me, film, _ in film.wanted ? me.pause(film) : me.play(film) }
        on(center.changePlaybackPositionCommand) { me, film, event in
            if let event = event as? MPChangePlaybackPositionCommandEvent { film.seek(event.positionTime) }
            me.publish()
        }
        for (command, by) in [(center.skipForwardCommand, 10.0), (center.skipBackwardCommand, -10.0)] {
            command.preferredIntervals = [10]
            on(command) { me, film, _ in
                film.seek(max(0, min(film.length ?? .infinity, film.at + by)))
                me.publish()
            }
        }
    }

    #if SMOKE
    // What the system does to a player when a call comes in.
    func halt(_ id: UInt32) { all[id]?.player.pause() }
    #endif

    private func publish() {
        let center = MPNowPlayingInfoCenter.default()
        guard let film = current, !film.player.isMuted, film.ready else {
            if center.nowPlayingInfo != nil { center.nowPlayingInfo = nil }
            return
        }
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: film.title,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: film.at,
            MPNowPlayingInfoPropertyDefaultPlaybackRate: 1.0,
            MPNowPlayingInfoPropertyPlaybackRate: film.wanted ? Double(film.player.defaultRate) : 0,
            MPNowPlayingInfoPropertyMediaType: (film.pictured ? MPNowPlayingInfoMediaType.video : .audio).rawValue
        ]
        if let length = film.length { info[MPMediaItemPropertyPlaybackDuration] = length }
        center.nowPlayingInfo = info
    }
}

private final class Film {
    private(set) var player = AVPlayer()
    let layer = AVPlayerLayer()
    var title = ""
    // Whether it should run. The player itself may still wait for data.
    private(set) var wanted = false
    // A call stopped it.
    var held = false
    // When the system stopped the player, and nobody else.
    private(set) var halted = -CFTimeInterval.infinity
    var volume: Float = 1 { didSet { player.volume = Film.silent ? 0 : volume } }
    #if targetEnvironment(simulator)
    // A simulator plays on the speakers of the Mac. `-silent YES` tests without disturbing anyone.
    private static let silent = UserDefaults.standard.bool(forKey: "silent")
    #else
    private static let silent = false
    #endif
    private(set) var ready = false
    private var failed = false
    private var ended = false
    private var closed = false
    // Only the last of many wishes during a drag is worth a seek of its own.
    private var target: Double?
    private var seeking = false
    private let url: URL
    private weak var owner: Films?
    private var done: ((String?) -> Void)?
    private var watched: [NSKeyValueObservation] = []
    private var end: NSObjectProtocol?

    init(url: URL, owner: Films, done: @escaping (String?) -> Void) {
        self.url = url
        self.owner = owner
        self.done = done
        layer.videoGravity = .resize
        layer.isHidden = true
    }

    func load() {
        let at = self.at, volume = self.volume, muted = player.isMuted, rate = player.defaultRate
        forget()
        ready = false
        failed = false
        ended = false
        wanted = false
        let item = AVPlayerItem(asset: AVURLAsset(url: url, options: [AVURLAssetPreferPreciseDurationAndTimingKey: url.isFileURL]))
        item.audioTimePitchAlgorithm = .timeDomain
        player = AVPlayer(playerItem: item)
        self.volume = volume
        player.isMuted = muted
        player.defaultRate = rate
        player.actionAtItemEnd = .pause
        layer.player = player
        if at > 0 { seek(at) }
        watched = [
            item.observe(\.status) { [weak self] _, _ in self?.later { $0.opened() } },
            item.observe(\.presentationSize) { [weak self] _, _ in self?.later { $0.tell() } },
            item.observe(\.duration) { [weak self] _, _ in self?.later { $0.tell() } },
            player.observe(\.timeControlStatus) { [weak self] _, _ in self?.later { $0.turned() } }
        ]
        end = NotificationCenter.default.addObserver(forName: AVPlayerItem.didPlayToEndTimeNotification,
                                                     object: item, queue: .main) { [weak self] _ in
            self?.ended = true
            self?.wanted = false
            self?.tell()
        }
    }

    // Rust may be in the middle of a call. Its turn ends first.
    private func later(_ work: @escaping (Film) -> Void) {
        DispatchQueue.main.async { [weak self] in
            if let self, !closed { work(self) }
        }
    }
    private func tell() { owner?.note(self) }

    private func opened() {
        switch player.currentItem?.status {
        case .readyToPlay:
            ready = true
            finish(nil)
        case .failed:
            failed = true
            wanted = false
            let error = player.currentItem?.error as NSError?
            // Without a connection the words of the system help more than ours.
            finish(error?.domain == NSURLErrorDomain ? error?.localizedDescription ?? "" : "This device cannot play the file.")
        default: return
        }
        tell()
    }
    private func finish(_ why: String?) {
        done?(why)
        done = nil
    }
    // The system stops a player too, for example when another app takes the sound.
    private func turned() {
        if ready, wanted, player.timeControlStatus == .paused, player.rate == 0, !starting {
            wanted = false
            if !ended { halted = CACurrentMediaTime() }
        }
        tell()
    }
    private var starting = false

    func play(after session: Bool) {
        held = false
        wanted = true
        if ended { seek(0) }
        guard session else { player.play(); return }
        starting = true
        owner?.soon { [weak self] in
            guard let self, !closed else { return }
            starting = false
            if wanted { player.play() }
        }
    }
    func pause() {
        held = false
        halted = -.infinity
        wanted = false
        player.pause()
    }

    func seek(_ to: Double) {
        ended = false
        target = to
        chase()
    }
    private func chase() {
        guard !seeking, let to = target else { return }
        seeking = true
        player.seek(to: CMTime(seconds: to, preferredTimescale: 60_000), toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] _ in
            self?.later {
                $0.seeking = false
                if $0.target == to { $0.target = nil } else { $0.chase() }
                $0.tell()
            }
        }
    }

    var flags: Int {
        if failed { return 16 }
        if !ready { return 0 }
        let waits = target != nil || (wanted && player.timeControlStatus != .playing)
        return 1 + (wanted ? 2 : 0) + (waits ? 4 : 0) + (ended ? 8 : 0)
    }
    var at: Double {
        if let target { return target }
        let now = player.currentTime().seconds
        return now.isFinite ? max(0, now) : 0
    }
    var length: Double? {
        let all = player.currentItem?.duration.seconds ?? .nan
        return all.isFinite && all > 0 ? all : nil
    }
    var size: CGSize { player.currentItem?.presentationSize ?? .zero }
    var pictured: Bool { size.width > 0 }

    private func forget() {
        watched.forEach { $0.invalidate() }
        watched = []
        if let end { NotificationCenter.default.removeObserver(end) }
        end = nil
        layer.player = nil
        player.replaceCurrentItem(with: nil)
    }
    func close() {
        closed = true
        wanted = false
        player.pause()
        forget()
        layer.removeFromSuperlayer()
        finish("Stopped")
    }
}
