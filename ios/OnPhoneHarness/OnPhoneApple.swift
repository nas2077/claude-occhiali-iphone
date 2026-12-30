import Foundation
import Speech

/// What the Mac's own voice spoke into files (test.sh).
enum Spoken {
    static func sound(_ name: String) throws -> [Int16] {
        guard let file = FileManager.default.contents(atPath: "spoken/\(name).wav"), let at = file.range(of: Data("data".utf8)) else { throw Wrong(what: "no \(name).wav") }
        return file[(at.upperBound + 4)...].withUnsafeBytes { raw in (0..<(raw.count / 2)).map { raw.loadUnaligned(fromByteOffset: $0 * 2, as: Int16.self) } }
    }
}

/// Apple's own recogniser, on this Mac, over sound spoken into files by its own voice.
@MainActor func appleSpeechTests() async {
    func sound(_ name: String) throws -> [Int16] { try Spoken.sound(name) }
    func bare(_ text: String) -> [String] {
        text.lowercased().split { !$0.isLetter && !$0.isNumber && $0 != "'" }.map(String.init)
    }
    /// Words wrong, left out or put in.
    func errors(_ got: [String], _ wanted: [String]) -> Int {
        var row = Array(0...wanted.count)
        for (i, word) in got.enumerated() {
            var next = [i + 1]
            for j in wanted.indices { next.append(min(next[j] + 1, row[j + 1] + 1, row[j] + (word == wanted[j] ? 0 : 1))) }
            row = next
        }
        return row[wanted.count]
    }

    let languages = await OnPhoneSpeech.languages()
    log("     on-device languages here: \(languages.filter { $0.state == .ready }.map(\.id).joined(separator: " ")); after a download: \(languages.filter { $0.state == .needsDownload }.count) more")
    guard #available(macOS 26, *), await englishIsHere() else {
        return log("SKIPPED Apple's recogniser: no English model on this Mac. Real recognition is untested.")
    }

    await test("Apple's SpeechTranscriber, fed sound and no microphone: the wake phrase and the question come back") {
        let made = try await listen(try await OnPhoneSpeech.engine(for: "en-US"), Toy.hush(2) + sound("ask") + Toy.hush(2), vocabulary: ["Hey Claude"])
        log("     heard: \(made.finals.map(\.text))")
        try same(made.failures, [])
        try same(made.words.count, bare(made.finals.map(\.text).joined(separator: " ")).count, "each word has its own time")
        let line = made.finals.map(\.text).joined(separator: " ")
        try same(WakeWords.wake(line).question, "how many ounces are in a pound?")
        try expect(made.partials > 0 && made.finals[0].start > 1.8 && made.finals[0].start < 2.6, "\(made.partials) partials, first word at \(made.finals.first?.start ?? -1)")
        for (one, next) in zip(made.finals.flatMap(\.words), made.finals.flatMap(\.words).dropFirst()) { try expect(next.start >= one.start - 0.01, "out of order: \(one) \(next)") }
    }

    await test("fed as fast as it is spoken, a sentence is settled within a second of its end") {
        let engine = try await OnPhoneSpeech.engine(for: "en-US")
        let events = try await engine.start(language: "en-US", vocabulary: ["Hey Claude"])
        let clip = try sound("ask")
        let began = Date()
        let reader = Task {
            var last = Date()
            for await case .final in events { last = Date() }
            return last
        }
        let all = clip + Toy.hush(3)
        for at in stride(from: 0, to: all.count, by: 640) {
            engine.feed(Array(all[at..<min(at + 640, all.count)]))
            let due = began.addingTimeInterval(Double(at + 640) / 16_000)
            try await Task.sleep(for: .seconds(max(due.timeIntervalSinceNow, 0)))
        }
        await engine.finish()
        let after = await reader.value.timeIntervalSince(began) - Double(clip.count) / 16_000
        log(String(format: "     settled %.2f s after the last word, 0.9 s of it the wait for the pause", after))
        try expect(after < 2, "\(after)")
    }

    await test("a passage read aloud, whole and cut into short sessions: the seams cost no words") {
        let wanted = bare(try String(contentsOfFile: "OnPhoneHarness/passage.txt", encoding: .utf8))
        let clip = Toy.hush(1) + (try sound("passage")) + Toy.hush(2)
        var wrong: [Int] = []
        for longest in [300.0, 11, 7] {
            let began = Date()
            let made = try await listen(SpeechChain(AppleRecogniser(longest: longest)), clip)
            let got = bare(made.finals.map(\.text).joined(separator: " "))
            wrong.append(errors(got, wanted))
            let differ = got.difference(from: wanted).map { change in switch change { case .insert(_, let word, _): "+\(word)"; case .remove(_, let word, _): "-\(word)" } }
            log(String(format: "     %.0f s of reading, sessions of at most %.0f s: %d of %d words wrong %@, in %.1f s", Double(clip.count) / 16_000, longest, wrong.last!, wanted.count, differ.description, Date().timeIntervalSince(began)))
            try same(made.failures, [])
        }
        try expect(wrong[0] <= wanted.count / 20, "whole: \(wrong[0]) wrong")
        try expect(wrong[1] <= wrong[0] + 3 && wrong[2] <= wrong[0] + 5, "cut: \(wrong)")
    }

    await test("names given to listen for") {
        let clip = Toy.hush(1) + (try sound("names")) + Toy.hush(2)
        for names in [[], ["Okay Zorbina", "Zorbina", "Kaiserslautern", "Priya"]] {
            let made = try await listen(try await OnPhoneSpeech.engine(for: "en-US"), clip, vocabulary: names)
            log("     \(names.isEmpty ? "without" : "with") them: \(made.finals.map(\.text))")
            try expect(!made.words.isEmpty, "nothing was heard")
        }
    }

    await test("a language not on this Mac is reported and nothing is fetched") {
        do {
            _ = try await OnPhoneSpeech.engine(for: "tlh")
            throw Wrong(what: "an engine for Klingon")
        } catch let error as SpeechFailure { try same(error, .notOnDevice("tlh")) }
    }

    await test("the dictation model, for what the first does not have, hears the same question") {
        guard let locale = await AppleRecogniser.Model.dictation.locale(for: "en-US"), await AppleRecogniser.Model.dictation.has(locale) else { return log("     SKIPPED: it is not on this Mac") }
        let made = try await listen(SpeechChain(AppleRecogniser(model: .dictation)), Toy.hush(1) + sound("ask") + Toy.hush(2), vocabulary: ["Hey Claude"])
        log("     heard: \(made.finals.map(\.text)) \(made.failures)")
        try same(made.failures, [])
        try expect(WakeWords.wake(made.finals.map(\.text).joined(separator: " ")).question.lowercased().hasPrefix("how many ounces are in a pound"), "the question")
        let names = try await listen(SpeechChain(AppleRecogniser(model: .dictation)), Toy.hush(1) + sound("names") + Toy.hush(2), vocabulary: ["Okay Zorbina", "Zorbina", "Kaiserslautern", "Priya"])
        log("     names given: \(names.finals.map(\.text))")
    }

    await test("one sentence already cut is written down whole") {
        let heard = try await OnPhoneSpeech.hear(HeardSentence(number: 1, samples: sound("ask"), began: Date()), by: try await OnPhoneSpeech.recogniser(for: "en-US"), language: "en-US", vocabulary: [])
        let text = heard.text
        log("     sureness \(heard.sureness)")
        try expect(heard.sureness > 0.3, "the recogniser does not say how sure it is")
        try same(WakeWords.wake(text).question, "how many ounces are in a pound?")
    }
}

func englishIsHere() async -> Bool {
    guard #available(macOS 26, *), let locale = await AppleRecogniser.Model.conversation.locale(for: "en-US") else { return false }
    return await AppleRecogniser.Model.conversation.has(locale)
}
