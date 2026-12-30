import Foundation
import Observation
import UserNotifications

/// Timers asked for out loud: "set a timer for ten minutes", by Ask or "Hey Claude". The desktop
/// works out what was asked for; the phone runs them. Each ends with a notification, which
/// comes even if Lens has been closed, and the glasses are told of them once and count them
/// down by themselves. Up to three run at a time, and they are remembered if Lens is closed and
/// opened again meanwhile.
@MainActor
@Observable
final class Timers {
    static let shared = Timers()

    struct Item: Codable, Identifiable, Sendable, Equatable {
        let id: UUID
        /// When it ends, on a whole second.
        let end: Date
        let seconds: Int
        /// What it is for, or "" when it was given no name.
        let label: String

        /// What to call it: its name, or failing that how long it runs, "10 min".
        var name: String { label.isEmpty ? Timers.short(seconds) : label }
    }

    private static let key = "runningTimers"
    /// How long after a timer ends the glasses are told it is gone. They ring it by their own
    /// clock, which is told the end a moment late; naming it no more before then would stop that.
    private static let grace: Duration = .seconds(3)

    /// The timers running, soonest first.
    private(set) var items: [Item] = []
    @ObservationIgnored private var waits: [UUID: Task<Void, Never>] = [:]

    private init() {
        if let saved = UserDefaults.standard.data(forKey: Self.key), let kept = try? JSONDecoder().decode([Item].self, from: saved) {
            // Those that ran out while Lens was closed have already had their notification.
            items = kept.filter { $0.end > Date() }.sorted { $0.end < $1.end }
            if items != kept { save() }
            for item in items { wait(for: item) }
        }
    }

    /// The timers as the glasses are told of them.
    var wire: [GlassesWire.Timer] { items.map { GlassesWire.Timer(end: $0.end, label: $0.name) } }

    /// What the desktop made of something said. Returns what to answer in place of its own
    /// words, when what it asked for could not be done.
    func take(_ said: Relay.TimerSaid) -> String? {
        if said.cancel == true { return cancel(label: said.label ?? "", all: said.all == true) }
        guard let seconds = said.seconds, seconds > 0 else { return nil }
        // Counted from when it was asked for, which is a moment ago by the time it gets here.
        let asked = said.at.flatMap { ISO8601DateFormatter.relay.date(from: $0) }.map { min($0, Date()) } ?? Date()
        return start(seconds: seconds, label: said.label ?? "", from: asked)
    }

    /// Start one. Returns why not, when three are already running.
    @discardableResult
    func start(seconds: Int, label: String, from asked: Date = Date()) -> String? {
        guard items.count < GlassesWire.maxTimers else { return "Three timers are already running. Cancel one first." }
        let end = Date(timeIntervalSince1970: (asked.timeIntervalSince1970 + Double(seconds)).rounded())
        guard end > Date() else { return nil }
        let item = Item(id: UUID(), end: end, seconds: seconds, label: label.trimmingCharacters(in: .whitespaces))
        items = (items + [item]).sorted { $0.end < $1.end }
        save()
        wait(for: item)
        notify(item)
        LinkJournal.note("timer set for \(seconds) s")
        tellGlasses()
        return nil
    }

    func cancel(_ id: UUID) {
        guard let item = items.first(where: { $0.id == id }) else { return }
        drop([item])
        LinkJournal.note("timer cancelled")
        tellGlasses()
    }

    /// Cancel by what was said: the one called `label`, every one, or else the only one running
    /// (with several, the one set last). Returns what to answer when there was none.
    private func cancel(label: String, all: Bool) -> String? {
        let wanted: [Item]
        if all {
            wanted = items
        } else if !label.isEmpty {
            wanted = items.filter { $0.label.localizedCaseInsensitiveContains(label) || label.localizedCaseInsensitiveContains($0.name) }
            if wanted.isEmpty { return items.isEmpty ? "No timer is running." : "No timer is called \(label)." }
        } else {
            wanted = items.max { ($0.end.timeIntervalSince1970 - Double($0.seconds)) < ($1.end.timeIntervalSince1970 - Double($1.seconds)) }.map { [$0] } ?? []
        }
        guard !wanted.isEmpty else { return "No timer is running." }
        drop(wanted)
        LinkJournal.note("timer cancelled")
        tellGlasses()
        return nil
    }

    private func drop(_ gone: [Item]) {
        for item in gone {
            waits[item.id]?.cancel()
            waits[item.id] = nil
        }
        UNUserNotificationCenter.current().removePendingNotificationRequests(withIdentifiers: gone.map { Self.notice($0.id) })
        items.removeAll { item in gone.contains { $0.id == item.id } }
        save()
    }

    /// It ran out: the notification has said so; here it leaves the list, and a moment later
    /// the glasses, which by then have rung it themselves.
    private func ended(_ id: UUID) {
        waits[id] = nil
        guard items.contains(where: { $0.id == id }) else { return }
        items.removeAll { $0.id == id }
        save()
        Task { [weak self] in
            try? await Task.sleep(for: Self.grace)
            self?.tellGlasses()
        }
    }

    private func wait(for item: Item) {
        waits[item.id] = Task { [weak self] in
            try? await Task.sleep(for: .seconds(max(0, item.end.timeIntervalSinceNow)))
            guard !Task.isCancelled else { return }
            self?.ended(item.id)
        }
    }

    private func notify(_ item: Item) {
        let content = UNMutableNotificationContent()
        content.title = "Timer done"
        content.body = item.name
        content.sound = .default
        let trigger = UNTimeIntervalNotificationTrigger(timeInterval: max(1, item.end.timeIntervalSinceNow), repeats: false)
        let request = UNNotificationRequest(identifier: Self.notice(item.id), content: content, trigger: trigger)
        Task {
            let center = UNUserNotificationCenter.current()
            _ = try? await center.requestAuthorization(options: [.alert, .sound])
            try? await center.add(request)
        }
    }

    private func tellGlasses() {
        GlassesLink.shared.post(.timers(wire))
    }

    private func save() {
        if items.isEmpty {
            UserDefaults.standard.removeObject(forKey: Self.key)
        } else if let data = try? JSONEncoder().encode(items) {
            UserDefaults.standard.set(data, forKey: Self.key)
        }
    }

    private static func notice(_ id: UUID) -> String { "timer-\(id.uuidString)" }

    /// "45 s", "10 min", "1h 30m": short enough for the glasses.
    nonisolated static func short(_ seconds: Int) -> String {
        switch (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        case (0, 0, let s): "\(s) s"
        case (0, let m, 0): "\(m) min"
        case (0, let m, let s): "\(m)m \(s)s"
        case (let h, 0, _): "\(h)h"
        case (let h, let m, _): "\(h)h \(m)m"
        }
    }
}
