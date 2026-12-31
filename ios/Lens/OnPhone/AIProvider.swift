import Foundation

/// Asking a language model from the phone, with the wearer's own key and no relay between.
///
/// The names are those of the design (handover/phone-only-design.md, 3.2). The requests are the relay's
/// (relay/llm.mjs) in Swift: the same for each provider, with the same ways round what one cannot do. Who is asked is in
/// `AISettings`; `ProviderClient` does the asking.
protocol AIProvider: Sendable {
    var can: Set<AIAbility> { get }
    func ask(_ request: AIRequest) async throws -> AIReply
    /// The answer as it is written. The last piece is `.done`, with the whole of it.
    func stream(_ request: AIRequest) -> AsyncThrowingStream<AIPiece, any Error>
}

/// `sound` is for a provider that is given sound to write down. None is yet.
enum AIAbility: String, Sendable, CaseIterable { case web, schema, tools, stream, sound }

struct AITool: Sendable, Equatable {
    var name: String
    var description: String
    /// JSON Schema of an object.
    var input: JSONValue
}

struct AIRequest: Sendable {
    /// How good a model is wanted: the best, the quickest, or the one between, for live translation.
    enum Tier: String, Codable, Sendable, CaseIterable { case smart, fast, draft }
    /// What it is for, to be counted by. Cards are the first to stop when the day's money runs low.
    enum Purpose: String, Codable, Sendable, CaseIterable { case cards, ask, translate, reminders }

    var purpose: Purpose
    var tier: Tier
    var system: String
    var user: String
    /// Quello che ci si è detti prima, dal più vecchio (solo ChatGPT: Claude se lo ricorda da sé).
    var prima: [Battuta] = []
    var maxTokens: Int
    /// Answer straight away, thinking not at all or as little as it can.
    var quickly = false
    /// The system text is the same every time and worth keeping ready (Claude).
    var cache = false
    var tools: [AITool] = []
    /// The form the answer must have, as JSON Schema.
    var schema: JSONValue?
    /// How many searches of the web it may make; 0 for none.
    var webSearches = 0
    /// For each try, from the first byte sent to the last one read.
    var timeout: Duration = .seconds(8)
    var retries = 0
}

/// Una domanda con la sua risposta.
struct Battuta: Sendable, Equatable {
    var domanda: String
    var risposta: String
}

struct AIUsage: Sendable, Equatable, Codable {
    /// Everything read, what was kept ready included.
    var input = 0
    var cached = 0
    /// Everything written, thinking included.
    var output = 0
    var searches = 0
    /// The provider did not say: counted at four letters a token.
    var guessed = false
}

struct AICall: Sendable, Equatable {
    var name: String
    var input: JSONValue
}

struct AIReply: Sendable, Equatable {
    /// A refusal is a reply with no words, not an error.
    enum Stop: String, Sendable { case end, max, refusal, tool, other }
    var text: String
    /// What was asked for with `schema`, or nil when the answer did not fit it.
    var data: JSONValue?
    var calls: [AICall] = []
    var stop = Stop.end
    var usage = AIUsage()
}

enum AIPiece: Sendable, Equatable {
    case text(String)
    case done(AIReply)
}

/// What went wrong, in words for the wearer. What the provider itself wrote can hold part of the key or of
/// what was sent, so it is not in here.
struct AIError: LocalizedError, Sendable, Equatable {
    enum Kind: String, Sendable {
        case noKey, key, credit, rate, model, blocked, length, request, server, cut, garbled, timeout, reach, cap, settings, noWeb
    }

    var kind: Kind
    /// For Lens.
    var message: String
    var errorDescription: String? { message }

    /// For the glasses, in a few words.
    var lens: String {
        switch kind {
        case .noKey: "Manca la chiave IA"
        case .key: "Chiave IA non accettata"
        case .credit: "Credito IA finito"
        case .rate, .server: "Occupato, riprova"
        case .blocked: "Nessuna risposta"
        case .reach: "Nessuna connessione"
        case .timeout: "Ci ha messo troppo"
        case .cap: "Limite IA di oggi raggiunto"
        case .noWeb: "Non posso cercare sul web"
        case .model: "Controlla le impostazioni IA"
        case .settings: message
        case .length, .request, .cut, .garbled: "Non riesco a rispondere"
        }
    }
}

// MARK: JSON

/// Any JSON. What is sent and read has a different form for each provider.
enum JSONValue: Sendable, Equatable {
    case null, bool(Bool), int(Int), number(Double), string(String), array([JSONValue]), object([String: JSONValue])

    subscript(_ name: String) -> JSONValue? { if case .object(let all) = self { all[name] } else { nil } }
    subscript(_ at: Int) -> JSONValue? { if case .array(let all) = self, all.indices.contains(at) { all[at] } else { nil } }
    var string: String? { if case .string(let value) = self { value } else { nil } }
    var array: [JSONValue]? { if case .array(let value) = self { value } else { nil } }
    var object: [String: JSONValue]? { if case .object(let value) = self { value } else { nil } }
    /// Not there, or null.
    var isNothing: Bool { self == .null }
    var int: Int? {
        switch self {
        case .int(let value): value
        case .number(let value): Int(exactly: value.rounded())
        default: nil
        }
    }

    init?(_ text: String) { self.init(Data(text.utf8)) }

    init?(_ data: Data) {
        guard let value = try? JSONDecoder().decode(JSONValue.self, from: data) else { return nil }
        self = value
    }

    /// The names in order, so that the same request is the same bytes and a provider can keep it ready.
    var data: Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        return (try? encoder.encode(self)) ?? Data()
    }

    var text: String { String(decoding: data, as: UTF8.self) }
}

extension JSONValue: Codable {
    init(from decoder: any Decoder) throws {
        let one = try decoder.singleValueContainer()
        if one.decodeNil() { self = .null }
        else if let value = try? one.decode(Bool.self) { self = .bool(value) }
        else if let value = try? one.decode(Int.self) { self = .int(value) }
        else if let value = try? one.decode(Double.self) { self = .number(value) }
        else if let value = try? one.decode(String.self) { self = .string(value) }
        else if let value = try? one.decode([JSONValue].self) { self = .array(value) }
        else { self = .object(try one.decode([String: JSONValue].self)) }
    }

    func encode(to encoder: any Encoder) throws {
        var one = encoder.singleValueContainer()
        switch self {
        case .null: try one.encodeNil()
        case .bool(let value): try one.encode(value)
        case .int(let value): try one.encode(value)
        case .number(let value): try one.encode(value)
        case .string(let value): try one.encode(value)
        case .array(let value): try one.encode(value)
        case .object(let value): try one.encode(value)
        }
    }
}

extension JSONValue: ExpressibleByStringLiteral, ExpressibleByIntegerLiteral, ExpressibleByBooleanLiteral,
    ExpressibleByArrayLiteral, ExpressibleByDictionaryLiteral {
    init(stringLiteral value: String) { self = .string(value) }
    init(integerLiteral value: Int) { self = .int(value) }
    init(booleanLiteral value: Bool) { self = .bool(value) }
    init(arrayLiteral elements: JSONValue...) { self = .array(elements) }
    init(dictionaryLiteral elements: (String, JSONValue)...) { self = .object(Dictionary(elements) { $1 }) }
}

// MARK: JSON of a given form (relay/llm.mjs: misfit, objectIn)

enum JSONForm {
    /// The object in `text`, whatever stands around it (a code fence, a word of greeting), with fields nobody
    /// asked for taken out; or what is wrong with it. The reason names places, never what stood there.
    static func object(in text: String, fitting schema: JSONValue) -> (data: JSONValue?, wrong: String) {
        var inner = text
        if let from = text.firstIndex(of: "{"), let to = text.lastIndex(of: "}"), from <= to { inner = String(text[from...to]) }
        guard var data = JSONValue(inner) else { return (nil, "it was not valid JSON") }
        let wrong = misfit(schema, &data, "the answer")
        return wrong.isEmpty ? (data, "") : (nil, wrong)
    }

    private static func misfit(_ schema: JSONValue, _ value: inout JSONValue, _ at: String) -> String {
        switch schema["type"]?.string {
        case "string":
            guard value.string != nil else { return "\(at) must be a string" }
            guard let choices = schema["enum"]?.array, !choices.contains(value) else { return "" }
            return "\(at) must be one of \(choices.compactMap(\.string).joined(separator: ", "))"
        case "array":
            guard var items = value.array else { return "\(at) must be a list" }
            for index in items.indices {
                let wrong = misfit(schema["items"] ?? [:], &items[index], "\(at)[\(index)]")
                if !wrong.isEmpty { return wrong }
            }
            value = .array(items)
            return ""
        case "object":
            guard var fields = value.object else { return "\(at) must be an object" }
            let wanted = schema["properties"]?.object ?? [:]
            fields = fields.filter { wanted[$0.key] != nil }
            for (name, inner) in wanted.sorted(by: { $0.key < $1.key }) {
                guard var field = fields[name] else { return "\"\(name)\" is missing from \(at)" }
                let wrong = misfit(inner, &field, "\"\(name)\"")
                if !wrong.isEmpty { return wrong }
                fields[name] = field
            }
            value = .object(fields)
            return ""
        default: return ""
        }
    }
}
