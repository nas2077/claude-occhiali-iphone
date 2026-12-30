import Foundation

/// Why something could not be fetched, in plain words.
struct InstallWebProblem: LocalizedError, Equatable {
    enum Kind: Equatable, Sendable {
        case offline, mobileData, broken, otherHost, insecure, tooLong
        case busy(minutes: Int?)
        case status(Int)
    }

    let kind: Kind
    /// Whose server it was, as the wearer knows it.
    let server: String

    /// Asking again for the rest may well work.
    var passes: Bool { [.offline, .mobileData, .broken].contains(kind) || kind == .status(500) || kind == .status(502) || kind == .status(503) }

    var errorDescription: String? {
        switch kind {
        case .offline: "Questo iPhone non ha connessione a internet."
        case .mobileData: "Questo iPhone è sui dati mobili o in modalità Risparmio dati, e non l'hai consentito. Usa il Wi-Fi, oppure consentilo."
        case .broken: "La connessione con \(server) si è interrotta."
        case .otherHost: "\(server) ha mandato l'app a un altro indirizzo, che l'app non segue."
        case .insecure: "La connessione con \(server) non era sicura, quindi non ho preso niente."
        case .tooLong: "\(server) ha mandato più del dovuto."
        case .busy(let minutes): "\(server) ha ricevuto troppe richieste da questa rete." + (minutes.map { " Riprova tra \($0) \($0 == 1 ? "minuto" : "minuti")." } ?? " Riprova più tardi.")
        case .status(404), .status(410): "\(server) non ha questo file."
        case .status(let code): "\(server) ha risposto con l'errore \(code)."
        }
    }
}

/// Where the bytes of an answer go. Called on one queue, in order; what it throws ends the request.
protocol InstallSink: AnyObject, Sendable {
    /// Only for an answer with contents (200 or 206).
    func began(_ reply: HTTPURLResponse) throws
    func take(_ data: Data) throws
}

/// Plain GETs over https to a few named hosts: no cookies, no cache, nothing said about the phone,
/// the wearer or the glasses, and a redirect is followed only to one of the same hosts.
struct InstallWeb: Sendable {
    let server: String
    let hosts: Set<String>
    var mobileData = true
    /// Tests put their stand-in for the network in here.
    var configuration: @Sendable () -> URLSessionConfiguration = { .ephemeral }

    /// The answer, once all of it is in `sink`: 200, 206 or 304. Anything else is thrown.
    func get(_ url: URL, headers: [String: String] = [:], into sink: any InstallSink) async throws -> HTTPURLResponse {
        guard Self.allowed(url, hosts) else { throw InstallWebProblem(kind: .otherHost, server: server) }
        let configuration = configuration()
        configuration.httpCookieStorage = nil
        configuration.httpShouldSetCookies = false
        configuration.urlCache = nil
        configuration.urlCredentialStorage = nil
        configuration.timeoutIntervalForRequest = 30
        configuration.timeoutIntervalForResource = 30 * 60
        configuration.allowsExpensiveNetworkAccess = mobileData
        configuration.allowsConstrainedNetworkAccess = mobileData
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData)
        // As the file lies there: places in it are counted when a download goes on.
        for (name, value) in ["User-Agent": "Lens", "Accept-Language": "en", "Accept-Encoding": "identity"].merging(headers, uniquingKeysWith: { $1 }) {
            request.setValue(value, forHTTPHeaderField: name)
        }
        let queue = OperationQueue()
        queue.maxConcurrentOperationCount = 1
        let getter = InstallGetter(server: server, hosts: hosts, sink: sink)
        let session = URLSession(configuration: configuration, delegate: getter, delegateQueue: queue)
        defer { session.finishTasksAndInvalidate() }
        let task = session.dataTask(with: request)
        do {
            return try await withTaskCancellationHandler {
                try await withCheckedThrowingContinuation { done in
                    queue.addOperation {
                        getter.done = done
                        task.resume()
                    }
                }
            } onCancel: {
                task.cancel()
            }
        } catch is CancellationError where !Task.isCancelled {
            // iOS let go of it; nobody here did.
            throw InstallWebProblem(kind: .broken, server: server)
        }
    }

    static func allowed(_ url: URL, _ hosts: Set<String>) -> Bool {
        url.scheme == "https" && url.user == nil && (url.port ?? 443) == 443 && hosts.contains(url.host()?.lowercased() ?? "")
    }
}

/// One request. Everything in it happens on the session's own queue.
private final class InstallGetter: NSObject, URLSessionDataDelegate, @unchecked Sendable {
    let server: String
    let hosts: Set<String>
    let sink: any InstallSink
    var done: CheckedContinuation<HTTPURLResponse, any Error>?
    private var reply: HTTPURLResponse?
    private var failure: (any Error)?

    init(server: String, hosts: Set<String>, sink: any InstallSink) {
        (self.server, self.hosts, self.sink) = (server, hosts, sink)
    }

    private func problem(_ kind: InstallWebProblem.Kind) -> InstallWebProblem { .init(kind: kind, server: server) }

    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
                    completionHandler: @escaping (URLRequest?) -> Void) {
        guard let url = request.url, InstallWeb.allowed(url, hosts), var next = task.originalRequest else {
            failure = problem(.otherHost)
            completionHandler(nil)
            return task.cancel()
        }
        next.url = url
        completionHandler(next)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
                    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void) {
        guard failure == nil, let http = response as? HTTPURLResponse else { return completionHandler(.cancel) }
        switch http.statusCode {
        case 200, 206:
            do {
                try sink.began(http)
                reply = http
                return completionHandler(.allow)
            } catch { failure = error }
        case 304: reply = http
        // GitHub says "too many" with 403 as well.
        case 429,
             403 where hosts.contains("github.com"): failure = problem(.busy(minutes: http.value(forHTTPHeaderField: "Retry-After").flatMap(Int.init).map { max(1, min($0, 86_400) / 60) }))
        default: failure = problem(.status(http.statusCode))
        }
        completionHandler(.cancel)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        guard failure == nil else { return }
        do { try sink.take(data) } catch {
            failure = error
            dataTask.cancel()
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: (any Error)?) {
        defer { done = nil }
        if let failure { done?.resume(throwing: failure); return }
        if let reply, error == nil || reply.statusCode == 304 { done?.resume(returning: reply); return }
        done?.resume(throwing: error.map(described) ?? problem(.broken))
    }

    private func described(_ error: any Error) -> any Error {
        guard let error = error as? URLError else { return problem(.broken) }
        if error.networkUnavailableReason != nil { return problem(.mobileData) }
        switch error.code {
        case .cancelled: return CancellationError()
        case .notConnectedToInternet, .dataNotAllowed, .internationalRoamingOff: return problem(.offline)
        case .secureConnectionFailed, .serverCertificateUntrusted, .serverCertificateHasBadDate, .serverCertificateNotYetValid,
             .serverCertificateHasUnknownRoot, .appTransportSecurityRequiresSecureConnection: return problem(.insecure)
        default: return problem(.broken)
        }
    }
}

/// A short answer, held in memory.
final class InstallMemorySink: InstallSink, @unchecked Sendable {
    private let lock = NSLock()
    private let most: Int
    private let server: String
    private var held = Data()

    init(most: Int, server: String) { (self.most, self.server) = (most, server) }

    var data: Data { lock.withLock { held } }
    func began(_ reply: HTTPURLResponse) throws {
        guard reply.statusCode == 200 else { throw InstallWebProblem(kind: .status(reply.statusCode), server: server) }
    }
    func take(_ data: Data) throws {
        try lock.withLock {
            guard held.count + data.count <= most else { throw InstallWebProblem(kind: .tooLong, server: server) }
            held.append(data)
        }
    }
}
