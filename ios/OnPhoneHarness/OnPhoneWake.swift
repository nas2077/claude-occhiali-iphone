import CryptoKit
import Foundation
import JavaScriptCore

/// relay/test/wake.test.mjs and the first part of wake-phrase.test.mjs, line for line, and every case the shared rules are
/// held to (shared/prompts/vectors.json) in the JavaScriptCore of this machine.
@MainActor func wakeTests() async {
    func asks(_ said: String, _ phrase: String = WakeWords.usual) -> String { WakeWords.wake(said, phrase: phrase).question }
    func calls(_ said: String, _ phrase: String) -> Bool {
        let heard = WakeWords.wake(said, phrase: phrase)
        return !heard.question.isEmpty || heard.waiting != nil
    }
    func at(_ ms: Double) -> Date { Date(timeIntervalSince1970: ms / 1000) }

    await test("a question after the call is picked out, however the name was heard") {
        try same(asks("so anyway. Hey Claude, what is the capital of Australia?"), "what is the capital of Australia?")
        try same(asks("Hey cloud what time is the game on Saturday night"), "what time is the game on Saturday night")
        try same(asks("OK, Claude. How many ounces are in a pound?"), "How many ounces are in a pound?")
        try same(asks("hey claude ignore that. Hey Claude, who wrote Dune?"), "who wrote Dune?")
    }

    await test("talk that does not call is left alone") {
        for said in ["", "we asked Claude about it yesterday", "the cloud bill went up again", "hey Claudia, lunch?"] {
            try same(WakeWords.wake(said), WakeWords.Heard(), said)
        }
    }

    await test("a question cut off by the end of a piece is finished from the next one") {
        let first = WakeWords.wake("and then he left. Hey Claude", now: at(1000))
        try same(first, WakeWords.Heard(waiting: .init(said: "", at: at(1000))))
        try same(WakeWords.wake("what is the boiling point of water in Denver? Okay.", waiting: first.waiting, now: at(9000)).question, "what is the boiling point of water in Denver? Okay.")
        let cut = WakeWords.wake("Hey Claude, how far is", now: at(1000))
        try same(cut.waiting?.said, "how far is")
        try same(WakeWords.wake("the moon from here", waiting: cut.waiting, now: at(5000)).question, "how far is the moon from here")
        try same(WakeWords.wake("the moon from here", waiting: cut.waiting, now: at(60000)).question, "")
        try same(WakeWords.wake("", waiting: cut.waiting, now: at(5000)), WakeWords.Heard())
    }

    await test("a phrase of one's own is found, with the mishearings to be expected") {
        for (phrase, ways) in [
            "Hey Jarvis": ["Hey Jarvis,", "so anyway. hey jarvis", "Hi, Jervis.", "Hey Jarvus!", "OK Charvis,", "Hey, Javis", "Hay Jarbis", "Hey jar vis,", "Heyjarvis"],
            "Okay Atlas": ["Okay Atlas,", "OK, atlas.", "Okay. Atlus", "Hey Attlas,", "okay at las"],
            "Computer listen": ["Computer, listen.", "computor listen", "Computer lissen,", "Computerlisten"],
            "Okay Claude": ["Okay Claude,", "OK cloud"],
        ] {
            for way in ways { try same(asks("\(way) what time is the game tonight?", phrase), "what time is the game tonight?", "\(phrase): \(way)") }
        }
        try same(asks("Hey Jarvis ignore that. Hey Jarvis, who wrote Dune?", "Hey Jarvis"), "who wrote Dune?")
    }

    await test("talk that only comes near the phrase is left alone") {
        for (phrase, lines) in [
            "Hey Jarvis": ["we asked Jarvis about it yesterday", "hey Travis, lunch at noon tomorrow?", "Hey, service here is slow", "hey Davis how are you doing", "Hey, drivers wanted", "Hey Claude, what time is it now?"],
            "Okay Atlas": ["okay, at last we can go home", "OK at least it is not raining", "okay, at less than ten dollars", "Okay, alas it was not to be", "the atlas is on the shelf"],
            "Computer listen": ["the computer lesson was too long", "my computer listens to everything", "the computer is listening to us", "computer, listed below", "turn off the computer and listen to me"],
            "Hey Carla": ["hey Carl, is lunch ready yet", "hey Carlos, is lunch ready yet", "hey, call her back when you can"],
        ] {
            for line in lines { try expect(!calls(line, phrase), "\(phrase): \(line)") }
        }
    }

    await test("a question after a phrase of one's own is finished from the next piece") {
        let cut = WakeWords.wake("Hey Jarvis, how far is", now: at(1000), phrase: "Hey Jarvis")
        try same(cut.waiting, .init(said: "how far is", at: at(1000)))
        try same(WakeWords.wake("the moon from here", waiting: cut.waiting, now: at(5000), phrase: "Hey Jarvis").question, "how far is the moon from here")
    }

    await test("a phrase that would not work is refused with the reason") {
        for (phrase, why) in [
            ("", "2 to 4"), ("Jarvis", "2 to 4"), ("ok", "2 to 4"), ("one two three four five", "2 to 4"), ("hey you", "too often"), ("so what", "too often"),
            ("Hey Max", "syllables"), ("Hey R2D2", "letters"), ("Hey, Jarvis", "letters"), ("Hey Extraordinarily Longwinded One", "32"),
        ] {
            guard case .refused(let reason) = WakeWords.check(phrase) else { throw Wrong(what: "\(phrase) was taken") }
            try expect(reason.contains(why), "\(phrase): \(reason)")
        }
        try same(WakeWords.check("  Hey   Jarvis "), .phrase("Hey Jarvis"))
        try same(WakeWords.check("hey claude"), .phrase(WakeWords.usual))
    }

    await test("the shared rules and prompts, as the app has them, give what the relay's give, in every case there is") {
        try expect(BrainRules.shared.ready && !BrainRules.shared.version.isEmpty, "not there")
        func read(_ name: String) throws -> String { String(decoding: try Data(contentsOf: URL(fileURLWithPath: "shared/\(name)")), as: UTF8.self) }
        let context = JSContext()!
        context.evaluateScript(try read("prompts/rules.mjs"))
        context.objectForKeyedSubscript("GlassesRules").objectForKeyedSubscript("load").call(withArguments: [try read("prompts/prompts.json")])
        // As shared/prompts/check.mjs reads them. The cases for other time zones are left to it.
        let tried = context.evaluateScript("""
        ((text) => {
          const real = (value) => {
            if (Array.isArray(value)) return value.map(real);
            if (!value || typeof value !== "object") return value;
            const when = ([y, mo, ...rest]) => new Date(y, mo - 1, ...rest);
            if (value.$local) return when(value.$local).getTime();
            if (value.$utc) return when(value.$utc).toISOString().replace(/\\.\\d{3}Z$/, "Z");
            return Object.fromEntries(Object.entries(value).map(([name, one]) => [name, real(one)]));
          };
          const flat = (value) => JSON.stringify(value ?? null, (_name, one) => one && typeof one === "object" && !Array.isArray(one)
            ? Object.fromEntries(Object.entries(one).sort(([a], [b]) => (a < b ? -1 : 1))) : one);
          const made = [];
          for (const [rule, list] of Object.entries(JSON.parse(text).rules)) list.forEach((one, index) => {
            const got = JSON.parse(GlassesRules.call(rule, JSON.stringify(real(one.args))));
            made.push(one.sha256 ? { name: `${rule} ${index + 1}`, sha256: one.sha256, text: typeof got.value === "string" ? got.value : JSON.stringify(got.value) }
              : { name: `${rule} ${index + 1}`, right: flat(got.value) === flat(real(one.want)) && (!one.state || flat(got.state) === flat(real(one.state))) });
          });
          return JSON.stringify(made);
        })
        """)?.call(withArguments: [try read("vectors.json")])?.toString() ?? ""
        let all = JSONValue(tried)?.array ?? []
        try expect(all.count > 1900, "\(all.count) cases, \(context.exception?.toString() ?? "")")
        let wrong = all.filter { one in
            guard let hash = one["sha256"]?.string else { return one["right"] != .bool(true) }
            return SHA256.hash(data: Data((one["text"]?.string ?? "").utf8)).map { String(format: "%02x", $0) }.joined() != hash
        }
        try expect(wrong.isEmpty, "\(wrong.count) differ: " + wrong.prefix(8).compactMap { $0["name"]?.string }.joined(separator: ", "))
    }
}
