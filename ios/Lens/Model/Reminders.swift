import EventKit
import Foundation

/// A reminder as the relay sends and receives it. `due` is ISO 8601, or nil when there is no time.
struct ReminderItem: Codable, Sendable, Hashable {
    let title: String
    let due: String?
}

/// Bridge to Apple Reminders. Reminders made here sync through iCloud like any other, and their alerts are
/// ordinary phone notifications, which the glasses mirror.
@MainActor
final class RemindersBridge {
    static let shared = RemindersBridge()

    private let store = EKEventStore()

    /// Asks once; afterwards returns what the person chose.
    func allowed() async -> Bool {
        switch EKEventStore.authorizationStatus(for: .reminder) {
        case .fullAccess: return true
        case .notDetermined: return (try? await store.requestFullAccessToReminders()) ?? false
        default: return false
        }
    }

    /// Adds one reminder to the default list. Returns false if Reminders access was refused or saving failed.
    @discardableResult
    func add(_ item: ReminderItem) async -> Bool {
        guard await allowed(), let list = store.defaultCalendarForNewReminders() else { return false }
        let reminder = EKReminder(eventStore: store)
        reminder.title = item.title
        reminder.calendar = list
        reminder.notes = "Aggiunto da Occhiali"
        if let due = item.due.flatMap(Self.date) {
            reminder.dueDateComponents = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute], from: due)
            reminder.addAlarm(EKAlarm(absoluteDate: due))
        }
        return (try? store.save(reminder, commit: true)) != nil
    }

    /// Unfinished reminders due in the next two weeks, plus undated ones, soonest first.
    func upcoming() async -> [ReminderItem] {
        guard await allowed() else { return [] }
        return await Self.fetch(until: Date().addingTimeInterval(14 * 86_400))
    }

    /// Reminders hands its answer back on a thread of its own, so nothing in here may belong to
    /// the main actor: a closure that did would end the app the moment it was called there.
    private nonisolated static func fetch(until end: Date) async -> [ReminderItem] {
        let store = EKEventStore()
        let predicate = store.predicateForIncompleteReminders(withDueDateStarting: nil, ending: end, calendars: nil)
        return await withCheckedContinuation { (continuation: CheckedContinuation<[ReminderItem], Never>) in
            store.fetchReminders(matching: predicate) { @Sendable found in
                // Copied into plain values here: EKReminder objects must not leave this callback.
                let formatter = ISO8601DateFormatter()
                var list: [(Date?, ReminderItem)] = []
                for reminder in found ?? [] {
                    guard let title = reminder.title, !title.isEmpty else { continue }
                    let due = reminder.dueDateComponents.flatMap { Calendar.current.date(from: $0) }
                    list.append((due, ReminderItem(title: title, due: due.map { formatter.string(from: $0) })))
                }
                list.sort { ($0.0 ?? .distantFuture) < ($1.0 ?? .distantFuture) }
                continuation.resume(returning: list.prefix(30).map(\.1))
            }
        }
    }

    /// Sends the upcoming list to the desktop so the glance screen can show what is next.
    func sync() async {
        guard EKEventStore.authorizationStatus(for: .reminder) == .fullAccess, let relay = Relay.current else { return }
        try? await relay.saveReminders(await upcoming())
    }

    private static func date(_ text: String) -> Date? {
        let plain = ISO8601DateFormatter()
        if let date = plain.date(from: text) { return date }
        let fractional = ISO8601DateFormatter()
        fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return fractional.date(from: text)
    }
}
