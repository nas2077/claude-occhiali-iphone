import Foundation

/// The first experiment of the phone-only design (8.2, test 1): does the phone go on turning the glasses' sound
/// into words while it is locked in a pocket? Runs the engine for a chosen time and keeps counts and times,
/// never a word. What it has is written down every minute, so that it is still there if iOS ends Lens.
///
/// The view is `OnPhoneSpeechTrial`. The sound comes from `GlassesEars`, by `feed` and `quiet`; while no trial
/// runs those two do nothing.
final class SpeechTrial: @unchecked Sendable {
    static let shared = SpeechTrial()

    struct Minute: Codable, Sendable, Equatable {
        var words = 0
        var speech = 0.0
        /// Lens was not on the screen, or the phone was locked, at some moment of it.
        var background = false
        var locked = false
        /// Of its 60 seconds. Nil in the results of an earlier Lens, which only knew the two above.
        var spent: Spent?
        /// Seconds with a voice in them, where the phone can tell.
        var voice: Double?

        /// L: locked for most of it, b: in the background for most of it. An earlier Lens marked a minute for a moment of it.
        var mark: String {
            guard let spent else { return locked ? "L" : background ? "b" : "" }
            let most = max(spent.front, spent.away, spent.locked, spent.asleep)
            return most == 0 ? "" : most == spent.locked ? "L" : most == spent.away ? "b" : most == spent.asleep ? "z" : ""
        }
    }

    /// Where Lens was, in seconds, by what iOS said.
    struct Spent: Codable, Sendable, Equatable {
        /// On the screen, also with Control Centre or a notice over it.
        var front = 0.0
        /// Another app or the Home Screen in front, and the phone's protected files open: not locked.
        var away = 0.0
        /// The protected files were shut. iOS shuts them some seconds after the phone locks, by the button or by itself.
        var locked = 0.0
        /// iOS did not let Lens run, so nothing is known of it.
        var asleep = 0.0

        static func + (a: Spent, b: Spent) -> Spent {
            Spent(front: a.front + b.front, away: a.away + b.away, locked: a.locked + b.locked, asleep: a.asleep + b.asleep)
        }
    }

    struct Result: Codable, Sendable, Equatable {
        var began: Date
        /// The time asked for, in minutes.
        var asked: Int
        var language: String
        var over = false
        var minutes: [Minute] = []
        /// Lines settled, those within 3 s of their last word reaching the phone, and the slowest.
        var lines = 0, prompt = 0
        var slowest = 0.0
        /// The same while the phone was locked.
        var lockedLines = 0, lockedPrompt = 0
        /// Stretches of speech, and those no word was made of (a cough, music, or a failure).
        var stretches = 0, wordless = 0
        /// Longer than 10 s with no sound or word of quiet from the glasses, and more than 10 s of speech with no word made of it.
        var soundGaps = 0, wordGaps = 0
        var longestSoundGap = 0.0
        var sessions = 0, restarts = 0
        /// Second looks at sound no word came of, and those that found words. Not in the results of an earlier Lens, nor are the next two.
        var looks: Int?, revived: Int?
        /// Words still being made out: how often they were shown, and how often within 3 s of being said. Quick here and slow
        /// to settle is how the recogniser works; slow in both is a phone that does not keep up.
        var early: Int?, earlyPrompt: Int?
        /// How often, by code.
        var errors: [String: Int] = [:]

        /// Words that came while the phone was locked, and seconds with a voice in them, in all and while it was.
        var lockedWords: Int?, voice: Double?, lockedVoice: Double?
        /// More than 10 s of voice with no word made of it, while locked.
        var lockedDeaf: Int?

        var words: Int { minutes.reduce(0) { $0 + $1.words } }
        var spent: Spent? { minutes.contains { $0.spent != nil } ? minutes.compactMap(\.spent).reduce(Spent(), +) : nil }

        /// What it came to, in plain words, for the owner to read first. The bar is the design's: 98 of 100 lines within 3 s.
        /// Only speech can fail it: noise and silence make no lines, and where nobody is known to have spoken it says so.
        var plain: String {
            let early = over ? "" : "Questa prova non è finita: o è ancora in corso, o iOS ha chiuso l'app dopo il minuto \(minutes.count). "
            guard let spent else { return early + "Viene da una versione precedente dell'app, che scambiava il rumore per parlato e un attimo di blocco per un minuto intero. Rifalla per saperlo." }
            if spent.locked < 60 { return early + "Il telefono è stato bloccato per \(Int(spent.locked)) secondi: troppo poco per dire se funziona da bloccato." }
            if lockedLines == 0 {
                guard let lockedVoice else { return early + "Con il telefono bloccato non è arrivato testo, e il telefono non ha potuto capire se qualcuno parlava. Riprova dove la gente parla." }
                if lockedVoice < 30 { return early + "Con il telefono bloccato nessuno ha parlato a lungo (\(Int(lockedVoice)) secondi): troppo poco per dirlo. Riprova dove la gente parla." }
                return early + "Da bloccato non funziona: qualcuno ha parlato per \(Int(lockedVoice)) secondi e niente è diventato testo."
            }
            let share = lockedPrompt * 100 / lockedLines
            let count = "Con il telefono bloccato, \(lockedPrompt) righe su \(lockedLines) (\(share)%) sono arrivate entro 3 secondi."
            let stopped = errors.isEmpty ? "" : " Il riconoscimento vocale si è fermato con un errore \(errors.values.reduce(0, +)) volte."
            if let lockedDeaf, lockedDeaf > 0 {
                return early + "Da bloccato funziona, ma non sempre: \(lockedDeaf) volte qualcuno ha parlato per più di 10 secondi e non è arrivato testo. " + count + stopped
            }
            if lockedLines < 20 { return early + "Quello che è stato detto è diventato testo, ma erano solo \(lockedLines) righe: troppo poche per essere sicuri. " + count + stopped }
            if share >= 98, errors.isEmpty { return early + "Da bloccato funziona. " + count }
            return early + "Da bloccato funziona, ma il testo può arrivare in ritardo. " + count + stopped
        }

        /// For the phone's log and the screen.
        var text: String {
            func share(_ part: Int, _ all: Int) -> String { all == 0 ? "nessuna" : "\(part) su \(all) (\(part * 100 / all)%)" }
            func time(_ seconds: Double) -> String { "\(Int(seconds) / 60):\(String(format: "%02d", Int(seconds) % 60))" }
            let place = spent.map { "bloccato (file protetti chiusi) \(time($0.locked)), sbloccato con l'app non in primo piano \(time($0.away)), app in primo piano \(time($0.front)), app non in funzione \(time($0.asleep))" }
                ?? "\(minutes.count(where: \.locked)) min bloccato in qualche momento, \(minutes.count(where: \.background)) min in secondo piano in qualche momento"
            let voices = voice.map { "\(Int($0)) s, \(Int(lockedVoice ?? 0)) s da bloccato; di questi, per oltre 10 s senza testo da bloccato: \(lockedDeaf ?? 0) volte" } ?? "non misurato"
            return """
                prova del parlato\(over ? "" : ", non finita"): \(minutes.count) min su \(asked), \(language)
                \(place)
                parole \(words)\(lockedWords.map { ", di cui \($0) da bloccato" } ?? ""); voce in \(voices)
                suono forte, voce o no: \(Int(minutes.reduce(0) { $0 + $1.speech })) s
                righe arrivate entro 3 s: \(share(prompt, lines)), da bloccato \(share(lockedPrompt, lockedLines)); la più lenta \(String(format: "%.1f", slowest)) s
                tratti di parlato \(stretches), senza parole \(wordless); sessioni \(sessions), riavvii \(restarts)
                secondi controlli sull'audio senza parole \(looks ?? 0), parole trovate così \(revived ?? 0)
                prime parole entro 3 s: \(share(earlyPrompt ?? 0, early ?? 0))
                vuoti oltre 10 s: \(soundGaps) nell'audio (il più lungo \(Int(longestSoundGap)) s), \(wordGaps) nelle parole
                errori: \(errors.isEmpty ? "nessuno" : errors.sorted { $0.key < $1.key }.map { "\($0.key) \($0.value)" }.joined(separator: ", "))
                parole al minuto: \(minutes.map { "\($0.words)\($0.mark)" }.joined(separator: " "))
                """
        }
    }

    private static let kept = "onPhoneSpeechTrial"
    private let defaults: UserDefaults
    private let now: @Sendable () -> Date
    private let lock = NSLock()
    // All of these with the lock held.
    private var chain: SpeechChain?
    private var result: Result?
    private var background = false
    private var locked = false
    private var lastSound: Date?
    /// When the sound up to each moment (in seconds of sound) reached the phone.
    private var arrivals: [(at: Double, when: Date)] = []
    private var position = 0
    private var speechAtWord = 0.0
    private var speechCounted = 0.0
    private var deaf = false
    private var tell: (@Sendable (String) -> Void)?
    private var meter: (any VoiceMeter)?
    /// Up to when the time has been put down to where Lens was.
    private var seen: Date?
    private var voiceSinceWord = 0.0

    init(defaults: UserDefaults = .standard, now: @escaping @Sendable () -> Date = { Date() }) {
        self.defaults = defaults
        self.now = now
        result = defaults.data(forKey: Self.kept).flatMap { try? JSONDecoder().decode(Result.self, from: $0) }
    }

    var running: Bool { lock.withLock { chain != nil } }
    /// Of the trial that runs, or of the last one, also if Lens was ended in the middle of it.
    var latest: Result? { lock.withLock { result } }

    /// `log` is given the result a line a minute and whole at the end.
    func start(minutes: Int, language: String, vocabulary: [String], engine: SpeechChain? = nil,
               meter: (@Sendable (@escaping @Sendable (Double) -> Void, @escaping @Sendable () -> Void) -> (any VoiceMeter)?) = { AppleVoiceMeter(heard: $0, failed: $1) },
               log: @escaping @Sendable (String) -> Void) async throws {
        guard !running else { return }
        let chain = if let engine { engine } else { try await OnPhoneSpeech.engine(for: language) }
        let events = try await chain.start(language: language, vocabulary: vocabulary)
        let made = meter({ [weak self] in self?.voice($0) }, { [weak self] in self?.noVoice() })
        let begun = lock.withLock {
            guard self.chain == nil else { return false }
            self.chain = chain
            result = Result(began: now(), asked: minutes, language: language)
            (lastSound, arrivals, position, speechAtWord, speechCounted, deaf) = (now(), [], 0, 0, 0, false)
            tell = log
            (self.meter, seen, voiceSinceWord) = (made, now(), 0)
            result?.lockedWords = 0
            result?.lockedDeaf = 0
            if made != nil {
                result?.voice = 0
                result?.lockedVoice = 0
            }
            keep()
            return true
        }
        guard begun else { return await chain.finish() }
        Task {
            for await event in events { self.heard(event) }
            self.close()
        }
        log("speech trial: started, \(minutes) min, \(language)")
    }

    /// Where Lens is: called at the start and at every change.
    func place(background: Bool, locked: Bool) {
        lock.withLock {
            // The time till now belongs to where Lens was.
            pass()
            (self.background, self.locked) = (background, locked)
            mark()
        }
    }

    func feed(_ pcm: [Int16]) {
        lock.withLock { chain == nil ? nil : meter }?.feed(pcm)
        arrived(pcm.count) { $0.feed(pcm) }
    }
    func quiet(_ samples: Int) { arrived(samples) { $0.quiet(samples) } }

    /// Ends it if its time is up. Sound arriving does that too, but in a silent room none arrives.
    func endIfOver() {
        let over = lock.withLock {
            guard chain != nil, let result else { return false }
            return now().timeIntervalSince(result.began) >= Double(result.asked * 60)
        }
        if over { stop() }
    }

    /// Ends it now. The result comes when the last words are in.
    func stop() {
        guard let chain = lock.withLock({ self.chain }) else { return }
        Task { await chain.finish() }
    }

    // MARK: Counting

    /// Somebody spoke for this long.
    private func voice(_ seconds: Double) {
        lock.withLock {
            guard chain != nil, var one = result else { return }
            one.voice = (one.voice ?? 0) + seconds
            if locked { one.lockedVoice = (one.lockedVoice ?? 0) + seconds }
            let before = voiceSinceWord
            voiceSinceWord += seconds
            if locked, before <= 10, voiceSinceWord > 10 { one.lockedDeaf = (one.lockedDeaf ?? 0) + 1 }
            result = one
            minute { $0.voice = ($0.voice ?? 0) + seconds }
        }
    }

    private func noVoice() {
        lock.withLock {
            guard chain != nil else { return }
            meter = nil
            result?.voice = nil
            result?.lockedVoice = nil
            tell?("speech trial: the phone cannot tell voices from other sound now")
        }
    }

    /// Puts the time since the last look down to where Lens was. It looks every 2 s: after much longer it was not running.
    /// With the lock held.
    private func pass() {
        guard chain != nil, let result, let from = seen else { return }
        let to = now()
        let asleep = to.timeIntervalSince(from) > 10
        var at = from.timeIntervalSince(result.began)
        let end = min(to.timeIntervalSince(result.began), Double(result.asked * 60))
        seen = to
        minute { _ in }
        while at < end, let count = self.result?.minutes.count {
            let index = min(Int(at / 60), count - 1)
            let part = min(end, Double(index + 1) * 60) - at
            guard index >= 0, part > 0 else { return }
            var spent = self.result?.minutes[index].spent ?? Spent()
            if asleep { spent.asleep += part } else if locked { spent.locked += part } else if background { spent.away += part } else { spent.front += part }
            self.result?.minutes[index].spent = spent
            at += part
        }
    }

    private func arrived(_ samples: Int, _ give: (SpeechChain) -> Void) {
        guard let chain = lock.withLock({ self.chain }) else { return }
        give(chain)
        let speech = chain.counts.speech
        let over = lock.withLock {
            let moment = now()
            let before = result?.minutes.count ?? 0
            pass()
            if let gap = lastSound.map({ moment.timeIntervalSince($0) }), gap > 10 {
                let longest = max(result?.longestSoundGap ?? 0, gap)
                result?.soundGaps += 1
                result?.longestSoundGap = longest
            }
            lastSound = moment
            position += samples
            arrivals.append((Double(position) / Double(SilenceGate.rate), moment))
            if arrivals.count > 4000 { arrivals.removeFirst(1000) }
            minute { $0.speech += speech - speechCounted }
            speechCounted = speech
            if speech - speechAtWord > 10, !deaf {
                deaf = true
                result?.wordGaps += 1
            }
            if let result, result.minutes.count > before, before > 0 {
                keep()
                let last = result.minutes[before - 1]
                tell?("speech trial: minute \(before), \(last.words) words of \(Int(last.speech)) s of loud sound, a voice in \(last.voice.map { "\(Int($0)) s" } ?? "?")\(["L": ", locked", "b": ", in the background", "z": ", mostly not running"][last.mark] ?? ""); so far \(result.wordless) of \(result.stretches) stretches without a word, \(result.looks ?? 0) second looks, \(result.revived ?? 0) found words")
            }
            return moment.timeIntervalSince(result?.began ?? moment) >= Double((result?.asked ?? 0) * 60)
        }
        if over { stop() }
    }

    private func heard(_ event: SpeechEvent) {
        let speech = lock.withLock { chain }?.counts.speech ?? 0
        lock.withLock {
            switch event {
            case .partial(let line):
                speechAtWord = speech
                deaf = false
                voiceSinceWord = 0
                if var one = result {
                    one.early = (one.early ?? 0) + 1
                    one.earlyPrompt = (one.earlyPrompt ?? 0) + (waited(line) <= 3 ? 1 : 0)
                    result = one
                }
            case .final(let line):
                speechAtWord = speech
                deaf = false
                voiceSinceWord = 0
                minute { $0.words += line.words.count }
                let took = waited(line)
                result?.lines += 1
                let slowest = max(result?.slowest ?? 0, took)
                result?.slowest = slowest
                result?.prompt += took <= 3 ? 1 : 0
                if locked {
                    let words = (result?.lockedWords ?? 0) + line.words.count
                    result?.lockedWords = words
                    result?.lockedLines += 1
                    result?.lockedPrompt += took <= 3 ? 1 : 0
                }
            case .failed(let failure):
                let code = if case .recogniser(let code) = failure { code } else { "\(failure)" }
                result?.errors[code, default: 0] += 1
            }
        }
    }

    /// Since the sound of its last word reached the phone. With the lock held.
    private func waited(_ line: HeardLine) -> Double {
        now().timeIntervalSince(arrivals.first { $0.at >= line.end }?.when ?? now())
    }

    private func close() {
        lock.withLock {
            copyCounts()
            pass()
            result?.over = true
            (chain, meter) = (nil, nil)
            keep()
            if let result { tell?(result.text + "\n" + result.plain) }
            tell = nil
        }
    }

    /// The minute now, with the ones before it in which nothing came. With the lock held, as are the next three.
    private func minute(_ change: (inout Minute) -> Void) {
        guard chain != nil, var one = result else { return }
        let at = min(Int(now().timeIntervalSince(one.began) / 60), max(one.asked - 1, 0))
        while one.minutes.count <= at { one.minutes.append(Minute(background: background, locked: locked)) }
        change(&one.minutes[at])
        result = one
    }

    private func mark() {
        minute {
            $0.background = $0.background || background
            $0.locked = $0.locked || locked
        }
    }

    private func copyCounts() {
        guard let counts = chain?.counts, var one = result else { return }
        (one.stretches, one.wordless, one.sessions, one.restarts) = (counts.stretches, counts.wordless, counts.sessions, counts.restarts)
        (one.looks, one.revived) = (counts.looks, counts.revived)
        result = one
    }

    private func keep() {
        copyCounts()
        defaults.set(try? JSONEncoder().encode(result), forKey: Self.kept)
    }
}
