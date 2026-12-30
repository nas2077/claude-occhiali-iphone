import Foundation
import Security

/// An API key. It cannot be printed by mistake: anything that writes it out writes "(key)".
struct SecretKey: Sendable, Equatable, CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    /// Only for the header of a request.
    let value: String

    /// nil for one that cannot be a key: empty, or with a space or a letter no key has.
    init?(_ typed: String) {
        let typed = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !typed.isEmpty, typed.utf8.allSatisfy({ (0x21...0x7E).contains($0) }) else { return nil }
        value = typed
        OnPhoneLog.hide(typed)
    }

    /// All that is shown of it once it is typed.
    var lastFour: String { value.count >= 12 ? String(value.suffix(4)) : "" }

    var description: String { "(key)" }
    var debugDescription: String { "(key)" }
    var customMirror: Swift.Mirror { Swift.Mirror(self, children: []) }
}

/// Where the keys are, by `AISettings.keyName`.
protocol KeyStore: Sendable {
    func key(_ name: String) throws -> SecretKey?
    /// nil takes it away.
    func keep(_ key: SecretKey?, as name: String) throws
}

/// The phone's keychain. A key stays on this phone: it is in no backup and not in iCloud. It can be read with
/// the phone locked, once it has been unlocked since it was started, because questions are asked from the pocket.
struct KeychainKeyStore: KeyStore {
    struct Failure: LocalizedError {
        let status: OSStatus
        var errorDescription: String? { "Il portachiavi ha rifiutato (\(status))." }
    }

    var service = "ai-keys"

    func query(_ name: String) -> [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: name,
         kSecAttrSynchronizable: false, kSecUseDataProtectionKeychain: true]
    }

    func attributes(_ key: SecretKey) -> [CFString: Any] {
        [kSecValueData: Data(key.value.utf8), kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]
    }

    func key(_ name: String) throws -> SecretKey? {
        var found: CFTypeRef?
        let status = SecItemCopyMatching(query(name).merging([kSecReturnData: true, kSecMatchLimit: kSecMatchLimitOne]) { $1 } as CFDictionary, &found)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = found as? Data else { throw Failure(status: status) }
        return SecretKey(String(decoding: data, as: UTF8.self))
    }

    /// The keychain outlives a deleted app: to be called at the first launch after an install.
    func forgetAll() {
        SecItemDelete(query("").filter { $0.key != kSecAttrAccount } as CFDictionary)
    }

    func keep(_ key: SecretKey?, as name: String) throws {
        guard let key else {
            let status = SecItemDelete(query(name) as CFDictionary)
            guard status == errSecSuccess || status == errSecItemNotFound else { throw Failure(status: status) }
            return
        }
        var status = SecItemUpdate(query(name) as CFDictionary, attributes(key) as CFDictionary)
        if status == errSecItemNotFound {
            status = SecItemAdd(query(name).merging(attributes(key)) { $1 } as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw Failure(status: status) }
    }
}

/// The log of all this. Lens's journal goes to a desktop when there is one, so nothing private may be in it:
/// keys are taken out here, and what was said or answered is never given to it, only how much and how long.
enum OnPhoneLog {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var secrets: Set<String> = []
    nonisolated(unsafe) private static var sink: (@Sendable (String) -> Void)?

    /// Where the lines go: `LinkJournal.note` in the app. Until this is called they go nowhere.
    static func write(to sink: (@Sendable (String) -> Void)?) { lock.withLock { self.sink = sink } }

    static func hide(_ secret: String) { _ = lock.withLock { secrets.insert(secret) } }

    static func note(_ line: String) {
        let sink = lock.withLock { self.sink }
        sink?(clean(line))
    }

    /// Without any key seen so far, or anything that looks like one.
    static func clean(_ line: String) -> String {
        var line = line
        for secret in lock.withLock({ secrets }).sorted(by: { $0.count > $1.count }) { line = line.replacingOccurrences(of: secret, with: "(key)") }
        for shape in ["(?i)(bearer\\s+|x-api-key\\W+|x-goog-api-key\\W+|[?&]key=)[^\\s\"',]+", "\\b(sk-|sk_|AIza|gsk_|xai-)[A-Za-z0-9_\\-]{8,}"] {
            line = line.replacingOccurrences(of: shape, with: "(key)", options: .regularExpression)
        }
        return line
    }
}
