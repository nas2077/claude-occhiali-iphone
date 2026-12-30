import Foundation

enum RelayError: LocalizedError, Sendable {
    /// There is no relay address yet.
    case badURL
    case unreachable
    case server(Int, String)
    case decoding

    var errorDescription: String? {
        switch self {
        case .badURL: RelayAddress.missing
        case .unreachable: "Non raggiungo il tuo computer. Controlla che sia in funzione e che questo telefono possa raggiungerlo (Tailscale acceso, se lo usi)."
        case .server(403, _): "Il tuo computer ha rifiutato questo telefono. Con Tailscale risponde solo all'account che lo possiede."
        case .server(502, let message), .server(503, let message), .server(504, let message):
            message.isEmpty ? "Il tuo computer è stato raggiunto, ma il programma non risponde." : message
        case .server(_, let message): message.isEmpty ? "Il tuo computer ha dato un errore." : message
        case .decoding: "Il tuo computer ha mandato una risposta che l'app non capisce."
        }
    }

    /// Worth trying the same upload again later.
    var isTemporary: Bool {
        switch self {
        case .unreachable, .server(502, _), .server(503, _), .server(504, _), .server(429, _): true
        default: false
        }
    }
}

/// One request to the relay, and what a screen says when it fails.
enum RelayCall {
    /// A request that was called off (the page was left, or pulled to refresh again) is not a relay that
    /// cannot be reached: saying so put a false "Can't reach" on a screen that was connected.
    static func data(for request: URLRequest, body: Data? = nil, in session: URLSession) async throws -> (Data, URLResponse) {
        do {
            if let body { return try await session.upload(for: request, from: body) }
            return try await session.data(for: request)
        } catch {
            throw calledOff(error) ? CancellationError() : RelayError.unreachable
        }
    }

    static func calledOff(_ error: any Error) -> Bool {
        Task.isCancelled || error is CancellationError || (error as? URLError)?.code == .cancelled
    }

    /// The words for a failure, or nil when the request was only called off: that is nothing to show.
    static func problem(_ error: any Error) -> String? {
        calledOff(error) ? nil : error.localizedDescription
    }

    /// For something the wearer asked for and has to hear about either way.
    static func words(_ error: any Error) -> String {
        problem(error) ?? "È stato fermato prima di finire. Riprova."
    }
}
