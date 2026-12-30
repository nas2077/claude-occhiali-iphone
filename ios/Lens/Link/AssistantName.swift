import Foundation

/// What the assistant behind the relay is called, and the wake phrase that goes with it. The relay's
/// health route gives a name only when it is not Claude that answers.
struct AssistantName: Equatable, Sendable {
    static let nameKey = "assistantName"
    static let modelKey = "assistantModel"
    /// The wake phrase as it was last accepted by the relay (`WakePhrase`), and whether it was typed.
    static let phraseKey = "wakePhrase"
    static let typedKey = "wakePhraseTyped"

    static let claudePhrase = "Hey Claude"
    static let otherPhrase = "Hey Assistant"

    var name = "Claude"
    /// The model the relay asks, where it is not Claude: its maker's name is not given.
    var model = ""

    init(name: String = "Claude", model: String = "") {
        self.name = name
        self.model = model
    }

    init(_ health: RelayAddress.Health) {
        guard let given = health.assistant?.trimmingCharacters(in: .whitespacesAndNewlines), !given.isEmpty else { return }
        name = given
        model = health.model ?? ""
    }

    var isClaude: Bool { self == AssistantName() }

    /// The wake phrase before anyone has chosen one.
    var usualPhrase: String { isClaude ? Self.claudePhrase : Self.otherPhrase }

    /// Who gets the text, for the page that asks before listening.
    var provider: String {
        if isClaude { return "Claude, from Anthropic" }
        return model.isEmpty ? "it goes by the name \(name) there" : "the model there is \(model)"
    }

    // MARK: Kept on the phone

    static func saved(in defaults: UserDefaults = .standard) -> AssistantName {
        defaults.string(forKey: nameKey).map { AssistantName(name: $0, model: defaults.string(forKey: modelKey) ?? "") } ?? AssistantName()
    }

    func save(in defaults: UserDefaults = .standard) {
        if isClaude {
            for key in [Self.nameKey, Self.modelKey] { defaults.removeObject(forKey: key) }
        } else {
            defaults.set(name, forKey: Self.nameKey)
            defaults.set(model, forKey: Self.modelKey)
        }
    }

    /// The phrase to hold the relay to: one that was typed. Nil when none was, and the relay's own
    /// is taken: that follows the assistant's name. A phrase stored by an earlier Lens, which did not
    /// note who chose it, counts as typed unless it is one that comes by itself.
    static func typedPhrase(in defaults: UserDefaults = .standard) -> String? {
        guard let stored = defaults.string(forKey: phraseKey) else { return nil }
        return defaults.bool(forKey: typedKey) || ![claudePhrase, otherPhrase].contains(stored) ? stored : nil
    }

    static func keepPhrase(_ phrase: String, typed: Bool, in defaults: UserDefaults = .standard) {
        defaults.set(phrase, forKey: phraseKey)
        defaults.set(typed, forKey: typedKey)
    }

    /// The phrase to show: the one typed, else the last the relay gave, else the usual one.
    static func phrase(in defaults: UserDefaults = .standard) -> String {
        defaults.string(forKey: phraseKey) ?? saved(in: defaults).usualPhrase
    }
}
