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
        case .unreachable: "Can't reach your relay. Check that it is running and that this phone can reach it (Tailscale on, if you use it)."
        case .server(403, _): "The relay refused this phone. With Tailscale it answers only the account that owns it."
        case .server(502, let message), .server(503, let message), .server(504, let message):
            message.isEmpty ? "Your computer was reached, but the relay on it is not answering." : message
        case .server(_, let message): message.isEmpty ? "The relay returned an error." : message
        case .decoding: "The relay sent a reply this app does not understand."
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
        problem(error) ?? "It was stopped before it was finished. Try again."
    }
}
