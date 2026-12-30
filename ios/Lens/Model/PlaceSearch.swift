import EventKit
import Foundation
import MapKit

/// Apple Maps' suggestions for what is being typed, nearest first, and the places Lens can
/// offer before anything is typed: where the next calendar entries are, and recent drives.
@MainActor
@Observable
final class PlaceSearch: NSObject, MKLocalSearchCompleterDelegate {
    struct Suggestion: Identifiable {
        let id = UUID()
        let title: String
        let detail: String
        /// What to search Apple Maps for.
        let query: String
    }

    private(set) var matches: [MKLocalSearchCompletion] = []
    private(set) var upcoming: [Suggestion] = []
    private(set) var recent: [String] = []

    @ObservationIgnored private let completer = MKLocalSearchCompleter()
    @ObservationIgnored private let store = EKEventStore()
    private static let recentKey = "navRecent"

    override init() {
        super.init()
        completer.delegate = self
        completer.resultTypes = [.address, .pointOfInterest]
        recent = UserDefaults.standard.stringArray(forKey: Self.recentKey) ?? []
    }

    /// Suggest for `text`, favouring places near `here`.
    func type(_ text: String, near here: CLLocation?) {
        let wanted = text.trimmingCharacters(in: .whitespaces)
        guard !wanted.isEmpty else {
            matches = []
            completer.cancel()
            return
        }
        if let here {
            completer.region = MKCoordinateRegion(center: here.coordinate, latitudinalMeters: 60_000, longitudinalMeters: 60_000)
        }
        completer.queryFragment = wanted
    }

    /// Calendar entries from now until the end of tomorrow that say where they are. Only read if
    /// the calendar is already allowed; this never asks.
    func refresh() {
        recent = UserDefaults.standard.stringArray(forKey: Self.recentKey) ?? []
        guard EKEventStore.authorizationStatus(for: .event) == .fullAccess else {
            upcoming = []
            return
        }
        let now = Date()
        let end = Calendar.current.date(byAdding: .day, value: 2, to: Calendar.current.startOfDay(for: now)) ?? now
        let events = store.events(matching: store.predicateForEvents(withStart: now.addingTimeInterval(-1800), end: end, calendars: nil))
        var seen = Set<String>()
        upcoming = events.sorted { $0.startDate < $1.startDate }.compactMap { event in
            guard !event.isAllDay, let place = Self.address(event), seen.insert(place).inserted else { return nil }
            let when = event.startDate.formatted(.dateTime.weekday(.abbreviated).hour().minute())
            return Suggestion(title: event.title ?? "Appuntamento in calendario", detail: "\(when) - \(place)", query: place)
        }.prefix(4).map { $0 }
    }

    /// Where an entry is, if that is a place and not a link to a call.
    private static func address(_ event: EKEvent) -> String? {
        let text = (event.structuredLocation?.title ?? event.location ?? "")
            .replacingOccurrences(of: "\n", with: ", ").trimmingCharacters(in: .whitespaces)
        let lower = text.lowercased()
        guard text.count >= 4, !lower.contains("http"), !lower.contains("microsoft teams"), !lower.contains("zoom"),
              !lower.contains("meet.google"), !lower.contains("webex") else { return nil }
        return text
    }

    /// Keep `place` at the top of the recent drives.
    static func remember(_ place: String) {
        var list = UserDefaults.standard.stringArray(forKey: recentKey) ?? []
        list.removeAll { $0.caseInsensitiveCompare(place) == .orderedSame }
        list.insert(place, at: 0)
        UserDefaults.standard.set(Array(list.prefix(6)), forKey: recentKey)
    }

    func forget(_ place: String) {
        recent.removeAll { $0 == place }
        UserDefaults.standard.set(recent, forKey: Self.recentKey)
    }

    nonisolated func completerDidUpdateResults(_ completer: MKLocalSearchCompleter) {
        // The completer was made on the main thread and reports there.
        nonisolated(unsafe) let results = completer.results
        MainActor.assumeIsolated { self.matches = Array(results.prefix(8)) }
    }

    nonisolated func completer(_ completer: MKLocalSearchCompleter, didFailWithError error: any Error) {
        Task { @MainActor in self.matches = [] }
    }
}
