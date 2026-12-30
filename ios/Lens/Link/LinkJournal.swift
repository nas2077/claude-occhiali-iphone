import Foundation

/// The last few times the link to the glasses ended, and why, as this phone saw it. The glasses'
/// own log says who hung up; this says what the phone thought had happened.
enum LinkJournal {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var lines: [String] = []

    nonisolated(unsafe) private static var changed = 0
    /// Hands the journal to the desktop; set by the app, absent in tests.
    nonisolated(unsafe) static var deliver: (@Sendable (String) async -> Void)?

    /// The file the journal is also written to, when the app asked for that.
    nonisolated(unsafe) private static var file: FileHandle?

    /// Keep the journal in this file as well, and take up what the last run of Lens left there:
    /// what happened before Lens was ended can then still be read.
    static func keep(at url: URL) {
        lock.lock()
        defer { lock.unlock() }
        let old = (try? String(contentsOf: url, encoding: .utf8))?.split(separator: "\n").suffix(200).map(String.init) ?? []
        lines = old + lines
        try? Data((lines.joined(separator: "\n") + "\n").utf8).write(to: url)
        file = try? FileHandle(forWritingTo: url)
        _ = try? file?.seekToEnd()
    }

    static func note(_ text: String) {
        let stamp = Date().formatted(.dateTime.hour().minute().second())
        lock.lock()
        lines.append("\(stamp) \(text)")
        try? file?.write(contentsOf: Data("\(stamp) \(text)\n".utf8))
        if lines.count > 300 { lines.removeFirst(lines.count - 300) }
        changed += 1
        let mine = changed
        lock.unlock()
        // A moment after the last line, the whole journal goes to the desktop, so that what went
        // wrong can be read there without anyone having to send it.
        guard let deliver else { return }
        Task {
            try? await Task.sleep(for: .seconds(2))
            let latest = lock.withLock { changed == mine }
            if latest { await deliver(recent(300)) }
        }
    }

    private static func recent(_ count: Int) -> String {
        lock.lock()
        defer { lock.unlock() }
        return lines.suffix(count).joined(separator: "\n")
    }
}
