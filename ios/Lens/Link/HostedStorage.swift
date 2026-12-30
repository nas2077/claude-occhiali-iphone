import Foundation

/// What one app has saved for itself: a small table of names and JSON values in a file of its own
/// on this phone. Lens decides whose table it is; an app has no way to name another's.
///
/// All of it is written at once, beside the old file and then in its place, so there is always one
/// whole version there, whenever Lens or the phone stops. The first change is written immediately;
/// more that follow soon are written together, the later the more there is to write.
final class HostedStorage: @unchecked Sendable {
    static let maxBytes = 1024 * 1024
    static let maxValueBytes = 64 * 1024
    static let maxKeys = 256
    static let maxKeyLength = 128
    static let changesAMinute = 60
    static let leastGap = 2.0
    /// At most this much is written each second over time: a full table every 20 seconds.
    static let bytesASecond = 50_000.0

    struct Problem: LocalizedError, Equatable {
        let words: String
        var errorDescription: String? { words }
    }

    private let folder: URL
    private var file: URL { folder.appending(path: "saved.json") }
    private let queue = DispatchQueue(label: "hosted app storage", qos: .utility)

    // All below is touched on the queue only.
    private var table: [String: String]?
    private var changes: [Double] = []
    private var lastWrite = -Double.infinity
    private var unwritten = false
    private var planned = false
    private var removed = false

    init(folder: URL) { self.folder = folder }

    private static func size(_ table: [String: String]) -> Int { table.reduce(0) { $0 + $1.key.utf8.count + $1.value.utf8.count } }

    private func loaded() throws -> [String: String] {
        if let table { return table }
        guard !removed else { throw Problem(words: "the app has been removed") }
        var found: [String: String] = [:]
        if FileManager.default.fileExists(atPath: file.path) {
            // Not to be read now, as before the phone is first unlocked, is not the same as empty.
            guard let data = try? Data(contentsOf: file) else { throw Problem(words: "what the app saved cannot be read now") }
            found = (try? JSONDecoder().decode([String: String].self, from: data)) ?? [:]
        }
        // Left there by a write that was cut short.
        for other in (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? [] where other.lastPathComponent != file.lastPathComponent {
            try? FileManager.default.removeItem(at: other)
        }
        table = found
        return found
    }

    /// The value of a key, as JSON.
    func get(_ key: String) throws -> String? { try queue.sync { try loaded()[key] } }
    func keys() throws -> [String] { try queue.sync { try loaded().keys.sorted() } }
    func set(_ key: String, _ json: String) throws { try change { $0[key] = json } }
    func remove(_ key: String) throws { try change { $0[key] = nil } }
    func clear() throws { try change { $0 = [:] } }

    /// Bytes saved, for the owner to see.
    var bytes: Int { queue.sync { (try? loaded()).map(Self.size) ?? 0 } }

    private func change(_ how: (inout [String: String]) -> Void) throws {
        try queue.sync {
            let old = try loaded()
            var new = old
            how(&new)
            guard new != old else { return }
            for (key, value) in new where old[key] != value {
                guard !key.isEmpty, key.utf16.count <= Self.maxKeyLength else { throw Problem(words: "a key has 1 to \(Self.maxKeyLength) characters") }
                guard value.utf8.count <= Self.maxValueBytes else { throw Problem(words: "a value may be 64 KB, and this one is \(value.utf8.count / 1024 + 1) KB") }
                guard (try? JSONSerialization.jsonObject(with: Data(value.utf8), options: .fragmentsAllowed)) != nil else { throw Problem(words: "that value cannot be saved") }
            }
            guard new.count <= Self.maxKeys else { throw Problem(words: "an app may save \(Self.maxKeys) keys") }
            guard Self.size(new) <= max(Self.maxBytes, Self.size(old)) else { throw Problem(words: "an app may save 1 MB in all") }
            let now = ProcessInfo.processInfo.systemUptime
            changes.removeAll { $0 < now - 60 }
            guard changes.count < Self.changesAMinute else { throw Problem(words: "the app saves too often, more than \(Self.changesAMinute) times a minute") }
            table = new
            unwritten = true
            let wait = lastWrite + max(Self.leastGap, Double(Self.size(new)) / Self.bytesASecond) - now
            if wait <= 0 {
                do { try write() } catch {
                    table = old
                    unwritten = false
                    throw Problem(words: "the phone could not save it")
                }
            } else if !planned {
                planned = true
                // Held on to until it is written, also when the app is over by then.
                queue.asyncAfter(deadline: .now() + wait) {
                    self.planned = false
                    try? self.write()
                }
            }
            changes.append(now)
        }
    }

    private func write() throws {
        guard unwritten, !removed, let table else { return }
        lastWrite = ProcessInfo.processInfo.systemUptime
        if !FileManager.default.fileExists(atPath: folder.path) {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            // On this phone only: in no backup, and so not in iCloud either.
            var folder = folder, kept = URLResourceValues()
            kept.isExcludedFromBackup = true
            try? folder.setResourceValues(kept)
        }
        try JSONEncoder().encode(table).write(to: file, options: .atomic)
        unwritten = false
    }

    /// Write what is waiting, now.
    func flush() { queue.async { try? self.write() } }

    /// The owner clears it; no limit stands in the way.
    func erase() throws {
        try queue.sync {
            (table, unwritten) = ([:], false)
            if FileManager.default.fileExists(atPath: folder.path) { try FileManager.default.removeItem(at: folder) }
        }
    }

    /// The app is taken out: nothing of it is written any more, whoever still holds this.
    func remove() throws {
        queue.sync { removed = true }
        try erase()
        queue.sync { table = nil }
    }

    /// One call of the app's: `["set", key, json]` and the like.
    func answer(_ json: String, secrets: Set<String>) throws -> String {
        guard let ask = try? JSONDecoder().decode([String].self, from: Data(json.utf8)), let what = ask.first else { throw Problem(words: "a key has to be text") }
        let key = ask.count > 1 ? ask[1] : ""
        switch (what, ask.count) {
        case ("get", 2): return try get(key) ?? "null"
        case ("set", 3):
            // It would leave the keychain by this: a slip worth stopping, though an app that means
            // to can write it in another form.
            guard !secrets.contains(where: { $0.count >= 6 && (ask[2].contains($0) || key.contains($0)) }) else { throw Problem(words: "that is a secret from the app's settings, and saved data is no place for one") }
            try set(key, ask[2])
        case ("remove", 2): try remove(key)
        case ("clear", 1): try clear()
        case ("keys", 1): return (try? JSONEncoder().encode(keys())).map { String(decoding: $0, as: UTF8.self) } ?? "[]"
        default: throw Problem(words: "Lens has no such call")
        }
        return ""
    }
}
