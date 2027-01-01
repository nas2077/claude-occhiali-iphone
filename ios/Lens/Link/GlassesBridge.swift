import Foundation

// MARK: What the bridge needs from the rest of the app

struct GlanceFeed: Decodable, Sendable {
    struct Todo: Decodable, Sendable {
        var title: String
        var due: String?
        /// The same in a word or two: "overdue 2h", "3:00 PM", "tmrw".
        var dueShort: String?
    }
    /// A timed calendar entry today.
    struct Entry: Decodable, Sendable {
        var title: String
        var start: String
        var end: String
        /// When to set off to be there on time, where the drive is known.
        var leaveBy: String?
    }
    struct Rain: Decodable, Sendable {
        var at: String
        var bars: String
    }
    var agenda: [Entry]?
    var rain: Rain?
    var sunset: String?
    /// The town the weather is for.
    var place: String?
    var nextReminder: String?
    var nextEvent: String?
    var weather: String?
    var recentTitle: String?
    var recentSummary: String?
    var recentAt: String?
    var recording: Bool?
    /// The desktop would like the glasses' own log read and sent to it.
    var wantLog: Bool?
    var title: String?
    var ambient: Bool?
    var started: String?
    var todos: [Todo]?
    var todoCount: Int?
    var meetingsToday: Int?
    var lastAt: String?
    var lastQuestion: String?
    var lastAnswer: String?
    var note: String?
    var noteAt: String?
    var heard: String?
}

struct AgentInfo: Decodable, Sendable, Equatable {
    var pane: String
    var status: String?
    var title: String?
    var folder: String?
    var agent: String?

    var name: String { [title, folder, agent].compactMap { $0 }.first { !$0.isEmpty } ?? "agent" }
}

struct RecentMeeting: Decodable, Sendable {
    var title: String
    var when: String?
    var summary: String?
    var actions: String?
}

/// What an agent is waiting on the wearer for, as the desktop read it from its terminal. Every
/// part may be missing: a desktop that says less is still understood.
struct AgentNeeds: Decodable, Sendable, Equatable {
    /// The command or question itself.
    var text: String?
    /// The answers that can be given: some of `yes`, `no`, `stop`, `continue`.
    var options: [String]?
    var kind: String?
    /// Names this asking. It goes back with the answer, and the desktop refuses an answer whose
    /// mark is no longer the one on the agent's screen.
    var mark: String?
}

extension AgentNeeds {
    private enum Keys: String, CodingKey { case text, options, kind, mark, id }

    /// Each part by itself, so one the desktop words differently or leaves out costs only that
    /// part. The mark has been called `id` as well.
    init(from decoder: any Decoder) throws {
        let parts = try decoder.container(keyedBy: Keys.self)
        text = try? parts.decodeIfPresent(String.self, forKey: .text)
        options = try? parts.decodeIfPresent([String].self, forKey: .options)
        kind = try? parts.decodeIfPresent(String.self, forKey: .kind)
        mark = (try? parts.decodeIfPresent(String.self, forKey: .mark)) ?? (try? parts.decodeIfPresent(String.self, forKey: .id))
    }
}

/// What an agent last said and, when it is waiting on the wearer, what for.
struct AgentSummary: Sendable, Equatable {
    var text: String
    var needs: AgentNeeds?
}

/// The desktop, as the glasses need it.
protocol GlassesBackend: Sendable {
    /// Chi risponde alle domande (`claude` o `chatgpt`) e, dopo il separatore, come si chiama chi porta gli occhiali.
    var ia: String { get async }
    func glance() async throws -> GlanceFeed
    func agents() async throws -> [AgentInfo]
    func recent() async throws -> [RecentMeeting]
    func todoDone(title: String) async throws
    /// A short account of what the agent in `pane` last said.
    func agentSummary(pane: String) async throws -> AgentSummary
    /// Answer what the agent is waiting on: `choice` is one of `GlassesWire.answers`, `mark` the
    /// one that came with what it asked. Throws what the desktop said if that has changed.
    func agentAnswer(pane: String, choice: String, mark: String) async throws
    /// The agent's terminal window as text.
    func agentOutput(pane: String) async throws -> String
    func agentPrompt(pane: String, text: String) async throws
    func ask(_ question: String) async throws -> String
}

extension GlassesBackend {
    var ia: String { get async { "claude" } }
}

/// What is heard, as the glasses' apps need it: a prompt, a translation, a pause.
protocol GlassesVoice: Sendable {
    /// Listen until the speaker pauses or `stop()` is called, and return what was said. `parole` ha quello che si è capito
    /// finora, ogni volta che cambia.
    func listen(parole: @escaping @Sendable (String) -> Void) async throws -> String
    /// End `listen()` now; it returns what was said so far.
    func stop() async
    /// End `listen()` now; it throws `CancellationError`.
    func cancel() async
    /// Translate speech until `stopTranslating()`; `line` gets each piece as (heard, english).
    func startTranslating(line: @escaping @Sendable (String, String) -> Void) async throws
    func stopTranslating() async
    /// Keep and send nothing that is heard for this many minutes; 0 ends that now. The bridge is
    /// told the outcome with `.pause(until:)`, as it is when the pause is set on the phone.
    func pauseListening(minutes: Int) async
}

// MARK: The bridge

/// Keeps the dashboard on the glasses up to date and does what the wearer asks from it.
///
/// Everything that touches the glasses happens in `run()`, one event at a time, so rows of a list
/// are never interleaved with anything else. Slow work (the desktop, the microphone) runs beside it
/// and comes back as an event.
actor GlassesBridge {
    enum Event: Sendable {
        case action(GlassesWire.Action)
        /// Fetch from the desktop and send what changed.
        case refresh
        case fetched(Snapshot)
        case agentSummary(pane: String, summary: AgentSummary)
        case agentOutput(String)
        /// The driving screen: a new frame from the navigator, or `.off` when the route ends.
        case nav(NavFrame)
        /// I testi da leggere, e i posti del navigatore col mezzo scelto.
        case testi(String)
        case posti(String, mezzo: String)
        case trovati(String, token: Int)
        /// I momenti del Life Log, dal più nuovo.
        case momenti([RecentMeeting])
        /// The apps whose phone notifications the glasses show (see `NotifyApps.rows`).
        case notify([String])
        case heard(String, token: Int)
        /// Le parole capite finora, mentre si parla.
        case sentendo(String, token: Int)
        /// `token` è quello della domanda: se intanto se n'è fatta un'altra, questa risposta non serve più.
        case answer(question: String, answer: String, token: Int)
        case nonRisponde(String, token: Int)
        case translation(heard: String, english: String)
        /// La traduzione accesa o spenta dal telefono.
        case traduci(Bool)
        /// Show a line on the glasses for a few seconds, then fetch again.
        case note(String)
        case voiceIdle(token: Int)
        case clearNote(token: Int)
        /// One line for the glasses' Live page: something just heard, or a card that came up by itself.
        case live(kind: GlassesWire.LiveKind, text: String)
        /// Until when the phone keeps and sends nothing it hears, or nil when it is listening.
        case pause(until: Date?)
        /// The timers running on the phone, whenever one starts, ends or is cancelled.
        case timers([GlassesWire.Timer])
        /// The desktop took an answer to what the agent in `pane` asked under `mark`.
        case answeredAgent(pane: String, mark: String)
    }

    /// Le cose da fare dei momenti come le hanno adesso gli occhiali.
    private var daFare: [String] = []

    struct Snapshot: Sendable {
        var glance: GlanceFeed?
        var agents: [AgentInfo]?
        var recent: [RecentMeeting]?
        var problem: String?
    }

    private enum Target: Sendable {
        case ask
        /// Un posto dove andare, detto nel Navigatore.
        case posto
        case agent(AgentInfo)
    }

    static let quickReplies = ["Yes", "Continue", "No", "Stop"]

    private let session: GlassesSession
    private let backend: any GlassesBackend
    private let voice: any GlassesVoice
    private let now: @Sendable () -> Date
    private let noteTime: Duration
    /// How long after an answer is sent before the agent's screen is read again.
    private let answerSettle: Duration
    private static let penso = "Ci penso..."
    private let sink: AsyncStream<Event>.Continuation
    private let events: AsyncStream<Event>

    /// What the glasses currently hold, so only changes are sent.
    private var sent: [String: String] = [:]
    private var rows: [String: [String]] = [:]
    private var revs: [String: Int] = [:]
    /// The to-do titles exactly as the desktop gave them, in the order of the rows on the glasses.
    private var todos: [String] = []
    private var agents: [AgentInfo] = []
    private var summaries: [String: String] = [:]
    private var nav = NavFrame.off
    private var testi = ""
    private var posti = (elenco: "", mezzo: "")
    /// Chi fa quello che il ponte non sa fare: aprire un testo, partire per un posto.
    private let altro: @Sendable (GlassesWire.Action) -> Void
    /// I posti trovati per quello che si è detto (`Posti.riga`).
    private let cerca: @Sendable (String) async throws -> String
    private var notifyApps: [String] = []
    private var target: Target?
    private var draft = ""
    private var voiceToken = 0
    private var noteToken = 0
    private var stopAsked: ContinuousClock.Instant?
    private var translating = false
    private var fetching = false
    /// The number of the next line for the Live page.
    private var liveSeq = 0
    /// Glasses on firmware without a Live page refused a line: no more are tried on this connection.
    private var liveRefused = false
    private var pauseUntil: Date?
    private var timers: [GlassesWire.Timer] = []
    /// Glasses on firmware without timers refused them: they are not told again on this connection.
    private var timersRefused = false
    /// What each agent is waiting on, by pane, with the number the glasses know it by.
    private var needs: [String: (asked: AgentNeeds, tag: Int)] = [:]
    private var needsTag = 0
    /// The mark of what each agent was last answered, so the same asking is not offered twice.
    private var answered: [String: String] = [:]
    /// Glasses on firmware that cannot show what an agent is waiting on refused it.
    private var needsRefused = false
    /// The agent the wearer has open.
    private var openPane: String?

    init(
        session: GlassesSession, backend: any GlassesBackend, voice: any GlassesVoice,
        noteTime: Duration = .seconds(6), answerSettle: Duration = .seconds(2),
        altro: @escaping @Sendable (GlassesWire.Action) -> Void = { _ in },
        cerca: @escaping @Sendable (String) async throws -> String = { _ in "" },
        now: @escaping @Sendable () -> Date = { Date() }
    ) {
        self.session = session
        self.backend = backend
        self.voice = voice
        self.noteTime = noteTime
        self.altro = altro
        self.cerca = cerca
        self.answerSettle = answerSettle
        self.now = now
        (events, sink) = AsyncStream.makeStream(of: Event.self)
    }

    nonisolated func post(_ event: Event) {
        sink.yield(event)
    }

    /// Sign in, set the glasses up, then serve them until the link drops. Throws why it ended.
    /// `ready` is called once the glasses have accepted the sign-in.
    /// `altro`: gli occhiali hanno il sistema di RayNeo o di un altro, e non sanno rispondere al resto. Si resta
    /// collegati senza chiedere altro che nome e carica, finché non se ne vanno. `nostri`: l'ultima volta avevano il nostro.
    func run(
        battery: Int = 100, charging: Bool = false, nostri: Bool = true, ogni: Duration = .seconds(60),
        altro: (@Sendable (GlassesSession.Status?) async -> Void)? = nil, ready: @Sendable () async -> Void = {}
    ) async throws {
        try await session.signIn()
        if let altro {
            let stato = try? await session.status()
            if !(stato?.firmware.map { StockVersion($0) == .custom } ?? nostri) {
                await altro(stato)
                let session = session
                let giro = Task {
                    while !Task.isCancelled {
                        try? await Task.sleep(for: ogni)
                        if !Task.isCancelled, let stato = try? await session.status() { await altro(stato) }
                    }
                }
                defer { giro.cancel() }
                for await _ in session.actions {}
                throw RNLink.Failure("Gli occhiali si sono scollegati.")
            }
        }
        try await session.setClock(now())
        try await session.setPhoneState(battery: battery, charging: charging)
        try await greet()
        await ready()
        let actions = session.actions
        let forward = Task { [sink] in
            for await action in actions { sink.yield(.action(action)) }
            sink.finish()
        }
        defer { forward.cancel() }
        post(.refresh)
        for await event in events {
            try await handle(event)
        }
        LinkJournal.note("the link to the glasses ended\(translating ? " while translating" : "")")
        await voice.cancel()
        await voice.stopTranslating()
        throw RNLink.Failure("Gli occhiali si sono scollegati.")
    }

    /// Put the glasses in a known state: nothing half-said left over from before.
    private func greet() async throws {
        sent.removeAll()
        rows.removeAll()
        try await put(.quickReplies, Self.quickReplies.joined(separator: GlassesWire.separator), raw: true)
        try await put(.voice, GlassesWire.Voice.idle.rawValue)
        try await put(.draft, "")
        try await put(.status, "")
        try await put(.ia, await backend.ia, raw: true)
        try await sendPause()
        try await sendTimers()
        try await sendNav()
        if !testi.isEmpty { try await put(.testi, testi, raw: true) }
        try await sendPosti()
        // Always sent again: glasses that restarted have forgotten it, and it is what makes
        // them ask the phone to secure the link.
        try await put(.notifyApp, notifyApps, force: true)
    }

    private var paused: Bool { pauseUntil.map { $0 > now() } ?? false }

    private func sendPause() async throws {
        try await put(.pause, GlassesWire.pause(until: pauseUntil, now: now()), raw: true)
    }

    /// Told whole each time: the glasses drop a timer that is no longer named. They count down
    /// from what is left as this is sent, so it is worked out now and not when the timer began.
    private func sendTimers() async throws {
        guard !timersRefused else { return }
        do {
            try await session.put(.timers, GlassesWire.timers(timers, now: now()))
        } catch let failure as RNLink.Failure where failure.message.hasPrefix("Gli occhiali hanno rifiutato") {
            timersRefused = true
        }
    }

    private func sendPosti() async throws {
        guard !posti.mezzo.isEmpty else { return }
        try await put(.navMezzo, posti.mezzo, raw: true)
        // Gli occhiali lo cancellano da soli quando comincia una ricerca.
        try await put(.navPlaces, posti.elenco, raw: true, force: true)
    }

    /// The pose goes first so the map never turns under an old position; the words last, because
    /// they are what switches the driving screen on.
    private func sendNav() async throws {
        if nav.text.isEmpty {
            try await put(.nav, "", raw: true)
            // Senza una strada resta la mappa di dove si è, se il Navigatore è aperto.
            guard !nav.pose.isEmpty else { return }
        }
        try await put(.navPose, nav.pose, raw: true)
        try await put(.navRoute, nav.route, raw: true)
        try await put(.navRoad, nav.roads)
        if !nav.text.isEmpty { try await put(.nav, nav.text, raw: true) }
    }

    // MARK: Sending only what changed

    private func put(_ field: GlassesWire.Field, _ value: String, raw: Bool = false, force: Bool = false) async throws {
        let value = raw ? value : GlassesWire.text(value, bytes: field.capacity)
        guard force || sent[field.rawValue] != value else { return }
        do {
            try await session.put(field, value)
        } catch let failure as RNLink.Failure where field.isExtra && failure.message.hasPrefix("Gli occhiali hanno rifiutato") {
            // Older firmware does not know this field. It is not asked again until the next
            // connection, and the rest of the dashboard goes ahead without it.
        }
        sent[field.rawValue] = value
    }

    private func nextRev(_ list: GlassesWire.List) -> Int {
        let rev = (revs[list.rawValue] ?? 0) % 255 + 1
        revs[list.rawValue] = rev
        return rev
    }

    /// Replace a list on the glasses if it differs from what they hold. Returns whether it was sent.
    @discardableResult
    private func put(_ list: GlassesWire.List, _ wanted: [String], force: Bool = false) async throws -> Bool {
        let wanted = Array(wanted.prefix(list.capacity))
        guard force || rows[list.rawValue] != wanted else { return false }
        let rev = nextRev(list)
        if wanted.isEmpty {
            try await session.put(row: list.rawValue, index: 0, count: 0, rev: rev, "")
        }
        for (index, row) in wanted.enumerated() {
            try await session.put(row: list.rawValue, index: index, count: wanted.count, rev: rev, row)
        }
        rows[list.rawValue] = wanted
        return true
    }

    private func row(_ parts: [(String, Int)]) -> String {
        parts.map { GlassesWire.text($0.0, bytes: $0.1) }.joined(separator: GlassesWire.separator)
    }

    private func note(_ text: String) async throws {
        try await put(.status, text)
        noteToken += 1
        let token = noteToken, time = noteTime
        Task { [sink] in
            try? await Task.sleep(for: time)
            sink.yield(.clearNote(token: token))
        }
    }

    private func setVoice(_ voice: GlassesWire.Voice) async throws {
        try await put(.voice, voice.rawValue)
    }

    // MARK: Events

    private func handle(_ event: Event) async throws {
        switch event {
        case .action(let action):
            try await act(action)
        case .refresh:
            guard !fetching else { return }
            fetching = true
            Task { [backend, sink] in
                var snapshot = Snapshot()
                do {
                    snapshot.glance = try await backend.glance()
                } catch {
                    snapshot.problem = "Non raggiungo il computer."
                }
                if snapshot.problem == nil {
                    // Agents come from Herdr and meetings from disk; either can be missing without the rest failing.
                    snapshot.agents = try? await backend.agents()
                    snapshot.recent = try? await backend.recent()
                }
                sink.yield(.fetched(snapshot))
            }
        case .fetched(let snapshot):
            fetching = false
            try await show(snapshot)
        case .agentSummary(let pane, let summary):
            summaries[pane] = summary.text
            // Only something that can be named in the answer, and has not been answered already.
            if let asked = summary.needs, let mark = asked.mark, !mark.isEmpty, !(asked.text ?? "").isEmpty, answered[pane] != mark {
                needsTag = (needsTag + 1) % 64
                needs[pane] = (asked, needsTag)
            } else {
                needs[pane] = nil
            }
            try await sendSummary(pane)
        case .answeredAgent(let pane, let mark):
            answered[pane] = mark
        case .pause(let until):
            pauseUntil = until
            try await sendPause()
            // The top line says what Lens is doing, and that has just changed.
            post(.refresh)
        case .timers(let running):
            timers = running
            try await sendTimers()
        case .nav(let frame):
            nav = frame
            try await sendNav()
        case .testi(let elenco):
            testi = elenco
            try await put(.testi, elenco, raw: true)
        case .posti(let elenco, let mezzo):
            posti = (elenco, mezzo)
            try await sendPosti()
        case .momenti(let momenti): try await show(Snapshot(recent: momenti))
        case .trovati(let elenco, let token):
            guard token == voiceToken else { return }
            try await put(.navPlaces, elenco, raw: true, force: true)
            try await put(.status, "")
            try await put(.draft, "")
        case .notify(let apps):
            notifyApps = apps
            try await put(.notifyApp, apps)
        case .agentOutput(let text):
            let lines = GlassesWire.lines(text)
            try await put(.agentOutput, lines.isEmpty ? ["La sua finestra è vuota."] : lines, force: true)
        case .heard(let text, let token):
            guard token == voiceToken else { return }
            draft = GlassesWire.text(text, bytes: GlassesWire.Field.draft.capacity)
            if draft.isEmpty {
                target = nil
                try await note("Non ho capito.")
            }
            try await put(.draft, draft)
            // Finito di parlare, parte: nessuno deve premere niente.
            if !draft.isEmpty { try await act(GlassesWire.Action(kind: .sendDraft, index: 0, rev: 0, arg: 0)) }
            try await setVoice(.idle)
        case .sentendo(let text, let token):
            guard token == voiceToken, sent[GlassesWire.Field.voice.rawValue] == GlassesWire.Voice.listening.rawValue else { return }
            try await put(.draft, text)
        case .voiceIdle(let token):
            guard token == voiceToken else { return }
            target = nil
            try await setVoice(.idle)
        case .nonRisponde(let perche, let token):
            guard token == voiceToken else { return }
            try await note(perche)
        case .answer(let question, let answer, let token):
            guard token == voiceToken else { return }
            try await put(.lastQuestion, question)
            // Anche uguale a quella di prima: è la risposta a questa domanda.
            try await put(.lastAnswer, answer, force: true)
            try await put(.status, "")
            try await put(.draft, "")
        case .traduci(let accesa):
            if accesa {
                try await act(GlassesWire.Action(kind: .translate, index: 0, rev: 0, arg: 1))
            } else if translating {
                stopAsked = nil
                translating = false
                await voice.stopTranslating()
                try await setVoice(.idle)
                post(.refresh)
            }

        case .translation(let heard, let english):
            guard translating else { return }
            try await put(.translation, english)
            try await put(.heard, heard)
        case .note(let text):
            try await note(text)
            post(.refresh)
        case .clearNote(let token):
            guard token == noteToken else { return }
            try await put(.status, "")
        case .live(let kind, let text):
            try await sendLive(kind, text)
        }
    }

    /// Add to the Live page. Only the new line goes over the link: the glasses keep the last few
    /// minutes themselves, which is what lets them rewind without asking the phone.
    private func sendLive(_ kind: GlassesWire.LiveKind, _ text: String) async throws {
        guard !liveRefused else { return }
        let time = Calendar.current.dateComponents([.hour, .minute, .second], from: now())
        let seconds = (time.hour ?? 0) * 3600 + (time.minute ?? 0) * 60 + (time.second ?? 0)
        for (index, words) in GlassesWire.liveLines(text, kind: kind).enumerated() {
            do {
                let kind = GlassesWire.liveKind(kind, line: index)
                try await session.put(.live, GlassesWire.live(seq: liveSeq, kind: kind, seconds: seconds, words: words))
            } catch let failure as RNLink.Failure where failure.message.hasPrefix("Gli occhiali hanno rifiutato") {
                liveRefused = true
                return
            }
            liveSeq = (liveSeq + 1) % 256
        }
    }

    private func show(_ snapshot: Snapshot) async throws {
        if let problem = snapshot.problem {
            return try await note(problem)
        }
        if let glance = snapshot.glance {
            let current = snapshot.agents ?? agents
            try await put(.ia, await backend.ia, raw: true)
            try await put(.mode, mode(glance))
            try await put(.tally, tally(glance))
            try await put(.highlight, highlight(glance))
            try await put(.agents, agentLine(current))
            try await put(.nextEvent, glance.nextEvent ?? "")
            try await put(.weather, GlassesWire.weather(glance.weather ?? ""), raw: true)
            try await put(.agenda, GlassesWire.agenda(glance.agenda ?? []), raw: true)
            try await put(.rain, glance.rain.flatMap { rain in GlassesWire.minute(rain.at).map { "\($0) \(rain.bars)" } } ?? "", raw: true)
            try await put(.place, (glance.weather ?? "").isEmpty ? "" : glance.place ?? "")
            try await put(.sun, GlassesWire.minute(glance.sunset ?? "").map(String.init) ?? "", raw: true)
            try await put(.nextReminder, glance.nextReminder ?? "")
            if !translating {
                try await put(.heard, glance.recording == true ? (glance.heard ?? "") : "")
            }
            let list = Array((glance.todos ?? []).prefix(GlassesWire.List.todo.capacity))
            try await put(.todo, list.map { row([($0.title, 80), ($0.dueShort ?? $0.due ?? "", 24)]) })
            todos = list.map(\.title)
        }
        if let recent = snapshot.recent {
            let list = Array(recent.prefix(GlassesWire.List.meeting.capacity))
            // Anche solo una cosa spuntata cambia quello che si legge.
            let cose = list.map { $0.actions ?? "" }
            if try await put(.meeting, list.map { row([($0.when ?? "", 24), ($0.title, 64), ($0.summary ?? "", 240)]) }, force: cose != daFare) {
                daFare = cose
                let rev = revs[GlassesWire.List.meeting.rawValue] ?? 0
                for (index, meeting) in list.enumerated() {
                    let actions = GlassesWire.text(meeting.actions ?? "", bytes: 240)
                    if !actions.isEmpty {
                        try await session.put(row: "meetingActions", index: index, count: list.count, rev: rev, actions)
                    }
                }
            }
        }
        if let list = snapshot.agents.map({ Array($0.prefix(GlassesWire.List.agent.capacity)) }) {
            // An agent that stopped or started waiting is no longer asking what it asked before.
            for agent in list where agents.first(where: { $0.pane == agent.pane })?.status != agent.status {
                needs[agent.pane] = nil
                if agent.pane == openPane, agents.contains(where: { $0.pane == agent.pane }) { readSummary(agent) }
            }
            agents = list
            if try await put(.agent, list.map { row([($0.status ?? "", 12), ($0.name, 48)]) }) {
                // The glasses drop what an agent said when its row changes hands; send what is known again.
                for agent in list where summaries[agent.pane] != nil {
                    try await sendSummary(agent.pane)
                }
            }
        }
    }

    private func sendSummary(_ pane: String) async throws {
        guard let index = agents.firstIndex(where: { $0.pane == pane }), let text = summaries[pane] else { return }
        let rev = revs[GlassesWire.List.agent.rawValue] ?? 0
        try await session.put(row: "agentReply", index: index, count: agents.count, rev: rev, GlassesWire.text(text, bytes: 300))
        guard !needsRefused else { return }
        // Sent every time, empty when it is waiting on nothing: the glasses start its page afresh.
        let asked = needs[pane].map { GlassesWire.needs(tag: $0.tag, options: $0.asked.options ?? [], words: $0.asked.text ?? "") } ?? ""
        do {
            try await session.put(row: GlassesWire.agentNeeds, index: index, count: agents.count, rev: rev, asked)
        } catch let failure as RNLink.Failure where failure.message.hasPrefix("Gli occhiali hanno rifiutato") {
            // Older firmware: the agent's page there is as it was, and answers go as prompts.
            needsRefused = true
        }
    }

    /// Ask the desktop what the agent last said and what it is waiting on.
    private func readSummary(_ agent: AgentInfo) {
        Task { [backend, sink] in
            let summary = (try? await backend.agentSummary(pane: agent.pane)) ?? AgentSummary(text: "Non riesco a leggere la risposta.")
            sink.yield(.agentSummary(pane: agent.pane, summary: summary))
        }
    }

    // MARK: What the wearer did

    private func act(_ action: GlassesWire.Action) async throws {
        if action.kind != .refresh {
            LinkJournal.note("the glasses asked: \(action.kind.rawValue) \(action.arg)\(translating ? " (translating)" : "")")
        }
        switch action.kind {
        case .refresh:
            // The app on the glasses was opened, perhaps after a restart: assume they hold nothing.
            let wasTranslating = translating
            try await greet()
            for list in [GlassesWire.List.todo, .meeting, .agent] { rows[list.rawValue] = nil }
            if wasTranslating { try await setVoice(.translating) }
            post(.refresh)

        case .todoDone:
            guard action.rev == revs[GlassesWire.List.todo.rawValue], todos.indices.contains(action.index) else {
                // Aimed at a list the glasses no longer have. Send the current one and let them press again.
                return try await resendTodos()
            }
            let title = todos.remove(at: action.index)
            var remaining = rows[GlassesWire.List.todo.rawValue] ?? []
            if remaining.indices.contains(action.index) { remaining.remove(at: action.index) }
            // The glasses took the row off already and wait for a fresh list before acting again.
            try await put(.todo, remaining, force: true)
            Task { [backend, sink] in
                do {
                    try await backend.todoDone(title: title)
                    sink.yield(.refresh)
                } catch {
                    sink.yield(.note("Non sono riuscito a segnarlo fatto. È di nuovo in lista."))
                }
            }

        case .agentOpen:
            guard let agent = agent(action) else { return }
            openPane = agent.pane
            // What it was waiting on when last looked at may not be what it is waiting on now:
            // nothing is offered to answer until the desktop has read its screen again.
            needs[agent.pane] = nil
            if summaries[agent.pane] != nil { try await sendSummary(agent.pane) }
            readSummary(agent)
            // Its whole window too, for the Output screen. The glasses show the last one until this lands.
            try await put(.agentOutput, [], force: true)
            Task { [backend, sink] in
                sink.yield(.agentOutput((try? await backend.agentOutput(pane: agent.pane)) ?? "Non riesco a leggere la sua finestra."))
            }

        case .agentReply:
            guard let agent = agent(action), Self.quickReplies.indices.contains(action.arg) else { return }
            prompt(agent, Self.quickReplies[action.arg])

        case .approve:
            guard let agent = agent(action) else { return }
            let tag = action.arg >> 2
            let choice = GlassesWire.answers[action.arg & 3]
            // The answer is to what the glasses were showing, and to nothing else.
            guard let held = needs[agent.pane], held.tag == tag, let mark = held.asked.mark,
                  (held.asked.options ?? []).contains(choice) else {
                try await note("È cambiato. Rileggilo.")
                return readSummary(agent)
            }
            // One answer to one asking: a second press finds nothing to answer.
            needs[agent.pane] = nil
            Task { [backend, sink, answerSettle] in
                do {
                    try await backend.agentAnswer(pane: agent.pane, choice: choice, mark: mark)
                    sink.yield(.answeredAgent(pane: agent.pane, mark: mark))
                    sink.yield(.note("Mandato \(choice) a \(agent.name)."))
                    // A moment for the agent to move on before its screen is read again.
                    try? await Task.sleep(for: answerSettle)
                } catch {
                    // The desktop says why: what was asked changed, or it could not tell which key answers it.
                    if let words = RelayCall.problem(error) { sink.yield(.note(words)) }
                }
                // Either way, what it is waiting on now.
                let summary = (try? await backend.agentSummary(pane: agent.pane)) ?? AgentSummary(text: "Non riesco a leggere la risposta.")
                sink.yield(.agentSummary(pane: agent.pane, summary: summary))
            }

        case .testo: altro(action)
        // «Cerca un posto»: si ascolta come per una domanda.
        case .mappa where action.arg == 5: try await listen(for: .posto)
        case .mappa: altro(action)

        case .pause:
            let minutes = action.arg
            Task { [voice] in await voice.pauseListening(minutes: minutes) }

        case .listen:
            if action.arg == 0 {
                try await listen(for: .ask)
            } else if let agent = agent(action) {
                try await listen(for: .agent(agent))
            }

        case .stopListening:
            guard sent[GlassesWire.Field.voice.rawValue] == GlassesWire.Voice.listening.rawValue else { return }
            try await setVoice(.thinking)
            Task { [voice] in await voice.stop() }

        case .discardDraft:
            voiceToken += 1
            draft = ""
            target = nil
            Task { [voice] in await voice.cancel() }
            try await put(.draft, "")
            try await setVoice(translating ? .translating : .idle)

        case .sendDraft:
            guard !draft.isEmpty, let target else {
                return try await put(.draft, "")
            }
            let text = draft
            draft = ""
            self.target = nil
            voiceToken += 1
            switch target {
            case .agent(let agent):
                try await put(.draft, "")
                prompt(agent, text)
            case .posto:
                noteToken += 1
                try await put(.status, "Cerco...")
                let token = voiceToken
                Task { [cerca, sink] in
                    do {
                        sink.yield(.trovati(try await cerca(text), token: token))
                    } catch {
                        sink.yield(.nonRisponde(RelayCall.problem(error) ?? "Mappe non risponde.", token: token))
                    }
                }
            case .ask:
                // Un avviso di prima, scadendo, cancellerebbe anche questo. La domanda resta sulla lente finché c'è la risposta.
                noteToken += 1
                try await put(.status, Self.penso)
                let token = voiceToken
                Task { [backend, sink] in
                    do {
                        sink.yield(.answer(question: text, answer: try await backend.ask(text), token: token))
                    } catch {
                        sink.yield(.nonRisponde(RelayCall.problem(error) ?? "Nessuna risposta.", token: token))
                    }
                }
            }

        case .translate:
            if action.arg == 1, !translating {
                do {
                    try await voice.startTranslating { [sink] heard, english in
                        sink.yield(.translation(heard: heard, english: english))
                    }
                    translating = true
                    try await put(.translation, "")
                    try await setVoice(.translating)
                } catch {
                    try await note(error.localizedDescription)
                }
            } else if action.arg == 0, translating {
                // The glasses also ask this when they take a jolt for a tap on the temple, which
                // pressing the crown itself can cause. So stopping takes two asks close together:
                // a second press. One alone is ignored and translation carries on.
                let now = ContinuousClock.now
                guard let asked = stopAsked, now - asked < .seconds(4) else {
                    stopAsked = now
                    LinkJournal.note("one ask to stop translating: ignored unless repeated")
                    return
                }
                stopAsked = nil
                translating = false
                await voice.stopTranslating()
                try await setVoice(.idle)
                post(.refresh)
            }
        }
    }

    /// Si ascolta una frase: le parole compaiono mentre si dicono, e finita parte da sola.
    private func listen(for wanted: Target) async throws {
        target = wanted
        draft = ""
        voiceToken += 1
        let token = voiceToken
        try await put(.draft, "")
        // Né «ci penso» né un avviso della domanda di prima.
        noteToken += 1
        try await put(.status, "")
        try await setVoice(.listening)
        Task { [voice, sink] in
            do {
                sink.yield(.heard(try await voice.listen { sink.yield(.sentendo($0, token: token)) }, token: token))
            } catch is CancellationError {
                sink.yield(.voiceIdle(token: token))
            } catch {
                sink.yield(.voiceIdle(token: token))
                if let words = RelayCall.problem(error) { sink.yield(.note(words)) }
            }
        }
    }

    private func agent(_ action: GlassesWire.Action) -> AgentInfo? {
        guard action.rev == revs[GlassesWire.List.agent.rawValue], agents.indices.contains(action.index) else { return nil }
        return agents[action.index]
    }

    private func resendTodos() async throws {
        try await put(.todo, rows[GlassesWire.List.todo.rawValue] ?? [], force: true)
    }

    private func prompt(_ agent: AgentInfo, _ text: String) {
        Task { [backend, sink] in
            do {
                try await backend.agentPrompt(pane: agent.pane, text: text)
                sink.yield(.note("Mandato a \(agent.name)."))
            } catch {
                if let words = RelayCall.problem(error) { sink.yield(.note(words)) }
            }
        }
    }

    // MARK: The dashboard's lines

    private func age(_ stamp: String?) -> TimeInterval {
        guard let stamp, !stamp.isEmpty else { return .infinity }
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        guard let date = formatter.date(from: stamp) ?? ISO8601DateFormatter().date(from: stamp) else { return .infinity }
        return now().timeIntervalSince(date)
    }

    private func span(_ seconds: TimeInterval) -> String {
        let minutes = seconds.isFinite ? max(0, Int(seconds / 60)) : 0
        return minutes < 60 ? "\(minutes)m" : "\(minutes / 60)h \(minutes % 60)m"
    }

    private func mode(_ glance: GlanceFeed) -> String {
        guard glance.recording == true else { return "" }
        let time = span(age(glance.started))
        // Paused, the glasses say so themselves; a meeting recorded by hand goes on and is still named.
        if glance.ambient == true || glance.title == "Listening" { return paused ? "" : "LISTENING \(time)" }
        return "REC \(time) - \(GlassesWire.text(glance.title ?? "Meeting", bytes: 24))"
    }

    private func tally(_ glance: GlanceFeed) -> String {
        let count = glance.todoCount ?? glance.todos?.count ?? 0
        let met = glance.meetingsToday ?? 0
        return "\(count) da fare - \(met) \(met == 1 ? "riunione scritta" : "riunioni scritte") oggi"
    }

    /// The newest thing worth reading, while it is new: a note from the meeting in progress or a meeting
    /// just written up. Mai una risposta di prima: quella si legge quando arriva e basta.
    private func highlight(_ glance: GlanceFeed) -> String {
        if glance.recording == true, let note = glance.note, !note.isEmpty, age(glance.noteAt) < 300 { return note }
        if let title = glance.recentTitle, !title.isEmpty, age(glance.recentAt) < 600 {
            return "Scritta: \(title). \(glance.recentSummary ?? "")"
        }
        return ""
    }

    private func agentLine(_ agents: [AgentInfo]) -> String {
        func count(_ status: String) -> Int { agents.filter { $0.status == status }.count }
        let waiting = agents.filter { $0.status == "blocked" }
        return [
            waiting.count == 1 ? "Needs you: \(waiting[0].name)" : waiting.isEmpty ? "" : "\(waiting.count) agents need you",
            count("done") > 0 ? "\(count("done")) done" : "",
            count("working") > 0 ? "\(count("working")) working" : "",
        ].filter { !$0.isEmpty }.joined(separator: " - ")
    }
}
