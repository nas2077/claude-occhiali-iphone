import UIKit

/// What is done with what the glasses' microphone hears: one spoken prompt at a time, a
/// stream to translate as people talk, or every sentence for the cards that come up by
/// themselves. Audio goes only to the relay on the desktop.
///
/// The sound is always the glasses' own (`GlassesEars`); the phone's microphone is never taken
/// up here. (The name is from when it was.) There is one sentence being gathered at a time. A
/// prompt or a translation takes the microphone from the cards, which start again when it is
/// done.
@MainActor
final class PhoneMicrophone: GlassesVoice {
    static let shared = PhoneMicrophone()

    private enum Ending { case stopped, cancelled }

    /// The language being translated from, as its two letters, or "auto" to let the desktop guess. Without
    /// a desktop there is nobody to guess: until one is chosen it is English, both ways.
    static var spokenLanguage: String {
        get { LinguaDaTradurre.valida(UserDefaults.standard.string(forKey: "translateFrom"), telefono: BrainMode.isPhone, note: Set(PhoneMind.tongues.keys)) }
        set { UserDefaults.standard.set(newValue, forKey: "translateFrom") }
    }

    private var ending: Ending?
    private var listening = false
    private var translation: Task<Void, Never>?
    /// A translation is taking the microphone up and has not started yet.
    private var preparing = false
    /// The sentence a translation was last shown for, and the last one whose finished form arrived.
    private var shownSentence = 0
    private var finishedSentence = 0
    /// Drafts sent and not yet answered, how many have been sent, and the last one shown.
    private var draftsOut = 0
    private var draftsSent = 0
    private var draftShown = 0
    /// How far into the sentence being said the last draft was taken.
    private var draftAt = 0.0
    /// The first draft goes once this much is held, about half a second of speech after the quiet
    /// kept in front of it, and another follows every `draftEvery` seconds.
    private static let firstDraft = 0.9
    private static let draftEvery = 0.5
    /// The draft on the lens, by itself, or "" when a finished line is there.
    private var draftText = ""
    /// A finished line that came after the next sentence had begun to show: kept in front of
    /// that sentence's drafts, with what was heard under it, and the sentence it is in front of.
    private var carried = ""
    private var carriedHeard = ""
    private var carriedBefore = 0
    /// How to say the wearer's own sentence is on the lens until then: a sentence still being
    /// said does not take its place before it can be read aloud. And which showing of it this
    /// is, so that its later screens are not shown once something else has been.
    private var sayUntil = ContinuousClock.now
    private var saying = 0
    /// About what the glasses show of a translation before cutting it short: four lines.
    private static let lensHolds = 150
    private var failures = 0
    private var cards: Task<Void, Never>?
    /// The microphone a voice sample is being recorded from, while one is.
    private var sampling: LiveMicrophone?
    private var samplePreparing = false
    /// Chi legge un testo ad alta voce non sta parlando con nessuno.
    private var wantsCards: Bool { ProactiveCards.shared.on && !SeguiVoce.shared.segue }
    private var busy: Bool { listening || preparing || translation != nil || sampling != nil }
    /// Something asked for is using a microphone, or about to: a question, a translation, a voice sample.
    var asked: Bool { busy || samplePreparing }

    private init() {}

    /// Start or stop what should be running, to match the settings. Safe to call at any time.
    func hold() async {
        if !wantsCards, !busy { release() }
        matchCards()
    }

    /// The microphone listened to: always the glasses' own.
    private var microphone: LiveMicrophone { GlassesEars.shared.ears }

    /// Done with it: what it has gathered is not kept.
    private func release() {
        microphone.capture(false)
    }

    /// Nothing is listened to, asked for or not, before that was agreed to once.
    private func agreed() throws {
        guard !ListeningConsent.agreed() else { return }
        ListeningAsk.shared.ask()
        throw RNLink.Failure(ListeningConsent.needed)
    }

    // MARK: One thing said

    func listen(parole: @escaping @Sendable (String) -> Void) async throws -> String {
        try agreed()
        // Una domanda nuova prende il posto di quella che si stava ancora ascoltando.
        if listening { ending = .cancelled }
        for _ in 0..<10 where listening { try? await Task.sleep(for: .milliseconds(50)) }
        guard !busy, !samplePreparing else { throw RNLink.Failure("Il microfono è già in uso.") }
        // Col microfono chiuso si aspetterebbe una voce che non può arrivare.
        if let stato = GlassesEars.shared.status, !stato.capturing, stato.why == "early" {
            throw RNLink.Failure("Occhiali appena accesi. Riprova tra un minuto.")
        }
        listening = true
        Sveglia.suona()
        // Finito di ascoltare il microfono è libero, anche se le parole sono ancora da capire.
        var finito = false
        func libera() {
            guard !finito else { return }
            finito = true
            listening = false
            matchCards()
        }
        defer { libera() }
        pauseCards()
        guard let brain = Brain.current else { throw RelayError.badURL }
        let microphone = microphone, diretta = brain.diretta()
        defer { diretta?.lascia() }
        // Scritto per esteso: il compilatore del Mac non digerisce la forma corta.
        var suono: (@Sendable ([Int16]) -> Void)?
        if let una = diretta { suono = { (pezzo: [Int16]) in una.senti(pezzo) } }
        microphone.capture(true, diretta: suono)
        ending = nil
        var fine = FineDomanda(), mostrate = ""
        let inizio = ContinuousClock.now
        var now = microphone.moment
        // Finché le parole smettono di arrivare, o nessuno parla, o chi parla dice basta.
        while ending == nil {
            try? await Task.sleep(for: .milliseconds(100))
            now = microphone.moment
            let dette = diretta?.parole ?? ""
            if dette != mostrate {
                mostrate = dette
                parole(dette)
            }
            let passati = (ContinuousClock.now - inizio) / .seconds(1)
            if fine.passo(ora: passati, parole: dette, quiete: now.quiet, parlato: now.spoke) != .ancora { break }
        }
        let how = ending
        ending = nil
        let audio = microphone.wav(clear: true)
        release()
        if how == .cancelled { throw CancellationError() }
        libera()
        if let diretta {
            let detto = await diretta.fine()
            if !detto.isEmpty { return detto }
        }
        // A press to stop means "that was it", even if it was said too quietly to register.
        guard now.spoke || how == .stopped else {
            LinkJournal.note("heard nobody speak: nothing stood out from the room")
            return ""
        }
        return try await brain.transcribe(audio, type: "audio/wav")
    }

    func stop() async { ending = .stopped }

    /// Asked for from the glasses' menu: keep nothing heard for a while, or with 0 listen again.
    func pauseListening(minutes: Int) async { ListeningPause.shared.pause(minutes: minutes) }

    func cancel() async { ending = .cancelled }

    // MARK: A voice sample

    /// How a voice sample is coming along.
    struct Sample: Sendable {
        /// Seconds recorded so far.
        let seconds: Double
        /// How loud it is now, from 0 (silence) to 1.
        let level: Double
        /// False once the glasses are not connected any more: no sound comes then.
        let running: Bool
    }

    /// Start recording a sample of someone's voice, for the desktop to learn it by. It takes the
    /// microphone from the cards the way a prompt does, and keeps the quiet between words too.
    /// End it with `endSample`, which gives the microphone back.
    func beginSample() async throws {
        try agreed()
        guard !busy, !samplePreparing else {
            throw RNLink.Failure("Il microfono è occupato dagli occhiali. Riprova quando hanno finito.")
        }
        guard GlassesLink.shared.connected else {
            throw RNLink.Failure("Prima collega gli occhiali. Si registra solo dal microfono degli occhiali.")
        }
        samplePreparing = true
        defer { samplePreparing = false }
        pauseCards()
        let microphone = microphone
        microphone.capture(true, whole: true)
        sampling = microphone
        UIApplication.shared.isIdleTimerDisabled = true
        LinkJournal.note("voice sample started")
    }

    /// The sample being recorded, or nil when none is.
    var sample: Sample? {
        guard let sampling else { return nil }
        let now = sampling.moment
        return Sample(seconds: now.seconds, level: Double(min(max((now.level + 60) / 45, 0), 1)), running: GlassesLink.shared.connected)
    }

    /// Stop recording the sample and hand it over as a WAV file, or nil if none was being
    /// recorded. Cards start again. Safe to call when nothing is being recorded.
    @discardableResult
    func endSample() -> Data? {
        guard let microphone = sampling else { return nil }
        sampling = nil
        UIApplication.shared.isIdleTimerDisabled = false
        let audio = microphone.wav(clear: true)
        LinkJournal.note("voice sample ended")
        release()
        matchCards()
        return audio
    }

    // MARK: Translation

    /// Translate as people talk: the sentence so far is sent twice a second while it is being
    /// said, and once more, whole, when the speaker pauses. A draft does not wait for the one
    /// before it to be answered; an answer that comes back after a later one is dropped.
    func startTranslating(line: @escaping @Sendable (String, String) -> Void) async throws {
        try agreed()
        guard translation == nil else { return }
        guard !listening, sampling == nil, !samplePreparing else { throw RNLink.Failure("Il microfono è già in uso.") }
        // Whatever could say no says it before the cards stop.
        guard Brain.current != nil else { throw RelayError.badURL }
        preparing = true
        defer {
            preparing = false
            // Not started after all: the cards go on.
            matchCards()
        }
        pauseCards()
        let microphone = microphone
        microphone.capture(true)
        shownSentence = 0
        finishedSentence = 0
        draftsOut = 0
        draftsSent = 0
        draftShown = 0
        draftAt = 0
        draftText = ""
        carried = ""
        failures = 0
        sayUntil = .now
        saying += 1
        TranslateSaid.shared.clear()
        TranslateSaid.shared.comincia()
        let from = Self.spokenLanguage
        let say = TranslateSaid.asked(for: from)
        // Left to the desktop, the pair is worked out and kept for this run of Translate.
        let auto = from == "auto"
        let session = auto ? UUID().uuidString : nil
        TranslateSaid.shared.pair(auto ? "" : nil)
        if auto { line(TranslateSaid.nameIt, TranslateSaid.lens("")) }
        // With Lens in front the phone stays awake for as long as it is translating.
        UIApplication.shared.isIdleTimerDisabled = true
        LinkJournal.note("translation started (\(UIApplication.shared.applicationState == .active ? "Lens in front" : "Lens in the background"))")
        translation = Task { [weak self] in
            await self?.sentences(from: microphone, growing: { microphone, number, seconds in
                // Two out at once at most: with the desktop out of reach they would only pile up.
                guard let self, self.draftsOut < 2, seconds >= Self.firstDraft, seconds - self.draftAt >= Self.draftEvery else { return }
                // Still talking: show what there is so far.
                self.draftAt = seconds
                self.draftsOut += 1
                self.draftsSent += 1
                let order = self.draftsSent
                let audio = microphone.wav(clear: false)
                Task {
                    let result = try? await Brain.current?.translate(audio, from: from, partial: true, say: false, session: nil, own: nil)
                    self.draftsOut -= 1
                    guard let result, !result.english.isEmpty, number > self.finishedSentence, number >= self.shownSentence,
                          order > self.draftShown, ContinuousClock.now >= self.sayUntil else { return }
                    self.draftShown = order
                    self.shownSentence = number
                    self.draftText = result.english
                    TranslateSaid.shared.riga(result.heard, result.english, numero: number)
                    // The finished line before it stays in front for as long as the lens has room for both.
                    if self.carriedBefore != number || self.carried.count + 1 + result.english.count > Self.lensHolds {
                        self.carried = ""
                    }
                    line(self.carried.isEmpty ? result.heard : self.carriedHeard,
                         self.carried.isEmpty ? result.english : self.carried + " " + result.english)
                }
            }, ended: { audio, number, seconds in
                guard let self else { return }
                self.draftAt = 0
                Task {
                    LinkJournal.note("sentence \(number) ended (\(String(format: "%.1f", seconds)) s)")
                    let own = auto || BrainMode.isPhone ? microphone.own(of: audio) : nil
                    let result: Relay.Translation
                    do {
                        guard let brain = Brain.current else { throw RelayError.badURL }
                        result = try await brain.translate(audio, from: from, partial: false, say: say, session: session, own: own)
                    } catch {
                        LinkJournal.note("sentence \(number): the desktop did not answer")
                        // Said on the glasses, so silence is never mistaken for nothing being said.
                        self.failures += 1
                        // By itself the phone knows at once what is the matter.
                        if BrainMode.isPhone, !RelayCall.calledOff(error) {
                            line("", (error as? AIError)?.lens ?? error.localizedDescription)
                        } else if self.failures == 2 {
                            LinkJournal.note("translation could not reach the desktop")
                            line("", Relay.current == nil ? RelayAddress.missing : "Non raggiungo il tuo computer.")
                        }
                        return
                    }
                    self.failures = 0
                    self.finishedSentence = max(self.finishedSentence, number)
                    // The pair the desktop has worked out goes in the dim line, in front of what
                    // was heard, and on the phone.
                    var heard = result.heard
                    if auto {
                        if let pair = result.pair { TranslateSaid.shared.pair(pair) }
                        let pair = TranslateSaid.shared.pair ?? ""
                        heard = result.hint.map { "\($0). \(TranslateSaid.nameIt)" }
                            ?? (pair.isEmpty ? result.heard : "[\(TranslateSaid.lens(pair))] \(result.heard)")
                        if result.command == true, !pair.isEmpty {
                            // The wearer named the language: said back, and nothing translated.
                            self.saying += 1
                            self.shownSentence = max(self.shownSentence, number)
                            self.carried = ""
                            self.draftText = ""
                            self.sayUntil = .now + .seconds(3)
                            line("Dillo in italiano per sentirlo in \(pair)", TranslateSaid.lens(pair))
                            return
                        }
                    }
                    guard !result.english.isEmpty else { return }
                    TranslateSaid.shared.riga(result.heard, result.native ?? result.english, numero: number)
                    if result.spoken == "en", result.native != nil, say || auto {
                        // The wearer's own sentence, to say in the other language. It takes the
                        // lens whatever is there, a screen at a time when it is long, and the
                        // phone shows it whole, in its own script.
                        self.saying += 1
                        let turn = self.saying
                        self.shownSentence = max(self.shownSentence, number)
                        self.carried = ""
                        self.draftText = ""
                        TranslateSaid.shared.show(native: result.native ?? result.english, say: result.say ?? "",
                                                  gloss: result.gloss ?? result.heard)
                        guard let cards = result.cards, !cards.isEmpty else {
                            // No respelling came. German and Spanish are still shown as written;
                            // Hindi and Marathi are in a script the glasses cannot draw.
                            let drawn = !(from.hasPrefix("hi") || from.hasPrefix("mr"))
                            let shown = auto ? GlassesWire.text(result.english, bytes: 240).count * 2 > result.english.count : drawn
                            line(heard, shown ? result.english : "Non è arrivato come si dice. Ripeti.")
                            return
                        }
                        self.sayUntil = .now + .seconds(cards.reduce(0) { $0 + TranslateSaid.hold($1) })
                        for (index, card) in cards.enumerated() {
                            line(card.under, card.top)
                            guard index < cards.count - 1 else { break }
                            try? await Task.sleep(for: .seconds(TranslateSaid.hold(card)))
                            guard turn == self.saying, self.translation != nil else { return }
                        }
                        return
                    }
                    self.saying += 1
                    guard number >= self.shownSentence else {
                        // The next sentence is already on the lens. Rather than be lost, the finished
                        // line goes in front of that sentence's draft, if the two fit together.
                        guard number == self.shownSentence - 1, !self.draftText.isEmpty,
                              result.english.count + 1 + self.draftText.count <= Self.lensHolds else { return }
                        self.carried = result.english
                        self.carriedHeard = heard
                        self.carriedBefore = number + 1
                        line(heard, result.english + " " + self.draftText)
                        return
                    }
                    self.shownSentence = number
                    self.carried = ""
                    self.draftText = ""
                    line(heard, result.english)
                }
            })
        }
    }

    func stopTranslating() async {
        guard let running = translation else { return }
        UIApplication.shared.isIdleTimerDisabled = false
        LinkJournal.note("translation stopped")
        running.cancel()
        await running.value
        translation = nil
        TranslateSaid.shared.finisci()
        release()
        matchCards()
    }

    // MARK: Sentences

    /// Watches the microphone until cancelled and hands over each sentence as it ends: its audio,
    /// its number and how long it ran. `growing` is called while one is still being said. Both
    /// translation and cards are cut this way.
    private func sentences(
        from microphone: LiveMicrophone,
        growing: (LiveMicrophone, Int, Double) -> Void,
        ended: (Data, Int, Double) -> Void
    ) async {
        var sentence = 1
        while !Task.isCancelled {
            try? await Task.sleep(for: .milliseconds(100))
            if Task.isCancelled { return }
            let now = microphone.moment
            guard now.spoke else { continue }
            if now.endsSentence {
                GlassesEars.shared.sentenceCut()
                ended(microphone.wav(clear: true), sentence, now.seconds)
                sentence += 1
            } else {
                growing(microphone, sentence, now.seconds)
            }
        }
    }

    // MARK: Cards

    /// The switch for cards changed.
    func cardsSwitched() {
        matchCards()
        if !ProactiveCards.shared.on, !busy { release() }
    }

    /// Start or stop sending sentences for cards, to match the switch and what else is going on.
    /// Safe to call at any time.
    private func matchCards() {
        guard wantsCards, !busy else {
            pauseCards()
            return
        }
        guard cards == nil else { return }
        cards = Task { [weak self] in await self?.runCards() }
    }

    /// Stop gathering sentences for cards. Whatever takes the microphone next starts it afresh.
    private func pauseCards() {
        cards?.cancel()
        cards = nil
        ProactiveCards.shared.microphone(listening: false, problem: nil)
    }

    private func runCards() async {
        guard !Task.isCancelled else { return }
        let microphone = microphone
        microphone.capture(true)
        ProactiveCards.shared.microphone(listening: true, problem: nil)
        LinkJournal.note("cards started (\(UIApplication.shared.applicationState == .active ? "Lens in front" : "Lens in the background"))")
        await sentences(from: microphone, growing: { _, _, _ in
        }, ended: { audio, _, _ in
            // From the glasses: which of it was loud enough there to be the wearer's own speech.
            ProactiveCards.shared.sentence(audio, own: GlassesEars.shared.ears.own(of: audio))
        })
    }
}
