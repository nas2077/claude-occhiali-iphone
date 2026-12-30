import Foundation

/// The network, played by the tests: every request is kept, and answered with what was laid ready.
final class Stub: URLProtocol, @unchecked Sendable {
    struct Answer {
        var status = 200
        var headers = ["content-type": "application/json"]
        var pieces: [Data] = []
        /// Breaks off after the pieces, or before anything when there are none.
        var error: URLError?
        /// Never ends.
        var hangs = false
        var redirect: String?

        static func json(_ value: JSONValue, _ status: Int = 200, _ headers: [String: String] = [:]) -> Answer {
            Answer(status: status, headers: ["content-type": "application/json"].merging(headers) { $1 }, pieces: [value.data])
        }
        /// Server-sent events, cut into pieces of a few bytes so that every seam is tried.
        static func events(_ list: [JSONValue], named: Bool = true, done: Bool = false, error: URLError? = nil) -> Answer {
            let text = list.map { (named ? "event: \($0["type"]?.string ?? "x")\r\n" : "") + "data: \($0.text)\r\n\r\n" }.joined() + (done ? "data: [DONE]\n\n" : "")
            let bytes = Array(text.utf8)
            return Answer(headers: ["content-type": "text/event-stream; charset=utf-8"], pieces: stride(from: 0, to: bytes.count, by: 7).map { Data(bytes[$0..<min($0 + 7, bytes.count)]) }, error: error)
        }
    }

    struct Asked {
        var url: String
        var headers: [String: String]
        var body: JSONValue
        var at = Date()
    }

    private static let lock = NSLock()
    nonisolated(unsafe) private static var ready: [Answer] = []
    nonisolated(unsafe) private static var kept: [Asked] = []

    nonisolated(unsafe) private static var player: ((JSONValue) -> Answer)?

    static func lay(_ answers: Answer...) { lock.withLock { (ready, kept, player) = (answers, [], nil) } }
    /// Answers by what is asked, for requests that go out side by side.
    static func play(_ answer: @escaping (JSONValue) -> Answer) { lock.withLock { (ready, kept, player) = ([], [], answer) } }
    static var asked: [Asked] { lock.withLock { kept } }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}

    override func startLoading() {
        var body = request.httpBody ?? Data()
        if let stream = request.httpBodyStream {
            stream.open()
            var buffer = [UInt8](repeating: 0, count: 65_536)
            while case let count = stream.read(&buffer, maxLength: buffer.count), count > 0 { body.append(contentsOf: buffer[..<count]) }
            stream.close()
        }
        let headers = (request.allHTTPHeaderFields ?? [:]).reduce(into: [:]) { $0[$1.key.lowercased()] = $1.value }
        let answer = Self.lock.withLock {
            Self.kept.append(Asked(url: request.url?.absoluteString ?? "", headers: headers, body: JSONValue(body) ?? .null))
            if let player = Self.player { return player(JSONValue(body) ?? .null) }
            return Self.ready.isEmpty ? Answer(status: 599) : Self.ready.removeFirst()
        }
        let url = request.url!
        if let to = answer.redirect {
            let head = HTTPURLResponse(url: url, statusCode: 307, httpVersion: "HTTP/1.1", headerFields: ["location": to])!
            client?.urlProtocol(self, wasRedirectedTo: URLRequest(url: URL(string: to)!), redirectResponse: head)
            client?.urlProtocol(self, didReceive: head, cacheStoragePolicy: .notAllowed)
            client?.urlProtocolDidFinishLoading(self)
            return
        }
        if let error = answer.error, answer.pieces.isEmpty { client?.urlProtocol(self, didFailWithError: error); return }
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: url, statusCode: answer.status, httpVersion: "HTTP/1.1", headerFields: answer.headers)!, cacheStoragePolicy: .notAllowed)
        for piece in answer.pieces { client?.urlProtocol(self, didLoad: piece) }
        if answer.hangs { return }
        // What came before the line broke has been read by then.
        if answer.error != nil { Thread.sleep(forTimeInterval: 0.2) }
        if let error = answer.error { client?.urlProtocol(self, didFailWithError: error) } else { client?.urlProtocolDidFinishLoading(self) }
    }
}

final class KeysInMemory: KeyStore, @unchecked Sendable {
    private let lock = NSLock()
    private var all: [String: SecretKey] = [:]
    init(_ all: [String: String] = [:]) { self.all = all.compactMapValues { SecretKey($0) } }
    func key(_ name: String) -> SecretKey? { lock.withLock { all[name] } }
    func keep(_ key: SecretKey?, as name: String) { lock.withLock { all[name] = key } }
}

let testKey = "sk-test-0123456789abcdef"

/// Round figures, so that sums can be read off: they are nobody's real prices.
let prices = AIPrices(date: "2026-12-29", models: [
    "claude-opus-5-5": .init(input: 10, cached: 1, output: 100, search: 0.01), "claude-haiku-5-5": .init(input: 1, cached: 0.1, output: 10, search: 0.01),
])

func asking(system: String = "S", user: String = "hello", maxTokens: Int = 2000, tier: AIRequest.Tier = .smart, purpose: AIRequest.Purpose = .ask,
            quickly: Bool = false, cache: Bool = false, tools: [AITool] = [], webSearches: Int = 0, timeout: Duration = .seconds(8), retries: Int = 0) -> AIRequest {
    AIRequest(purpose: purpose, tier: tier, system: system, user: user, maxTokens: maxTokens, quickly: quickly, cache: cache, tools: tools,
              webSearches: webSearches, timeout: timeout, retries: retries)
}

extension AIProvider {
    func complete(system: String, user: String, json: JSONValue? = nil, retries: Int = 0) async throws -> AIReply {
        var one = asking(system: system, user: user, retries: retries)
        one.schema = json
        return try await ask(one)
    }

    func stream(system: String, user: String) -> AsyncThrowingStream<AIPiece, any Error> { stream(asking(system: system, user: user)) }
}

func freshMeter(now: @escaping @Sendable () -> Date = { Date() }) -> UsageMeter {
    UsageMeter(prices: prices, defaults: UserDefaults(suiteName: "lens-onphone-\(UUID().uuidString)")!, now: now)
}

func client(_ settings: AISettings = AISettings(), meter: UsageMeter = freshMeter()) -> ProviderClient {
    let web = AITransport.plain
    web.protocolClasses = [Stub.self]
    let keys = KeysInMemory(["anthropic": testKey, "openai": testKey, "gemini": testKey])
    return ProviderClient(settings, keys: keys, meter: meter, transport: web)
}

let openai = AISettings(provider: .openai, models: ["smart": "big", "fast": "small"], search: true)
let gemini = AISettings(provider: .gemini, models: ["smart": "big", "fast": "small"], search: true)
let ownServer = AISettings(provider: .compatible, models: ["smart": "local"], baseURL: "http://127.0.0.1:11434/v1/")

enum Say {
    static func claude(_ text: String, stop: String = "end_turn") -> JSONValue {
        ["type": "message", "role": "assistant", "content": [["type": "text", "text": .string(text)]], "stop_reason": .string(stop),
         "usage": ["input_tokens": 10, "cache_read_input_tokens": 5, "cache_creation_input_tokens": 2, "output_tokens": 7]]
    }
    static func openai(_ text: String) -> JSONValue {
        ["status": "completed", "error": .null, "output": [["type": "reasoning"], ["type": "message", "content": [["type": "output_text", "text": .string(text)]]]],
         "usage": ["input_tokens": 11, "output_tokens": 8, "input_tokens_details": ["cached_tokens": 3]]]
    }
    static func gemini(_ text: String) -> JSONValue {
        ["status": "completed", "steps": [["type": "thought"], ["type": "model_output", "content": [["type": "text", "text": .string(text)]]]],
         "usage": ["total_input_tokens": 12, "total_output_tokens": 4, "total_thought_tokens": 5, "total_cached_tokens": 1]]
    }
    static func own(_ text: String) -> JSONValue {
        ["choices": [["message": ["role": "assistant", "content": .string(text)], "finish_reason": "stop"]], "usage": ["prompt_tokens": 13, "completion_tokens": 9]]
    }
}

@MainActor func failure(_ ask: @MainActor () async throws -> Void) async throws -> AIError {
    do { try await ask() } catch let error as AIError { return error }
    throw Wrong(what: "it did not fail")
}

@MainActor func aiTests() async {
    let schema: JSONValue = ["type": "object", "properties": ["title": ["type": "string"], "kind": ["type": "string", "enum": ["a", "b"]]], "required": ["title", "kind"], "additionalProperties": false]
    let tool = AITool(name: "look", description: "Looks.", input: ["type": "object", "properties": ["query": ["type": "string"]], "required": ["query"], "additionalProperties": false])

    await test("Claude is asked as the relay asks it: a plain question, with the fallback") {
        Stub.lay(.json(Say.claude(" Hi. ")))
        let meter = freshMeter()
        let made = try await client(meter: meter).complete(system: "S", user: "hello")
        try same(made, AIReply(text: "Hi.", usage: AIUsage(input: 17, cached: 5, output: 7)))
        let sent = Stub.asked[0]
        try same(sent.url, "https://api.anthropic.com/v1/messages")
        try same(sent.headers.filter { $0.key.hasPrefix("anthropic") || ["x-api-key", "content-type", "authorization"].contains($0.key) },
                 ["anthropic-version": "2026-10-21", "anthropic-beta": "server-side-fallback-2026-07-01", "x-api-key": testKey, "content-type": "application/json"])
        try same(sent.body, ["model": "claude-opus-5-5", "max_tokens": 2000, "fallbacks": "default", "output_config": ["effort": "low"], "system": "S",
                             "messages": [["role": "user", "content": "hello"]]])
        try same([meter.today.requests, meter.today.used.input, meter.today.used.output, meter.today.guessed], [1, 17, 7, 0])
        // Twelve read afresh at $10 a million, five kept ready at $1, seven written at $100.
        try expect(abs(meter.today.dollars - 0.000825) < 1e-9 && meter.today.by["ask"] == meter.today.dollars, "\(meter.today)")
    }

    await test("Claude is asked as the relay asks it: quickly, with tools, for JSON, and on the web") {
        Stub.lay(.json(["content": [["type": "tool_use", "id": "t", "name": "look", "input": ["query": "x"]]], "stop_reason": "tool_use"]))
        let ai = client()
        let sorted = try await ai.ask(asking(system: "S", user: "hello", maxTokens: 300, tier: .fast, quickly: true, cache: true, tools: [tool]))
        try same(sorted.calls, [AICall(name: "look", input: ["query": "x"])])
        try same(sorted.stop, .tool)
        try same(Stub.asked[0].body, ["model": "claude-haiku-5-5", "max_tokens": 300, "thinking": ["type": "disabled"],
                                      "system": [["type": "text", "text": "S", "cache_control": ["type": "ephemeral"]]],
                                      "tools": [["name": "look", "description": "Looks.", "strict": true, "input_schema": tool.input]], "messages": [["role": "user", "content": "hello"]]])
        try expect(Stub.asked[0].headers["anthropic-beta"] == nil, "the fallback header without the fallback")

        Stub.lay(.json(Say.claude("{\"title\":\"T\",\"kind\":\"a\"}")))
        let formed = try await ai.complete(system: "S", user: "hello", json: schema)
        try same(formed.data, ["title": "T", "kind": "a"])
        try same(Stub.asked[0].body["output_config"], ["effort": "low", "format": ["type": "json_schema", "schema": ["type": "object", "properties": ["title": ["type": "string"], "kind": ["enum": ["a", "b"]]], "required": ["title", "kind"], "additionalProperties": false]]])
        try expect(Stub.asked[0].body["fallbacks"] == nil, "fallbacks")

        let search: JSONValue = [["type": "text", "text": "Let me look."], ["type": "server_tool_use", "id": "s"]]
        Stub.lay(.json(["content": search, "stop_reason": "pause_turn"]),
                 .json(["content": [["type": "web_search_tool_result"], ["type": "text", "text": "It is "], ["type": "text", "text": "4."]], "stop_reason": "end_turn"]))
        let found = try await ai.ask(asking(system: "S", user: "hello", maxTokens: 1500, tier: .fast, webSearches: 2))
        try same(found.text, "It is 4.")
        try same(Stub.asked[0].body, ["model": "claude-haiku-5-5", "max_tokens": 1500, "system": "S", "tools": [["type": "web_search_20260318", "name": "web_search", "max_uses": 2]], "messages": [["role": "user", "content": "hello"]]])
        try same(Stub.asked[1].body["messages"], [["role": "user", "content": "hello"], ["role": "assistant", "content": search]])
    }

    await test("OpenAI is asked as the relay asks it") {
        let ai = client(openai)
        Stub.lay(.json(Say.openai("Hi.")))
        let made = try await ai.complete(system: "S", user: "hello")
        try same(made, AIReply(text: "Hi.", usage: AIUsage(input: 11, cached: 3, output: 8)))
        try same(Stub.asked[0].url, "https://api.openai.com/v1/responses")
        try same(Stub.asked[0].headers["authorization"], "Bearer \(testKey)")
        try same(Stub.asked[0].body, ["model": "big", "instructions": "S", "input": "hello", "max_output_tokens": 27000, "store": false, "reasoning": ["effort": "low"]])
        Stub.lay(.json(["status": "completed", "output": [["type": "function_call", "name": "look", "arguments": "{\"query\":\"x\"}"]]]))
        let sorted = try await ai.ask(asking(system: "S", user: "hello", maxTokens: 300, tier: .fast, quickly: true, tools: [tool]))
        try same(sorted.calls, [AICall(name: "look", input: ["query": "x"])])
        try same(Stub.asked[0].body["tools"], [["type": "function", "name": "look", "description": "Looks.", "parameters": tool.input, "strict": true]])
        try same(Stub.asked[0].body["model"], "small")
        Stub.lay(.json(["status": "completed", "output": [["type": "web_search_call"], ["type": "message", "content": [["type": "output_text", "text": "It is 4 ([site.com](https://site.com/a))."]]]]]))
        try same(try await ai.ask(asking(system: "S", user: "hello", webSearches: 2)).text, "It is 4.")
        try same(Stub.asked[0].body["tools"], [["type": "web_search"]])
        try same(Stub.asked[0].body["max_tool_calls"], 2)
        Stub.lay(.json(Say.openai("{\"title\":\"T\",\"kind\":\"b\"}")))
        try same(try await ai.complete(system: "S", user: "hello", json: schema).data, ["title": "T", "kind": "b"])
        try same(Stub.asked[0].body["text"], ["format": ["type": "json_schema", "name": "reply", "schema": schema, "strict": true]])
    }

    await test("Gemini is asked as the relay asks it") {
        let ai = client(gemini)
        Stub.lay(.json(Say.gemini("Hi.")))
        let made = try await ai.complete(system: "S", user: "hello")
        try same(made, AIReply(text: "Hi.", usage: AIUsage(input: 12, cached: 1, output: 9)))
        try same(Stub.asked[0].url, "https://generativelanguage.googleapis.com/v1beta/interactions")
        try same([Stub.asked[0].headers["x-goog-api-key"], Stub.asked[0].headers["api-revision"]], [testKey, "2026-05-20"])
        try same(Stub.asked[0].body, ["model": "big", "system_instruction": "S", "input": "hello", "store": false, "generation_config": ["max_output_tokens": 27000, "thinking_level": "low"]])
        Stub.lay(.json(["status": "requires_action", "steps": [["type": "function_call", "name": "look", "arguments": ["query": "x"]]]]))
        let sorted = try await ai.ask(asking(system: "S", user: "hello", quickly: true, tools: [tool]))
        try same([sorted.calls.first?.name, sorted.stop.rawValue], ["look", "tool"])
        try same(Stub.asked[0].body["generation_config"]?["thinking_level"], "minimal")
        Stub.lay(.json(Say.gemini("{\"title\":\"T\",\"kind\":\"b\"}")))
        _ = try await ai.complete(system: "S", user: "hello", json: schema)
        try same(Stub.asked[0].body["response_format"], ["type": "text", "mime_type": "application/json", "schema": schema])
        Stub.lay(.json(Say.gemini("4")))
        _ = try await ai.ask(asking(system: "S", user: "hello", webSearches: 1))
        try same(Stub.asked[0].body["tools"], [["type": "google_search"]])
    }

    await test("a server of one's own is asked as the relay asks it, key or none, and its thinking is left out") {
        Stub.lay(.json(Say.own("<think>hm</think>\nHi.")))
        let ai = client(ownServer)
        try same(try await ai.complete(system: "S", user: "hello").text, "Hi.")
        try same(Stub.asked[0].url, "http://127.0.0.1:11434/v1/chat/completions")
        try expect(Stub.asked[0].headers["authorization"] == nil, "a key from nowhere")
        try same(Stub.asked[0].body, ["model": "local", "max_tokens": 8192, "stream": false, "messages": [["role": "system", "content": "S"], ["role": "user", "content": "hello"]]])
        // It does not know JSON schemas and says so: asked again without, in words, and not offered one afterwards.
        Stub.lay(.json(["error": ["message": "response_format json_schema is not supported"]], 400), .json(Say.own("Sure: {\"title\":\"T\",\"kind\":\"a\",\"more\":1}")), .json(Say.own("{\"title\":\"T\",\"kind\":\"a\"}")))
        try same(try await ai.complete(system: "S", user: "hello", json: schema).data, ["title": "T", "kind": "a"])
        _ = try await ai.complete(system: "S", user: "hello", json: schema)
        try same(Stub.asked.map { $0.body["response_format"]?["type"]?.string }, ["json_schema", "json_object", "json_object"])
        // JSON that does not fit is asked for once more, with the reason.
        Stub.lay(.json(Say.own("{\"title\":\"T\",\"kind\":\"z\"}")), .json(Say.own("no")))
        try expect(try await ai.complete(system: "S", user: "hello", json: schema).data == nil, "bad JSON was taken")
        try expect(Stub.asked.count == 2 && Stub.asked[1].body.text.contains("must be one of a, b"), Stub.asked.last?.body.text ?? "")
    }

    await test("answers come in as they are written, from every provider") {
        let words = ["The cap", "ital is Par", "is \u{1F5FC}."]
        let claude: [JSONValue] = [["type": "message_start", "message": ["usage": ["input_tokens": 10, "output_tokens": 1]]], ["type": "ping"], ["type": "content_block_start", "index": 0],
                                   ["type": "content_block_delta", "delta": ["type": "thinking_delta", "thinking": "hm"]]]
            + words.map { ["type": "content_block_delta", "delta": ["type": "text_delta", "text": .string($0)]] }
            + [["type": "message_delta", "delta": ["stop_reason": "end_turn"], "usage": ["output_tokens": 7]], ["type": "message_stop"]]
        let responses: [JSONValue] = words.map { ["type": "response.output_text.delta", "delta": .string($0)] } + [["type": "response.completed", "response": Say.openai(words.joined())]]
        let interactions: [JSONValue] = [["event_type": "step.delta", "delta": ["type": "thought", "text": "hm"]]] + words.map { ["event_type": "step.delta", "delta": ["type": "text", "text": .string($0)]] }
            + [["event_type": "interaction.completed", "interaction": ["status": "completed", "usage": ["total_input_tokens": 12, "total_output_tokens": 9]]]]
        let own: [JSONValue] = (["<th", "ink>hm</thi", "nk>\n"] + words).map { ["choices": [["delta": ["content": .string($0)], "finish_reason": .null]]] } + [["choices": [["delta": [:], "finish_reason": "stop"]]]]
        for (settings, events, input) in [(AISettings(), claude, 10), (openai, responses, 11), (gemini, interactions, 12), (ownServer, own, nil)] as [(AISettings, [JSONValue], Int?)] {
            let name = settings.provider.rawValue
            Stub.lay(.events(events, named: settings.provider != .compatible, done: settings.provider == .compatible))
            let meter = freshMeter()
            var pieces: [String] = []
            var done: AIReply?
            for try await piece in client(settings, meter: meter).stream(system: "S", user: "hello") {
                switch piece {
                case .text(let more): pieces.append(more)
                case .done(let reply): done = reply
                }
            }
            try same(pieces, words, name)
            try same(done?.text, "The capital is Paris \u{1F5FC}.", name)
            try same(done?.stop, .end, name)
            try same(Stub.asked[0].body["stream"], true, name)
            if let input { try same(meter.today.used.input, input, name) } else { try same(meter.today.guessed, 1, name) }
        }
        try expect(Stub.asked[0].url.hasSuffix("/chat/completions"), "")
    }

    await test("a stream that breaks off, or carries an error, is an error and is not begun again") {
        let start: [JSONValue] = [["type": "message_start", "message": ["usage": ["input_tokens": 10, "output_tokens": 1]]], ["type": "content_block_delta", "delta": ["type": "text_delta", "text": "The"]]]
        for (answer, kind) in [(Stub.Answer.events(start), AIError.Kind.cut), (.events(start, error: URLError(.networkConnectionLost)), .cut),
                               (.events(start + [["type": "error", "error": ["type": "overloaded_error", "message": "x"]]]), .server)] {
            Stub.lay(answer, .json(Say.claude("again")))
            let meter = freshMeter()
            var got = ""
            let error = try await failure { for try await case .text(let more) in client(meter: meter).stream(system: "S", user: "hello") { got += more } }
            try same(error.kind, kind)
            try same([got, "\(Stub.asked.count)", "\(meter.today.used.input)"], ["The", "1", "10"])
        }
    }

    await test("what goes wrong is said in plain words, and nothing of what the provider wrote is passed on") {
        let secret = "marker \(testKey)"
        func body(_ type: String, _ code: String = "") -> JSONValue { ["error": ["type": .string(type), "code": .string(code), "message": .string(secret)]] }
        for (settings, answer, kind, tries) in [
            (AISettings(), Stub.Answer.json(body("authentication_error"), 401), AIError.Kind.key, 1),
            (AISettings(), .json(["error": ["type": "invalid_request_error", "message": "Your credit balance is too low"]], 400), .credit, 1),
            (AISettings(), .json(body("billing_error"), 402), .credit, 1), (AISettings(), .json(body("not_found_error"), 404), .model, 1),
            (AISettings(), .json(body("invalid_request_error"), 400), .request, 1), (openai, .json(body("insufficient_quota", "insufficient_quota"), 429), .credit, 1),
            (openai, .json(body("", "context_length_exceeded"), 400), .length, 1), (gemini, .json([body("", "x")], 403), .key, 1),
            (AISettings(), .json(["hello": 1]), .garbled, 1), (AISettings(), Stub.Answer(pieces: [Data("<html>marker".utf8)]), .garbled, 1),
            (AISettings(), Stub.Answer(error: URLError(.notConnectedToInternet)), .reach, 3), (AISettings(), Stub.Answer(redirect: "https://example.com/v1/messages"), .request, 1),
        ] {
            Stub.lay(answer, answer, answer, answer)
            let error = try await failure { _ = try await client(settings).complete(system: "S", user: "hello", retries: 2) }
            try same(error.kind, kind, error.message)
            try same(Stub.asked.count, tries, "tries for \(kind)")
            try expect(!"\(error) \(error.localizedDescription)".contains("marker") && !"\(error)".contains(testKey), "\(error)")
            log("     \(kind.rawValue): \(error.message) [\(error.lens)]")
        }
    }

    await test("a refusal is an answer with no words, however the provider puts it") {
        for (settings, answer) in [
            (AISettings(), Stub.Answer.json(Say.claude("I", stop: "refusal"))), (openai, .json(["status": "completed", "output": [["type": "message", "content": [["type": "refusal", "refusal": "no"]]]]])),
            (openai, .json(["error": ["code": "content_policy_violation"]], 400)), (gemini, .json(["status": "failed", "error": ["code": "safety"]])),
            (ownServer, .json(["choices": [["message": ["content": ""], "finish_reason": "content_filter"]]])),
        ] {
            Stub.lay(answer)
            let made = try await client(settings).complete(system: "S", user: "hello")
            try same(made.stop, .refusal, settings.provider.rawValue)
            try same(try await failure { _ = try made.words() }.kind, .blocked)
        }
    }

    await test("busy or broken is tried again after a while, as often as the request says") {
        Stub.lay(.json(["error": [:]], 429, ["retry-after": "0.3"]), .json(["error": [:]], 500), .json(Say.claude("Hi.")))
        let meter = freshMeter()
        try same(try await client(meter: meter).complete(system: "S", user: "hello", retries: 2).text, "Hi.")
        let times = Stub.asked.map(\.at)
        let waits = zip(times, times.dropFirst()).map { $1.timeIntervalSince($0) }
        try expect(waits.count == 2 && waits[0] >= 0.29 && waits[0] < 0.7 && waits[1] >= 0.7 && waits[1] < 1.6, "\(waits)")
        try same(meter.today.requests, 3)
        for (answer, kind, tries) in [(Stub.Answer.json([:], 429), AIError.Kind.rate, 3), (.json([:], 529), .server, 3), (.json([:], 429, ["retry-after": "60"]), .rate, 1), (.json([:], 500, ["x-should-retry": "false"]), .server, 1)] {
            Stub.lay(answer, answer, answer, answer)
            try same(try await failure { _ = try await client().complete(system: "S", user: "hello", retries: 2) }.kind, kind)
            try same(Stub.asked.count, tries)
        }
        Stub.lay(.json([:], 500), .json(Say.claude("Hi.")))
        _ = try await failure { _ = try await client().ask(asking(system: "S", user: "hello")) }
        try same(Stub.asked.count, 1)
    }

    await test("one that never answers is given up on in time, and a question can be called off") {
        Stub.lay(Stub.Answer(pieces: [Data("{".utf8)], hangs: true))
        let began = Date()
        let error = try await failure { _ = try await client().ask(asking(timeout: .seconds(1))) }
        try expect(error.kind == .timeout && Date().timeIntervalSince(began) < 1.8, "\(error) after \(Date().timeIntervalSince(began))")
        Stub.lay(Stub.Answer(hangs: true))
        let asking = Task { try await client().complete(system: "S", user: "hello") }
        try await Task.sleep(for: .milliseconds(200))
        asking.cancel()
        let stopped = Date()
        if case .failure(let error) = await asking.result { try expect(error is CancellationError, "\(error)") } else { throw Wrong(what: "it answered") }
        try expect(Date().timeIntervalSince(stopped) < 1 && Stub.asked.count == 1, "it went on")
    }

    await test("a dollar a day and no more: the count outlives a restart, starts again at midnight, and cards stop first") {
        let clock = Clock()
        let name = "lens-onphone-\(UUID().uuidString)"
        func meter() -> UsageMeter { UsageMeter(prices: prices, defaults: UserDefaults(suiteName: name)!, now: { clock.now }) }
        defer { UserDefaults.standard.removePersistentDomain(forName: name) }
        let one = meter()
        try same(one.cap, .init(dollars: 1, cardsShare: 0.8, requests: 500))
        let opus = "claude-opus-5-5"
        // Set aside what it could come to ($0.20 for the most it may write), then count what it came to.
        let first = try one.reserve(.cards, model: opus, input: 0, output: 2000, searches: 0)
        let others = try (0..<3).map { _ in try one.reserve(.cards, model: opus, input: 0, output: 2000, searches: 0) }
        try same(try await failure { _ = try one.reserve(.cards, model: opus, input: 0, output: 2000, searches: 0) }.kind, .cap)
        let question = try one.reserve(.ask, model: opus, input: 0, output: 1999, searches: 0)
        try same(try await failure { _ = try one.reserve(.ask, model: opus, input: 0, output: 2000, searches: 0) }.kind, .cap)
        one.settle(first, AIUsage(output: 7900))
        for each in others + [question] { one.settle(each, nil) }
        try expect(abs(one.today.dollars - 0.79) < 1e-9, "\(one.today)")
        try same(try await failure { _ = try one.reserve(.cards, model: opus, input: 0, output: 200, searches: 0) }.kind, .cap)

        // The same through a client: nothing is sent over the limit.
        Stub.lay(.json(Say.claude("a")), .json(Say.claude("b")))
        let ai = client(meter: one)
        _ = try await ai.complete(system: "S", user: "hello")
        one.settle(try one.reserve(.ask, model: opus, input: 0, output: 1, searches: 1), AIUsage(searches: 2))
        let error = try await failure { _ = try await ai.complete(system: "S", user: "hello") }
        try same([error.kind.rawValue, error.lens], ["cap", "Daily AI limit reached"])
        try same(Stub.asked.count, 1)

        let again = meter()
        try same(again.today, one.today)
        try same(Set(again.today.by.keys), ["cards", "ask"])
        clock.now += 86_400
        try same(again.today.dollars, 0)
        _ = try again.reserve(.ask, model: opus, input: 0, output: 2000, searches: 0)
        try same(again.days.count, 2)
    }

    await test("a model with no known price is counted by requests") {
        let meter = freshMeter()
        for _ in 0..<500 { meter.settle(try meter.reserve(.ask, model: "local", input: 9, output: 9, searches: 0), AIUsage(input: 9, output: 9)) }
        try same(try await failure { _ = try meter.reserve(.ask, model: "local", input: 9, output: 9, searches: 0) }.kind, .cap)
        _ = try meter.reserve(.ask, model: "claude-haiku-5-5", input: 9, output: 9, searches: 0)
        try same([meter.today.dollars, Double(meter.today.used.output)], [0, 4500])
    }

    await test("a key cannot be printed, goes only where it belongs, and is kept on this phone alone") {
        let key = SecretKey(" \(testKey)\n")!
        try same([key.value, key.lastFour], [testKey, "cdef"])
        try expect(!"\(key) \(String(reflecting: key)) \([key])".contains("0123"), "printed: \([key])")
        var dumped = ""
        dump(key, to: &dumped)
        try expect(!dumped.contains("0123"), dumped)
        for bad in ["", "  ", "two words", "k\u{00E9}y"] { try expect(SecretKey(bad) == nil, bad) }
        for line in ["sent \(testKey) off", "Authorization: Bearer abcdefgh.ijk", "x-api-key: zzz999", "?key=AIzaSyD123456789 x", "sk-ant-api03-abcdefghij"] {
            let clean = OnPhoneLog.clean(line)
            try expect(clean.contains("(key)") && !["0123", "abcdefgh", "zzz999", "AIza"].contains { clean.contains($0) }, clean)
        }
        try same(OnPhoneLog.clean("ai: answered in 412 ms, end"), "ai: answered in 412 ms, end")
        let store = KeychainKeyStore()
        let put = store.attributes(key), ask = store.query("openai")
        try same(put[kSecAttrAccessible] as? String, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly as String)
        try same(ask[kSecAttrSynchronizable] as? Bool, false)
        try same(ask[kSecAttrAccount] as? String, "openai")
        // The key for one server is not the key for another.
        var other = ownServer
        other.baseURL = "https://ai.example.com/v1"
        try expect(other.keyName != ownServer.keyName && ownServer.keyName.contains("127.0.0.1:11434"), other.keyName)
        try same(try await failure { _ = try await ProviderClient(AISettings(), keys: KeysInMemory(), meter: freshMeter()).complete(system: "S", user: "hello") }.kind, .noKey)
    }

    await test("settings that cannot work are said before anything is sent") {
        Stub.lay()
        for (settings, sign) in [(AISettings(provider: .openai), "name of the OpenAI model"), (AISettings(provider: .compatible, models: ["smart": "m"], baseURL: "http://ai.example.com/v1"), "https://"),
                                 (AISettings(provider: .compatible, models: ["smart": "m"], baseURL: "nonsense"), "not an address"), (AISettings(provider: .gemini, models: ["smart": "<name>"]), "not a model name")] {
            let error = try await failure { _ = try await client(settings).complete(system: "S", user: "hello") }
            try expect(error.kind == .settings && error.message.contains(sign), error.message)
        }
        try same(Stub.asked.count, 0)
        for host in ["localhost", "10.1.2.3", "192.168.0.4", "172.16.0.1", "100.100.1.1", "desk", "desk.tail1.ts.net", "::1", "fd00::1"] { try expect(AISettings.nearby(host), host) }
        for host in ["8.8.8.8", "172.32.0.1", "100.128.0.1", "example.com", "10.0.0.1.example.com", "ts.net.example.com"] { try expect(!AISettings.nearby(host), host) }
        try same(AISettings.address("https://u:p@example.com"), nil)
    }
}

final class Clock: @unchecked Sendable {
    private let lock = NSLock()
    private var time = Date(timeIntervalSince1970: 1_800_000_000)
    var now: Date {
        get { lock.withLock { time } }
        set { lock.withLock { time = newValue } }
    }
}
