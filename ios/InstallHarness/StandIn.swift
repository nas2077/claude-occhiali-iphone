import CryptoKit
import Foundation

/// The internet, for the tests: every request of a session made with `StandIn.configuration` ends here, so
/// nothing can reach GitHub or RayNeo.
final class StandIn: URLProtocol, @unchecked Sendable {
    struct Answer {
        var status = 200
        var headers: [String: String] = [:]
        var body = Data()
        /// The connection breaks after this many bytes of the body.
        var breaksAfter: Int?
        var error: URLError?
    }

    private static let lock = NSLock()
    nonisolated(unsafe) private static var answer: (URLRequest) -> Answer = { _ in Answer(status: 404) }
    nonisolated(unsafe) private static var asked: [URLRequest] = []

    static func serve(_ answer: @escaping (URLRequest) -> Answer) { lock.withLock { (self.answer, asked) = (answer, []) } }
    static var requests: [URLRequest] { lock.withLock { asked } }
    /// How many so far, the one being answered with them. Only from inside an answer, which holds the lock.
    static var requestsCount: Int { asked.count }

    static let configuration: @Sendable () -> URLSessionConfiguration = {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [StandIn.self]
        return configuration
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}

    override func startLoading() {
        let answer = Self.lock.withLock {
            Self.asked.append(request)
            return Self.answer(request)
        }
        guard let client, let url = request.url else { return }
        if let error = answer.error { return client.urlProtocol(self, didFailWithError: error) }
        let reply = HTTPURLResponse(url: url, statusCode: answer.status, httpVersion: "HTTP/1.1",
                                    headerFields: ["Content-Length": "\(answer.body.count)"].merging(answer.headers) { $1 })!
        if let to = answer.headers["Location"].flatMap(URL.init(string:)) {
            return client.urlProtocol(self, wasRedirectedTo: URLRequest(url: to), redirectResponse: reply)
        }
        client.urlProtocol(self, didReceive: reply, cacheStoragePolicy: .notAllowed)
        var rest = answer.body.prefix(answer.breaksAfter ?? answer.body.count)
        while !rest.isEmpty {
            client.urlProtocol(self, didLoad: Data(rest.prefix(300_000)))
            rest = rest.dropFirst(300_000)
        }
        guard answer.breaksAfter != nil else { return client.urlProtocolDidFinishLoading(self) }
        // An error at once would throw away what is still on its way to the reader.
        Thread.sleep(forTimeInterval: 0.1)
        client.urlProtocol(self, didFailWithError: URLError(.networkConnectionLost))
    }
}

/// GitHub as Lens sees it, with releases of the made-up firmware, and RayNeo's file server beside it.
final class StandInServers: @unchecked Sendable {
    static let key = Curve25519.Signing.PrivateKey()
    static let publicKey = key.publicKey.rawRepresentation.base64EncodedString()
    static let stockAddress = URL(string: "https://files.rayneo.example/ota/stock.zip")!

    /// By tag, then by file.
    var files: [String: [String: Data]] = [:]
    var latest = ""
    var stock = Data()
    var stockTag = "\"one\""
    /// Looked at first: something else than the proper answer, or nil.
    var instead: (URLRequest) -> StandIn.Answer? = { _ in nil }

    static func description(_ c: Case, version: String, minLens: Int = 100, earlier: [String] = [], change: (inout [String: Any]) -> Void = { _ in }) throws -> Data {
        var text = try JSONSerialization.jsonObject(with: JSONEncoder().encode(c.release)) as! [String: Any]
        let payload = try Data(contentsOf: c.payload), crc = payload.dropFirst(0x20).prefix(4).reversed().reduce(UInt32(0)) { $0 << 8 | UInt32($1) }
        text["version"] = version
        text["format"] = 1
        text["min_lens"] = minLens
        text["notes"] = "Test"
        text["earlier"] = earlier
        var piece = text["payload"] as! [String: Any]
        piece["crc32"] = crc
        text["payload"] = piece
        change(&text)
        return try JSONSerialization.data(withJSONObject: text, options: [.sortedKeys])
    }

    func publish(_ c: Case, _ version: String, _ text: Data? = nil, signature: Data? = nil) throws {
        let text = try text ?? Self.description(c, version: version), tag = ReleaseVersion(version)!.tag
        files[tag] = [
            "release.json": text, "release.json.sig": try signature ?? Self.key.signature(for: text),
            "io-local-mux.bin": try Data(contentsOf: c.mux), "io-local-payload.bin": try Data(contentsOf: c.payload),
        ]
        latest = tag
    }

    func start() { StandIn.serve { [unowned self] in instead($0) ?? answer($0) } }

    private func answer(_ request: URLRequest) -> StandIn.Answer {
        let url = request.url!, parts = url.path().split(separator: "/").map(String.init)
        func redirect(_ to: String) -> StandIn.Answer { .init(status: 302, headers: ["Location": to]) }
        switch url.host()! {
        case "github.com":
            guard parts.count == 6, Array(parts[0..<3]) == ["nelssec", "io-local", "releases"] else { return .init(status: 404) }
            if parts[3] == "latest" { return latest.isEmpty ? .init(status: 404) : redirect("https://github.com/nelssec/io-local/releases/download/\(latest)/\(parts[5])") }
            guard files[parts[4]]?[parts[5]] != nil else { return .init(status: 404) }
            return redirect("https://release-assets.githubusercontent.com/\(parts[4])/\(parts[5])?sig=abc")
        case "release-assets.githubusercontent.com":
            let data = files[parts[0]]![parts[1]]!, tag = "\"\(InstallBytes.sha256(data).prefix(12))\""
            return request.value(forHTTPHeaderField: "If-None-Match") == tag ? .init(status: 304, headers: ["ETag": tag]) : .init(headers: ["ETag": tag], body: data)
        case Self.stockAddress.host():
            guard let range = request.value(forHTTPHeaderField: "Range"), let from = Int(range.dropFirst(6).dropLast()),
                  request.value(forHTTPHeaderField: "If-Range") == stockTag else { return .init(headers: ["ETag": stockTag], body: stock) }
            return .init(status: 206, headers: ["ETag": stockTag, "Content-Range": "bytes \(from)-\(stock.count - 1)/\(stock.count)"], body: stock.dropFirst(from))
        default: return .init(error: URLError(.cannotFindHost))
        }
    }

    /// What Lens uses, pointed at these.
    static func releases(cache: URL, layout: InstallLayout, keys: [String] = [publicKey], lens: Int = 100) -> PublishedReleases {
        var releases = PublishedReleases(keys: keys, lens: lens, cache: cache, layout: layout)
        releases.web.configuration = StandIn.configuration
        return releases
    }

    static func stockFile(_ c: Case) -> StockFile {
        StockFile(address: stockAddress, size: c.release.stock.size, sha256: c.release.stock.sha256, configuration: StandIn.configuration, waits: [.milliseconds(1), .milliseconds(1)])
    }
}
