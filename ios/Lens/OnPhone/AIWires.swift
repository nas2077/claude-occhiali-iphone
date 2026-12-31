import Foundation

/// How each provider is spoken to: what is sent, and what is made of what comes back. Field for field what
/// the relay sends (relay/llm-claude.mjs, llm-openai.mjs, llm-gemini.mjs); the names are from there and are
/// not to be guessed at here.
protocol AIWire: Sendable {
    func build(_ asked: WireAsk) -> WireCall
    /// nil when it is not an answer at all.
    func read(_ value: JSONValue, _ asked: WireAsk) throws -> WireRead?
    func gatherer() -> any WireGatherer
}

struct WireAsk: Sendable {
    var model: String
    var system: String
    var user: String
    var prima: [Battuta] = []
    var limit: Int
    /// The provider's own word for how hard to think; empty to say nothing of it.
    var effort = ""
    var quickly = false
    var cache = false
    var tools: [AITool] = []
    var searches = 0
    var schema: JSONValue?
    /// Any JSON object will do.
    var json = false
    var stream = false
    /// Claude: another Claude model answers when this one cannot.
    var fallbacks = false
    /// Claude: what a paused turn had written, sent back so that it goes on.
    var paused: JSONValue?
}

struct WireCall: Sendable {
    var url: String
    var headers: [String: String] = [:]
    var body: JSONValue
}

struct WireRead: Sendable {
    var reply: AIReply
    var paused: JSONValue?
}

/// Puts an answer together from a stream of events.
protocol WireGatherer {
    /// The words this event brings, and the whole answer once it is complete.
    mutating func take(_ event: JSONValue) throws -> (text: String, done: AIReply?)
    /// The stream is over: the answer, or nil when it was cut off.
    mutating func end() -> AIReply?
    /// What is known to have been used so far.
    var usage: AIUsage? { get }
}

/// A failure with what the provider wrote about it, which goes no further than `ProviderClient`.
struct WireFailure: Error {
    var error: AIError
    var about = ""
    /// Seconds to wait before trying again; nil when it is not worth it.
    var again: Double?

    /// relay/llm-http.mjs, `failed`. `said` is the provider's own { code, type, message, param }.
    static func from(_ label: String, _ model: String, status: Int, said: JSONValue) -> WireFailure {
        let word = { (name: String) in said[name]?.string ?? said[name]?.int.map(String.init) ?? "" }
        let (code, type, message, param) = (word("code").lowercased(), word("type").lowercased(), word("message"), word("param"))
        func fits(_ text: String, _ pattern: String) -> Bool { text.range(of: pattern, options: [.regularExpression, .caseInsensitive]) != nil }
        let noCredit = "^(insufficient_quota|credit_balance_exhausted|payment_required|billing_error|billing_hard_limit_reached|\\w+_(spend|usage)_limit_exceeded)$"
        let blocked = "^(safety|recitation|language|prohibited_content|spii|blocklist|content_blocked|content_filter|content_policy_violation|invalid_prompt)$"
        let about = "\(param) \(code) \(message)"
        func made(_ kind: AIError.Kind, _ words: String) -> WireFailure { WireFailure(error: AIError(kind: kind, message: words), about: about) }

        // Il conto ChatGPT ha i suoi errori (developers.openai.com/siwc).
        switch code {
        case "subscription_sharing_user_not_eligible": return made(.credit, "Per usare ChatGPT qui serve l’abbonamento Plus o Pro.")
        case "subscription_sharing_usage_limit_exceeded": return made(.credit, "Hai finito l’uso di ChatGPT per adesso. Riprova più tardi.")
        case "subscription_sharing_usage_unavailable": return made(.server, "ChatGPT non riesce a controllare il tuo abbonamento. Riprova tra poco.")
        case "subscription_sharing_unsupported_capability": return made(.request, "\(label) non ha accettato la richiesta.")
        default: break
        }
        if fits(code, blocked) { return made(.blocked, "\(label) ha rifiutato la richiesta.") }
        if status == 402 || fits(code, noCredit) || fits(type, noCredit) || (status == 400 && fits(message, "credit balance")) {
            return made(.credit, "\(label): il tuo account ha finito il credito o ha raggiunto il limite.")
        }
        if status == 401 || status == 403 || code == "authentication" || ["authentication_error", "permission_error"].contains(type) {
            return made(.key, "\(label) non ha accettato la tua chiave. Controllala nelle Impostazioni.")
        }
        if status == 429 || code == "rate_limit_exceeded" || type == "rate_limit_error" {
            return made(.rate, "\(label) sta ricevendo troppe richieste. Riprova tra poco.")
        }
        if status == 404 { return made(.model, "\(label) non conosce il modello \u{201C}\(model)\u{201D}, oppure l'indirizzo è sbagliato.") }
        if status == 413 || (status == 400 && fits("\(code) \(param) \(message)", "context.{0,20}(length|window|size)|max(imum)?[_ ](\\w+[_ ])?(tokens|context)|too many tokens|too long")) {
            return made(.length, "\(label): testo troppo lungo per il modello \u{201C}\(model)\u{201D}.")
        }
        if (300..<400).contains(status) { return made(.request, "\(label) ha girato la richiesta a un altro indirizzo. L'app non lo segue.") }
        if [400, 422, 501].contains(status) { return made(.request, "\(label) non ha accettato la richiesta.") }
        return made(.server, "\(label) ha un problema in questo momento\(status > 0 ? " (\(status))" : ""). Riprova tra poco.")
    }
}

private func joined(_ parts: [JSONValue], _ type: String) -> String {
    parts.filter { $0["type"]?.string == type }.compactMap { $0["text"]?.string }.joined()
}

private func trimmed(_ text: String) -> String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

/// The input of a tool call, sent as JSON in a string.
private func parsed(_ given: JSONValue?) -> JSONValue {
    if let text = given?.string { return JSONValue(text).flatMap { $0.object == nil ? nil : $0 } ?? [:] }
    return given?.object == nil ? [:] : given ?? [:]
}

extension AIUsage {
    /// To be filled in by `AITransport`.
    static let unknown = AIUsage(guessed: true)
}

// MARK: Claude

struct ClaudeWire: AIWire {
    var base: String
    var key: SecretKey?
    var label = AISettings.Provider.anthropic.label
    static let version = "2026-10-21"
    static let fallbackBeta = "server-side-fallback-2026-07-01"

    func build(_ asked: WireAsk) -> WireCall {
        var body: [String: JSONValue] = [
            "model": .string(asked.model), "max_tokens": .int(asked.limit),
            "system": asked.cache ? [["type": "text", "text": .string(asked.system), "cache_control": ["type": "ephemeral"]]] : .string(asked.system),
        ]
        var messages: [JSONValue] = [["role": "user", "content": .string(asked.user)]]
        if let paused = asked.paused { messages.append(["role": "assistant", "content": paused]) }
        body["messages"] = .array(messages)
        var output: [String: JSONValue] = [:]
        if !asked.effort.isEmpty { output["effort"] = .string(asked.effort) }
        if let schema = asked.schema { output["format"] = ["type": "json_schema", "schema": Self.strict(schema)] }
        if !output.isEmpty { body["output_config"] = .object(output) }
        if asked.fallbacks { body["fallbacks"] = "default" }
        if asked.quickly { body["thinking"] = ["type": "disabled"] }
        if asked.searches > 0 {
            body["tools"] = [["type": "web_search_20260318", "name": "web_search", "max_uses": .int(asked.searches)]]
        } else if !asked.tools.isEmpty {
            body["tools"] = .array(asked.tools.map {
                ["name": .string($0.name), "description": .string($0.description), "strict": true, "input_schema": $0.input]
            })
        }
        if asked.stream { body["stream"] = true }
        var headers = ["anthropic-version": Self.version]
        if asked.fallbacks { headers["anthropic-beta"] = Self.fallbackBeta }
        if let key { headers["x-api-key"] = key.value }
        return WireCall(url: base + "/messages", headers: headers, body: .object(body))
    }

    /// As Anthropic's own library sends a schema: a list of choices stands without its type.
    static func strict(_ schema: JSONValue) -> JSONValue {
        guard var fields = schema.object else { return schema }
        if fields["enum"] != nil { fields["type"] = nil }
        if let items = fields["items"] { fields["items"] = strict(items) }
        if let inner = fields["properties"]?.object { fields["properties"] = .object(inner.mapValues(strict)) }
        return .object(fields)
    }

    fileprivate static func stop(_ reason: String?) -> AIReply.Stop {
        ["end_turn": .end, "max_tokens": .max, "refusal": .refusal, "tool_use": .tool][reason ?? ""] ?? .other
    }

    fileprivate static func usage(_ value: JSONValue?) -> AIUsage? {
        guard let value, let input = value["input_tokens"]?.int else { return nil }
        let cached = value["cache_read_input_tokens"]?.int ?? 0
        return AIUsage(input: input + cached + (value["cache_creation_input_tokens"]?.int ?? 0), cached: cached, output: value["output_tokens"]?.int ?? 0,
                       searches: value["server_tool_use"]?["web_search_requests"]?.int ?? 0)
    }

    func read(_ value: JSONValue, _ asked: WireAsk) throws -> WireRead? {
        guard let content = value["content"]?.array else { return nil }
        // After a search, what it wrote last: anything before that is it saying what it is about to look up.
        let from = asked.searches > 0 ? (content.lastIndex { $0["type"]?.string != "text" }).map { $0 + 1 } ?? 0 : 0
        let reason = value["stop_reason"]?.string
        return WireRead(
            reply: AIReply(
                text: trimmed(joined(Array(content[from...]), "text")),
                calls: content.filter { $0["type"]?.string == "tool_use" }.map { AICall(name: $0["name"]?.string ?? "", input: parsed($0["input"])) },
                stop: Self.stop(reason), usage: Self.usage(value["usage"]) ?? .unknown
            ),
            paused: reason == "pause_turn" ? .array(content) : nil
        )
    }

    func gatherer() -> any WireGatherer { Gatherer(label: label) }

    private struct Gatherer: WireGatherer {
        let label: String
        var text = ""
        var stop: String?
        var usage: AIUsage?

        mutating func take(_ event: JSONValue) throws -> (text: String, done: AIReply?) {
            switch event["type"]?.string {
            case "message_start": usage = ClaudeWire.usage(event["message"]?["usage"])
            case "content_block_delta" where event["delta"]?["type"]?.string == "text_delta":
                let more = event["delta"]?["text"]?.string ?? ""
                text += more
                return (more, nil)
            case "message_delta":
                stop = event["delta"]?["stop_reason"]?.string ?? stop
                let now = event["usage"]
                usage = ClaudeWire.usage(now) ?? usage
                if let output = now?["output_tokens"]?.int { usage = usage ?? AIUsage(); usage?.output = output }
            case "error": throw WireFailure.from(label, "", status: 0, said: event["error"] ?? .null)
            case "message_stop": return ("", AIReply(text: trimmed(text), stop: ClaudeWire.stop(stop), usage: usage ?? .unknown))
            default: break
            }
            return ("", nil)
        }

        mutating func end() -> AIReply? { nil }
    }
}

// MARK: OpenAI

struct ResponsesWire: AIWire {
    var base: String
    var key: SecretKey?
    var label = AISettings.Provider.openai.label
    /// Col conto ChatGPT si può mandare meno: sempre a pezzi, senza limiti di lunghezza, e la conversazione tutta intera ogni volta.
    var conto = false

    private func colConto(_ asked: WireAsk) -> WireCall {
        func detto(_ chi: String, _ testo: String) -> JSONValue { ["role": .string(chi), "content": .string(testo)] }
        var body: [String: JSONValue] = [
            "model": .string(asked.model), "instructions": .string(asked.system), "store": false, "stream": true,
            "input": .array(asked.prima.flatMap { [detto("user", $0.domanda), detto("assistant", $0.risposta)] } + [detto("user", asked.user)]),
        ]
        if !asked.effort.isEmpty { body["reasoning"] = ["effort": .string(asked.effort)] }
        if asked.searches > 0 { body["tools"] = [["type": "web_search"]] }
        if let schema = asked.schema {
            body["text"] = ["format": ["type": "json_schema", "name": "reply", "schema": schema, "strict": true]]
        } else if asked.json {
            body["text"] = ["format": ["type": "json_object"]]
        }
        return WireCall(url: base + "/responses", headers: bearer(key), body: .object(body))
    }

    func build(_ asked: WireAsk) -> WireCall {
        if conto { return colConto(asked) }
        var body: [String: JSONValue] = [
            "model": .string(asked.model), "instructions": .string(asked.system), "input": .string(asked.user), "max_output_tokens": .int(asked.limit),
            // Otherwise OpenAI keeps each answer for a month.
            "store": false,
        ]
        if !asked.effort.isEmpty { body["reasoning"] = ["effort": .string(asked.effort)] }
        if asked.searches > 0 {
            body["tools"] = [["type": "web_search"]]
            body["max_tool_calls"] = .int(asked.searches)
        } else if !asked.tools.isEmpty {
            body["tools"] = .array(asked.tools.map {
                ["type": "function", "name": .string($0.name), "description": .string($0.description), "parameters": $0.input, "strict": true]
            })
        }
        if let schema = asked.schema {
            body["text"] = ["format": ["type": "json_schema", "name": "reply", "schema": schema, "strict": true]]
        } else if asked.json {
            body["text"] = ["format": ["type": "json_object"]]
        }
        if asked.stream { body["stream"] = true }
        return WireCall(url: base + "/responses", headers: bearer(key), body: .object(body))
    }

    func read(_ value: JSONValue, _ asked: WireAsk) throws -> WireRead? {
        try Self.read(value, label, asked.model).map { WireRead(reply: $0) }
    }

    fileprivate static func read(_ value: JSONValue, _ label: String, _ model: String) throws -> AIReply? {
        let status = value["status"]?.string
        if status == "failed" || value["error"]?.isNothing == false {
            throw WireFailure.from(label, model, status: 0, said: value["error"] ?? .null)
        }
        guard let output = value["output"]?.array else { return nil }
        // After a search, what it wrote last.
        let from = (output.lastIndex { $0["type"]?.string == "web_search_call" }).map { $0 + 1 } ?? 0
        let said = output[from...].filter { $0["type"]?.string == "message" }.flatMap { $0["content"]?.array ?? [] }
        let calls = output.filter { $0["type"]?.string == "function_call" }.map { AICall(name: $0["name"]?.string ?? "", input: parsed($0["arguments"])) }
        let why = value["incomplete_details"]?["reason"]?.string
        let stop: AIReply.Stop = said.contains { $0["type"]?.string == "refusal" } || why == "content_filter" ? .refusal
            : status == "incomplete" ? (why == "max_output_tokens" ? .max : .other) : calls.isEmpty ? .end : .tool
        let used = value["usage"]
        let usage = used?["input_tokens"]?.int.map {
            AIUsage(input: $0, cached: used?["input_tokens_details"]?["cached_tokens"]?.int ?? 0, output: used?["output_tokens"]?.int ?? 0,
                    searches: output.count { $0["type"]?.string == "web_search_call" })
        }
        return AIReply(text: trimmed(joined(said, "output_text")), calls: calls, stop: stop, usage: usage ?? .unknown)
    }

    func gatherer() -> any WireGatherer { Gatherer(label: label) }

    private struct Gatherer: WireGatherer {
        let label: String
        var text = ""
        var usage: AIUsage?

        mutating func take(_ event: JSONValue) throws -> (text: String, done: AIReply?) {
            switch event["type"]?.string {
            case "response.output_text.delta":
                let more = event["delta"]?.string ?? ""
                text += more
                return (more, nil)
            case "error": throw WireFailure.from(label, "", status: 0, said: event["error"] ?? event)
            case "response.failed": throw WireFailure.from(label, "", status: 0, said: event["response"]?["error"] ?? .null)
            case "response.completed", "response.incomplete":
                guard var made = try ResponsesWire.read(event["response"] ?? .null, label, "") else { return ("", nil) }
                if made.text.isEmpty { made.text = trimmed(text) }
                usage = made.usage
                return ("", made)
            default: return ("", nil)
            }
        }

        mutating func end() -> AIReply? { nil }
    }
}

private func bearer(_ key: SecretKey?) -> [String: String] { key.map { ["authorization": "Bearer \($0.value)"] } ?? [:] }

// MARK: Any server that speaks OpenAI's Chat Completions

struct CompletionsWire: AIWire {
    var base: String
    var key: SecretKey?
    var label = AISettings.Provider.compatible.label

    func build(_ asked: WireAsk) -> WireCall {
        var body: [String: JSONValue] = [
            "model": .string(asked.model),
            "messages": [["role": "system", "content": .string(asked.system)], ["role": "user", "content": .string(asked.user)]],
            // The newer max_completion_tokens is not known to every such server.
            "max_tokens": .int(asked.limit), "stream": .bool(asked.stream),
        ]
        if !asked.effort.isEmpty { body["reasoning_effort"] = .string(asked.effort) }
        if !asked.tools.isEmpty {
            body["tools"] = .array(asked.tools.map {
                ["type": "function", "function": ["name": .string($0.name), "description": .string($0.description), "parameters": $0.input]]
            })
        }
        if let schema = asked.schema {
            body["response_format"] = ["type": "json_schema", "json_schema": ["name": "reply", "strict": true, "schema": schema]]
        } else if asked.json {
            body["response_format"] = ["type": "json_object"]
        }
        return WireCall(url: base + "/chat/completions", headers: bearer(key), body: .object(body))
    }

    private static func failure(_ label: String, _ model: String, _ error: JSONValue) -> WireFailure {
        .from(label, model, status: 0, said: error.string.map { ["message": .string($0)] } ?? error)
    }

    private static func stop(_ reason: String?, _ calls: [AICall]) -> AIReply.Stop {
        reason == "content_filter" ? .refusal : reason == "length" ? .max : calls.isEmpty ? .end : .tool
    }

    private static func usage(_ value: JSONValue?) -> AIUsage? {
        value?["prompt_tokens"]?.int.map {
            AIUsage(input: $0, cached: value?["prompt_tokens_details"]?["cached_tokens"]?.int ?? 0, output: value?["completion_tokens"]?.int ?? 0)
        }
    }

    /// Some models on a server of one's own write their thinking in front of the answer. An answer that never came
    /// out of its thinking is no answer.
    static func withoutThinking(_ text: String) -> String {
        if let end = text.range(of: "</think>", options: .backwards) { return trimmed(String(text[end.upperBound...])) }
        return trimmed(text).hasPrefix("<think>") ? "" : trimmed(text)
    }

    func read(_ value: JSONValue, _ asked: WireAsk) throws -> WireRead? {
        if let error = value["error"], !error.isNothing { throw Self.failure(label, asked.model, error) }
        guard let first = value["choices"]?[0], let message = first["message"], message.object != nil else { return nil }
        let calls = (message["tool_calls"]?.array ?? []).compactMap(\.["function"]).map { AICall(name: $0["name"]?.string ?? "", input: parsed($0["arguments"])) }
        let refused = message["refusal"]?.string?.isEmpty == false
        return WireRead(reply: AIReply(
            text: Self.withoutThinking(message["content"]?.string ?? ""), calls: calls,
            stop: refused ? .refusal : Self.stop(first["finish_reason"]?.string, calls), usage: Self.usage(value["usage"]) ?? .unknown
        ))
    }

    func gatherer() -> any WireGatherer { Gatherer(label: label) }

    private struct Gatherer: WireGatherer {
        let label: String
        var text = ""
        var shown = 0
        var refused = false
        var reason: String?
        var usage: AIUsage?

        mutating func take(_ event: JSONValue) throws -> (text: String, done: AIReply?) {
            if let error = event["error"], !error.isNothing { throw CompletionsWire.failure(label, "", error) }
            usage = CompletionsWire.usage(event["usage"]) ?? usage
            guard let first = event["choices"]?[0] else { return ("", nil) }
            text += first["delta"]?["content"]?.string ?? ""
            if first["delta"]?["refusal"]?.string?.isEmpty == false { refused = true }
            reason = first["finish_reason"]?.string ?? reason
            return (fresh(), nil)
        }

        /// What may be shown and has not been: nothing while it is thinking, or may be about to.
        private mutating func fresh() -> String {
            let start = text.drop(while: \.isWhitespace)
            var from = start.startIndex
            if start.hasPrefix("<think>") {
                guard let end = text.range(of: "</think>") else { return "" }
                from = text[end.upperBound...].firstIndex { !$0.isWhitespace } ?? text.endIndex
            } else if "<think>".hasPrefix(start) {
                return ""
            }
            let answer = text[from...]
            defer { shown = answer.count }
            return String(answer.dropFirst(shown))
        }

        mutating func end() -> AIReply? {
            guard let reason else { return nil }
            return AIReply(text: CompletionsWire.withoutThinking(text), stop: refused ? .refusal : CompletionsWire.stop(reason, []), usage: usage ?? .unknown)
        }
    }
}

// MARK: Gemini

/// The Interactions API, which Google's documentation gives as the one to use.
struct InteractionsWire: AIWire {
    var base: String
    var key: SecretKey?
    var label = AISettings.Provider.gemini.label
    static let revision = "2026-05-20"

    func build(_ asked: WireAsk) -> WireCall {
        var settings: [String: JSONValue] = ["max_output_tokens": .int(asked.limit)]
        if !asked.effort.isEmpty { settings["thinking_level"] = .string(asked.effort) }
        var body: [String: JSONValue] = [
            "model": .string(asked.model), "system_instruction": .string(asked.system), "input": .string(asked.user),
            // Otherwise Google keeps each exchange for later requests to refer to.
            "store": false, "generation_config": .object(settings),
        ]
        if asked.searches > 0 {
            body["tools"] = [["type": "google_search"]]
        } else if !asked.tools.isEmpty {
            body["tools"] = .array(asked.tools.map {
                ["type": "function", "name": .string($0.name), "description": .string($0.description), "parameters": $0.input]
            })
        }
        if asked.schema != nil || asked.json {
            var format: [String: JSONValue] = ["type": "text", "mime_type": "application/json"]
            format["schema"] = asked.schema
            body["response_format"] = .object(format)
        }
        if asked.stream { body["stream"] = true }
        var headers = ["api-revision": Self.revision]
        if let key { headers["x-goog-api-key"] = key.value }
        return WireCall(url: base + "/interactions" + (asked.stream ? "?alt=sse" : ""), headers: headers, body: .object(body))
    }

    private static func stop(_ status: String?) -> AIReply.Stop {
        ["completed": .end, "requires_action": .tool, "incomplete": .max][status ?? ""] ?? .other
    }

    private static func usage(_ value: JSONValue?) -> AIUsage? {
        value?["total_input_tokens"]?.int.map {
            AIUsage(input: $0, cached: value?["total_cached_tokens"]?.int ?? 0, output: (value?["total_output_tokens"]?.int ?? 0) + (value?["total_thought_tokens"]?.int ?? 0),
                    searches: (value?["grounding_tool_count"]?.array ?? []).reduce(0) { $0 + ($1["count"]?.int ?? 0) })
        }
    }

    func read(_ value: JSONValue, _ asked: WireAsk) throws -> WireRead? {
        if value["error"]?.isNothing == false || value["status"]?.string == "failed" {
            throw WireFailure.from(label, asked.model, status: 0, said: value["error"] ?? .null)
        }
        guard let steps = value["steps"]?.array else { return nil }
        let from = (steps.lastIndex { $0["type"]?.string?.hasPrefix("google_search_") == true }).map { $0 + 1 } ?? 0
        let calls = steps.filter { $0["type"]?.string == "function_call" }.map { AICall(name: $0["name"]?.string ?? "", input: parsed($0["arguments"])) }
        let said = steps[from...].filter { $0["type"]?.string == "model_output" }.flatMap { $0["content"]?.array ?? [] }
        return WireRead(reply: AIReply(
            text: trimmed(joined(said, "text")), calls: calls, stop: calls.isEmpty ? Self.stop(value["status"]?.string) : .tool, usage: Self.usage(value["usage"]) ?? .unknown
        ))
    }

    func gatherer() -> any WireGatherer { Gatherer(label: label) }

    private struct Gatherer: WireGatherer {
        let label: String
        var text = ""
        var usage: AIUsage?

        mutating func take(_ event: JSONValue) throws -> (text: String, done: AIReply?) {
            switch event["event_type"]?.string {
            case "error": throw WireFailure.from(label, "", status: 0, said: event["error"] ?? .null)
            // The deltas of its thinking are of another type.
            case "step.delta" where event["delta"]?["type"]?.string == "text":
                let more = event["delta"]?["text"]?.string ?? ""
                text += more
                return (more, nil)
            case "interaction.completed":
                let whole = event["interaction"]
                if whole?["status"]?.string == "failed" { throw WireFailure.from(label, "", status: 0, said: whole?["error"] ?? .null) }
                usage = InteractionsWire.usage(whole?["usage"])
                return ("", AIReply(text: trimmed(text), stop: InteractionsWire.stop(whole?["status"]?.string), usage: usage ?? .unknown))
            default: return ("", nil)
            }
        }

        mutating func end() -> AIReply? { nil }
    }
}
