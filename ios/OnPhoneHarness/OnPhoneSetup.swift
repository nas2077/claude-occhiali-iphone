import Foundation

/// What is set for Lens on this phone alone, and what comes of it: who is asked, what it is called, where text goes, what it costs.
@MainActor func setupTests() async {
    func fresh(_ keys: [String: String] = [:], phone: FakePhone? = FakePhone(), defaults: UserDefaults? = nil) -> PhoneSetup {
        let web = AITransport.plain
        web.protocolClasses = [Stub.self]
        return PhoneSetup(defaults: defaults ?? UserDefaults(suiteName: "lens-onphone-\(UUID().uuidString)")!, keys: KeysInMemory(keys), meter: freshMeter(), phone: phone, transport: web)
    }

    await test("as it comes Apple's model answers, nothing goes anywhere, cards are off and a dollar a day is the limit") {
        let setup = fresh(["anthropic": testKey])
        try expect(!setup.usesAccount && setup.ai().account == nil && setup.ai().phone != nil, "a key alone is enough to be asked")
        try same([setup.name, setup.goes], ["Assistant", "Da nessuna parte: risponde il modello di Apple su questo iPhone."])
        let mind = setup.mind(phrase: nil)
        try same([mind.phrase, mind.name, mind.language], ["Hey Assistant", "Assistant", "en-US"])
        try expect(!mind.cards, "cards are on")
        try same(setup.meter.cap, .init(dollars: 1))
        let gone = FakePhone()
        gone.missing = .switchedOff
        let none = fresh(phone: gone)
        try expect(!none.answers && none.goes.hasPrefix("Nowhere yet"), none.goes)
    }

    await test("a provider is asked once it is picked and has its key, and only that one") {
        let defaults = UserDefaults(suiteName: "lens-onphone-\(UUID().uuidString)")!
        let setup = fresh(defaults: defaults)
        setup.kept.account = true
        try expect(!setup.usesAccount && setup.name == "Assistant", "asked without a key")
        setup.kept.cards = true
        try expect(!setup.mind(phrase: nil).cards, "cards without anyone to make them")
        try setup.keys.keep(SecretKey(testKey), as: "anthropic")
        try expect(setup.usesAccount && setup.mind(phrase: nil).cards, "not asked with one")
        try same([setup.name, setup.mind(phrase: nil).phrase, setup.mind(phrase: "Hey Jarvis").phrase], ["Claude", "Hey Claude", "Hey Jarvis"])
        try same(setup.goes, "A Claude, di Anthropic, con la tua chiave.")
        Stub.lay(.json(Say.claude("One.")), .json(Say.openai("Two.")))
        _ = try await setup.ai().ask(asking())
        // Another provider: the first one's key does not go there, and nothing is asked until there is one and a model.
        setup.kept.ai = AISettings(provider: .openai)
        try expect(!setup.usesAccount, "asked with another provider's key")
        try setup.keys.keep(SecretKey(testKey + "2"), as: "openai")
        try expect(!setup.usesAccount, "asked without a model")
        setup.kept.ai.models["smart"] = "big"
        _ = try await setup.ai().ask(asking())
        try same(Stub.asked.map { URL(string: $0.url)?.host() }, ["api.anthropic.com", "api.openai.com"])
        try same(setup.name, "Assistant")
        setup.kept.ai = ownServer
        try expect(setup.usesAccount && setup.goes == "To your own AI server, 127.0.0.1.", setup.goes)
        // Kept over a restart, and no key among it.
        try same(fresh(defaults: defaults).kept, setup.kept)
        try expect(!String(decoding: defaults.data(forKey: PhoneSetup.key) ?? Data(), as: UTF8.self).contains("sk-test"), "the key is in the settings")
    }

    await test("the provider's own list of models: asked with the key, read whoever wrote it, and not on the bill") {
        let meter = freshMeter()
        Stub.lay(.json(["data": [["type": "model", "id": "claude-opus-5-5"], ["type": "model", "id": "claude-haiku-5-5"]], "has_more": false]),
                 .json(["object": "list", "data": [["id": "big", "object": "model"]]]),
                 .json(["models": [["name": "models/gemini-big", "supportedGenerationMethods": ["generateContent"]], ["name": "models/embed", "supportedGenerationMethods": ["embedContent"]]]]),
                 .json(["object": "list", "data": [["id": "local"]]]))
        try same(try await client(meter: meter).models(), ["claude-opus-5-5", "claude-haiku-5-5"])
        try same(try await client(AISettings(provider: .openai), meter: meter).models(), ["big"], "it needs no model to be set")
        try same(try await client(AISettings(provider: .gemini), meter: meter).models(), ["gemini-big"])
        try same(try await client(ownServer, meter: meter).models(), ["local"])
        try same(Stub.asked.map(\.url), ["https://api.anthropic.com/v1/models?limit=1000", "https://api.openai.com/v1/models",
                                         "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000", "http://127.0.0.1:11434/v1/models"])
        try expect(Stub.asked.allSatisfy { $0.body == .null && !$0.url.contains("sk-") }, "something was sent along")
        try same([Stub.asked[0].headers["x-api-key"], Stub.asked[1].headers["authorization"], Stub.asked[2].headers["x-goog-api-key"], Stub.asked[3].headers["authorization"]],
                 [testKey, "Bearer " + testKey, testKey, nil])
        try same(meter.today.requests, 0)
        Stub.lay(.json(["error": ["type": "authentication_error", "message": "invalid x-api-key"]], 401))
        try same(try await failure { _ = try await client().models() }.kind, .key)
        Stub.lay()
        try same(try await failure { _ = try await fresh().client(AISettings()).models() }.kind, .noKey)
        try same(Stub.asked.count, 0)
    }

    await test("Check tries each model with a few words, and says which is wrong") {
        Stub.lay(.json(Say.claude("OK")), .json(Say.claude("OK")))
        let meter = freshMeter()
        try await client(meter: meter).check()
        try same(Stub.asked.map { $0.body["model"] }, ["claude-opus-5-5", "claude-haiku-5-5"])
        try expect(Stub.asked.allSatisfy { $0.body.data.count < 400 && ($0.body["max_tokens"]?.int ?? 9999) <= 50 }, "not tiny")
        try same(meter.today.requests, 2, "it is counted like any other")
        Stub.lay(.json(["error": ["type": "not_found_error", "message": "model: nonsense"]], 404))
        let error = try await failure { try await client(AISettings(models: ["smart": "nonsense"])).check() }
        try expect(error.kind == .model && error.message.contains("nonsense"), error.message)
    }

    await test("the price file: dated, from the providers' own pages, with a price for every model Lens uses by itself") {
        let all = AIPrices.bundled
        try same(all.date, "2026-12-29")
        try expect(all.models.count > 40, "\(all.models.count)")
        try same(Set((all.sources ?? [:]).values.compactMap { URL(string: $0)?.host() }), ["platform.claude.com", "developers.openai.com", "ai.google.dev"])
        for tier in AIRequest.Tier.allCases { try expect(all.price(AISettings().model(tier)) != nil, "no price for \(AISettings().model(tier))") }
        for (name, price) in all.models { try expect(price.input > 0 && price.output > price.input && (price.cached ?? 0) < price.input && (price.search ?? 0) > 0, name) }
        try same(all.price("claude-haiku-4-5-20251001"), all.models["claude-haiku-4-5"], "the same model with its day")
        try expect(all.price("claude-haiku-4") == nil && all.price("local") == nil, "a price for one it does not know")
        // A question as they are: well under a cent with Claude, so a dollar goes a long way.
        let cost = all.price("claude-opus-5-5")?.cost(AIUsage(input: 700, output: 150)) ?? 1
        try expect(cost > 0.001 && cost < 0.01, "\(cost)")
    }
}

/// What the speech trial says of itself: only speech can fail it.
@MainActor func trialWordsTests() async {
    await test("the speech trial fails only on speech: not on noise, silence or a phone that was not locked") {
        func said(locked: Double = 300, voice: Double? = 200, lines: Int, prompt: Int, deaf: Int = 0, over: Bool = true) -> String {
            var result = SpeechTrial.Result(began: Date(), asked: 6, language: "en-US", over: over)
            result.minutes = [.init(words: 50, speech: 250, background: true, locked: true, spent: .init(front: 60, locked: locked))]
            (result.lines, result.prompt, result.lockedLines, result.lockedPrompt) = (lines, prompt, lines, prompt)
            (result.voice, result.lockedVoice, result.lockedDeaf) = (voice, voice, deaf)
            return result.plain
        }
        for (words, wanted) in [
            (said(lines: 100, prompt: 99), "Da bloccato funziona. "), (said(lines: 73, prompt: 50), "Da bloccato funziona, ma il testo può arrivare in ritardo. "),
            (said(lines: 100, prompt: 99, deaf: 2), "It works locked, but not all the time: 2 times"), (said(lines: 0, prompt: 0), "It does not work locked: somebody spoke for 200 s"),
            (said(voice: 3, lines: 0, prompt: 0), "Nobody spoke for long"), (said(voice: nil, lines: 0, prompt: 0), "No text came while the phone was locked, and"),
            (said(voice: 20, lines: 4, prompt: 2), "What was said came out as text, but it was only 4"), (said(locked: 5, lines: 100, prompt: 100), "The phone was locked for 5 seconds"),
            (said(lines: 100, prompt: 99, over: false), "This one has not finished"),
        ] { try expect(words.hasPrefix(wanted), words) }
        // As an earlier Lens kept it: read, and not judged by what it could not know.
        let old = #"{"began":0,"asked":30,"language":"en-US","over":true,"minutes":[{"words":88,"speech":50,"background":true,"locked":true}],"lines":73,"prompt":50,"slowest":8.4,"lockedLines":73,"lockedPrompt":50,"stretches":30,"wordless":8,"soundGaps":0,"wordGaps":2,"longestSoundGap":0,"sessions":30,"restarts":0,"errors":{}}"#
        let read = try JSONDecoder().decode(SpeechTrial.Result.self, from: Data(old.utf8))
        try expect(read.plain.hasPrefix("È from an earlier Lens") && read.text.contains("1 min locked at some moment"), read.text)
    }

    await test("a voice is told from noise by the phone itself, and a loud machine is none") {
        let heard = Tally(), noise = Tally()
        guard let one = AppleVoiceMeter(heard: { heard.add($0) }, failed: {}), let other = AppleVoiceMeter(heard: { noise.add($0) }, failed: {}) else { throw Wrong(what: "none") }
        let spoken = try Spoken.sound("passage")
        for at in stride(from: 0, to: spoken.count, by: 640) { one.feed(Array(spoken[at..<min(at + 640, spoken.count)])) }
        var level = 0.0
        for _ in 0..<(25 * 30) { other.feed((0..<640).map { _ in level = level * 0.9 + .random(in: -1500...1500); return Int16(level) }) }
        for _ in 0..<100 where heard.sum < Double(spoken.count) / 16_000 - 3 { try await Task.sleep(for: .milliseconds(50)) }
        try await Task.sleep(for: .milliseconds(500))
        try expect(heard.sum > Double(spoken.count) / 16_000 - 3 && noise.sum == 0, "\(heard.sum) and \(noise.sum)")
    }

    await test("the speech trial says for how long the phone was locked, Lens was not in front, or did not run") {
        final class Time: @unchecked Sendable { var now = Date(timeIntervalSince1970: 1_800_000_000) }
        final class Told: VoiceMeter, @unchecked Sendable {
            var tell: (@Sendable (Double) -> Void)?
            func feed(_ pcm: [Int16]) {}
        }
        let time = Time(), told = Told(), name = "lens-onphone-\(UUID().uuidString)"
        defer { UserDefaults.standard.removePersistentDomain(forName: name) }
        let trial = SpeechTrial(defaults: UserDefaults(suiteName: name)!, now: { time.now })
        trial.place(background: false, locked: false)
        try await trial.start(minutes: 5, language: "en-US", vocabulary: [], engine: SpeechChain(ToyRecogniser()), meter: { heard, _ in told.tell = heard; return told }) { _ in }
        func pass(_ seconds: Int, background: Bool, locked: Bool) {
            trial.place(background: background, locked: locked)
            for _ in 0..<(seconds / 2) {
                time.now += 2
                trial.place(background: background, locked: locked)
            }
        }
        pass(50, background: false, locked: false)
        pass(20, background: true, locked: false)
        pass(80, background: true, locked: true)
        // A car goes by, and somebody speaks for 12 s with nothing made of it.
        trial.feed([Int16](repeating: 1000, count: 16_000 * 20))
        told.tell?(12)
        time.now += 60
        trial.place(background: false, locked: false)
        trial.stop()
        for _ in 0..<100 where trial.running { try await Task.sleep(for: .milliseconds(20)) }
        guard let result = trial.latest else { throw Wrong(what: "no result") }
        try same(result.spent, .init(front: 50, away: 20, locked: 80, asleep: 60))
        try same(result.minutes.map(\.mark), ["", "L", "L", "z"], "\(result.minutes.map(\.spent))")
        try same([result.lockedVoice, result.voice, result.lockedDeaf.map(Double.init)], [12, 12, 1])
        try expect(result.text.contains("bloccato (file protetti chiusi) 1:20, sbloccato con l'app non in primo piano 0:20, app in primo piano 0:50, app non in funzione 1:00"), result.text)
        try expect(result.plain.hasPrefix("Nobody spoke for long while the phone was locked (12 seconds)"), result.plain)
    }

    final class Tally: @unchecked Sendable {
        private let lock = NSLock()
        private var all = 0.0
        func add(_ more: Double) { lock.withLock { all += more } }
        var sum: Double { lock.withLock { all } }
    }
}
