import UIKit
import os

// What Rust asks of this app. The C functions carry no context, and one surface lives per thread.
private weak var surface: Surface?
private let woken = OSAllocatedUnfairLock(initialState: false)

extension Surface {
    // Before rg_init. The numbers are those of mobile/ABI.md.
    func connect() {
        surface = self
        rg_connect({ number, what, id, a, b, data, length in
            let bytes = data.map { Data(bytes: $0, count: Int(length)) } ?? Data()
            // Rust may not be entered again before this call has returned.
            DispatchQueue.main.async { surface?.request(number, what, id, a, b, bytes) }
        }, { id, what, value in
            surface?.films.act(id, what, value) ?? 0
        }, {
            // Any thread. Many wakes before the next turn of the screen are one.
            let first = woken.withLock { pending in
                defer { pending = true }
                return !pending
            }
            guard first else { return }
            DispatchQueue.main.async {
                woken.withLock { $0 = false }
                surface?.send(.wake)
            }
        })
    }

    private func request(_ number: UInt32, _ what: Int32, _ id: UInt32, _ a: Double, _ b: Double, _ data: Data) {
        let text = { String(decoding: data, as: UTF8.self) }
        let answer: Files.Answer = { [weak self] in self?.answer(number, $0) }
        switch what {
        case 1: files.choose(many: a != 0, kinds: text(), answer: answer)
        case 2: files.read(id, at: UInt64(a), count: Int(b), answer: answer)
        case 3: files.forget(id)
        case 4: files.save(text(), ask: b != 0, answer: answer)
        case 5: files.write(id, at: UInt64(a), data, answer: answer)
        case 6: files.finish(id, keep: b != 0, answer: answer)
        case 7: files.discard(id)
        case 8: DispatchQueue.main.asyncAfter(deadline: .now() + a / 1000) { answer(.success(Data())) }
        case 9:
            let place = text()
            let url = a != 0 ? files.url(UInt32(a)) : place.hasPrefix("/") ? URL(fileURLWithPath: place) : URL(string: place)
            films.open(id, url) { answer($0.map { .failure(Files.Trouble($0)) } ?? .success(Data())) }
        case 10: films.title(id, text())
        case 11: haptic(id)
        case 12: if let url = URL(string: text()) { UIApplication.shared.open(url) }
        case 13: (window?.rootViewController as? Controller)?.whole(film: id)
        default: answer(.failure(Files.Trouble("This app cannot do that.")))
        }
    }

    private func answer(_ number: UInt32, _ result: Result<Data, Files.Trouble>) {
        guard number != 0 else { return }
        switch result {
        case .success(let data): send(.answer, number, true, data)
        case .failure(let why): send(.answer, number, false, Data(why.words.utf8))
        }
    }
}
