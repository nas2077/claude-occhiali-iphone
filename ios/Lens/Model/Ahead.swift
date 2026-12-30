import EventKit
import Foundation
import Observation

/// What Lens brings up before it is asked: a briefing the first time the glasses connect in the
/// morning, a nudge about something promised and not done, and a few lines ten minutes before a
/// meeting. The desktop works each out from the days it has written up; this decides when to ask
/// and puts the lines on the glasses' Live page. Each has its own switch in Settings.
@MainActor
@Observable
final class Ahead {
    static let shared = Ahead()

    struct Briefing: Codable, Sendable, Equatable {
        let lines: [String]
        var written: String?
    }

    /// Something the wearer said they would do, a day old or more and not ticked off.
    struct Nudge: Codable, Sendable, Identifiable, Hashable {
        let id: String
        let what: String
        /// The day it was said, ISO 8601.
        let since: String
        var who: String?

        var sinceDate: Date? { ISO8601DateFormatter.relay.date(from: since) ?? ISO8601DateFormatter().date(from: since) }
    }

    enum Answer: String, Sendable { case done, later, drop }

    private static let briefingKey = "aheadBriefing"
    private static let nudgesKey = "aheadNudges"
    private static let prepKey = "aheadPrep"
    private static let briefedKey = "aheadBriefedDay"
    private static let nudgedKey = "aheadNudgedDay"
    private static let lastNudgeKey = "aheadLastNudge"
    private static let preppedKey = "aheadPrepped"

    /// The briefing is for the morning: not before this hour.
    private static let morning = 5
    /// A nudge comes in the day, not first thing and not at night.
    private static let nudgeHours = 9..<21
    /// How long before a meeting its lines come up.
    private static let before: TimeInterval = 10 * 60

    /// On until switched off.
    private static func flag(_ key: String) -> Bool { UserDefaults.standard.object(forKey: key) as? Bool ?? true }

    var briefingOn: Bool {
        get {
            access(keyPath: \.briefingOn)
            return Self.flag(Self.briefingKey)
        }
        set {
            withMutation(keyPath: \.briefingOn) { UserDefaults.standard.set(newValue, forKey: Self.briefingKey) }
        }
    }

    var nudgesOn: Bool {
        get {
            access(keyPath: \.nudgesOn)
            return Self.flag(Self.nudgesKey)
        }
        set {
            withMutation(keyPath: \.nudgesOn) { UserDefaults.standard.set(newValue, forKey: Self.nudgesKey) }
        }
    }

    var prepOn: Bool {
        get {
            access(keyPath: \.prepOn)
            return Self.flag(Self.prepKey)
        }
        set {
            withMutation(keyPath: \.prepOn) { UserDefaults.standard.set(newValue, forKey: Self.prepKey) }
        }
    }

    /// The last briefing fetched, and the day it is for.
    private var briefing: Briefing?
    private var briefingDay = ""
    /// What is still open, for the Memory tab. Empty with the switch off.
    private(set) var nudges: [Nudge] = []

    /// Today's briefing, once it has been fetched and has something in it.
    var todays: Briefing? {
        guard briefingOn, briefingDay == MemoryDates.key(Date()), let briefing, !briefing.lines.isEmpty else { return nil }
        return briefing
    }

    @ObservationIgnored private let store = EKEventStore()
    @ObservationIgnored private var loop: Task<Void, Never>?
    @ObservationIgnored private var briefingBusy = false
    @ObservationIgnored private var prepBusy = false
    @ObservationIgnored private var nudgeBusy = false
    /// Not asked again before these: a briefing with nothing in it, or a desktop that did not answer.
    @ObservationIgnored private var briefingNext = Date.distantPast
    @ObservationIgnored private var nudgesNext = Date.distantPast

    private init() {}

    /// Starts looking once a minute for something due. Safe to call more than once.
    func start() {
        guard loop == nil else { return }
        loop = Task { [weak self] in
            while !Task.isCancelled {
                self?.look()
                try? await Task.sleep(for: .seconds(60))
            }
        }
    }

    /// The glasses have just connected: the morning's briefing may be due.
    func glassesConnected() {
        look()
    }

    private func look() {
        Task { await self.morningBriefing() }
        Task { await self.beforeMeetings() }
        Task { await self.nudge() }
    }

    // MARK: The morning briefing

    /// Once a day, the first time the glasses are connected in the morning.
    private func morningBriefing() async {
        let now = Date()
        let today = MemoryDates.key(now)
        guard briefingOn, !briefingBusy, GlassesLink.shared.connected, now >= briefingNext,
              Calendar.current.component(.hour, from: now) >= Self.morning,
              UserDefaults.standard.string(forKey: Self.briefedKey) != today else { return }
        briefingBusy = true
        defer { briefingBusy = false }
        guard let reply = await fetchBriefing(today) else {
            briefingNext = Date().addingTimeInterval(5 * 60)
            return
        }
        guard !reply.lines.isEmpty else {
            // Nothing to say yet: the calendar or the weather may come later in the morning.
            briefingNext = Date().addingTimeInterval(30 * 60)
            return
        }
        // Gone while the desktop was writing it: it is shown when they are back.
        guard GlassesLink.shared.connected else { return }
        for line in reply.lines { GlassesLink.shared.post(.live(kind: .card, text: line)) }
        UserDefaults.standard.set(today, forKey: Self.briefedKey)
        LinkJournal.note("briefing: \(reply.lines.count) lines to the glasses")
    }

    private func fetchBriefing(_ day: String) async -> Briefing? {
        guard let relay = Relay.current, let reply = try? await relay.briefing(day) else { return nil }
        briefing = reply
        briefingDay = day
        return reply
    }

    // MARK: Before a meeting

    private struct Coming: Sendable {
        let title: String
        let start: Date
        let people: [String]
        var key: String { "\(title)|\(ISO8601DateFormatter().string(from: start))" }
    }

    /// Calendar entries with a title that start within ten minutes. None unless the calendar is
    /// switched on for the dashboard: that switch is what says Lens may read it.
    private func coming() -> [Coming] {
        guard DashboardFeed.shared.calendarEnabled, EKEventStore.authorizationStatus(for: .event) == .fullAccess else { return [] }
        let now = Date()
        let until = now.addingTimeInterval(Self.before)
        return store.events(matching: store.predicateForEvents(withStart: now, end: until, calendars: nil))
            .compactMap { event in
                guard !event.isAllDay, event.status != .canceled, let start = event.startDate, start > now, start <= until,
                      let title = event.title?.trimmingCharacters(in: .whitespacesAndNewlines), !title.isEmpty else { return nil }
                let people = (event.attendees ?? []).filter { !$0.isCurrentUser }.compactMap(\.name)
                return Coming(title: title, start: start, people: people)
            }
    }

    /// Once for each event: what was decided last time and what is owed, when anything was kept.
    private func beforeMeetings() async {
        guard prepOn, !prepBusy, GlassesLink.shared.connected, let relay = Relay.current else { return }
        prepBusy = true
        defer { prepBusy = false }
        for event in coming() {
            let done = UserDefaults.standard.stringArray(forKey: Self.preppedKey) ?? []
            guard !done.contains(event.key) else { continue }
            // No answer: asked again in a minute, while the meeting has still not begun.
            guard let lines = try? await relay.prep(title: event.title, start: event.start, people: event.people) else { continue }
            UserDefaults.standard.set(Array((done + [event.key]).suffix(30)), forKey: Self.preppedKey)
            guard !lines.isEmpty, GlassesLink.shared.connected else { continue }
            GlassesLink.shared.post(.live(kind: .card, text: "Prima di \(event.title):"))
            for line in lines { GlassesLink.shared.post(.live(kind: .card, text: line)) }
            LinkJournal.note("prep: \(lines.count) lines to the glasses")
        }
    }

    // MARK: Still open

    /// What is still open, for the Memory tab, and today's briefing with it.
    func refresh() async {
        if nudgesOn {
            _ = await loadNudges()
        } else {
            nudges = []
        }
        let today = MemoryDates.key(Date())
        if briefingOn, todays == nil { _ = await fetchBriefing(today) }
    }

    /// False when the desktop did not answer: what was listed before may no longer be so.
    private func loadNudges() async -> Bool {
        guard let relay = Relay.current, let found = try? await relay.nudges() else { return false }
        nudges = found
        return true
    }

    /// The wearer's answer to one. Returns what went wrong, if anything did.
    func answer(_ nudge: Nudge, _ answer: Answer) async -> String? {
        do {
            guard let relay = Relay.current else { throw RelayError.badURL }
            nudges = try await relay.answerNudge(nudge.id, answer.rawValue)
            return nil
        } catch {
            return RelayCall.problem(error)
        }
    }

    /// At most one a day on the glasses, and none while listening is paused.
    private func nudge() async {
        let now = Date()
        let today = MemoryDates.key(now)
        guard nudgesOn, !nudgeBusy, GlassesLink.shared.connected, !ListeningPause.shared.isPaused, now >= nudgesNext,
              Self.nudgeHours.contains(Calendar.current.component(.hour, from: now)),
              UserDefaults.standard.string(forKey: Self.nudgedKey) != today else { return }
        nudgeBusy = true
        defer { nudgeBusy = false }
        nudgesNext = now.addingTimeInterval(30 * 60)
        guard await loadNudges(), GlassesLink.shared.connected, !ListeningPause.shared.isPaused else { return }
        // Not the one from yesterday again, when there is another.
        let last = UserDefaults.standard.string(forKey: Self.lastNudgeKey)
        guard let one = nudges.first(where: { $0.id != last }) ?? nudges.first else { return }
        GlassesLink.shared.post(.live(kind: .reminder, text: "Ancora aperto: \(one.what)"))
        UserDefaults.standard.set(today, forKey: Self.nudgedKey)
        UserDefaults.standard.set(one.id, forKey: Self.lastNudgeKey)
        LinkJournal.note("nudge: one line to the glasses")
    }
}
