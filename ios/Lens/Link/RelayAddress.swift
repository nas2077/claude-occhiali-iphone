import Foundation

/// The address of the owner's own relay. Lens comes without one: it is typed on the first
/// opening or in Settings, and kept only on this phone.
enum RelayAddress {
    static let key = "relayAddress"
    /// The first opening's question has been answered or put off, and is not asked again.
    static let askedKey = "relayAddressAsked"

    /// Shown wherever something needs the relay and there is no address yet.
    static var missing: String { BrainMode.isPhone ? BrainMode.needsRelay : "Metti l'indirizzo del tuo computer nelle Impostazioni." }
    static let unusable = "Non è un indirizzo utilizzabile. Deve essere tipo computer.example.ts.net o computer.example.ts.net:8460."

    /// What was typed as the address the relay is called at, or nil when it is not one. Takes a
    /// host, a host with a port, or a whole https address, of which only host and port are kept.
    static func normal(_ typed: String) -> URL? {
        var rest = Substring(typed.trimmingCharacters(in: .whitespacesAndNewlines))
        if let mark = rest.range(of: "://") {
            guard rest[..<mark.lowerBound].lowercased() == "https" else { return nil }
            rest = rest[mark.upperBound...]
        }
        rest = rest.prefix { !"/?#".contains($0) }
        let pattern = /([a-z0-9](?:[a-z0-9._\-]*[a-z0-9])?|\[[0-9a-f:.]+\])(?::([0-9]{1,5}))?/
        guard let parts = rest.lowercased().wholeMatch(of: pattern), !parts.1.contains("..") else { return nil }
        var port = ""
        if let given = parts.2 {
            guard let number = Int(given), (1...65535).contains(number) else { return nil }
            port = ":\(number)"
        }
        return URL(string: "https://\(parts.1)\(port)")
    }

    static func saved(in defaults: UserDefaults = .standard) -> URL? {
        defaults.string(forKey: key).flatMap(normal)
    }

    /// Whether to ask for the address as Lens opens: there is none, and it was not put off before.
    static func shouldAsk(in defaults: UserDefaults = .standard) -> Bool {
        BrainMode.saved(in: defaults) == .relay && saved(in: defaults) == nil && !defaults.bool(forKey: askedKey)
    }

    // MARK: Is a relay there?

    struct Answer: Sendable, Equatable {
        let reached: Bool
        let words: String
    }

    struct Health: Decodable, Sendable {
        let ok: Bool
        let whisper: Bool
        var model: String?
        /// What the assistant is called, given only when it is not Claude that answers.
        var assistant: String?
    }

    /// What the relay says of itself, or nil when none answers.
    static func health(_ base: URL) async -> Health? {
        var request = URLRequest(url: base.appending(path: "api/health"))
        request.timeoutInterval = 10
        request.cachePolicy = .reloadIgnoringLocalCacheData
        guard let (data, response) = try? await URLSession.shared.data(for: request),
              (response as? HTTPURLResponse)?.statusCode == 200 else { return nil }
        return try? JSONDecoder().decode(Health.self, from: data)
    }

    /// Calls the relay's health route and says in plain words how that went.
    static func check(_ base: URL) async -> Answer {
        var request = URLRequest(url: base.appending(path: "api/health"))
        request.timeoutInterval = 10
        request.cachePolicy = .reloadIgnoringLocalCacheData
        do {
            let (data, response) = try await URLSession.shared.data(for: request)
            let code = (response as? HTTPURLResponse)?.statusCode ?? 0
            guard code == 200 else { return Answer(reached: false, words: why(status: code)) }
            guard let health = try? JSONDecoder().decode(Health.self, from: data), health.ok else {
                return Answer(reached: false, words: "Non raggiunto: a questo indirizzo risponde qualcosa, ma non è il programma giusto. Controlla la porta.")
            }
            return Answer(reached: true, words: health.whisper ? "Raggiunto. Il computer risponde e la trascrizione del parlato funziona."
                                                               : "Raggiunto. Il computer risponde, ma lì la trascrizione del parlato è spenta.")
        } catch {
            return Answer(reached: false, words: why((error as? URLError)?.code ?? .unknown))
        }
    }

    static func why(status: Int) -> String {
        switch status {
        case 401, 403: "Non raggiunto: il computer ha rifiutato questo telefono. Con Tailscale risponde solo all'account che lo possiede."
        case 502, 503, 504: "Non raggiunto: il computer risponde, ma il programma non è in funzione."
        default: "Non raggiunto: a questo indirizzo risponde qualcosa, ma non è il programma giusto. Controlla la porta."
        }
    }

    static func why(_ code: URLError.Code) -> String {
        switch code {
        case .notConnectedToInternet, .dataNotAllowed, .networkConnectionLost:
            "Non raggiunto: questo telefono non ha connessione."
        case .cannotFindHost, .dnsLookupFailed:
            "Non raggiunto: nessun computer ha questo nome. Controlla come è scritto, e che Tailscale sia acceso, se lo usi."
        case .cannotConnectToHost:
            "Non raggiunto: lì non risponde niente. Controlla la porta e che il programma sia in funzione."
        case .timedOut:
            "Non raggiunto: nessuna risposta in 10 secondi. Controlla che il computer sia acceso, e che Tailscale sia attivo, se lo usi."
        case .secureConnectionFailed, .serverCertificateUntrusted, .serverCertificateHasBadDate, .serverCertificateNotYetValid,
             .serverCertificateHasUnknownRoot, .appTransportSecurityRequiresSecureConnection:
            "Non raggiunto: a questo indirizzo non c'è una connessione sicura. Usa il nome Tailscale completo del computer, non il numero."
        default:
            "Non raggiunto. Controlla l'indirizzo, che il computer sia acceso, e che Tailscale sia attivo, se lo usi."
        }
    }
}
