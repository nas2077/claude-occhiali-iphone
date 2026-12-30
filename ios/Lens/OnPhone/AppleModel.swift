import Foundation
#if canImport(FoundationModels)
import FoundationModels
#endif

/// An AI that runs on the phone itself: no key, no network and no cost, but a small one. `PhoneFirst` decides what it is given.
protocol OnPhoneModel: AIProvider {
    /// nil when it can be asked now.
    var missing: OnPhoneModelMissing? { get }
    /// Tokens it can hold at once: rules, question, forms and answer together.
    var context: Int { get }
    /// How many of them a request takes, its answer not counted.
    func size(of request: AIRequest) async -> Int
}

enum OnPhoneModelMissing: String, Sendable {
    /// Before iOS 26, or a phone without Apple Intelligence.
    case phone
    case switchedOff
    /// Still being fetched by iOS, or busy for some other reason.
    case notReady

    /// For Settings.
    var message: String {
        switch self {
        case .phone: "Questo telefono non ha Apple Intelligence."
        case .switchedOff: "Apple Intelligence è spenta nelle Impostazioni del telefono."
        case .notReady: "Apple Intelligence si sta ancora preparando su questo telefono."
        }
    }
}

/// Apple's own model on the phone, through the Foundation Models framework (iOS 26 and later).
///
/// What Apple's documentation says of it (developer.apple.com/documentation/foundationmodels, read 29 Dec 2026):
/// the context is 4,096 tokens, on some phones with iOS 27 up to 8K, so it is asked and not assumed; a token is
/// three to four letters of English; it is not meant for sums, code or logical reasoning; there is no web search; a
/// language it does not know is an error. In the background it may be used, up to a limit that
/// is not stated: past it comes `rateLimited`.
struct AppleModel: OnPhoneModel {
    let can: Set<AIAbility> = [.schema, .tools, .stream]
    private let meter: UsageMeter?

    init(meter: UsageMeter? = nil) { self.meter = meter }

    var missing: OnPhoneModelMissing? {
        #if canImport(FoundationModels)
        guard #available(iOS 26, macOS 26, *) else { return .phone }
        switch SystemLanguageModel.default.availability {
        case .available: return nil
        case .unavailable(.deviceNotEligible): return .phone
        case .unavailable(.appleIntelligenceNotEnabled): return .switchedOff
        case .unavailable: return .notReady
        }
        #else
        return .phone
        #endif
    }

    var context: Int {
        #if canImport(FoundationModels)
        if #available(iOS 26, macOS 26, *), missing == nil { return SystemLanguageModel.default.contextSize }
        #endif
        return 0
    }

    /// The languages Apple names for it, "en-US". Hindi and Marathi were not among them on macOS 27.0.1.
    var languages: [String] {
        #if canImport(FoundationModels)
        if #available(iOS 26, macOS 26, *) { return SystemLanguageModel.default.supportedLanguages.map(\.minimalIdentifier).sorted() }
        #endif
        return []
    }

    func size(of request: AIRequest) async -> Int {
        #if canImport(FoundationModels)
        if #available(iOS 26.4, macOS 26.4, *), let count = try? await AppleAsk(request).count() { return count }
        #endif
        // Before 26.4 it does not say: counted on the safe side of Apple's three to four letters a token.
        let forms = (request.schema?.data.count ?? 0) + request.tools.reduce(0) { $0 + $1.description.utf8.count + $1.input.data.count }
        return (request.system.utf8.count + request.user.utf8.count + forms) / 3 + 50
    }

    func ask(_ request: AIRequest) async throws -> AIReply { try await answer(request, nil) }

    func stream(_ request: AIRequest) -> AsyncThrowingStream<AIPiece, any Error> {
        AsyncThrowingStream { out in
            let work = Task {
                do {
                    out.yield(.done(try await answer(request) { out.yield(.text($0)) }))
                    out.finish()
                } catch {
                    out.finish(throwing: error)
                }
            }
            out.onTermination = { _ in work.cancel() }
        }
    }

    private func answer(_ request: AIRequest, _ told: (@Sendable (String) -> Void)?) async throws -> AIReply {
        #if canImport(FoundationModels)
        guard #available(iOS 26, macOS 26, *), missing == nil else { throw AIError(kind: .settings, message: (missing ?? .phone).message) }
        if request.webSearches > 0 { throw AIError(kind: .noWeb, message: "Il modello di Apple sul telefono non può cercare sul web.") }
        meter?.free(request.purpose)
        let began = Date()
        do {
            let made = try await withThrowingTaskGroup(of: AIReply.self) { group in
                group.addTask { try await AppleAsk(request).answer(told) }
                group.addTask {
                    try await Task.sleep(for: request.timeout)
                    throw AIError(kind: .timeout, message: "Il modello sul telefono ci ha messo troppo a rispondere.")
                }
                defer { group.cancelAll() }
                return try await group.next()!
            }
            OnPhoneLog.note("ai: \(request.purpose.rawValue) answered on the phone in \(Int(Date().timeIntervalSince(began) * 1000)) ms, \(made.stop.rawValue)")
            return made
        } catch {
            try Task.checkCancellation()
            let failure = error as? AIError ?? AppleAsk.failure(error)
            if failure.kind == .blocked { return AIReply(text: "", stop: .refusal) }
            OnPhoneLog.note("ai: the phone's model failed: \(failure.kind.rawValue)")
            throw failure
        }
        #else
        throw AIError(kind: .settings, message: OnPhoneModelMissing.phone.message)
        #endif
    }
}

#if canImport(FoundationModels)
/// One request in the framework's terms. A new session each time: a session remembers, and fills up.
@available(iOS 26, macOS 26, *)
private struct AppleAsk {
    let request: AIRequest
    let schema: GenerationSchema?
    let tools: [Called]

    init(_ request: AIRequest) throws {
        self.request = request
        do {
            schema = try request.schema.map { try GenerationSchema(root: Self.form($0, "Risposta"), dependencies: []) }
            tools = try request.tools.map { Called(name: $0.name, description: $0.description, parameters: try GenerationSchema(root: Self.form($0.input, $0.name), dependencies: [])) }
        } catch let error as AIError {
            throw error
        } catch {
            throw AIError(kind: .request, message: "Il modello sul telefono non sa compilare questo modulo.")
        }
    }

    @available(iOS 26.4, macOS 26.4, *)
    func count() async throws -> Int {
        let model = SystemLanguageModel.default
        var all = try await model.tokenCount(for: Instructions(request.system)) + model.tokenCount(for: Prompt(request.user))
        if !tools.isEmpty { all += try await model.tokenCount(for: tools) }
        if let schema { all += try await model.tokenCount(for: schema) }
        return all
    }

    func answer(_ told: (@Sendable (String) -> Void)?) async throws -> AIReply {
        let session = LanguageModelSession(tools: tools, instructions: request.system)
        // No limit on the length: Apple warns that one leaves an answer broken off. The time is limited instead.
        // Always its likeliest answer: these are facts and forms, not stories.
        #if compiler(>=6.4)
        let options = GenerationOptions(samplingMode: .greedy)
        #else
        let options = GenerationOptions(sampling: .greedy)
        #endif
        do {
            if let schema {
                let made = try await session.respond(to: request.user, schema: schema, options: options).content.jsonString
                guard let data = JSONValue(made), let form = request.schema, JSONForm.object(in: made, fitting: form).0 != nil else {
                    throw AIError(kind: .garbled, message: "Il modello sul telefono non ha compilato il modulo.")
                }
                return reply(made, data: data)
            }
            guard let told else { return reply(try await session.respond(to: request.user, options: options).content) }
            var whole = ""
            for try await piece in session.streamResponse(to: request.user, options: options) {
                // Each piece is all of it so far.
                if piece.content.hasPrefix(whole), piece.content.count > whole.count { told(String(piece.content.dropFirst(whole.count))) }
                whole = piece.content
            }
            return reply(whole)
        } catch let error as LanguageModelSession.ToolCallError {
            guard let call = error.underlyingError as? Stop else { throw error }
            return AIReply(text: "", calls: [call.call], stop: .tool, usage: usage(call.call.input.text))
        }
    }

    private func reply(_ text: String, data: JSONValue? = nil) -> AIReply { AIReply(text: text, data: data, usage: usage(text)) }

    /// Nobody is charged for it, so it is only roughly counted.
    private func usage(_ written: String) -> AIUsage {
        AIUsage(input: (request.system.utf8.count + request.user.utf8.count) / 4, output: written.utf8.count / 4 + 1, guessed: true)
    }

    /// The framework runs a tool itself and goes on writing. Here the caller runs it, so the answer stops at the call.
    struct Stop: Error { let call: AICall }

    struct Called: Tool {
        let name: String
        let description: String
        let parameters: GenerationSchema

        func call(arguments: GeneratedContent) async throws -> String {
            throw Stop(call: AICall(name: name, input: JSONValue(arguments.jsonString) ?? .object([:])))
        }
    }

    /// JSON Schema, as far as Lens uses it, as the framework's own kind.
    private static func form(_ value: JSONValue, _ name: String) throws -> DynamicGenerationSchema {
        let about = value["description"]?.string
        if let choices = value["enum"]?.array {
            let words = choices.compactMap(\.string)
            guard words.count == choices.count, !words.isEmpty else { throw unknown }
            return DynamicGenerationSchema(name: name, description: about, anyOf: words)
        }
        switch value["type"]?.string {
        case "object":
            let needed = Set((value["required"]?.array ?? []).compactMap(\.string))
            return DynamicGenerationSchema(name: name, description: about, properties: try (value["properties"]?.object ?? [:]).sorted { $0.key < $1.key }.map { key, one in
                .init(name: key, description: one["description"]?.string, schema: try form(one, "\(name)_\(key)"), isOptional: !needed.contains(key))
            })
        case "array":
            guard let items = value["items"] else { throw unknown }
            return DynamicGenerationSchema(arrayOf: try form(items, "\(name)_item"), minimumElements: value["minItems"]?.int, maximumElements: value["maxItems"]?.int)
        case "string": return DynamicGenerationSchema(type: String.self)
        case "integer": return DynamicGenerationSchema(type: Int.self)
        case "number": return DynamicGenerationSchema(type: Double.self)
        case "boolean": return DynamicGenerationSchema(type: Bool.self)
        default: throw unknown
        }
    }

    private static let unknown = AIError(kind: .request, message: "Il modello sul telefono non sa compilare questo modulo.")

    /// iOS 27 has new errors in place of those of iOS 26.
    static func failure(_ error: any Error) -> AIError {
        func made(_ kind: AIError.Kind, _ words: String) -> AIError { AIError(kind: kind, message: "Il modello sul telefono \(words).") }
        #if compiler(>=6.4)
        if #available(iOS 27, macOS 27, *), let error = error as? LanguageModelError {
            switch error {
            case .contextSizeExceeded: return made(.length, "non regge un testo così lungo")
            case .rateLimited: return made(.rate, "riceve troppe richieste mentre l'app è in secondo piano")
            case .guardrailViolation, .refusal: return made(.blocked, "ha rifiutato la richiesta")
            case .unsupportedLanguageOrLocale: return made(.model, "non conosce quella lingua")
            case .timeout: return made(.timeout, "ci ha messo troppo a rispondere")
            default: return made(.request, "non ha potuto accettare la richiesta")
            }
        }
        #endif
        if let error = error as? LanguageModelSession.GenerationError {
            switch error {
            case .exceededContextWindowSize: return made(.length, "non regge un testo così lungo")
            case .rateLimited: return made(.rate, "riceve troppe richieste mentre l'app è in secondo piano")
            case .guardrailViolation, .refusal: return made(.blocked, "ha rifiutato la richiesta")
            case .unsupportedLanguageOrLocale: return made(.model, "non conosce quella lingua")
            case .decodingFailure: return made(.garbled, "non ha compilato il modulo")
            default: return made(.server, "non è riuscito a rispondere")
            }
        }
        return made(.server, "non è riuscito a rispondere")
    }
}
#endif
