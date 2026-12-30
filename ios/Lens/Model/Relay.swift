import Foundation

struct Segment: Codable, Sendable, Hashable {
    let seq: Int
    let at: String
    let text: String
    /// Who said it, when the desktop knew the voice. Older relays leave it out.
    var speaker: String?
}

/// A voice the desktop can tell apart: a named person, or one heard often enough to be worth naming.
struct Voice: Codable, Sendable, Identifiable, Hashable {
    let id: String
    var name: String
    var known: Bool
    var me: Bool
    var clips: Int
    var seconds: Double
    var lastHeard: String?

    var lastHeardDate: Date? {
        lastHeard.flatMap { ISO8601DateFormatter.relay.date(from: $0) ?? ISO8601DateFormatter().date(from: $0) }
    }
}

struct VoiceList: Codable, Sendable {
    /// False when the voice models are not installed on the desktop.
    let ready: Bool
    let voices: [Voice]
}

struct VoiceEnrolment: Codable, Sendable {
    let voice: Voice
    /// Seconds of speech the desktop found in the sample.
    let seconds: Double
}

struct Note: Codable, Sendable, Hashable {
    let at: String
    let text: String
}

struct Meeting: Codable, Sendable, Identifiable, Hashable {
    let id: String
    var title: String
    let started: String
    var ended: String?
    var segments: [Segment]
    var notes: [Note]
    var summary: String

    var transcript: String { segments.map(\.text).joined(separator: "\n") }
}

struct MeetingRow: Codable, Sendable, Identifiable, Hashable {
    let id: String
    let title: String
    let started: String
    let ended: String?
    let segments: Int
    let hasSummary: Bool
    /// "ambient" for a stretch of all-day listening; older relays leave it out.
    var kind: String?

    var isListening: Bool { kind == "ambient" }
    var startedDate: Date? { ISO8601DateFormatter.relay.date(from: started) }
}

struct GlassesSettings: Codable, Sendable, Hashable {
    var captionsEnabled: Bool
    var translationEnabled: Bool
    var headUpAngle: Int

    init(captionsEnabled: Bool = true, translationEnabled: Bool = true, headUpAngle: Int = 20) {
        self.captionsEnabled = captionsEnabled
        self.translationEnabled = translationEnabled
        self.headUpAngle = headUpAngle
    }
}

struct GlassesSettingsSync: Codable, Sendable {
    let state: String
    let detail: String
}

struct GlassesSettingsState: Codable, Sendable {
    let settings: GlassesSettings
    let revision: Int
    let sync: GlassesSettingsSync
}

struct GlassesSettingsUpdate: Encodable, Sendable {
    let settings: GlassesSettings
}

struct ChunkResult: Codable, Sendable {
    let text: String
    let segments: Int
    let note: Note?
    /// Lines the desktop wants shown on the glasses, such as "the agent finished".
    let pushes: [String]?
    /// Commitments the desktop heard, to add to Apple Reminders.
    let reminders: [ReminderItem]?
    /// Timers asked for by "Hey Claude" since the last piece.
    let timers: [Relay.TimerSaid]?
}

extension ISO8601DateFormatter {
    nonisolated(unsafe) static let relay: ISO8601DateFormatter = {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return formatter
    }()
}

/// Client for the relay on the desktop. There is no key: `tailscale serve` tells the relay which Tailscale
/// account is calling, and the relay only answers its owner.
struct Relay: Sendable {
    let base: URL

    /// The relay at the address typed on this phone, or nil while there is none, or Lens is set to work without it.
    static var current: Relay? { BrainMode.isPhone ? nil : RelayAddress.saved().map(Relay.init(base:)) }

    private static let session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 60
        config.timeoutIntervalForResource = 600
        config.waitsForConnectivity = false
        config.httpCookieAcceptPolicy = .never
        config.urlCache = nil
        return URLSession(configuration: config)
    }()

    func request(_ path: String, query: [URLQueryItem] = [], method: String = "GET") throws -> URLRequest {
        guard var components = URLComponents(url: base, resolvingAgainstBaseURL: false) else { throw RelayError.badURL }
        components.path = path
        if !query.isEmpty { components.queryItems = query }
        guard let url = components.url else { throw RelayError.badURL }
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        return request
    }

    func send<T: Decodable & Sendable>(_ request: URLRequest, body: Data? = nil, timeout: TimeInterval = 60) async throws -> T {
        var request = request
        request.timeoutInterval = timeout
        let (data, response) = try await RelayCall.data(for: request, body: body, in: Self.session)
        guard let http = response as? HTTPURLResponse else { throw RelayError.unreachable }
        guard (200..<300).contains(http.statusCode) else {
            let message = (try? JSONDecoder().decode([String: String].self, from: data))?["error"] ?? ""
            throw RelayError.server(http.statusCode, message)
        }
        do {
            return try JSONDecoder().decode(T.self, from: data)
        } catch {
            throw RelayError.decoding
        }
    }

    private func json(_ path: String, _ payload: [String: String]) throws -> (URLRequest, Data) {
        var request = try request(path, method: "POST")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        return (request, try JSONEncoder().encode(payload))
    }

    func glassesSettings() async throws -> GlassesSettingsState {
        try await send(request("/api/glasses/settings"), timeout: 20)
    }

    func updateGlassesSettings(_ settings: GlassesSettings) async throws -> GlassesSettingsState {
        var request = try request("/api/glasses/settings", method: "PUT")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let body = try JSONEncoder().encode(GlassesSettingsUpdate(settings: settings))
        return try await send(request, body: body, timeout: 20)
    }

    func ask(_ question: String) async throws -> String {
        let (request, body) = try json("/api/ask", ["question": question])
        let reply: Asked = try await send(request, body: body, timeout: 120)
        // "Remind me to ...": the desktop kept it as a to-do; it goes into Reminders here, the
        // way one caught by the cards does.
        if let item = reply.captured {
            Task { @MainActor in
                if await RemindersBridge.shared.add(item) { await RemindersBridge.shared.sync() }
            }
        }
        // "Set a timer for ten minutes": the desktop worked out what was asked; the timer runs here.
        if let timer = reply.timer, let instead = await Timers.shared.take(timer) { return instead }
        return reply.answer ?? ""
    }

    /// A timer the desktop heard asked for: one to start, `seconds` long from `at`, or with
    /// `cancel` one to stop: the one called `label`, every one with `all`, or the only one.
    struct TimerSaid: Codable, Sendable {
        var seconds: Int?
        var label: String?
        var cancel: Bool?
        var all: Bool?
        var at: String?
    }

    /// What `/api/ask` says. Only the answer is always there.
    private struct Asked: Decodable, Sendable {
        let answer: String?
        /// Where it came from: `general`, `memory`, `web` or `capture`.
        let from: String?
        /// When a remembered answer was said, ISO 8601, or empty.
        let when: String?
        /// A to-do the question had the desktop add.
        let captured: ReminderItem?
        /// A timer the question asked for.
        let timer: TimerSaid?
        enum Keys: String, CodingKey { case answer, from, when, captured, timer }
        init(from decoder: any Decoder) throws {
            let parts = try decoder.container(keyedBy: Keys.self)
            answer = try? parts.decodeIfPresent(String.self, forKey: .answer)
            from = try? parts.decodeIfPresent(String.self, forKey: .from)
            when = try? parts.decodeIfPresent(String.self, forKey: .when)
            captured = try? parts.decodeIfPresent(ReminderItem.self, forKey: .captured)
            timer = try? parts.decodeIfPresent(TimerSaid.self, forKey: .timer)
        }
    }

    /// The days of a month (`2026-12`) that have anything recorded, and the to-dos open now.
    func memoryMonth(_ month: String) async throws -> MemoryMonth {
        try await send(request("/api/memory/month/\(month)"), timeout: 20)
    }

    /// A day (`day/2026-12-24`) or a span (`span/2026-12-21/2026-12-27`) written up. The first asking
    /// has Claude write it, which can take a minute or two for a long span.
    func memory(_ which: String) async throws -> MemoryReply {
        try await send(request("/api/memory/\(which)"), timeout: 600)
    }

    /// The morning's few lines for a day (`2026-12-24`). The first asking has Claude write them,
    /// and yesterday's write-up first if there is none yet, which can take a minute or two.
    func briefing(_ day: String) async throws -> Ahead.Briefing {
        try await send(request("/api/briefing/\(day)"), timeout: 300)
    }

    private struct Nudges: Decodable, Sendable { let nudges: [Ahead.Nudge] }

    /// What the wearer said they would do, a day old or more and not ticked off: three at most.
    func nudges() async throws -> [Ahead.Nudge] {
        let reply: Nudges = try await send(request("/api/nudges"), timeout: 40)
        return reply.nudges
    }

    /// `action` is "done", "later" or "drop". Answers with what is open after it.
    func answerNudge(_ id: String, _ action: String) async throws -> [Ahead.Nudge] {
        let (request, body) = try json("/api/nudges/\(id)", ["action": action])
        let reply: Nudges = try await send(request, body: body, timeout: 40)
        return reply.nudges
    }

    /// A few lines for a meeting about to start, from what the desktop kept about it and the
    /// people in it. Empty when it kept nothing.
    func prep(title: String, start: Date, people: [String]) async throws -> [String] {
        struct Asked: Encodable, Sendable { let title: String; let start: String; let people: [String] }
        var request = try request("/api/prep", method: "POST")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let body = try JSONEncoder().encode(Asked(title: title, start: ISO8601DateFormatter.relay.string(from: start), people: people))
        let reply: [String: [String]] = try await send(request, body: body, timeout: 60)
        return reply["lines"] ?? []
    }

    func meetings() async throws -> [MeetingRow] {
        let reply: [String: [MeetingRow]] = try await send(request("/api/meetings"), timeout: 20)
        return reply["meetings"] ?? []
    }

    func meeting(_ id: String) async throws -> Meeting {
        try await send(request("/api/meetings/\(id)"), timeout: 20)
    }

    func startMeeting(title: String, ambient: Bool = false) async throws -> Meeting {
        let (request, body) = try json("/api/meetings", ambient ? ["title": title, "kind": "ambient"] : ["title": title])
        return try await send(request, body: body, timeout: 20)
    }

    /// One piece of a meeting, as a WAV file of what the glasses heard.
    func upload(_ audio: Data, to id: String, seq: Int, notes: Bool) async throws -> ChunkResult {
        let query = [URLQueryItem(name: "seq", value: String(seq)), URLQueryItem(name: "notes", value: notes ? "1" : "0")]
        var request = try request("/api/meetings/\(id)/audio", query: query, method: "POST")
        request.setValue("audio/wav", forHTTPHeaderField: "Content-Type")
        return try await send(request, body: audio, timeout: 300)
    }

    /// Sound the glasses kept while the phone was away, as a WAV file, with when it was recorded.
    /// The desktop puts it into the day's transcript where it belongs in time and does nothing
    /// else about it: no card, no answer, no reminder.
    /// `own` says where in it the wearer was speaking, by the glasses (`GlassesAudio.ownQuery`).
    func uploadLate(_ audio: Data, to id: String, at: Date, known: Bool = false, own: String? = nil) async throws -> ChunkResult {
        var query = [URLQueryItem(name: "at", value: ISO8601DateFormatter().string(from: at)),
                     URLQueryItem(name: "late", value: "1"), URLQueryItem(name: "notes", value: "0")]
        if known { query.append(URLQueryItem(name: "known", value: "1")) }
        if let own { query.append(URLQueryItem(name: "own", value: own)) }
        var request = try request("/api/meetings/\(id)/audio", query: query, method: "POST")
        request.setValue("audio/wav", forHTTPHeaderField: "Content-Type")
        return try await send(request, body: audio, timeout: 300)
    }

    /// Ends the meeting and has the relay write the summary. Can take a minute or two for a long meeting.
    func finish(_ id: String) async throws -> Meeting {
        try await send(request("/api/meetings/\(id)/finish", method: "POST"), body: Data(), timeout: 600)
    }

    func vocabulary() async throws -> [String] {
        let reply: [String: [String]] = try await send(request("/api/vocabulary"), timeout: 20)
        return reply["terms"] ?? []
    }

    func saveVocabulary(_ terms: [String]) async throws -> [String] {
        var request = try request("/api/vocabulary", method: "PUT")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let reply: [String: [String]] = try await send(request, body: try JSONEncoder().encode(["terms": terms]), timeout: 20)
        return reply["terms"] ?? []
    }

    func saveReminders(_ items: [ReminderItem]) async throws {
        var request = try request("/api/reminders", method: "PUT")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let _: [String: Int] = try await send(request, body: try JSONEncoder().encode(["items": items]), timeout: 20)
    }

    /// Replaces the phone's dashboard feed on the desktop. Returns how many calendar entries were kept.
    func saveDashboard(_ feed: DashboardFeedBody) async throws -> Int {
        var request = try request("/api/dashboard", method: "PUT")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let reply: [String: Int] = try await send(request, body: try JSONEncoder().encode(feed), timeout: 20)
        return reply["events"] ?? 0
    }

    // MARK: For the glasses

    private func pane(_ pane: String, _ action: String) -> String {
        // The request builder percent-encodes the path; encoding here as well sent "%253A" for ":".
        "/api/agents/\(pane)/\(action)"
    }

    func glance() async throws -> GlanceFeed {
        try await send(request("/api/glance"), timeout: 20)
    }

    func agents() async throws -> [AgentInfo] {
        struct Reply: Decodable, Sendable { let agents: [AgentInfo] }
        let reply: Reply = try await send(request("/api/agents"), timeout: 20)
        return reply.agents
    }

    func recent() async throws -> [RecentMeeting] {
        let reply: [String: [RecentMeeting]] = try await send(request("/api/recent"), timeout: 20)
        return reply["meetings"] ?? []
    }

    func todoDone(_ title: String) async throws {
        let (request, body) = try json("/api/todos/done", ["title": title])
        let _: [String: Int] = try await send(request, body: body, timeout: 20)
    }

    /// A short account of what the agent last said. The desktop writes it, which can take a while.
    /// When the agent is waiting on the wearer, `needs` is what for, as the desktop read it from the
    /// agent's screen. A desktop that does not send it is one whose agents are answered there.
    func agentSummary(_ pane: String) async throws -> AgentSummary {
        struct Reply: Decodable, Sendable {
            let summary: String?
            let needs: AgentNeeds?
            enum Keys: String, CodingKey { case summary, needs }
            // A `needs` of a shape this app does not know is none, not a summary that cannot be read.
            init(from decoder: any Decoder) throws {
                let parts = try decoder.container(keyedBy: Keys.self)
                summary = try? parts.decodeIfPresent(String.self, forKey: .summary)
                needs = try? parts.decodeIfPresent(AgentNeeds.self, forKey: .needs)
            }
        }
        let reply: Reply = try await send(request(self.pane(pane, "reply")), timeout: 90)
        return AgentSummary(text: reply.summary ?? "", needs: reply.needs)
    }

    /// Answer what the agent is waiting on. `mark` names what was asked; the desktop answers 409
    /// with the reason when the agent's screen no longer shows that, and nothing is sent to it.
    func agentAnswer(_ pane: String, choice: String, mark: String) async throws {
        // The desktop calls the mark the prompt's `id`, and reads it back as `prompt`.
        let (request, body) = try json(self.pane(pane, "reply"), ["choice": choice, "prompt": mark])
        let _: Accepted = try await send(request, body: body, timeout: 30)
    }

    /// Whatever the desktop says once it has taken something: nothing in it is needed.
    private struct Accepted: Decodable, Sendable {}

    struct RoadLine: Decodable, Sendable {
        let kind: Int
        /// Whole metres east and north of the position asked about.
        let points: [[Int]]
    }

    /// Street lines around a position, from the road data on the desktop.
    func roads(lat: Double, lon: Double, radius: Int) async throws -> [RoadLine] {
        struct Reply: Decodable, Sendable { let roads: [RoadLine] }
        let query = [
            URLQueryItem(name: "lat", value: String(format: "%.6f", lat)),
            URLQueryItem(name: "lon", value: String(format: "%.6f", lon)),
            URLQueryItem(name: "radius", value: String(radius)),
        ]
        let reply: Reply = try await send(request("/api/roads", query: query), timeout: 15)
        return reply.roads
    }

    /// The agent's terminal window as text.
    func agentOutput(_ pane: String) async throws -> String {
        struct Reply: Decodable, Sendable { let text: String? }
        let reply: Reply = try await send(request(self.pane(pane, "output")), timeout: 30)
        return reply.text ?? ""
    }

    func agentPrompt(_ pane: String, _ text: String) async throws {
        let (request, body) = try json(self.pane(pane, "prompt"), ["text": text])
        let _: [String: Bool] = try await send(request, body: body, timeout: 30)
    }

    /// This phone's own journal of the link and the microphone, kept on the desktop.
    func savePhoneLog(_ log: Data) async throws {
        var request = try request("/api/phone-log", method: "POST")
        request.setValue("text/plain", forHTTPHeaderField: "Content-Type")
        let _: [String: Int] = try await send(request, body: log, timeout: 10)
    }

    func saveGlassesLog(_ log: Data) async throws -> Int {
        var request = try request("/api/glasses-log", method: "POST")
        request.setValue("text/plain", forHTTPHeaderField: "Content-Type")
        let reply: [String: Int] = try await send(request, body: log, timeout: 60)
        return reply["bytes"] ?? 0
    }

    func transcribe(_ audio: Data, type: String = "audio/mp4") async throws -> String {
        var request = try request("/api/transcribe", method: "POST")
        request.setValue(type, forHTTPHeaderField: "Content-Type")
        let reply: [String: String] = try await send(request, body: audio, timeout: 120)
        return reply["text"] ?? ""
    }

    struct Translation: Decodable, Sendable {
        /// One screen of the glasses' Translate page: `top` bright, `under` dim beneath it.
        struct Card: Decodable, Sendable {
            let top: String
            let under: String
        }

        let heard: String
        let english: String
        /// Asked how to say it: which language the sentence was in ("en" is the wearer's own),
        /// and for the wearer's own its rendering as written, how to say it, what it means, and
        /// the screens the glasses show of it. All absent from a desktop that does not know how.
        var spoken: String?
        var native: String?
        var say: String?
        var gloss: String?
        var cards: [Card]?
        /// With the pair left to the desktop: the conversation's other language by name, once it
        /// is known; `hint` when the wearer spoke first and it is not; `command` when the wearer
        /// named it aloud; `theirs` for somebody else's English, shown as heard.
        var pair: String?
        var hint: String?
        var command: Bool?
        var theirs: Bool?
    }

    /// `from` is the language spoken ("de", "auto", or "de-en" for a conversation both ways);
    /// `partial` is a sentence still being said; `say` asks how to say the wearer's own aloud.
    /// With `from` "auto", `session` names this run of Translate, for which the desktop works out
    /// and keeps the pair, and `own` says where in the sentence the wearer was speaking.
    func translate(_ audio: Data, from: String, partial: Bool, say: Bool = false, session: String? = nil,
                   own: String? = nil) async throws -> Translation {
        var query = [URLQueryItem(name: "from", value: from)]
        if partial { query.append(URLQueryItem(name: "partial", value: "1")) }
        if say { query.append(URLQueryItem(name: "say", value: "1")) }
        if from == "auto", let session {
            query.append(URLQueryItem(name: "two", value: "1"))
            query.append(URLQueryItem(name: "session", value: session))
        }
        if let own { query.append(URLQueryItem(name: "own", value: own)) }
        var request = try request("/api/translate", query: query, method: "POST")
        request.setValue("audio/wav", forHTTPHeaderField: "Content-Type")
        // A draft is replaced within the second, so one that has not come by then is not waited for.
        return try await send(request, body: audio, timeout: partial ? 4 : 30)
    }

    /// What the desktop made of one sentence while cards are on. `kind` is "card", "task" or
    /// "reminder" when there is a card. `pending` names work still going on, a look-up on the web
    /// or a reminder being written, whose result `proactiveLater` fetches.
    struct Proactive: Decodable, Sendable {
        var heard: String?
        var card: String?
        var kind: String?
        var pending: String?
        /// The sentence went into the all-day transcript, so its audio need not be sent again.
        var kept: Bool?
        var pushes: [String]?
        var reminders: [ReminderItem]?
        /// Timers asked for by "Hey Claude" since the last sentence.
        var timers: [TimerSaid]?
        /// Who said it, or "" when the desktop did not know the voice.
        var speaker: String?
        /// Left out on purpose: only named voices are wanted and this was not one.
        var ignored: Bool?
    }

    /// One finished sentence, for a card if it calls for one. `meeting` is the all-day listening
    /// session under way, which then keeps the sentence as part of the day. `known` has the
    /// desktop leave out anything not said by a named voice.
    /// `own` says where in it the wearer was speaking, by the glasses (`GlassesAudio.ownQuery`).
    func proactive(_ audio: Data, meeting: String?, known: Bool = false, own: String? = nil) async throws -> Proactive {
        var query = meeting.map { [URLQueryItem(name: "meeting", value: $0)] } ?? []
        if known { query.append(URLQueryItem(name: "known", value: "1")) }
        if let own { query.append(URLQueryItem(name: "own", value: own)) }
        var request = try request("/api/proactive", query: query, method: "POST")
        request.setValue("audio/wav", forHTTPHeaderField: "Content-Type")
        return try await send(request, body: audio, timeout: 20)
    }

    /// The rest of a sentence's reply, once the desktop has it. It waits there, not here.
    func proactiveLater(_ id: String) async throws -> Proactive {
        try await send(request("/api/proactive/later/\(id)"), timeout: 40)
    }

    // MARK: Voices

    /// The voices the desktop knows, named people first.
    func voices() async throws -> VoiceList {
        try await send(request("/api/voices"), timeout: 20)
    }

    /// Teach the desktop a voice from 10 to 40 seconds of it, as a 16 kHz mono WAV file. With
    /// `id` the sample is added to a voice it already has.
    func enrolVoice(_ audio: Data, name: String, me: Bool, id: String? = nil) async throws -> VoiceEnrolment {
        var query = [URLQueryItem(name: "name", value: name)]
        if me { query.append(URLQueryItem(name: "me", value: "1")) }
        if let id { query.append(URLQueryItem(name: "id", value: id)) }
        var request = try request("/api/voices/enrol", query: query, method: "POST")
        request.setValue("audio/wav", forHTTPHeaderField: "Content-Type")
        return try await send(request, body: audio, timeout: 120)
    }

    private struct VoiceChange: Encodable, Sendable {
        var name: String?
        var me: Bool?
        var mergeInto: String?
    }

    /// Rename a voice, say whose it is, or fold it into another person's.
    func updateVoice(_ id: String, name: String? = nil, me: Bool? = nil, mergeInto: String? = nil) async throws -> Voice {
        struct Reply: Decodable, Sendable { let voice: Voice }
        var request = try request("/api/voices/\(id)", method: "PUT")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let body = try JSONEncoder().encode(VoiceChange(name: name, me: me, mergeInto: mergeInto))
        let reply: Reply = try await send(request, body: body, timeout: 20)
        return reply.voice
    }

    func deleteVoice(_ id: String) async throws {
        let _: [String: Bool] = try await send(request("/api/voices/\(id)", method: "DELETE"), timeout: 20)
    }

    struct FirmwarePackageInfo: Decodable, Sendable {
        struct Member: Decodable, Sendable {
            let name: String
            let size: Int
            let sha256: String
        }
        let name: String
        let sha256: String
        let size: Int
        let version: String
        let members: [Member]
    }

    /// The audited firmware package on the desktop: what it is and the files in it.
    func firmwarePackage() async throws -> FirmwarePackageInfo {
        try await send(request("/api/glasses/firmware/package"), timeout: 60)
    }

    /// One file of the firmware package, as bytes.
    /// The io-local build on the desktop that glasses already running io-local can be given.
    struct IoLocalUpdate: Decodable, Sendable, Equatable {
        let version: String
        let size: Int
        let sha256: String
        let crc32: UInt32
    }

    func ioLocalUpdate() async throws -> IoLocalUpdate {
        try await send(try request("/api/glasses/firmware/update"))
    }

    func ioLocalPayload() async throws -> Data {
        var request = try request("/api/glasses/firmware/update/payload")
        request.timeoutInterval = 120
        let (data, response) = try await RelayCall.data(for: request, in: Self.session)
        guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
            throw RelayError.server((response as? HTTPURLResponse)?.statusCode ?? 0, "Il tuo computer non ha consegnato l'aggiornamento.")
        }
        return data
    }

    /// The hosted apps the owner has built on the desktop.
    func hostedApps() async throws -> [HostedApps.OnDesktop] {
        let answer: [String: [HostedApps.OnDesktop]] = try await send(try request("/api/hosted-apps"), timeout: 20)
        return answer["apps"] ?? []
    }

    func hostedApp(_ name: String) async throws -> Data {
        let (data, response) = try await RelayCall.data(for: try request("/api/hosted-apps/\(name)"), in: Self.session)
        guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
            throw RelayError.server((response as? HTTPURLResponse)?.statusCode ?? 0, "Il tuo computer non ha consegnato \(name).")
        }
        return data
    }

    func firmwareMember(_ name: String) async throws -> Data {
        var request = try request("/api/glasses/firmware/package/\(name)")
        request.timeoutInterval = 300
        let (data, response) = try await RelayCall.data(for: request, in: Self.session)
        guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
            throw RelayError.server((response as? HTTPURLResponse)?.statusCode ?? 0, "Il tuo computer non ha consegnato \(name).")
        }
        return data
    }

    /// Has the desktop drop its own Bluetooth connection to the glasses, so this phone can have it.
    func releaseGlasses() async throws {
        let _: [String: Bool] = try await send(request("/api/glasses/release", method: "POST"), body: Data(), timeout: 10)
    }

    func delete(_ id: String) async throws {
        let _: [String: Bool] = try await send(request("/api/meetings/\(id)", method: "DELETE"), timeout: 20)
    }
}
