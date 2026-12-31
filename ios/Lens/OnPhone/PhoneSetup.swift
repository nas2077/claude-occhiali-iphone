import Foundation

/// What the wearer has set for Lens without a relay, and the AI that comes of it. The keys are in the `KeyStore` and nowhere else.
final class PhoneSetup: @unchecked Sendable {
    struct Kept: Codable, Sendable, Equatable {
        /// Whether the wearer's own account at a provider is asked. Without it only the model on the phone is, and nothing is sent anywhere.
        var account = false
        var ai = AISettings()
        var cards = false
        var terms: [String]?
        /// What the wearer speaks.
        var language = "it-IT"
        /// Risponde il Claude di Anas, dalla sua porta (`ClaudeMio`). nil finché non è stato deciso.
        var mio: Bool?
        var limiti: Limiti?
    }

    static let key = "onPhoneSetup"

    let meter: UsageMeter
    let keys: any KeyStore
    let phone: (any OnPhoneModel)?
    /// Il conto ChatGPT, collegato o no.
    let conto: ContoChatGPT
    /// La conversazione con ChatGPT.
    let filo = Filo()
    private let defaults: UserDefaults
    private let transport: URLSessionConfiguration
    private let lock = NSLock()
    private var now: Kept
    /// Kept as long as the settings are the same: it remembers what its models turned out not to do.
    private var made: (ai: AISettings, client: ProviderClient)?

    init(defaults: UserDefaults = .standard, keys: any KeyStore = KeychainKeyStore(), meter: UsageMeter, phone: (any OnPhoneModel)?, transport: URLSessionConfiguration = AITransport.plain) {
        (self.defaults, self.keys, self.meter, self.phone, self.transport) = (defaults, keys, meter, phone, transport)
        // Le impostazioni si possono usare da ogni filo: lo dice la documentazione di Apple.
        nonisolated(unsafe) let suoi = defaults
        conto = ContoChatGPT(keys: keys, defaults: suoi, transport: transport)
        now = defaults.data(forKey: Self.key).flatMap { try? JSONDecoder().decode(Kept.self, from: $0) } ?? Kept()
    }

    var kept: Kept {
        get { lock.withLock { now } }
        set {
            lock.withLock {
                now = newValue
                defaults.set(try? JSONEncoder().encode(newValue), forKey: Self.key)
            }
        }
    }

    /// Whether there is a key for these settings. One that cannot be read just now, before the phone is first unlocked, is there.
    func hasKey(_ ai: AISettings) -> Bool {
        do { return try keys.key(ai.keyName) != nil } catch { return true }
    }

    /// The account is set up well enough to be asked.
    var usesAccount: Bool {
        let kept = kept
        return kept.account && kept.ai.problem == nil && (kept.ai.provider == .compatible || hasKey(kept.ai))
    }

    func client(_ ai: AISettings) -> ProviderClient {
        lock.withLock {
            if let made, made.ai == ai { return made.client }
            let client = ProviderClient(ai, keys: keys, meter: meter, transport: transport, conto: conto)
            made = (ai, client)
            return client
        }
    }

    func ai() -> PhoneFirst { PhoneFirst(phone: phone, account: usesAccount ? client(kept.ai) : nil) }

    /// What it is called: Claude only where Claude answers.
    var name: String {
        guard usesAccount else { return "Assistant" }
        return kept.ai.provider == .anthropic || kept.mio == true ? "Claude" : kept.ai.provider == .chatgpt ? "ChatGPT" : "Assistant"
    }

    /// Whether anything can answer at all.
    var answers: Bool { usesAccount || (phone != nil && phone?.missing == nil) }

    /// Where text goes, for the pages that ask before listening and in Settings.
    var goes: String {
        guard usesAccount else {
            return answers ? "Da nessuna parte: risponde il modello di Apple su questo iPhone." : "Ancora da nessuna parte: non c'è niente di configurato che possa rispondere."
        }
        if kept.mio == true { return "Al tuo Claude, col tuo abbonamento." }
        return switch kept.ai.provider {
        case .anthropic: "A Claude, di Anthropic, con la tua chiave."
        case .openai: "A OpenAI, con la tua chiave."
        case .gemini: "A Gemini, di Google, con la tua chiave."
        case .chatgpt: "A ChatGPT, di OpenAI, col tuo abbonamento."
        case .compatible: "Al tuo server IA, \(URL(string: kept.ai.base)?.host() ?? "")."
        }
    }

    /// I limiti scelti, con le domande di oggi già contate: chiederli conta una domanda.
    var limiti: Limiti {
        get { kept.limiti ?? Limiti() }
        set { kept.limiti = newValue }
    }

    func contaDomanda(_ adesso: Date = Date()) -> Limiti {
        var limiti = limiti
        limiti.conta(adesso)
        self.limiti = limiti
        return limiti
    }

    /// The settings as `PhoneMind` wants them. `phrase` is the one typed, or nil for the usual one.
    func mind(phrase: String?) -> PhoneMind.Settings {
        let kept = kept
        return .init(name: name, phrase: phrase ?? "Hey \(name)", cards: kept.cards && usesAccount, terms: kept.terms ?? [], language: kept.language)
    }
}
