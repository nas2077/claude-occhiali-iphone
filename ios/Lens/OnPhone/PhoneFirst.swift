import Foundation

/// Two AIs as one: the model on the phone, which costs nothing, for what it is good enough at, and the wearer's
/// own account for the rest, and for whatever the phone's model cannot do after all.
struct PhoneFirst: AIProvider {
    enum Order: String, Codable, Sendable, CaseIterable {
        /// Free where it can be: the account is only asked when the phone's model is not there, declines or fails.
        case phone
        /// Better answers: the phone's model only stands in when the account cannot be used, as with no
        /// network, no credit or the day's limit reached.
        case account
        case accountOnly
    }

    var phone: (any OnPhoneModel)?
    /// nil without a key.
    var account: (any AIProvider)?
    /// The owner's choice: with a key the account answers and the phone's model stands in; with no key the phone's model is the free way.
    var order = Order.account

    /// The longest the phone's model is waited for when the account could answer instead.
    static let patience = Duration.seconds(8)
    /// Room kept for an answer, in tokens. Those for the glasses are far shorter.
    static let room = 500

    /// What the phone's model may be given: a plain question. Measured on 29 Dec 2026 on a Mac with macOS 27, with the relay's own
    /// rules: 14 of 16 everyday questions were answered rightly (wrong: how long to boil an egg, and at what heat
    /// water boils in Denver). The rest is kept from it, because there it made things up:
    /// - cards: "Actually: dogs are not allowed outside", for a line that needed no card;
    /// - reminders and to-dos: a job out of small talk, and the wrong day for "by Friday";
    /// - choosing among tools: "is a tomato a fruit" was looked for in the wearer's own past;
    /// - the web it does not have; looking back and write-ups do not fit it.
    static func suits(_ request: AIRequest) -> Bool {
        request.purpose == .ask && request.webSearches == 0 && request.tools.isEmpty && request.schema == nil
    }

    var can: Set<AIAbility> { (account?.can ?? []).union(phone?.missing == nil ? phone?.can ?? [] : []) }

    func ask(_ request: AIRequest) async throws -> AIReply { try await each(request) { try await $0.ask($1) } }

    func stream(_ request: AIRequest) -> AsyncThrowingStream<AIPiece, any Error> {
        AsyncThrowingStream { out in
            let work = Task {
                do {
                    let made = try await each(request) { one, request in
                        var begun = false
                        do {
                            for try await piece in one.stream(request) {
                                switch piece {
                                case .text:
                                    begun = true
                                    out.yield(piece)
                                case .done(let reply): return reply
                                }
                            }
                            throw AIError(kind: .cut, message: "La risposta si è fermata a metà.")
                        } catch let error as AIError where begun {
                            // Part of it is on the lens: another answer cannot follow it.
                            throw Begun(error: error)
                        }
                    }
                    out.yield(.done(made))
                    out.finish()
                } catch {
                    out.finish(throwing: (error as? Begun)?.error ?? error)
                }
            }
            out.onTermination = { _ in work.cancel() }
        }
    }

    private struct Begun: Error { let error: AIError }

    private func each(_ request: AIRequest, _ ask: (any AIProvider, AIRequest) async throws -> AIReply) async throws -> AIReply {
        let local = await fitting(request)
        if order == .phone, let local {
            var quick = request
            if account != nil { quick.timeout = min(request.timeout, Self.patience) }
            do {
                let made = try await ask(local, quick)
                if account == nil || made.stop != .refusal { return made }
                OnPhoneLog.note("ai: the phone's model declined; the account is asked")
            } catch let error as AIError {
                guard account != nil else { throw error }
                OnPhoneLog.note("ai: the phone's model failed (\(error.kind.rawValue)); the account is asked")
            }
        }
        guard let account else {
            if order != .phone, order != .accountOnly, let local { return try await ask(local, request) }
            throw AIError(kind: .noKey, message: phone.map { $0.missing?.message ?? "Il modello sul telefono non può farlo." }.map { "\($0) Per questo aggiungi una chiave IA nelle Impostazioni." }
                ?? "Manca la chiave IA. Aggiungila nelle Impostazioni.")
        }
        do {
            return try await ask(account, request)
        } catch let error as AIError where order == .account && Self.outside.contains(error.kind) {
            guard let local else { throw error }
            OnPhoneLog.note("ai: the account cannot be used (\(error.kind.rawValue)); the phone's model stands in")
            do { return try await ask(local, request) } catch is AIError { throw error }
        }
    }

    /// Nothing to do with the question itself.
    private static let outside: Set<AIError.Kind> = [.noKey, .key, .credit, .rate, .server, .reach, .timeout, .cap]

    /// The phone's model, when this is for it, it is there, and it has the room.
    private func fitting(_ request: AIRequest) async -> (any OnPhoneModel)? {
        guard order != .accountOnly, Self.suits(request), let phone, phone.missing == nil else { return nil }
        return await phone.size(of: request) + min(request.maxTokens, Self.room) <= phone.context ? phone : nil
    }
}
