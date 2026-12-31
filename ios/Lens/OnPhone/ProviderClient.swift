import Foundation

/// Asks the provider in `AISettings` with the key in the `KeyStore`. What a provider or a model cannot do is
/// worked around here, so no caller has to know (relay/llm.mjs).
///
/// There is no going over to another provider when one fails: that would send what was heard somewhere the
/// wearer did not choose.
final class ProviderClient: AIProvider, @unchecked Sendable {
    private let settings: AISettings
    private let keys: any KeyStore
    private let transport: AITransport
    private let conto: ContoChatGPT?
    private let lock = NSLock()
    /// What each model has refused, so it is found out once and not at every request.
    private var gaps: [String: Set<Gap>] = [:]

    private enum Gap: String { case web, effort, schema, json, tools }

    init(_ settings: AISettings, keys: any KeyStore, meter: UsageMeter, transport configuration: URLSessionConfiguration = AITransport.plain, conto: ContoChatGPT? = nil) {
        self.settings = settings
        self.conto = conto
        self.keys = keys
        transport = AITransport(configuration, meter: meter)
    }

    /// A schema or a tool that a model does not take is put to it in words, so those can always be asked for.
    var can: Set<AIAbility> {
        let web = settings.canSearch && !missing(settings.model(.fast)).contains(.web)
        return web ? [.web, .schema, .tools, .stream] : [.schema, .tools, .stream]
    }

    func ask(_ asked: AIRequest) async throws -> AIReply {
        try await plainly { try await self.answer(asked, stream: false) { _ in } }
    }

    func stream(_ asked: AIRequest) -> AsyncThrowingStream<AIPiece, any Error> {
        AsyncThrowingStream { out in
            let work = Task {
                do {
                    let told = Told()
                    let made = try await self.plainly {
                        try await self.answer(asked, stream: true) { more in
                            told.set()
                            out.yield(.text(more))
                        }
                    }
                    // Not everything can be had bit by bit: then it comes in one.
                    if !told.value, !made.text.isEmpty { out.yield(.text(made.text)) }
                    out.yield(.done(made))
                    out.finish()
                } catch {
                    out.finish(throwing: error)
                }
            }
            out.onTermination = { _ in work.cancel() }
        }
    }

    // MARK: Before it is used

    /// The names of the models this key may use, from the provider itself. It costs nothing. Asked only when the wearer wants the list.
    func models() async throws -> [String] {
        guard !settings.base.isEmpty else { throw AIError(kind: .settings, message: settings.problem ?? "") }
        if settings.provider == .chatgpt { return try await conto?.modelli().map(\.id) ?? [] }
        let key = try keys.key(settings.keyName)
        if key == nil, settings.provider != .compatible { throw Self.noKey(settings) }
        let (path, headers): (String, [String: String]) = switch settings.provider {
        case .anthropic: ("/models?limit=1000", ["anthropic-version": ClaudeWire.version].merging(key.map { ["x-api-key": $0.value] } ?? [:]) { $1 })
        case .gemini: ("/models?pageSize=1000", key.map { ["x-goog-api-key": $0.value] } ?? [:])
        case .openai, .compatible, .chatgpt: ("/models", key.map { ["authorization": "Bearer \($0.value)"] } ?? [:])
        }
        do {
            let made = try await transport.get(settings.base + path, headers, label: settings.provider.label)
            let names = (made["data"]?.array ?? made["models"]?.array ?? []).compactMap { one -> String? in
                // Those that cannot write an answer are of no use here, where the provider says so.
                if let ways = one["supportedGenerationMethods"]?.array, !ways.contains("generateContent") { return nil }
                return (one["id"] ?? one["name"])?.string.map { $0.hasPrefix("models/") ? String($0.dropFirst(7)) : $0 }
            }
            guard !names.isEmpty else { throw AIError(kind: .garbled, message: "\(settings.provider.label) non ha dato l'elenco dei modelli. Scrivi tu il nome.") }
            return names
        } catch let failure as WireFailure {
            throw failure.error
        }
    }

    /// Whether the key and the models work, with a request of a few words to each. Only when the wearer presses Check.
    func check() async throws {
        for tier in settings.model(.smart) == settings.model(.fast) ? [AIRequest.Tier.smart] : [.smart, .fast] {
            _ = try await ask(AIRequest(purpose: .ask, tier: tier, system: "Reply with the one word OK.", user: "OK?", maxTokens: 50, quickly: true, timeout: .seconds(30)))
        }
    }

    private static func noKey(_ settings: AISettings) -> AIError {
        AIError(kind: .noKey, message: "Manca la chiave per \(settings.provider.label). Aggiungila nelle Impostazioni.")
    }

    // MARK: Asking

    /// Failures without what the provider wrote about them.
    private func plainly(_ ask: () async throws -> AIReply) async throws -> AIReply {
        do {
            return try await ask()
        } catch let failure as WireFailure {
            if failure.error.kind == .blocked { return AIReply(text: "", stop: .refusal) }
            OnPhoneLog.note("ai: \(settings.provider.rawValue) failed: \(failure.error.kind.rawValue)")
            throw failure.error
        }
    }

    private func answer(_ asked: AIRequest, stream: Bool, _ told: @escaping @Sendable (String) -> Void) async throws -> AIReply {
        if let problem = settings.problem { throw AIError(kind: .settings, message: problem) }
        if settings.provider == .chatgpt { return try await colConto(asked, stream, told) }
        let key = try keys.key(settings.keyName)
        if key == nil, settings.provider != .compatible {
            throw Self.noKey(settings)
        }
        if asked.webSearches > 0, !can.contains(.web) { throw AIError(kind: .noWeb, message: "Con queste impostazioni \(settings.provider.label) non può cercare sul web.") }
        if settings.provider == .anthropic { return try await claude(asked, ClaudeWire(base: settings.base, key: key), stream, told) }

        let wire: any AIWire = switch settings.provider {
        case .openai: ResponsesWire(base: settings.base, key: key)
        case .gemini: InteractionsWire(base: settings.base, key: key)
        default: CompletionsWire(base: settings.base, key: key)
        }
        return try await formed(asked, wire, stream, told)
    }

    /// Col conto ChatGPT: la chiave dura un'ora e la rinnova il conto. Rifiutata, si rinnova una volta e si riprova.
    private func colConto(_ asked: AIRequest, _ stream: Bool, _ told: @escaping @Sendable (String) -> Void) async throws -> AIReply {
        guard let conto else { throw Self.noKey(settings) }
        let key = try await conto.chiave()
        do {
            return try await formed(asked, ResponsesWire(base: settings.base, key: key, label: settings.provider.label, conto: true), stream, told)
        } catch let failure as WireFailure where failure.error.kind == .key {
            let nuova = try await conto.chiave(invece: key)
            do {
                return try await formed(asked, ResponsesWire(base: settings.base, key: nuova, label: settings.provider.label, conto: true), stream, told)
            } catch let failure as WireFailure where failure.error.kind == .key {
                throw ContoChatGPT.scaduto
            }
        }
    }

    private func formed(_ asked: AIRequest, _ wire: any AIWire, _ stream: Bool, _ told: @escaping @Sendable (String) -> Void) async throws -> AIReply {
        let made = try await other(asked, wire, stream, told)
        guard let schema = asked.schema, made.stop == .end else { return made }
        let (data, wrong) = JSONForm.object(in: made.text, fitting: schema)
        if let data { return made.with(data) }
        // Asked once more, told what was the matter. A second bad answer is given up on.
        OnPhoneLog.note("ai: the JSON did not fit; asked again")
        var again = asked
        again.user = "\(asked.user)\n\nYour last answer could not be used: \(wrong). It was:\n\(made.text.prefix(4000))\n\nAnswer again, with only the JSON object asked for."
        let second = try await other(again, wire, false, told)
        return second.with(second.stop == .end ? JSONForm.object(in: second.text, fitting: schema).data : nil)
    }

    /// relay/llm-claude.mjs
    private func claude(_ asked: AIRequest, _ wire: ClaudeWire, _ stream: Bool, _ told: @escaping @Sendable (String) -> Void) async throws -> AIReply {
        let model = settings.model(asked.tier)
        let plain = asked.schema == nil && asked.tools.isEmpty && asked.webSearches == 0 && !asked.cache
        var one = WireAsk(
            model: model, system: asked.system, user: asked.user, limit: asked.maxTokens,
            // Only the main model is told how hard to think.
            effort: model == settings.model(.smart) && !asked.quickly && asked.webSearches == 0 ? "low" : "",
            quickly: asked.quickly, cache: asked.cache, tools: asked.tools, searches: asked.webSearches, schema: asked.schema,
            stream: stream && asked.schema == nil && asked.tools.isEmpty && asked.webSearches == 0, fallbacks: plain
        )
        var made = try await transport.post(one, wire, label: wire.label, asked, told)
        // A long search can pause the turn; sending the same conversation back with what it has so far carries on.
        for _ in 0..<2 where asked.webSearches > 0 {
            guard let paused = made.paused else { break }
            one.paused = paused
            made = try await transport.post(one, wire, label: wire.label, asked, told)
        }
        guard asked.schema != nil, made.reply.stop == .end else { return made.reply }
        return made.reply.with(JSONValue(made.reply.text))
    }

    /// relay/llm.mjs, `overHttp`
    private func other(_ asked: AIRequest, _ wire: any AIWire, _ stream: Bool, _ told: @escaping @Sendable (String) -> Void) async throws -> AIReply {
        let model = settings.model(asked.tier)
        let own = settings.provider == .compatible
        var user = asked.user
        if settings.maxInput > 0, user.count > settings.maxInput {
            let head = settings.maxInput / 5
            OnPhoneLog.note("ai: \(user.count - settings.maxInput) characters left out")
            user = "\(user.prefix(head))\n[... some of it left out ...]\n\(user.suffix(settings.maxInput - head))"
        }
        let conto = settings.provider == .chatgpt
        while true {
            // Gli strumenti dell'app, col conto ChatGPT, si chiedono a parole.
            let without = missing(model).union(conto ? [.tools] : [])
            let inWords = !asked.tools.isEmpty && without.contains(.tools)
            let strict = asked.schema != nil && !without.contains(.schema)
            let loose = ((asked.schema != nil && !strict) || inWords) && !without.contains(.json)
            if asked.webSearches > 0, without.contains(.web) {
                throw AIError(kind: .noWeb, message: "Con questo modello \(settings.provider.label) non può cercare sul web.")
            }
            // The names for how hard to think differ from server to server, so one of one's own is told only what is set for it.
            let effort = without.contains(.effort) ? "" : asked.quickly ? settings.leastEffort : own ? "" : "low"
            var system = asked.system
            // A server that takes the schema and quietly ignores it is common enough to say it in words there as well.
            if let schema = asked.schema, !strict || own {
                system += "\n\nReply with one JSON object and nothing else: no code fence, no words around it. It must fit this JSON Schema:\n\(schema.text)"
            }
            if inWords { system += Self.toolsInWords(asked.tools) }
            let one = WireAsk(
                model: model, system: system, user: user, prima: asked.prima,
                // What a model thinks before it answers counts towards the most it may write, so there is room for that too.
                limit: min(asked.maxTokens + (asked.quickly ? 4000 : 25_000), settings.mostOutput),
                effort: effort, tools: inWords ? [] : asked.tools, searches: asked.webSearches, schema: strict ? asked.schema : nil, json: loose,
                stream: conto || asked.tools.isEmpty && asked.webSearches == 0 && ((stream && asked.schema == nil) || asked.maxTokens >= 4000)
            )
            do {
                let aloud = stream && asked.schema == nil
                var patient = asked
                patient.timeout = max(asked.timeout, .seconds(settings.leastSeconds))
                var made = try await transport.post(one, wire, label: settings.provider.label, patient) { if aloud { told($0) } }.reply
                if inWords { made.calls = Self.tool(in: made.text, asked.tools) }
                if asked.webSearches > 0 { made.text = Self.withoutLinks(made.text) }
                return made
            } catch let failure as WireFailure {
                guard let gap = Self.blamed(failure, [
                    .web: asked.webSearches > 0, .effort: !effort.isEmpty, .schema: strict, .json: loose, .tools: !asked.tools.isEmpty && !inWords,
                ]) else { throw failure }
                lock.withLock { _ = gaps[model, default: []].insert(gap) }
                OnPhoneLog.note("ai: the model does not take \(gap.rawValue); going on without")
            }
        }
    }

    // MARK: What a model turns out not to do

    private func missing(_ model: String) -> Set<Gap> { lock.withLock { gaps[model] ?? [] } }

    /// Which of the extras in a request a provider's refusal is about, read from the field it names or its words.
    private static func blamed(_ failure: WireFailure, _ used: [Gap: Bool]) -> Gap? {
        guard failure.error.kind == .request else { return nil }
        let signs: [(Gap, String)] = [
            (.web, "web_search|google_search|search"), (.effort, "reasoning|thinking|effort"),
            (.schema, "response_format|json_schema|schema|structured|text\\.format"),
            (.json, "response_format|json_object|json mode|text\\.format|mime"), (.tools, "tool|function"),
        ]
        return signs.first { used[$0.0] == true && failure.about.range(of: $0.1, options: [.regularExpression, .caseInsensitive]) != nil }?.0
    }

    private static func toolsInWords(_ tools: [AITool]) -> String {
        "\n\nYou cannot call tools directly. Instead of anything else you were told to reply, reply with one JSON object: "
            + "{\"tool\": the name of the tool you would call or \"none\", \"input\": its input as an object}. The tools:\n"
            + tools.map { "- \($0.name): \($0.description) Its input fits \($0.input.text)" }.joined(separator: "\n")
    }

    private static func tool(in text: String, _ tools: [AITool]) -> [AICall] {
        guard let from = text.firstIndex(of: "{"), let to = text.lastIndex(of: "}"), from < to, let made = JSONValue(String(text[from...to])),
              let name = made["tool"]?.string, tools.contains(where: { $0.name == name }) else { return [] }
        return [AICall(name: name, input: made["input"].flatMap { $0.object == nil ? nil : $0 } ?? [:])]
    }

    /// Links to where something was found, which the lens has no use for and no room for.
    static func withoutLinks(_ text: String) -> String {
        let link = "\\[([^\\]]*)\\]\\([^)\\s]*\\)"
        var text = text.replacingOccurrences(of: "\\s*\\(\(link)(?:[,;]?\\s*\(link))*\\)", with: "", options: .regularExpression)
        text = text.replacingOccurrences(of: "\\[[\\w-]+(\\.[\\w-]+)+\\]\\([^)\\s]*\\)", with: "", options: .regularExpression)
        return text.replacingOccurrences(of: link, with: "$1", options: .regularExpression).trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

/// Whether any of a stream was passed on.
private final class Told: @unchecked Sendable {
    private let lock = NSLock()
    private var told = false
    var value: Bool { lock.withLock { told } }
    func set() { lock.withLock { told = true } }
}

extension AIReply {
    fileprivate func with(_ data: JSONValue?) -> AIReply {
        var made = self
        made.data = data
        return made
    }

    /// The words, or why there are none.
    func words(from label: String = "Il modello") throws -> String {
        if stop == .refusal { throw AIError(kind: .blocked, message: "\(label) ha rifiutato la richiesta.") }
        if stop == .max, text.isEmpty { throw AIError(kind: .cut, message: "\(label) ha finito lo spazio prima di rispondere.") }
        return text
    }
}

// MARK: Over the network

/// One request and its tries (relay/llm-http.mjs).
final class AITransport: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    /// Nothing is kept: no cookies, no copies of answers on the phone's disk.
    static var plain: URLSessionConfiguration {
        let plain = URLSessionConfiguration.ephemeral
        plain.urlCache = nil
        plain.httpShouldSetCookies = false
        plain.waitsForConnectivity = false
        return plain
    }

    private let session: URLSession
    private let meter: UsageMeter

    init(_ configuration: URLSessionConfiguration, meter: UsageMeter) {
        session = URLSession(configuration: configuration)
        self.meter = meter
    }

    deinit { session.finishTasksAndInvalidate() }

    /// A redirect is refused: the key and what was heard go to the address that was set and no other.
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest) async -> URLRequest? {
        nil
    }

    /// Something the provider tells for nothing: it is not counted.
    func get(_ address: String, _ headers: [String: String], label: String) async throws -> JSONValue {
        guard let url = URL(string: address) else { throw AIError(kind: .settings, message: "L'indirizzo di \(label) non è giusto.") }
        var http = URLRequest(url: url, timeoutInterval: 20)
        for (name, value) in headers { http.setValue(value, forHTTPHeaderField: name) }
        do {
            let (data, response) = try await session.data(for: http, delegate: self)
            let value = JSONValue(data) ?? .null
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            guard (200..<300).contains(status) else { throw WireFailure.from(label, "", status: status, said: (value[0] ?? value)["error"] ?? .null) }
            return value
        } catch let error as URLError {
            throw try Self.lost(error, label, WireFailure(error: AIError(kind: .timeout, message: "\(label) ci ha messo troppo a rispondere.")))
        }
    }

    func post(_ asked: WireAsk, _ wire: any AIWire, label: String, _ request: AIRequest, _ told: @escaping @Sendable (String) -> Void) async throws -> WireRead {
        let call = wire.build(asked)
        guard let url = URL(string: call.url) else { throw AIError(kind: .settings, message: "L'indirizzo di \(label) non è giusto.") }
        let seconds = Double(request.timeout.components.seconds) + Double(request.timeout.components.attoseconds) / 1e18
        let body = call.body.data
        var http = URLRequest(url: url, timeoutInterval: seconds)
        http.httpMethod = "POST"
        http.httpBody = body
        http.setValue("application/json", forHTTPHeaderField: "content-type")
        for (name, value) in call.headers { http.setValue(value, forHTTPHeaderField: name) }

        for tries in 0... {
            try Task.checkCancellation()
            let held = try meter.reserve(request.purpose, model: asked.model, input: body.count / 4, output: request.maxTokens, searches: asked.searches)
            let began = Date()
            let used = Used()
            defer { meter.settle(held, used.value) }
            do {
                var made = try await once(http, asked, wire, label, seconds, used, told)
                // The provider did not say what it used.
                if made.reply.usage.guessed { made.reply.usage = AIUsage(input: body.count / 4, output: made.reply.text.utf8.count / 4 + 1, guessed: true) }
                used.value = made.reply.usage
                OnPhoneLog.note("ai: \(request.purpose.rawValue) answered in \(Int(Date().timeIntervalSince(began) * 1000)) ms, \(made.reply.stop.rawValue)")
                return made
            } catch let failure as WireFailure {
                guard tries < request.retries, let again = failure.again else { throw failure }
                try await Task.sleep(for: .seconds(again >= 0 ? again : 0.5 * pow(2, Double(tries)) * Double.random(in: 0.75...1.25)))
            }
        }
        throw CancellationError()
    }

    /// What one try is known to have used.
    private final class Used: @unchecked Sendable {
        private let lock = NSLock()
        private var used: AIUsage?
        var value: AIUsage? {
            get { lock.withLock { used } }
            set { lock.withLock { used = newValue } }
        }
    }

    /// One try, within its time.
    private func once(_ request: URLRequest, _ asked: WireAsk, _ wire: any AIWire, _ label: String, _ seconds: Double, _ used: Used,
                      _ told: @escaping @Sendable (String) -> Void) async throws -> WireRead {
        let late = WireFailure(error: AIError(kind: .timeout, message: "\(label) ci ha messo troppo a rispondere."))
        return try await withThrowingTaskGroup(of: WireRead.self) { group in
            group.addTask { try await self.exchange(request, asked, wire, label, late, used, told) }
            group.addTask {
                try await Task.sleep(for: .seconds(seconds))
                throw late
            }
            defer { group.cancelAll() }
            return try await group.next()!
        }
    }

    private func exchange(_ request: URLRequest, _ asked: WireAsk, _ wire: any AIWire, _ label: String, _ late: WireFailure, _ used: Used,
                          _ told: @escaping @Sendable (String) -> Void) async throws -> WireRead {
        let garbled = WireFailure(error: AIError(kind: .garbled, message: "\(label) ha mandato qualcosa che non riesco a leggere."))
        let cut = WireFailure(error: AIError(kind: .cut, message: "\(label) si è fermato a metà di una risposta."))
        let bytes: URLSession.AsyncBytes
        let response: HTTPURLResponse
        do {
            let (body, head) = try await session.bytes(for: request, delegate: self)
            guard let head = head as? HTTPURLResponse else { throw garbled }
            (bytes, response) = (body, head)
        } catch let error as URLError {
            throw try Self.lost(error, label, late)
        }
        guard (200..<300).contains(response.statusCode) else {
            let text = (try? await Self.all(bytes, most: 100_000)) ?? Data()
            let value = JSONValue(text)
            let error = (value?[0] ?? value)?["error"] ?? .null
            var failure = WireFailure.from(label, asked.model, status: response.statusCode, said: error.string.map { ["message": .string($0)] } ?? error)
            failure.again = Self.pause(response, failure.error.kind)
            throw failure
        }
        guard asked.stream, response.value(forHTTPHeaderField: "content-type")?.contains("event-stream") == true else {
            let text: Data
            do { text = try await Self.all(bytes, most: 20_000_000) } catch let error as URLError {
                throw error.code == .cancelled || error.code == .timedOut ? try Self.lost(error, label, late) : cut
            }
            guard let value = JSONValue(text), value.object != nil, let made = try wire.read(value, asked) else { throw garbled }
            return made
        }
        var gatherer = wire.gatherer()
        var events = ServerEvents()
        // Broken off, what is known to have been used still counts.
        defer { used.value = gatherer.usage }
        do {
            for try await byte in bytes {
                guard let data = events.take(byte) else { continue }
                if data == "[DONE]" { break }
                guard let event = JSONValue(data) else { throw garbled }
                let (text, done) = try gatherer.take(event)
                if !text.isEmpty { told(text) }
                if let done { return WireRead(reply: done) }
            }
        } catch let error as URLError {
            throw error.code == .cancelled || error.code == .timedOut ? try Self.lost(error, label, late) : cut
        }
        guard let made = gatherer.end() else { throw cut }
        return WireRead(reply: made)
    }

    private static func all(_ bytes: URLSession.AsyncBytes, most: Int) async throws -> Data {
        var data = Data()
        for try await byte in bytes {
            data.append(byte)
            if data.count >= most { break }
        }
        return data
    }

    private static func lost(_ error: URLError, _ label: String, _ late: WireFailure) throws -> WireFailure {
        switch error.code {
        case .cancelled: throw CancellationError()
        case .timedOut: return late
        case .notConnectedToInternet, .dataNotAllowed, .internationalRoamingOff:
            return WireFailure(error: AIError(kind: .reach, message: "Il telefono non ha connessione a internet."), again: -1)
        case .appTransportSecurityRequiresSecureConnection:
            return WireFailure(error: AIError(kind: .reach, message: "iOS non permette http:// verso quell'indirizzo. Usa il numero del computer o il suo nome .local, oppure https://."))
        default:
            return WireFailure(error: AIError(kind: .reach, message: "Non riesco a raggiungere \(label == "Il server IA" ? "il server IA" : label)."), again: -1)
        }
    }

    /// How long to wait before trying again: seconds, -1 for the usual, nil when it is not worth it.
    static func pause(_ response: HTTPURLResponse, _ kind: AIError.Kind) -> Double? {
        let status = response.statusCode
        guard [408, 409, 429].contains(status) || status >= 500, kind != .credit, status != 501 else { return nil }
        if response.value(forHTTPHeaderField: "x-should-retry") == "false" { return nil }
        let after = response.value(forHTTPHeaderField: "retry-after") ?? ""
        let asked = response.value(forHTTPHeaderField: "retry-after-ms").flatMap(Double.init).map { $0 / 1000 } ?? Double(after)
            ?? HTTPDates.date(after)?.timeIntervalSinceNow ?? 0
        return asked > 20 ? nil : asked > 0 ? asked : -1
    }
}

private enum HTTPDates {
    static func date(_ text: String) -> Date? {
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = "EEE, dd MMM yyyy HH:mm:ss zzz"
        return format.date(from: text)
    }
}

/// A stream of server-sent events, a byte at a time: gives the data of each when it is complete. What comes
/// after the last blank line was cut off and is never given.
struct ServerEvents {
    private var line: [UInt8] = []
    private var data: [String] = []
    private var wasReturn = false

    mutating func take(_ byte: UInt8) -> String? {
        defer { wasReturn = byte == 0x0D }
        // A line ends with either or both; the second of the two ends nothing more.
        if byte == 0x0A, wasReturn { return nil }
        guard byte == 0x0A || byte == 0x0D else {
            line.append(byte)
            return nil
        }
        defer { line = [] }
        if line.isEmpty {
            defer { data = [] }
            return data.isEmpty ? nil : data.joined(separator: "\n")
        }
        let text = String(decoding: line, as: UTF8.self)
        if text.hasPrefix("data:") {
            let rest = text.dropFirst(5)
            data.append(String(rest.hasPrefix(" ") ? rest.dropFirst() : rest))
        }
        return nil
    }
}
