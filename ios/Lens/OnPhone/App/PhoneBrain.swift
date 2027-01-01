import EventKit
import Foundation
import Speech

/// Lens without a relay: `PhoneMind` joined to the rest of the app. It takes what the relay is sent and gives what the relay gives.
/// What was heard goes to no one but the provider in `PhoneSetup`, and nowhere without one.
final class PhoneBrain: LensBrain {
    static let shared = PhoneBrain()

    let setup: PhoneSetup
    let mind: PhoneMind

    private init() {
        OnPhoneLog.write { LinkJournal.note($0) }
        let meter = UsageMeter(prices: .bundled)
        let keys = KeychainKeyStore()
        let setup = PhoneSetup(keys: keys, meter: meter, phone: AppleModel(meter: meter))
        // The keychain outlives a deleted app, the settings do not: without any, this is a fresh install, and keys of an earlier one
        // go. This is only ever made with Lens on the screen or set to this phone, so the settings can be read: before the
        // phone is first unlocked they look empty, and neither is so then.
        if UserDefaults.standard.object(forKey: PhoneSetup.key) == nil {
            keys.forgetAll()
            setup.kept = setup.kept
        }
        if let porta = Porta.nelPacco() { setup.apri(porta) }
        self.setup = setup
        mind = PhoneMind(.init(
            recogniser: { language in
                try Self.allowed()
                return try await OnPhoneSpeech.recogniser(for: language)
            },
            ai: { setup.ai() }, translation: PhoneTranslation(),
            settings: { setup.mind(phrase: AssistantName.typedPhrase()) },
            day: { await DashboardFeed.shared.phoneDay() },
            claude: { setup.mente },
            impegni: { Self.impegni() },
            viaggio: { await Navigator.shared.viaggia($0) },
            passato: { await GiornataViva.shared.perVoce($0) },
            limiti: { setup.contaDomanda() },
            comando: { await $0.esegui() },
            detto: { parole in Task { @MainActor in LetturaVoce.shared.leggi(parole) } }
        ))
    }

    /// I prossimi sette giorni del calendario, se l'app può leggerlo.
    private static func impegni() -> [String] {
        guard EKEventStore.authorizationStatus(for: .event) == .fullAccess else { return [] }
        let store = EKEventStore(), adesso = Date()
        let presi = store.events(matching: store.predicateForEvents(withStart: adesso, end: adesso.addingTimeInterval(7 * 86_400), calendars: nil))
        let stile = Date.FormatStyle(locale: Locale(identifier: "it_IT")).weekday(.wide).day().month(.wide)
        return presi.prefix(40).map { uno in
            let quando = uno.startDate.formatted(stile) + (uno.isAllDay ? "" : " alle " + uno.startDate.formatted(Date.FormatStyle(locale: Locale(identifier: "it_IT")).hour().minute()))
            return "- \(quando): \(uno.title ?? "impegno")" + ((uno.location?.isEmpty ?? true) ? "" : ", \(uno.location!.prefix(60))")
        }
    }

    // MARK: Leave to turn speech into text

    /// Needs iOS 26: Apple's recogniser that runs on the phone alone.
    static var possible: Bool {
        if #available(iOS 26, *) { true } else { false }
    }

    static var speechAllowed: SFSpeechRecognizerAuthorizationStatus { SFSpeechRecognizer.authorizationStatus() }

    /// Asks iOS for it, the first time. Called only after a page has said what it is for.
    @MainActor
    static func askForSpeech() async {
        guard speechAllowed == .notDetermined else { return }
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
            // iOS answers on a thread of its own.
            SFSpeechRecognizer.requestAuthorization { @Sendable _ in done.resume() }
        }
    }

    private static func allowed() throws {
        switch speechAllowed {
        case .authorized: return
        case .notDetermined: throw AIError(kind: .settings, message: "L'app non può ancora trasformare il parlato in testo. Apri l'app, Impostazioni, Questo telefono.")
        default: throw AIError(kind: .settings, message: "Il riconoscimento vocale è spento per l'app. Consentilo nelle Impostazioni del telefono > Privacy e sicurezza > Riconoscimento vocale.")
        }
    }

    // MARK: What the relay does otherwise

    private static func sentence(_ audio: Data) -> HeardSentence {
        // As `GlassesAudio.wav` writes them: 44 bytes, then the samples.
        let sound = [UInt8](audio.dropFirst(44))
        let samples = stride(from: 0, to: sound.count - 1, by: 2).map { Int16(bitPattern: UInt16(sound[$0]) | UInt16(sound[$0 + 1]) << 8) }
        return HeardSentence(number: 0, samples: samples, began: Date())
    }

    private static func read<T: Decodable>(_ made: JSONValue) throws -> T {
        do { return try JSONDecoder().decode(T.self, from: made.data) } catch { throw AIError(kind: .garbled, message: "L'app non è riuscita a leggere la sua stessa risposta.") }
    }

    func transcribe(_ audio: Data, type: String) async throws -> String { try await mind.transcribe(Self.sentence(audio)) }

    func diretta() -> Diretta? {
        let mind = mind
        return Diretta { try await mind.sessione() }
    }

    /// Chi trasforma in parole un discorso lungo, mentre lo si dice.
    func ascolto(_ lingua: String) async throws -> SpeechChain {
        try Self.allowed()
        return try await OnPhoneSpeech.engine(for: lingua)
    }

    func ask(_ question: String) async throws -> String {
        let made = try await mind.answer(question)
        if let item = made["captured"] {
            guard await add([item]) else { return Self.notAdded }
        }
        if let timer = made["timer"], let instead = await Timers.shared.take(try Self.read(timer)) { return instead }
        return made["answer"]?.string ?? ""
    }

    func proactive(_ audio: Data, meeting: String?, known: Bool, own: String?) async throws -> Relay.Proactive {
        do {
            // Quando è stata detta: adesso, meno quanto dura.
            let detta = Date().addingTimeInterval(-Double(max(0, audio.count - 44)) / 2 / Double(GlassesAudio.rate))
            var reply: Relay.Proactive = try Self.read(try await mind.heard(Self.sentence(audio)))
            if let heard = reply.heard, await GiornataViva.shared.sentita(heard, chi: Giornata.chi(own), alle: detta) { reply.kept = true }
            return reply
        } catch let error where !RelayCall.calledOff(error) {
            throw RelayError.server(400, error.localizedDescription)
        }
    }

    /// Reminders are written here, not by the caller: only then is it known whether "Added" is true.
    func proactiveLater(_ id: String) async throws -> Relay.Proactive {
        var made = (await mind.rest(id)).object ?? [:]
        if let items = made.removeValue(forKey: "reminders")?.array, !(await add(items)), made["pushes"] != nil { made["pushes"] = [.string(Self.notAdded)] }
        return try Self.read(.object(made))
    }

    func translate(_ audio: Data, from: String, partial: Bool, say: Bool, session: String?, own: String?) async throws -> Relay.Translation {
        try Self.read(try await mind.translate(Self.sentence(audio), .init(from: from, partial: partial, say: say), own: own))
    }

    func vocabulary() async throws -> [String] { setup.kept.terms ?? [] }

    func saveVocabulary(_ terms: [String]) async throws -> [String] {
        setup.kept.terms = Array(terms.prefix(200))
        return setup.kept.terms ?? []
    }

    func glance() async throws -> GlanceFeed { try Self.read(await mind.glance()) }
    func agents() async throws -> [AgentInfo] { [] }
    func recent() async throws -> [RecentMeeting] { await GiornataViva.shared.perLente }

    // MARK: Reminders

    private static let notAdded = "Non aggiunto: consenti Promemoria all'app nelle Impostazioni del telefono."

    private func add(_ items: [JSONValue]) async -> Bool {
        var all = true
        for item in items {
            guard let one: ReminderItem = try? Self.read(item) else { continue }
            if !(await RemindersBridge.shared.add(one)) { all = false }
        }
        await PhoneReminders.shared.changed()
        return all
    }

    func todoDone(_ title: String) async throws {
        guard await PhoneReminders.shared.done(title) else { throw AIError(kind: .request, message: "Non è più in Promemoria.") }
    }
}

/// Apple Reminders as the dashboard needs them, looked up at most once a minute: the glasses' page is made afresh far more often.
@MainActor
final class PhoneReminders {
    static let shared = PhoneReminders()
    private let store = EKEventStore()
    private var kept: (items: [ReminderItem], at: Date)?

    func changed() { kept = nil }

    /// Nobody is asked for leave here: a page being drawn is no moment for that.
    func open() async -> [ReminderItem] {
        guard EKEventStore.authorizationStatus(for: .reminder) == .fullAccess else { return [] }
        if let kept, Date().timeIntervalSince(kept.at) < 60 { return kept.items }
        let items = await RemindersBridge.shared.upcoming()
        kept = (items, Date())
        return items
    }

    /// Ticks off the first open one of that name.
    func done(_ title: String) async -> Bool {
        guard EKEventStore.authorizationStatus(for: .reminder) == .fullAccess, let id = await Self.find(title),
              let reminder = store.calendarItem(withIdentifier: id) as? EKReminder else { return false }
        reminder.isCompleted = true
        changed()
        return (try? store.save(reminder, commit: true)) != nil
    }

    /// Reminders answers on a thread of its own, so nothing in here may belong to the main actor (see `RemindersBridge.fetch`).
    private nonisolated static func find(_ title: String) async -> String? {
        let store = EKEventStore()
        let open = store.predicateForIncompleteReminders(withDueDateStarting: nil, ending: nil, calendars: nil)
        return await withCheckedContinuation { (done: CheckedContinuation<String?, Never>) in
            store.fetchReminders(matching: open) { @Sendable found in
                let same = (found ?? []).filter { $0.title == title }
                let due = { (one: EKReminder) in one.dueDateComponents.flatMap { Calendar.current.date(from: $0) } ?? .distantFuture }
                done.resume(returning: same.min { due($0) < due($1) }?.calendarItemIdentifier)
            }
        }
    }
}

extension DashboardFeed {
    /// The day as the brain on the phone needs it: from what was last put together, and Reminders.
    func phoneDay() async -> PhoneDay {
        let date = { (text: String?) in text.flatMap(PhoneDay.date) }
        var day = PhoneDay()
        if let now = shown?.weather, let at = date(now.at) {
            day.weather = .init(temperature: now.temperature, unit: now.unit, condition: now.condition, high: now.high, low: now.low, at: at,
                                rainStart: date(now.rainStart), rainEnd: date(now.rainEnd), rainBars: now.rainBars, sunset: date(now.sunset), place: now.place ?? "")
        }
        day.events = (shown?.events ?? []).compactMap { event in
            guard let start = date(event.start), let end = date(event.end) else { return nil }
            return .init(title: event.title, start: start, end: end, allDay: event.allDay, travelMinutes: event.travelMinutes)
        }
        day.reminders = await PhoneReminders.shared.open().map { ["title": .string($0.title), "due": $0.due.map(JSONValue.string) ?? .null] }
        return day
    }
}

/// Changing from one to the other. Nothing is lost by it: the relay keeps what it has and its address stays, and so do the key, the
/// settings and the count of what was used on the phone.
@MainActor
enum BrainSwitch {
    /// Returns why not, or nil when it is done.
    static func to(_ mode: BrainMode) async -> String? {
        guard mode != BrainMode.saved() else { return nil }
        let recorder = MeetingRecorder.shared
        if recorder.phase != .idle, !recorder.ambient { return "Si sta registrando o scrivendo una riunione. Cambia quando ha finito." }
        guard mode == .relay || PhoneBrain.possible else { return "Senza il tuo computer l'app funziona solo su iOS 26 o successivo." }
        if PhoneMicrophone.shared.asked { return "Gli occhiali stanno ascoltando una domanda o traducendo. Cambia quando hanno finito." }
        // The day's session at the relay is closed while there still is one to close it at.
        if recorder.phase == .recording {
            Task { await recorder.stop() }
            for _ in 0..<20 where recorder.phase == .recording { try? await Task.sleep(for: .milliseconds(50)) }
        }
        ListeningConsent.addressComing()
        if mode == .phone { GlassesEars.shared.setAside(true) }
        mode.save()
        if mode == .relay { GlassesEars.shared.setAside(false) }
        LinkJournal.note("Lens now works \(mode == .phone ? "on this phone alone" : "with the relay")")
        await PhoneBrain.shared.mind.forget()
        WakePhrase.shared.modeChanged()
        // Who agreed to listening long ago has not been asked for these by iOS. Everybody else is after agreeing.
        if mode == .phone, ListeningConsent.agreed() {
            await PhoneBrain.askForSpeech()
            _ = await RemindersBridge.shared.allowed()
        }
        // What waited for the other one starts now.
        MeetingRecorder.shared.keepListening()
        await DashboardFeed.shared.send(force: true)
        return nil
    }
}
