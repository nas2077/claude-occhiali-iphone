import Foundation

/// A stand-in for speech: each word is a steady tone of its own loudness, so a recogniser can be made that
/// hears exactly the sound it was given, no more, and gets a word wrong when it was cut in half.
enum Toy {
    static let words = ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet", "kilo", "lima", "mike",
                        "november", "oscar", "papa", "quebec", "romeo", "sierra", "tango", "uniform", "victor", "whiskey", "xray", "yankee", "zulu"]
    static let word = 4800, gap = 640

    static func say(_ numbers: some Sequence<Int>) -> [Int16] {
        numbers.flatMap { [Int16](repeating: Int16(2000 + 100 * ($0 % 26)), count: word) + [Int16](repeating: 5, count: gap) }
    }

    static func hush(_ seconds: Double) -> [Int16] { [Int16](repeating: 5, count: Int(seconds * 16_000)) }

    /// Turns sound into words as it comes.
    struct Ear {
        private(set) var words: [HeardWord] = []
        private var value: Int16 = 0
        private var began = 0
        private(set) var count = 0

        mutating func take(_ sound: [Int16]) {
            for sample in sound {
                if sample != value {
                    if let word { words.append(word) }
                    (value, began) = (sample, count)
                }
                count += 1
            }
        }

        /// The one still being said.
        var word: HeardWord? {
            guard value >= 2000 else { return nil }
            let name = Toy.words[(Int(value) - 2000) / 100]
            return HeardWord(text: " " + (count - began >= Toy.word * 9 / 10 ? name : "\(name.prefix(2))-"), start: Double(began) / 16_000, end: Double(count) / 16_000)
        }

        var all: [HeardWord] { words + (word.map { [$0] } ?? []) }
    }
}

/// Hears toys. It can be told to break off, or to say nothing after the end.
final class ToyRecogniser: Recogniser, @unchecked Sendable {
    let longest: Double
    private let lock = NSLock()
    private var _sessions = 0, _live = 0, _most = 0, _samples = 0
    /// The sessions (counted from 1, the first a trial) that break off, and after how many samples.
    let breaks: [Int: Int]
    let hangs: Set<Int>
    let settlesEach: Int
    /// Sessions that take everything, say nothing, and end as if all were well.
    let mute: Set<Int>

    init(longest: Double = 50, breaks: [Int: Int] = [:], hangs: Set<Int> = [], settlesEach: Int = .max, mute: Set<Int> = []) {
        (self.longest, self.breaks, self.hangs, self.settlesEach, self.mute) = (longest, breaks, hangs, settlesEach, mute)
    }

    var sessions: Int { lock.withLock { _sessions } }
    var most: Int { lock.withLock { _most } }
    var samples: Int { lock.withLock { _samples } }

    func session(language: String, vocabulary: [String]) async throws -> any RecogniserSession {
        if language == "xx" { throw SpeechFailure.notOnDevice(language) }
        let number = lock.withLock {
            _sessions += 1
            _live += 1
            _most = max(_most, _live)
            return _sessions
        }
        return Session(self, number)
    }

    fileprivate func ended() { lock.withLock { _live -= 1 } }
    fileprivate func given(_ count: Int) { lock.withLock { _samples += count } }

    private final class Session: RecogniserSession, @unchecked Sendable {
        let results: AsyncThrowingStream<Recognised, any Error>
        private let out: AsyncThrowingStream<Recognised, any Error>.Continuation
        private let owner: ToyRecogniser
        private let number: Int
        private let lock = NSLock()
        private var ear = Toy.Ear()
        private var settled = 0
        private var over = false

        init(_ owner: ToyRecogniser, _ number: Int) {
            (self.owner, self.number) = (owner, number)
            (results, out) = AsyncThrowingStream<Recognised, any Error>.makeStream()
        }

        func feed(_ pcm: [Int16]) {
            lock.withLock {
                guard !over else { return }
                owner.given(pcm.count)
                ear.take(pcm)
                if let most = owner.breaks[number], ear.count > most { return finish(SpeechFailure.recogniser("toy")) }
                if owner.mute.contains(number) { return }
                let words = ear.all
                // As the newer recogniser does: some words are settled while more are said.
                if words.count - settled > owner.settlesEach {
                    out.yield(.settled(Array(words[settled..<(words.count - 1)])))
                    settled = words.count - 1
                }
                out.yield(.volatile(Array(words[settled...])))
            }
        }

        func end() {
            lock.withLock {
                guard !over, !owner.hangs.contains(number) else { return }
                if !owner.mute.contains(number) { out.yield(.settled(Array(ear.all[settled...]))) }
                finish(nil)
            }
        }

        func cancel() { lock.withLock { if !over { finish(nil) } } }

        private func finish(_ error: (any Error)?) {
            over = true
            owner.ended()
            out.finish(throwing: error)
        }
    }
}

struct Listened {
    var finals: [HeardLine] = []
    var partials = 0
    var failures: [SpeechFailure] = []
    var words: [String] { finals.flatMap(\.words).map { $0.text.trimmingCharacters(in: .whitespaces) } }
}

/// Runs an engine over sound given in pieces of `step` samples.
func listen(_ engine: any SpeechEngine, _ sound: [Int16], language: String = "en-US", vocabulary: [String] = [], step: Int = 640, pace: Duration? = nil) async throws -> Listened {
    let events = try await engine.start(language: language, vocabulary: vocabulary)
    let reader = Task {
        var made = Listened()
        for await event in events {
            switch event {
            case .partial: made.partials += 1
            case .final(let line): made.finals.append(line)
            case .failed(let failure): made.failures.append(failure)
            }
        }
        return made
    }
    var at = 0
    while at < sound.count {
        engine.feed(Array(sound[at..<min(at + step, sound.count)]))
        at += step
        if let pace { try await Task.sleep(for: pace) }
    }
    await engine.finish()
    return await reader.value
}

@MainActor func chainTests() async {
    let all = (0..<26).map { Toy.words[$0] }

    await test("nothing is recognised while nobody speaks, and each stretch of speech is heard whole") {
        let toy = ToyRecogniser()
        let made = try await listen(SpeechChain(toy), Toy.hush(30) + Toy.say(0..<4) + Toy.hush(20) + Toy.say(4..<9) + Toy.hush(60), step: 1000)
        try same(made.words, Array(all[0..<9]))
        try same(made.finals.count, 2, "lines")
        try same(toy.sessions, 3, "one to try, one for each stretch")
        try expect(Double(toy.samples) / 16_000 < 9 * 0.34 + 2 * 1.4, "\(Double(toy.samples) / 16_000) s given of 113")
        try expect(abs(made.finals[0].start - 30) < 0.1 && abs(made.finals[1].start - (30 + 4 * 0.34 + 20)) < 0.1, "times: \(made.finals.map(\.start))")
    }

    await test("a click is not speech, and quiet the glasses left out keeps the clock right") {
        let toy = ToyRecogniser()
        let chain = SpeechChain(toy)
        let events = try await chain.start(language: "en-US", vocabulary: [])
        chain.feed(Toy.hush(1) + [Int16](repeating: 9000, count: 300) + Toy.hush(1))
        chain.quiet(16_000 * 3600)
        chain.feed(Toy.hush(0.1) + Toy.say(0..<3))
        chain.quiet(16_000 * 2)
        await chain.finish()
        var finals: [HeardLine] = []
        for await case .final(let line) in events { finals.append(line) }
        try same(finals.map(\.text), ["alpha bravo charlie"])
        try expect(abs(finals[0].start - 3602.12) < 0.1, "\(finals[0].start)")
        try same(toy.sessions, 2)
    }

    await test("talk without a pause is cut into sessions, and no word is lost, cut or doubled at a seam") {
        // Lengths that put the cut at the start, the middle and the end of a word, and between two.
        for longest in stride(from: 5.0, through: 6.0, by: 0.05) {
            for settles in [Int.max, 4] {
                let toy = ToyRecogniser(longest: longest, settlesEach: settles)
                let made = try await listen(SpeechChain(toy), Toy.hush(1) + Toy.say(0..<130) + Toy.hush(2))
                try same(made.words, (0..<130).map { all[$0 % 26] }, "cut each \(longest) s, settled each \(settles)")
                try expect(toy.sessions > 7 && toy.most == 1, "\(toy.sessions) sessions, \(toy.most) at once")
                try same(made.failures, [])
            }
        }
    }

    await test("the same word said again and again is not taken for a repeat at a seam") {
        let toy = ToyRecogniser(longest: 5.15)
        let made = try await listen(SpeechChain(toy), Toy.hush(1) + Toy.say([Int](repeating: 13, count: 60)) + Toy.hush(2))
        try same(made.words, [String](repeating: "november", count: 60))
    }

    await test("two hours of talk go through without a word lost") {
        let toy = ToyRecogniser()
        let count = 2 * 3600 * 16_000 / (Toy.word + Toy.gap)
        // The sound is let in as fast as it is taken up, so the most that may wait is raised for it.
        var limits = SpeechChain.Limits()
        limits.waiting = 1e9
        let made = try await listen(SpeechChain(toy, limits: limits), Toy.hush(1) + Toy.say(0..<count) + Toy.hush(2), step: 6400)
        try expect(made.words == (0..<count).map { all[$0 % 26] }, "\(made.words.count) words of \(count)")
        try expect(toy.sessions > 140, "\(toy.sessions) sessions")
    }

    await test("a recogniser that breaks off is started again from the last settled word") {
        let toy = ToyRecogniser(longest: 6, breaks: [2: 40_000, 4: 70_000, 5: 20_000], settlesEach: 4)
        let made = try await listen(SpeechChain(toy), Toy.hush(1) + Toy.say(0..<60) + Toy.hush(2))
        try same(made.words, (0..<60).map { all[$0 % 26] })
        try same(made.failures, [], "it recovered, so nothing is said")
    }

    await test("one that keeps failing says so once, and the next thing said is tried afresh") {
        let toy = ToyRecogniser(breaks: [2: 1000, 3: 1000, 4: 1000])
        let made = try await listen(SpeechChain(toy), Toy.hush(1) + Toy.say(0..<10) + Toy.hush(3) + Toy.say(10..<14) + Toy.hush(2))
        try same(made.failures, [.recogniser("toy")])
        try same(made.words, Array(all[10..<14]))
    }

    await test("one that never answers is given up on, and heard again by the next") {
        var limits = SpeechChain.Limits()
        limits.patience = 0.2
        let made = try await listen(SpeechChain(ToyRecogniser(hangs: [2]), limits: limits), Toy.hush(1) + Toy.say(0..<5) + Toy.hush(2))
        try same(made.words, Array(all[0..<5]))
    }

    await test("one that goes deaf without a word of it gets a second look, and nothing said is lost") {
        // The second session says nothing: a short stretch is looked at again when it is over, a long one while it goes on.
        let brief = SpeechChain(ToyRecogniser(mute: [2]))
        try same(try await listen(brief, Toy.hush(1) + Toy.say(0..<12) + Toy.hush(2)).words, Array(all[0..<12]))
        try same([brief.counts.looks, brief.counts.revived, brief.counts.wordless, brief.counts.restarts], [1, 1, 0, 0])
        let long = SpeechChain(ToyRecogniser(mute: [2]))
        try same(try await listen(long, Toy.hush(1) + Toy.say(0..<100) + Toy.hush(2), pace: .milliseconds(1)).words, (0..<100).map { all[$0 % 26] })
        try same([long.counts.looks, long.counts.revived], [1, 1])
    }

    await test("a loud machine is looked at again only now and then, and finds no words and no error") {
        // Loud enough to open the gate, and no word to the toy.
        let noise = SpeechChain(ToyRecogniser())
        let made = try await listen(noise, Toy.hush(1) + [Int16](repeating: 1000, count: 16_000 * 60) + Toy.say(0..<5) + Toy.hush(2), pace: .milliseconds(1))
        try same(made.words, Array(all[0..<5]))
        try same(made.failures, [])
        try expect((1...3).contains(noise.counts.looks) && noise.counts.revived == 0, "\(noise.counts)")
        let short = SpeechChain(ToyRecogniser())
        _ = try await listen(short, Toy.hush(1) + [Int16](repeating: 1000, count: 16_000) + Toy.hush(2))
        try same([short.counts.wordless, short.counts.looks], [1, 0], "a second of noise is not worth it")
    }

    await test("a sentence that gets no answer in time is an error, not silence") {
        let sentence = HeardSentence(number: 1, samples: Toy.say(0..<4), began: Date())
        do {
            _ = try await OnPhoneSpeech.hear(sentence, by: ToyRecogniser(hangs: [1]), language: "en-US", vocabulary: [], within: .milliseconds(200))
        } catch { return try same(error as? SpeechFailure, .recogniser("nessuna risposta")) }
        throw Wrong(what: "taken for nothing said")
    }

    await test("a language the phone cannot do is refused at the start") {
        do {
            _ = try await SpeechChain(ToyRecogniser()).start(language: "xx", vocabulary: [])
        } catch { return try same(error as? SpeechFailure, .notOnDevice("xx")) }
        throw Wrong(what: "it started")
    }

    await test("at a seam a word heard differently, or missed by one side, comes out once") {
        func words(_ list: [(String, Double)]) -> [HeardWord] { list.map { HeardWord(text: " " + $0.0, start: $0.1, end: $0.1 + 0.3) } }
        var stitch = Stitch()
        stitch.begin(at: 0, again: false)
        try same(stitch.settle(words([("we", 0), ("should", 8.0), ("ship", 8.4), ("it", 8.8), ("tomor", 9.75)]), cutAt: 10).map(\.text), [" we", " should", " ship", " it"])
        stitch.begin(at: 8, again: true)
        try same(stitch.settle(words([("chip", 8.4), ("at", 8.85), ("tomorrow", 9.8), ("noon", 10.4)]), cutAt: nil).map(\.text), [" tomorrow", " noon"])
        // The next session hears nothing of a word held back: it is not lost.
        _ = stitch.settle(words([("then", 19.75)]), cutAt: 20)
        stitch.begin(at: 18, again: true)
        try same(stitch.settle(words([("later", 24)]), cutAt: nil).map(\.text), [" then", " later"])
        _ = stitch.settle(words([("bye", 29.9)]), cutAt: 30)
        try same(stitch.end().map(\.text), [" bye"])
    }
}

/// The trial of recognition with the phone locked, played through in no time.
@MainActor func trialTests() async {
    await test("the speech trial counts words, waits, gaps and restarts, by the minute, and keeps no words") {
        let clock = Clock()
        let name = "lens-onphone-\(UUID().uuidString)"
        defer { UserDefaults.standard.removePersistentDomain(forName: name) }
        let trial = SpeechTrial(defaults: UserDefaults(suiteName: name)!, now: { clock.now })
        let lines = Journal()
        // Nothing runs yet: sound is let go.
        trial.feed(Toy.say(0..<3))
        try expect(trial.latest == nil && !trial.running, "it ran by itself")
        let toy = ToyRecogniser(breaks: [3: 10_000])
        try await trial.start(minutes: 3, language: "en-US", vocabulary: [], engine: SpeechChain(toy)) { lines.add($0) }
        trial.place(background: false, locked: false)
        func play(_ sound: [Int16]) async throws {
            for at in stride(from: 0, to: sound.count, by: 6400) {
                clock.now += 0.4
                trial.feed(Array(sound[at..<min(at + 6400, sound.count)]))
                try await Task.sleep(for: .milliseconds(10))
            }
            try await Task.sleep(for: .milliseconds(100))
        }
        try await play(Toy.hush(2) + Toy.say(0..<10) + Toy.hush(4))
        trial.place(background: true, locked: true)
        clock.now += 60
        try await play(Toy.hush(2) + Toy.say(0..<20) + Toy.hush(4))
        clock.now += 5
        trial.quiet(16_000 * 5)
        let middle = trial.latest
        clock.now += 95
        trial.quiet(16_000 * 95)
        for _ in 0..<100 where trial.running { try await Task.sleep(for: .milliseconds(20)) }
        guard let result = trial.latest else { throw Wrong(what: "no result") }
        log(result.text.split(separator: "\n").map { "     \($0)" }.joined(separator: "\n"))
        try expect(result.over && middle?.over == false, "over")
        try same(result.minutes.map(\.words), [10, 20, 0])
        try same(result.minutes.map(\.locked), [true, true, true])
        try same([result.lines, result.lockedLines, result.stretches, result.wordless, result.restarts, result.soundGaps, result.lockedPrompt], [2, 1, 2, 0, 1, 2, 1])
        try expect(result.longestSoundGap > 89 && result.errors.isEmpty, "\(result)")
        try same(SpeechTrial(defaults: UserDefaults(suiteName: name)!).latest, result, "kept for the next launch")
        for word in Toy.words { try expect(!lines.text.contains(word) && !result.text.contains(word), word) }
    }
}
