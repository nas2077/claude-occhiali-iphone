import Foundation
import Security

/// One thing an app asks its owner to fill in, as its manifest declares it. Lens draws the form
/// itself; nothing of the app's is run or shown for it.
struct HostedField: Sendable, Equatable, Identifiable {
    struct Option: Sendable, Equatable { var value: String, label: String }

    enum Kind: Sendable, Equatable {
        case text, secret, toggle, address
        case number(min: Double?, max: Double?, step: Double?)
        case choice([Option])
    }

    static let maxFields = 24
    static let maxLabel = 60
    static let maxHelp = 300
    static let maxOptions = 20
    static let maxText = 1000
    static let maxSecret = 4000

    var key: String
    var label: String
    var kind: Kind
    var help = ""
    var required = false
    var preset: HostedValue?
    var id: String { key }

    // MARK: Reading the manifest

    /// `settings` of a manifest. Anything not understood is a mistake, said in words when the app
    /// is put in, and never left out in silence.
    static func list(_ raw: Any?) throws -> [HostedField] {
        guard let raw else { return [] }
        guard let rows = raw as? [Any] else { throw problem("\"settings\" deve essere una lista") }
        guard rows.count <= maxFields else { throw problem("i campi sono \(rows.count), e il massimo è \(maxFields)") }
        var fields: [HostedField] = []
        for (at, row) in rows.enumerated() {
            guard let row = row as? [String: Any] else { throw problem("il campo \(at + 1) non è un oggetto") }
            let field = try one(row, "campo \(at + 1)")
            guard !fields.contains(where: { $0.key == field.key }) else { throw problem("due campi hanno la chiave \"\(field.key)\"") }
            fields.append(field)
        }
        return fields
    }

    private static func problem(_ words: String) -> HostedPackage.Problem { .init(words: "Le impostazioni dell'app non si possono usare: \(words).") }

    private static func one(_ row: [String: Any], _ place: String) throws -> HostedField {
        guard let key = row["key"] as? String, isKey(key) else {
            throw problem("\(place) ha bisogno di una chiave: una lettera minuscola, poi fino a 31 lettere, cifre o _")
        }
        let place = "\"\(key)\""
        func words(_ name: String, _ most: Int, in row: [String: Any], _ place: String) throws -> String {
            guard let value = row[name] else { return "" }
            guard let text = value as? String, text.count <= most, isPlain(text) else { throw problem("il campo \(name) di \(place) deve stare su una riga di al massimo \(most) caratteri") }
            return text.trimmingCharacters(in: .whitespaces)
        }
        func flag(_ name: String) throws -> Bool {
            guard let value = row[name] else { return false }
            guard let flag = Self.flag(value) else { throw problem("\(name) di \(place) deve essere true o false") }
            return flag
        }
        func number(_ name: String) throws -> Double? {
            guard let value = row[name] else { return nil }
            guard let number = Self.number(value) else { throw problem("\(name) di \(place) deve essere un numero") }
            return number
        }
        let label = try words("label", maxLabel, in: row, place)
        guard !label.isEmpty else { throw problem("\(place) ha bisogno di un'etichetta") }

        var known: Set<String> = ["key", "label", "kind", "help", "required", "default"]
        let kind: Kind
        switch row["kind"] as? String {
        case "text": kind = .text
        case "secret": kind = .secret
        case "switch": kind = .toggle
        case "address": kind = .address
        case "number":
            known.formUnion(["min", "max", "step"])
            let (min, max, step) = (try number("min"), try number("max"), try number("step"))
            if let min, let max, min >= max { throw problem("min di \(place) deve essere sotto il suo max") }
            if let step, step <= 0 { throw problem("step di \(place) deve essere maggiore di zero") }
            kind = .number(min: min, max: max, step: step)
        case "choice":
            known.insert("options")
            guard let rows = row["options"] as? [Any], (2...maxOptions).contains(rows.count) else { throw problem("\(place) ha bisogno di 2 a \(maxOptions) opzioni") }
            var options: [Option] = []
            for item in rows {
                let option: Option
                if let text = item as? String {
                    option = Option(value: text, label: text)
                } else if let item = item as? [String: Any], let value = item["value"] as? String, Set(item.keys).isSubset(of: ["value", "label"]) {
                    let label = try words("label", maxLabel, in: item, "un'opzione di \(place)")
                    option = Option(value: value, label: label.isEmpty ? value : label)
                } else { throw problem("un'opzione di \(place) non è né testo né { value, label }") }
                guard !option.value.isEmpty, option.value.count <= maxLabel, isPlain(option.value) else { throw problem("un'opzione di \(place) è vuota o troppo lunga") }
                guard !options.contains(where: { $0.value == option.value }) else { throw problem("due opzioni di \(place) sono uguali") }
                options.append(option)
            }
            kind = .choice(options)
        default: throw problem("il tipo di \(place) deve essere text, secret, number, switch, choice o address")
        }
        if let odd = row.keys.filter({ !known.contains($0) }).min() { throw problem("\(place) ha \"\(odd.prefix(30))\", che l'app non conosce") }

        var field = HostedField(key: key, label: label, kind: kind, help: try words("help", maxHelp, in: row, place), required: try flag("required"))
        if let raw = row["default"] {
            guard kind != .secret else { throw problem("\(place) è un segreto, e un segreto non ha un valore predefinito") }
            var value: HostedValue?
            switch kind {
            case .toggle: value = Self.flag(raw).map { .flag($0) }
            case .number: value = Self.number(raw).map { .number($0) }
            case .address: value = (raw as? String).flatMap { try? HostedHome.read($0) }.map { .text($0.origin) }
            default: value = (raw as? String).map { .text($0) }
            }
            guard let value, field.fits(value) else { throw problem("il valore predefinito di \(place) non va bene") }
            field.preset = value
        }
        return field
    }

    private static func isKey(_ key: String) -> Bool {
        (1...32).contains(key.utf8.count) && (97...122).contains(key.utf8.first!)
            && key.utf8.allSatisfy { (48...57).contains($0) || (65...90).contains($0) || (97...122).contains($0) || $0 == 95 }
    }

    fileprivate static func isPlain(_ text: String) -> Bool { !text.unicodeScalars.contains { $0.value < 32 || $0.value == 127 || $0.value == 0x2028 || $0.value == 0x2029 } }

    /// JSON's true and 1 look the same to Foundation unless one looks closely.
    private static func flag(_ raw: Any) -> Bool? {
        guard let raw = raw as? NSNumber, CFGetTypeID(raw) == CFBooleanGetTypeID() else { return nil }
        return raw.boolValue
    }

    private static func number(_ raw: Any) -> Double? {
        guard let raw = raw as? NSNumber, CFGetTypeID(raw) != CFBooleanGetTypeID(), raw.doubleValue.isFinite, abs(raw.doubleValue) <= 1e12 else { return nil }
        return raw.doubleValue
    }

    // MARK: What the owner fills in

    /// What was typed (or `true`, `false`, or an option's value) as a value; `nil` for nothing.
    func accept(_ typed: String) throws -> HostedValue? {
        func bad(_ words: String) -> HostedPackage.Problem { .init(words: words) }
        let typed = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        if typed.isEmpty { return nil }
        switch kind {
        case .text:
            guard typed.count <= Self.maxText else { throw bad("Al massimo \(Self.maxText) caratteri.") }
            guard Self.isPlain(typed) else { throw bad("Solo una riga di testo.") }
            return .text(typed)
        case .secret:
            guard typed.count <= Self.maxSecret else { throw bad("Al massimo \(Self.maxSecret) caratteri.") }
            guard Self.isPlain(typed) else { throw bad("Solo una riga di testo.") }
            return .secret(typed)
        case .toggle: return .flag(typed == "true")
        case .address: return .text(try HostedHome.read(typed).origin)
        case .choice(let options):
            guard options.contains(where: { $0.value == typed }) else { throw bad("Scegli una delle opzioni.") }
            return .text(typed)
        case .number(let min, let max, let step):
            guard var number = Double(typed.replacingOccurrences(of: ",", with: ".")), number.isFinite, abs(number) <= 1e12 else { throw bad("Scrivi un numero.") }
            if let min, number < min { throw bad("Almeno \(HostedValue.words(min)).") }
            if let max, number > max { throw bad("Al massimo \(HostedValue.words(max)).") }
            if let step {
                let base = min ?? 0
                number = base + ((number - base) / step).rounded() * step
                if let max, number > max { number -= step }
                // 0.1 three times is not quite 0.3.
                number = Double(String(format: "%.9f", number)) ?? number
            }
            return .number(number)
        }
    }

    /// A whole form as it was typed, by key: what to keep, and what is wrong with the rest. A
    /// needed field may stay empty; the app and its page then say so.
    static func accept(_ typed: [String: String], _ fields: [HostedField]) -> (values: [String: HostedValue], wrong: [String: String]) {
        var values: [String: HostedValue] = [:], wrong: [String: String] = [:]
        for field in fields {
            do { values[field.key] = try field.accept(typed[field.key] ?? "") } catch { wrong[field.key] = error.localizedDescription }
        }
        return (values, wrong)
    }

    /// Whether a value kept earlier is still one this field may have.
    func fits(_ value: HostedValue) -> Bool {
        switch (kind, value) {
        case (.toggle, .flag): true
        case (.secret, .secret(let text)): !text.isEmpty && text.count <= Self.maxSecret && Self.isPlain(text)
        case (.text, .text(let text)): text.count <= Self.maxText && Self.isPlain(text)
        case (.address, .text(let text)): (try? HostedHome.read(text))?.origin == text
        case (.choice(let options), .text(let text)): options.contains { $0.value == text }
        case (.number(let min, let max, _), .number(let number)): number >= min ?? -.infinity && number <= max ?? .infinity
        default: false
        }
    }
}

/// What a field holds. A secret cannot be printed or encoded by mistake.
enum HostedValue: Sendable, Equatable, Codable, CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    case text(String), number(Double), flag(Bool), secret(String)

    init(from decoder: any Decoder) throws {
        let box = try decoder.singleValueContainer()
        if let flag = try? box.decode(Bool.self) { self = .flag(flag) } else if let number = try? box.decode(Double.self) { self = .number(number) } else { self = .text(try box.decode(String.self)) }
    }

    func encode(to encoder: any Encoder) throws {
        var box = encoder.singleValueContainer()
        switch self {
        case .text(let text): try box.encode(text)
        case .number(let number): try box.encode(number)
        case .flag(let flag): try box.encode(flag)
        case .secret: throw EncodingError.invalidValue("(secret)", .init(codingPath: encoder.codingPath, debugDescription: "un segreto si tiene solo nel portachiavi"))
        }
    }

    static func words(_ number: Double) -> String { number == number.rounded() && abs(number) < 1e15 ? String(Int(number)) : String(number) }

    /// As it stands in the form.
    var typed: String {
        switch self {
        case .text(let text), .secret(let text): text
        case .number(let number): Self.words(number)
        case .flag(let flag): flag ? "true" : "false"
        }
    }

    fileprivate var plain: Any {
        switch self {
        case .text(let text), .secret(let text): text
        case .number(let number): number
        case .flag(let flag): flag
        }
    }

    var description: String { if case .secret = self { "(secret)" } else { typed } }
    var debugDescription: String { description }
    var customMirror: Swift.Mirror { Swift.Mirror(self, children: []) }
}

/// What one app is handed: its values, and what still has to be filled in.
struct HostedSettings: Sendable, Equatable {
    private(set) var values: [String: HostedValue] = [:]
    /// Labels of required fields with nothing in them.
    private(set) var missing: [String] = []
    /// The addresses in its `address` fields.
    private(set) var homes: Set<HostedHome> = []

    init() {}

    init(_ fields: [HostedField], kept: [String: HostedValue]) {
        for field in fields {
            guard let value = kept[field.key].flatMap({ field.fits($0) ? $0 : nil }) ?? field.preset else {
                if field.kind == .toggle { values[field.key] = .flag(false) } else if field.required { missing.append(field.label) }
                continue
            }
            values[field.key] = value
            if field.kind == .address, let home = try? HostedHome.read(value.typed) { homes.insert(home) }
        }
    }

    var secrets: Set<String> { Set(values.values.compactMap { if case .secret(let text) = $0 { text } else { nil } }) }
    var holdsSecret: Bool { !secrets.isEmpty }

    /// As the form shows them.
    var typed: [String: String] { values.mapValues(\.typed) }

    /// For the app alone: secrets are in it.
    var forApp: [String: Any] { ["values": values.mapValues(\.plain), "missing": missing] }
}

/// What the owner allowed one app. It belongs to the very file it was given for: another file
/// under the same name starts with nothing.
struct HostedAllowed: Codable, Equatable {
    var file: String
    var hosts: Set<String> = []
    var calendar = false
    /// Addresses on the home network, and for one whose certificate the phone does not know, the
    /// fingerprint the owner agreed to. Empty text: none.
    var home: [String: String] = [:]

    init(file: String) { self.file = file }

    init(from decoder: any Decoder) throws {
        let box = try decoder.container(keyedBy: CodingKeys.self)
        file = try box.decode(String.self, forKey: .file)
        hosts = try box.decode(Set<String>.self, forKey: .hosts)
        calendar = try box.decode(Bool.self, forKey: .calendar)
        // Lens before 29 December 2026 did not write this.
        home = try box.decodeIfPresent([String: String].self, forKey: .home) ?? [:]
    }

    /// Leave belongs to an address, not to the field it was typed in: with another address there,
    /// it is gone.
    mutating func keepOnly(_ named: Set<HostedHome>) {
        let origins = Set(named.map(\.origin))
        home = home.filter { origins.contains($0.key) }
    }
}

// MARK: Keeping

/// Where secrets are kept.
protocol HostedVault {
    func read(_ name: String) throws -> String?
    /// `nil` takes it away.
    func write(_ secret: String?, _ name: String) throws
    func names() throws -> [String]
}

/// The phone's keychain: on this phone only, in no backup and not in iCloud. It can be read with
/// the phone locked, once it has been unlocked since it was started, because apps for the glasses
/// run from the pocket.
struct HostedKeychain: HostedVault {
    struct Failure: LocalizedError {
        let status: OSStatus
        var errorDescription: String? { "Il portachiavi ha rifiutato (\(status))." }
    }

    var service = "hosted-apps"

    private var all: [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrSynchronizable: false, kSecUseDataProtectionKeychain: true]
    }

    private func one(_ name: String) -> [CFString: Any] { all.merging([kSecAttrAccount: name]) { $1 } }

    func read(_ name: String) throws -> String? {
        var found: CFTypeRef?
        let status = SecItemCopyMatching(one(name).merging([kSecReturnData: true, kSecMatchLimit: kSecMatchLimitOne]) { $1 } as CFDictionary, &found)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = found as? Data else { throw Failure(status: status) }
        return String(decoding: data, as: UTF8.self)
    }

    func write(_ secret: String?, _ name: String) throws {
        guard let secret else {
            let status = SecItemDelete(one(name) as CFDictionary)
            guard status == errSecSuccess || status == errSecItemNotFound else { throw Failure(status: status) }
            return
        }
        let value: [CFString: Any] = [kSecValueData: Data(secret.utf8), kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]
        var status = SecItemUpdate(one(name) as CFDictionary, value as CFDictionary)
        if status == errSecItemNotFound { status = SecItemAdd(one(name).merging(value) { $1 } as CFDictionary, nil) }
        guard status == errSecSuccess else { throw Failure(status: status) }
    }

    func names() throws -> [String] {
        var found: CFTypeRef?
        let status = SecItemCopyMatching(all.merging([kSecReturnAttributes: true, kSecMatchLimit: kSecMatchLimitAll]) { $1 } as CFDictionary, &found)
        if status == errSecItemNotFound { return [] }
        guard status == errSecSuccess, let rows = found as? [[CFString: Any]] else { throw Failure(status: status) }
        return rows.compactMap { $0[kSecAttrAccount] as? String }
    }
}

/// What the owner filled in, by app: secrets in the vault, all else among Lens's own settings.
struct HostedValues {
    static let key = "hostedAppsSettings"
    let defaults: UserDefaults
    let vault: any HostedVault

    /// No package name has a space in it, so one app's names never begin like another's.
    private func name(_ app: String, _ key: String) -> String { app + " " + key }

    private var kept: [String: [String: HostedValue]] {
        get { defaults.data(forKey: Self.key).flatMap { try? JSONDecoder().decode([String: [String: HostedValue]].self, from: $0) } ?? [:] }
        nonmutating set { if newValue.isEmpty { defaults.removeObject(forKey: Self.key) } else if let data = try? JSONEncoder().encode(newValue) { defaults.set(data, forKey: Self.key) } }
    }

    func settings(_ app: String, _ fields: [HostedField]) -> HostedSettings {
        var values = kept[app] ?? [:]
        for field in fields where field.kind == .secret { values[field.key] = (try? vault.read(name(app, field.key))).flatMap { $0 }.map { .secret($0) } }
        return HostedSettings(fields, kept: values)
    }

    func keep(_ values: [String: HostedValue], app: String, _ fields: [HostedField]) throws {
        var plain: [String: HostedValue] = [:]
        for field in fields {
            if field.kind == .secret {
                try vault.write(values[field.key]?.typed, name(app, field.key))
            } else { plain[field.key] = values[field.key] }
        }
        var all = kept
        all[app] = plain.isEmpty ? nil : plain
        kept = all
    }

    /// Another file has come under the same name. What does not fit it goes, and the secrets too,
    /// unless it is known to be from the same maker: they were not typed for this file.
    func replaced(_ app: String, _ fields: [HostedField], sameMaker: Bool) throws {
        let wanted = Dictionary(uniqueKeysWithValues: fields.map { ($0.key, $0) })
        var all = kept
        all[app] = all[app]?.filter { wanted[$0.key]?.fits($0.value) == true }
        kept = all
        for item in try vault.names() where item.hasPrefix(name(app, "")) {
            if !sameMaker || wanted[String(item.dropFirst(app.count + 1))]?.kind != .secret { try vault.write(nil, item) }
        }
    }

    func remove(_ app: String) throws {
        var all = kept
        all[app] = nil
        kept = all
        for item in try vault.names() where item.hasPrefix(name(app, "")) { try vault.write(nil, item) }
    }

    /// The keychain outlives a deleted Lens: take out what belongs to no app that is here.
    func keepOnly(_ apps: Set<String>) {
        kept = kept.filter { apps.contains($0.key) }
        for item in (try? vault.names()) ?? [] where !apps.contains(String(item.prefix { $0 != " " })) { try? vault.write(nil, item) }
    }
}
