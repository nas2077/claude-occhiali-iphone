import Foundation

/// Which model is asked, from where: everything but the key, which is in the `KeyStore`. The figures and
/// the rules are the relay's (relay/llm-config.mjs).
struct AISettings: Codable, Sendable, Equatable {
    enum Provider: String, Codable, Sendable, CaseIterable {
        case anthropic, openai, gemini
        /// Any server that speaks OpenAI's Chat Completions: Ollama, LM Studio, llama.cpp, many hosted ones.
        case compatible
        /// ChatGPT col conto di Anas: si entra col suo abbonamento (`ContoChatGPT`), senza chiavi.
        case chatgpt

        var label: String {
            switch self {
            case .anthropic: "Claude"
            case .openai: "OpenAI"
            case .gemini: "Gemini"
            case .compatible: "Il server IA"
            case .chatgpt: "ChatGPT"
            }
        }
    }

    var provider = Provider.anthropic
    /// The names the provider gives its models. Claude's are known; the others need at least `smart`.
    var models: [String: String] = [:]
    /// Only for `compatible`: "http://192.168.1.20:11434/v1".
    var baseURL = ""
    /// Whether the web may be searched. Claude always can, `compatible` never; the others when it is switched on.
    var search = false
    /// The provider's word for the least thinking, for quick questions. Empty for the usual one.
    var quickEffort = ""
    var quickSeconds: Int?
    /// The most tokens an answer may have, thinking included.
    var maxOutput: Int?
    /// The most characters sent; 0 for no limit.
    var maxInput = 0

    private static let claude: [AIRequest.Tier: String] = [.smart: "claude-opus-5-5", .fast: "claude-haiku-5-5", .draft: "claude-sonnet-5-6"]

    func model(_ tier: AIRequest.Tier) -> String {
        let named = { (tier: AIRequest.Tier) in
            models[tier.rawValue]?.trimmingCharacters(in: .whitespacesAndNewlines).nonEmpty
        }
        if provider == .anthropic { return named(tier) ?? Self.claude[tier] ?? "" }
        let fast = named(.fast) ?? named(.smart) ?? ""
        return switch tier {
        case .smart: named(.smart) ?? ""
        case .fast: fast
        case .draft: named(.draft) ?? fast
        }
    }

    var canSearch: Bool { provider == .anthropic || (search && provider != .compatible) }
    var leastEffort: String { quickEffort.nonEmpty ?? [.openai: "low", .chatgpt: "low", .gemini: "minimal"][provider] ?? "" }
    /// The least time a request is given: a server of one's own can need longer than a caller would wait for Claude.
    var leastSeconds: Double { Double(quickSeconds ?? (provider == .compatible ? 20 : 0)) }
    var mostOutput: Int { maxOutput ?? (provider == .compatible ? 8192 : 32_000) }

    var base: String {
        switch provider {
        case .anthropic: "https://api.anthropic.com/v1"
        case .openai, .chatgpt: "https://api.openai.com/v1"
        case .gemini: "https://generativelanguage.googleapis.com/v1beta"
        case .compatible: Self.address(baseURL) ?? ""
        }
    }

    /// Where the key for these settings is kept. A key for a server of one's own belongs to that server: typing
    /// another address does not send it there.
    var keyName: String {
        guard provider == .compatible, let url = URL(string: base), let host = url.host() else { return provider.rawValue }
        return "compatible \(url.scheme ?? "")://\(host):\(url.port ?? 0)"
    }

    /// What has to be put right before anything can be asked, or nil.
    var problem: String? {
        if provider == .compatible, Self.address(baseURL) == nil {
            return "Non è un indirizzo utilizzabile. Deve essere tipo http://192.168.1.20:11434/v1, e uno fuori dalla tua rete deve iniziare con https://."
        }
        if model(.smart).isEmpty { return "Scrivi il nome del modello \(provider == .compatible ? "" : provider.label + " ")da usare." }
        for tier in AIRequest.Tier.allCases where model(tier).contains(where: { $0.isWhitespace || $0 == "<" || $0 == ">" }) {
            return "Il nome del modello \(tier.rawValue) non è valido."
        }
        return nil
    }

    /// The address tidied, or nil when it is none, or plain http to somewhere out on the internet.
    static func address(_ typed: String) -> String? {
        let typed = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let parts = URLComponents(string: typed), let scheme = parts.scheme?.lowercased(), let host = parts.host, !host.isEmpty,
              parts.user == nil, parts.password == nil, parts.query == nil, parts.fragment == nil,
              scheme == "https" || (scheme == "http" && nearby(host)), let url = parts.string
        else { return nil }
        return url.replacingOccurrences(of: "/+$", with: "", options: .regularExpression)
    }

    /// Plain http is for one's own network. What was heard does not cross the internet in the clear.
    static func nearby(_ host: String) -> Bool {
        let name = host.trimmingCharacters(in: CharacterSet(charactersIn: "[]")).lowercased()
        func fits(_ pattern: String) -> Bool { name.range(of: pattern, options: .regularExpression) != nil }
        if name == "localhost" || fits("\\.(localhost|local|lan|internal|ts\\.net)$") || fits("^[a-z0-9-]+$") { return true }
        if name == "::1" || fits("^f[cd][0-9a-f]{2}:") || fits("^fe80:") { return true }
        guard fits("^\\d+\\.\\d+\\.\\d+\\.\\d+$") else { return false }
        let four = name.split(separator: ".").compactMap { Int($0) }
        guard four.count == 4, four.allSatisfy({ $0 < 256 }) else { return false }
        let (a, b) = (four[0], four[1])
        return a == 127 || a == 10 || (a == 192 && b == 168) || (a == 172 && (16...31).contains(b)) || (a == 100 && (64...127).contains(b)) || (a == 169 && b == 254)
    }
}

extension String {
    fileprivate var nonEmpty: String? { isEmpty ? nil : self }
}
