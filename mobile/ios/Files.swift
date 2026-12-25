import PhotosUI
import UIKit
import UniformTypeIdentifiers

// Files that a person chose, and files that the application makes for them. All of them are copies
// in a temporary folder of this app, which Rust reads by itself.
final class Files: NSObject {
    typealias Answer = (Result<Data, Trouble>) -> Void
    struct Trouble: Error {
        let words: String
        init(_ words: String) { self.words = words }
    }

    private var files = [UInt32: URL]()
    private var places = [UInt32: Place]()
    private var last: UInt32 = 0
    private var chosen: (([URL]) -> Void)?
    // What the open picker returns is where a file went, not a file to take.
    private var exporting = false
    private let work = DispatchQueue(label: "org.rusty-gui.files", qos: .userInitiated)
    private static let folder = FileManager.default.temporaryDirectory.appendingPathComponent("rusty-gui-files")
    weak var surface: UIView?
    // Where the person touched last. On an iPad a menu points there.
    var touched = CGPoint.zero

    private struct Place {
        let url: URL
        let handle: FileHandle
        let ask: Bool
    }

    override init() {
        super.init()
        // What an earlier run left when it was stopped.
        let folder = Files.folder
        try? FileManager.default.removeItem(at: folder)
    }

    // Each file has a folder of its own, so that it keeps its name.
    private static func home() throws -> URL {
        let home = folder.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        return home
    }

    func url(_ id: UInt32) -> URL? { files[id] }

    private func add(_ url: URL) -> [String: Any]? {
        guard let about = try? url.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey]),
              about.isRegularFile == true else { return nil }
        last += 1
        files[last] = url
        return ["file": last, "name": url.lastPathComponent, "size": about.fileSize ?? 0, "path": url.path,
                "type": UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? ""]
    }
    private func rows(_ urls: [URL]) -> Data {
        (try? JSONSerialization.data(withJSONObject: urls.compactMap(add))) ?? Data("[]".utf8)
    }

    // MARK: Requests, with the numbers of mobile/ABI.md. An answer never comes before this returned.

    func choose(many: Bool, kinds: String, answer: @escaping Answer) {
        let types = kinds.split(separator: ",").compactMap { UTType(filenameExtension: String($0.drop { $0 == "." })) }
        took([])
        chosen = { [weak self] urls in
            guard let self else { return }
            answer(.success(rows(urls)))
        }
        // The names of other systems for a kind are not known here. Then anything may be chosen.
        let known = types.isEmpty ? [.item] : types
        let photos = types.isEmpty || types.contains { $0.conforms(to: .image) }
        let videos = types.isEmpty || types.contains { $0.conforms(to: .audiovisualContent) && !$0.conforms(to: .audio) }
        guard photos || videos else { return browse(known, many) }
        let menu = UIAlertController(title: nil, message: nil, preferredStyle: .actionSheet)
        menu.addAction(UIAlertAction(title: "Photo Library", style: .default) { [self] _ in
            var want = PHPickerConfiguration()
            want.selectionLimit = many ? 0 : 1
            want.filter = photos && videos ? .any(of: [.images, .videos]) : photos ? .images : .videos
            // Pictures in the format of Apple become JPEG, which everybody can read.
            want.preferredAssetRepresentationMode = .compatible
            let picker = PHPickerViewController(configuration: want)
            picker.delegate = self
            show(picker)
        })
        if photos, UIImagePickerController.isSourceTypeAvailable(.camera),
           Bundle.main.object(forInfoDictionaryKey: "NSCameraUsageDescription") != nil {
            menu.addAction(UIAlertAction(title: "Take Photo", style: .default) { [self] _ in
                let camera = UIImagePickerController()
                camera.sourceType = .camera
                camera.delegate = self
                show(camera)
            })
        }
        menu.addAction(UIAlertAction(title: "Choose Files", style: .default) { [self] _ in browse(known, many) })
        menu.addAction(UIAlertAction(title: "Cancel", style: .cancel) { [self] _ in took([]) })
        show(menu)
    }

    private func browse(_ types: [UTType], _ many: Bool) {
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: types, asCopy: true)
        picker.allowsMultipleSelection = many
        picker.delegate = self
        show(picker)
    }

    private func took(_ urls: [URL]) {
        exporting = false
        let done = chosen
        chosen = nil
        done?(urls)
    }

    func read(_ id: UInt32, at: UInt64, count: Int, answer: @escaping Answer) {
        guard let url = files[id] else { return answer(.failure(Trouble("The file is gone. Choose it again."))) }
        run(answer) {
            let file = try FileHandle(forReadingFrom: url)
            defer { try? file.close() }
            try file.seek(toOffset: at)
            return try file.read(upToCount: count) ?? Data()
        }
    }

    func forget(_ id: UInt32) {
        guard let url = files.removeValue(forKey: id) else { return }
        work.async { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
    }

    func save(_ name: String, ask: Bool, answer: @escaping Answer) {
        do {
            let safe = name.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-")
            let url = try Files.home().appendingPathComponent(safe.isEmpty || safe.hasPrefix(".") ? "download" + safe : safe)
            try Data().write(to: url)
            last += 1
            places[last] = Place(url: url, handle: try FileHandle(forWritingTo: url), ask: ask)
            answer(.success(Data(String(last).utf8)))
        } catch { answer(.failure(Files.trouble(error))) }
    }

    func write(_ id: UInt32, at: UInt64, _ data: Data, answer: @escaping Answer) {
        guard let place = places[id] else { return answer(.failure(Trouble("Stopped"))) }
        run(answer) {
            try place.handle.seek(toOffset: at)
            try place.handle.write(contentsOf: data)
            return Data()
        }
    }

    func finish(_ id: UInt32, keep: Bool, answer: @escaping Answer) {
        guard let place = places.removeValue(forKey: id) else { return answer(.failure(Trouble("Stopped"))) }
        run({ [weak self] closed in
            guard let self else { return }
            if case .failure = closed { return answer(closed) }
            if keep { return answer(.success(rows([place.url]))) }
            hand(place, answer)
        }) {
            try place.handle.close()
            return Data()
        }
    }

    // The sheet of the system: Files, Photos, AirDrop, or another app.
    private func hand(_ place: Place, _ answer: @escaping Answer) {
        let gone = { try? FileManager.default.removeItem(at: place.url.deletingLastPathComponent()) }
        if place.ask {
            let picker = UIDocumentPickerViewController(forExporting: [place.url], asCopy: true)
            picker.delegate = self
            took([])
            exporting = true
            chosen = { urls in
                _ = gone()
                answer(urls.isEmpty ? .failure(Trouble("The file was not saved.")) : .success(Data()))
            }
            show(picker)
        } else {
            let sheet = UIActivityViewController(activityItems: [place.url], applicationActivities: nil)
            sheet.completionWithItemsHandler = { _, done, _, error in
                _ = gone()
                if let error { answer(.failure(Files.trouble(error))) }
                else { answer(done ? .success(Data()) : .failure(Trouble("The file was not saved."))) }
            }
            show(sheet)
        }
    }

    func discard(_ id: UInt32) {
        guard let place = places.removeValue(forKey: id) else { return }
        work.async {
            try? place.handle.close()
            try? FileManager.default.removeItem(at: place.url.deletingLastPathComponent())
        }
    }

    func clear() {
        for id in Array(places.keys) { discard(id) }
        for id in Array(files.keys) { forget(id) }
        chosen = nil
    }

    private func run(_ answer: @escaping Answer, _ job: @escaping () throws -> Data) {
        work.async {
            let done = Result(catching: job).mapError(Files.trouble)
            DispatchQueue.main.async { answer(done) }
        }
    }
    private static func trouble(_ error: Error) -> Trouble {
        (error as? CocoaError)?.code == .fileWriteOutOfSpace
            ? Trouble("There is no room left on this device.") : Trouble(error.localizedDescription)
    }

    private func show(_ sheet: UIViewController) {
        guard let surface, var top = surface.window?.rootViewController else { return took([]) }
        while let next = top.presentedViewController, !next.isBeingDismissed { top = next }
        sheet.popoverPresentationController?.sourceView = surface
        sheet.popoverPresentationController?.sourceRect = CGRect(origin: touched, size: CGSize(width: 1, height: 1))
        if !(sheet is UIAlertController) { sheet.presentationController?.delegate = self }
        top.present(sheet, animated: true)
    }
}

extension Files: UIDocumentPickerDelegate, PHPickerViewControllerDelegate, UIAdaptivePresentationControllerDelegate,
                 UIImagePickerControllerDelegate, UINavigationControllerDelegate {
    // Swiped down.
    func presentationControllerDidDismiss(_ sheet: UIPresentationController) { took([]) }

    func documentPickerWasCancelled(_ picker: UIDocumentPickerViewController) { took([]) }
    func documentPicker(_ picker: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        if exporting { return took(urls) }
        // The copies lie together in an inbox. Each moves to a folder of its own.
        work.async {
            let moved = urls.compactMap { url -> URL? in
                guard let home = try? Files.home() else { return nil }
                let place = home.appendingPathComponent(url.lastPathComponent)
                do { try FileManager.default.moveItem(at: url, to: place) } catch { return nil }
                return place
            }
            DispatchQueue.main.async { [self] in took(moved) }
        }
    }

    func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        picker.dismiss(animated: true)
        let group = DispatchGroup()
        var all = [URL?](repeating: nil, count: results.count)
        for (i, one) in results.enumerated() {
            let kinds = one.itemProvider.registeredTypeIdentifiers.compactMap { UTType($0) }
            guard let kind = kinds.first(where: { $0.conforms(to: .audiovisualContent) || $0.conforms(to: .image) }) else { continue }
            group.enter()
            one.itemProvider.loadFileRepresentation(forTypeIdentifier: kind.identifier) { url, _ in
                // It is gone when this returns.
                var kept: URL?
                if let url, let place = try? Files.home().appendingPathComponent(url.lastPathComponent),
                   (try? FileManager.default.moveItem(at: url, to: place)) != nil { kept = place }
                DispatchQueue.main.async {
                    all[i] = kept
                    group.leave()
                }
            }
        }
        group.notify(queue: .main) { [self] in took(all.compactMap { $0 }) }
    }

    func imagePickerControllerDidCancel(_ camera: UIImagePickerController) {
        camera.dismiss(animated: true)
        took([])
    }
    func imagePickerController(_ camera: UIImagePickerController,
                               didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
        camera.dismiss(animated: true)
        let photo = info[.originalImage] as? UIImage
        work.async {
            var url: URL?
            if let jpeg = photo?.jpegData(compressionQuality: 0.9), let place = try? Files.home().appendingPathComponent("Photo.jpg"),
               (try? jpeg.write(to: place)) != nil { url = place }
            DispatchQueue.main.async { [self] in took([url].compactMap { $0 }) }
        }
    }
}
