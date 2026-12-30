import Foundation

/// In place of Apple's model: answers from a list, and says how large everything is.
final class FakePhone: OnPhoneModel, @unchecked Sendable {
    let can: Set<AIAbility> = [.schema, .tools, .stream]
    var missing: OnPhoneModelMissing?
    let context = 4096
    var tokens = 200
    var answers: [Result<AIReply, AIError>] = []
    var asked: [AIRequest] = []

    init(_ answers: Result<AIReply, AIError>...) { self.answers = answers }
    func size(of request: AIRequest) async -> Int { tokens }
    func ask(_ request: AIRequest) async throws -> AIReply {
        asked.append(request)
        return try answers.removeFirst().get()
    }
    /// Half the words, then the rest or the error.
    func stream(_ request: AIRequest) -> AsyncThrowingStream<AIPiece, any Error> {
        asked.append(request)
        let answer = answers.removeFirst()
        return AsyncThrowingStream { out in
            switch answer {
            case .success(let reply):
                out.yield(.text(reply.text))
                out.yield(.done(reply))
                out.finish()
            case .failure(let error):
                if error.kind == .cut { out.yield(.text("Half")) }
                out.finish(throwing: error)
            }
        }
    }
}

private func said(_ text: String) -> Result<AIReply, AIError> { .success(AIReply(text: text)) }
private func failed(_ kind: AIError.Kind) -> Result<AIReply, AIError> { .failure(AIError(kind: kind, message: "x")) }

@MainActor func freeTests() async {
    await test("a plain question goes to the phone's model, everything else to the account") {
        for (request, local) in [
            (asking(), true), (asking(tier: .fast), true), (asking(webSearches: 1), false), (asking(purpose: .cards), false), (asking(purpose: .reminders), false),
            (asking(purpose: .translate), false), (asking(tools: [AITool(name: "t", description: "", input: ["type": "object"])]), false),
        ] {
            let (phone, account) = (FakePhone(said("phone")), FakePhone(said("account")))
            try same(try await PhoneFirst(phone: phone, account: account, order: .phone).ask(request).text, local ? "phone" : "account")
            try same([phone.asked.count, account.asked.count], local ? [1, 0] : [0, 1])
        }
    }

    await test("the account is asked when the phone's model is not there, has no room, declines or fails") {
        for make in [
            { $0.missing = .switchedOff }, { $0.missing = .phone }, { $0.tokens = 3700 }, { $0.answers = [.success(AIReply(text: "", stop: .refusal))] },
            { $0.answers = [failed(.model)] }, { $0.answers = [failed(.length)] }, { $0.answers = [failed(.rate)] }, { $0.answers = [failed(.timeout)] },
        ] as [(FakePhone) -> Void] {
            let (phone, account) = (FakePhone(), FakePhone(said("account")))
            make(phone)
            try same(try await PhoneFirst(phone: phone, account: account, order: .phone).ask(asking(timeout: .seconds(30))).text, "account")
            // The phone's is not waited for as long as an account would be; the account has its full time.
            try expect(phone.asked.allSatisfy { $0.timeout == .seconds(8) } && account.asked[0].timeout == .seconds(30), "time")
        }
    }

    await test("with no key the phone's model answers what it can, and the rest says what is missing") {
        try same(try await PhoneFirst(phone: FakePhone(said("phone")), account: nil).ask(asking()).text, "phone")
        try same(try await PhoneFirst(phone: FakePhone(said("phone")), account: nil, order: .account).ask(asking()).text, "phone")
        try same(try await failure { _ = try await PhoneFirst(phone: FakePhone(failed(.length)), account: nil).ask(asking()) }.kind, .length)
        let off = FakePhone()
        off.missing = .switchedOff
        for one in [PhoneFirst(phone: off, account: nil), PhoneFirst(phone: nil, account: nil), PhoneFirst(phone: FakePhone(said("phone")), account: nil, order: .accountOnly)] {
            try same(try await failure { _ = try await one.ask(asking()) }.kind, .noKey)
        }
        try same(try await failure { _ = try await PhoneFirst(phone: FakePhone(), account: nil).ask(asking(webSearches: 1)) }.kind, .noKey)
    }

    await test("account first: the phone's model stands in when the account cannot be used, not when it declines") {
        for (kind, text) in [(AIError.Kind.reach, "phone"), (.credit, "phone"), (.cap, "phone"), (.garbled, nil), (.request, nil)] {
            let one = PhoneFirst(phone: FakePhone(said("phone")), account: FakePhone(failed(kind)), order: .account)
            if let text { try same(try await one.ask(asking()).text, text) } else { try same(try await failure { _ = try await one.ask(asking()) }.kind, kind) }
        }
        let declined = PhoneFirst(phone: FakePhone(said("phone")), account: FakePhone(.success(AIReply(text: "", stop: .refusal))), order: .account)
        try same(try await declined.ask(asking()).stop, .refusal)
        // What went wrong first is what is said.
        let neither = PhoneFirst(phone: FakePhone(failed(.server)), account: FakePhone(failed(.reach)), order: .account)
        try same(try await failure { _ = try await neither.ask(asking()) }.kind, .reach)
    }

    await test("as it is written: another AI takes over only while nothing has been shown") {
        func read(_ one: PhoneFirst) async throws -> [String] {
            var all: [String] = []
            for try await piece in one.stream(asking()) { if case .text(let text) = piece { all.append(text) } }
            return all
        }
        try same(try await read(PhoneFirst(phone: FakePhone(failed(.rate)), account: FakePhone(said("account")), order: .phone)), ["account"])
        let account = FakePhone(said("account"))
        try same(try await failure { _ = try await read(PhoneFirst(phone: FakePhone(failed(.cut)), account: account, order: .phone)) }.kind, .cut)
        try same(account.asked.count, 0)
    }

    await test("Apple's own model, where this Mac has it: a question, a form, a tool, too much text, and nothing on the bill") {
        let meter = freshMeter()
        let model = AppleModel(meter: meter)
        if let missing = model.missing { return log("     SKIPPED, the real model is untested here: \(missing.message)") }
        var ask = asking(system: AskPrompts(rules: .shared).ask, user: "how many ounces are in a pound?", timeout: .seconds(60))
        let made = try await model.ask(ask)
        log("     context \(model.context); said: \(made.text)")
        try expect(made.text.contains("16"), made.text)
        var pieces = ""
        for try await piece in model.stream(ask) { if case .text(let more) = piece { pieces += more } }
        try same(pieces, made.text)
        ask.schema = ["type": "object", "properties": ["fruit": ["type": "string", "enum": ["yes", "no"]], "colours": ["type": "array", "items": ["type": "string"], "maxItems": 2]], "required": ["fruit", "colours"]]
        ask.user = "Is an apple a fruit, and what colours is it?"
        let form = try await model.ask(ask).data
        try same(form?["fruit"]?.string, "yes", form?.text ?? "no form")
        ask.schema = nil
        ask.system = "You keep the wearer's to-do list with the tools you have."
        ask.tools = [AITool(name: "add_todo", description: "Put something on the wearer's to-do list.", input: ["type": "object", "properties": ["title": ["type": "string"]], "required": ["title"]])]
        ask.user = "Put milk on my to-do list."
        let called = try await model.ask(ask)
        try same([called.stop.rawValue, called.calls.first?.name], ["tool", "add_todo"])
        try expect(called.calls.first?.input["title"]?.string?.lowercased().contains("milk") == true, "\(called.calls)")
        ask.tools = []
        ask.user = String(repeating: "We talked about the crane and the harbour. ", count: 600)
        try expect(await model.size(of: ask) > model.context, "size")
        try same(try await failure { _ = try await model.ask(ask) }.kind, .length)
        ask.webSearches = 1
        try same(try await failure { _ = try await model.ask(ask) }.kind, .noWeb)
        try same([meter.today.dollars, Double(meter.today.requests), Double(meter.today.onPhone?["ask"] ?? 0)], [0, 0, 5])
    }

    await test("translation by the phone, where the languages are there") {
        let phone = PhoneTranslation()
        for language in ["hi", "mr", "es", "de", "fr", "it"] {
            log("     \(language): to English \(await phone.state(from: language, to: "en").rawValue), from it \(await phone.state(from: "en", to: language).rawValue)")
        }
        try same(try await failure { _ = try await phone.translate("नमस्कार", from: "mr", to: "en") }.kind, .model)
        var tried = 0
        for (line, from, to, part) in [("मुझे कल सुबह नौ बजे स्टेशन जाना है।", "hi", "en", "station"), ("The train leaves at nine.", "en", "hi", "ट्रेन"), ("The train leaves at nine.", "en", "es", "tren")]
            where await phone.state(from: from, to: to) == .ready {
            tried += 1
            let made = try await phone.translate(line, from: from, to: to)
            log("     \(from) to \(to): \(made)")
            try expect(made.lowercased().contains(part), made)
        }
        if tried == 0 { log("     SKIPPED: no language pair is on this Mac, so real translation is untested") }
    }
}
