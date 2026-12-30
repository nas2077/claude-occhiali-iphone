import CoreLocation
import EventKit
import Foundation
import MapKit
import UIKit
import WeatherKit

/// A calendar entry as the relay receives it. Times are ISO 8601.
struct DashboardEvent: Codable, Sendable, Hashable {
    let title: String
    let start: String
    let end: String
    let allDay: Bool
    let location: String?
    /// Minutes to drive there from where the phone is now, when Lens was able to work it out.
    var travelMinutes: Int?
}

/// Current conditions from Apple Weather, already in the phone's own temperature unit.
struct DashboardWeather: Codable, Sendable, Hashable {
    let temperature: Int
    let unit: String
    let condition: String
    let high: Int?
    let low: Int?
    let symbol: String
    let at: String
    /// When rain starts and stops in the coming hour, where Apple has a minute-by-minute forecast.
    let rainStart: String?
    let rainEnd: String?
    /// How hard it rains in each five minutes of the hour after `at`, a digit 0 to 9 for each.
    var rainBars: String?
    var sunset: String?
    /// The town the reading is for.
    var place: String?
}

/// Everything the phone contributes to the glasses dashboard, sent whole each time.
struct DashboardFeedBody: Codable, Sendable, Hashable {
    let events: [DashboardEvent]
    let weather: DashboardWeather?
    let phoneBattery: Int?
    let phoneCharging: Bool
}

/// Sends what only the phone knows (calendar, weather, its own battery, reminders) to the desktop relay, which
/// keeps it locally and shows it on the glasses. The phone's location goes only to Apple Weather, never to the relay.
@MainActor
@Observable
final class DashboardFeed {
    static let shared = DashboardFeed()

    /// One line for Settings: when the feed last went out, or why it did not.
    private(set) var status = "Not sent yet."
    /// What was last put together for the glasses, for showing here too.
    private(set) var shown: DashboardFeedBody?

    @ObservationIgnored private let store = EKEventStore()
    @ObservationIgnored private var started = false
    @ObservationIgnored private var sending = false
    @ObservationIgnored private var again = false
    @ObservationIgnored private var lastBody: DashboardFeedBody?
    @ObservationIgnored private var lastSent = Date.distantPast

    @ObservationIgnored private let locator = CLLocationManager()
    @ObservationIgnored private var weather: DashboardWeather?
    @ObservationIgnored private var weatherFetched = Date.distantPast
    /// Why the last attempt to get the weather failed, for the status line.
    @ObservationIgnored private var weatherProblem = ""

    private static let calendarKey = "feedCalendar"
    @ObservationIgnored private var travel: [String: (minutes: Int?, at: Date)] = [:]

    private static let weatherKey = "feedWeather"
    private static let travelKey = "feedTravel"
    /// A travel time is worked out again after this long, since the phone may have moved.
    private static let travelInterval: TimeInterval = 10 * 60
    /// Apple Weather is asked at most this often.
    private static let weatherInterval: TimeInterval = 30 * 60
    /// An unchanged feed is still re-sent this often, so the relay can tell the phone is alive.
    private static let heartbeat: TimeInterval = 30 * 60

    /// Whether calendar entries are included. Off until the person turns it on in Settings.
    var calendarEnabled: Bool {
        get {
            access(keyPath: \.calendarEnabled)
            return UserDefaults.standard.bool(forKey: Self.calendarKey)
        }
        set {
            withMutation(keyPath: \.calendarEnabled) {
                UserDefaults.standard.set(newValue, forKey: Self.calendarKey)
            }
        }
    }

    /// Whether the weather is included. Off until the person turns it on in Settings.
    var weatherEnabled: Bool {
        get {
            access(keyPath: \.weatherEnabled)
            return UserDefaults.standard.bool(forKey: Self.weatherKey)
        }
        set {
            withMutation(keyPath: \.weatherEnabled) {
                UserDefaults.standard.set(newValue, forKey: Self.weatherKey)
            }
        }
    }

    /// Whether "time to leave" is worked out for the next event. Off until turned on in Settings.
    var travelEnabled: Bool {
        get {
            access(keyPath: \.travelEnabled)
            return UserDefaults.standard.bool(forKey: Self.travelKey)
        }
        set {
            withMutation(keyPath: \.travelEnabled) {
                UserDefaults.standard.set(newValue, forKey: Self.travelKey)
            }
        }
    }

    /// Turns "time to leave" on or off. Turning it on asks for location access the first time.
    func setTravel(_ on: Bool) async {
        travelEnabled = on ? await askForLocation() : false
        travel = [:]
        await send(force: true)
    }

    /// Asks for location access if it has not been asked yet. Returns whether Lens may use it.
    private func askForLocation() async -> Bool {
        if locator.authorizationStatus == .notDetermined {
            locator.requestWhenInUseAuthorization()
            // The answer arrives on its own; wait for the person to choose, but not for ever.
            for _ in 0..<120 where locator.authorizationStatus == .notDetermined {
                try? await Task.sleep(for: .milliseconds(500))
            }
        }
        if !locationAllowed { status = "Location access is off. Allow it in Settings > Privacy > Location Services > Lens." }
        return locationAllowed
    }

    /// Turns the weather part on or off. Turning it on asks for location access the first time.
    func setWeather(_ on: Bool) async {
        if on {
            weatherEnabled = await askForLocation()
        } else {
            weatherEnabled = false
            weather = nil
        }
        weatherFetched = .distantPast
        await send(force: true)
    }

    private var locationAllowed: Bool {
        let status = locator.authorizationStatus
        return status == .authorizedWhenInUse || status == .authorizedAlways
    }

    /// Turns the calendar part on or off. Turning it on asks for calendar access the first time.
    func setCalendar(_ on: Bool) async {
        if on {
            let granted: Bool
            switch EKEventStore.authorizationStatus(for: .event) {
            case .fullAccess: granted = true
            case .notDetermined: granted = (try? await store.requestFullAccessToEvents()) ?? false
            default: granted = false
            }
            calendarEnabled = granted
            if !granted { status = "Calendar access is off. Allow it in Settings > Privacy > Calendars > Lens." }
        } else {
            calendarEnabled = false
        }
        await send(force: true)
    }

    /// Starts keeping the relay up to date. Safe to call more than once.
    func start() {
        guard !started else { return }
        started = true
        UIDevice.current.isBatteryMonitoringEnabled = true
        let center = NotificationCenter.default
        let triggers: [Notification.Name] = [
            .EKEventStoreChanged,
            UIDevice.batteryStateDidChangeNotification,
            UIApplication.didBecomeActiveNotification,
        ]
        for name in triggers {
            center.addObserver(forName: name, object: nil, queue: .main) { _ in
                Task { @MainActor in await DashboardFeed.shared.send() }
            }
        }
        Task {
            while !Task.isCancelled {
                await send()
                try? await Task.sleep(for: .seconds(600))
            }
        }
    }

    /// Sends the feed if it changed, or if the heartbeat is due. `force` sends regardless.
    func send(force: Bool = false) async {
        // One send at a time; a trigger that arrives meanwhile runs once more afterwards.
        if sending {
            again = true
            return
        }
        sending = true
        defer { sending = false }
        repeat {
            again = false
            await sendOnce(force: force)
        } while again
    }

    private func sendOnce(force: Bool) async {
        // Kept on the phone, so whether or not there is a desktop.
        HostedApps.shared.keep(entriesForApps())
        if BrainMode.isPhone {
            await refreshWeather()
            shown = DashboardFeedBody(events: await withTravel(upcomingEvents()), weather: weather, phoneBattery: batteryPercent(), phoneCharging: charging())
            let missing = weatherEnabled && weather == nil ? " The weather is not there: \(weatherProblem.isEmpty ? "location access is off" : weatherProblem)." : ""
            status = "Brought up to date at \(Date().formatted(date: .omitted, time: .shortened)), on this phone.\(missing)"
            lastBody = nil
            return
        }
        guard let relay = Relay.current else {
            status = RelayError.badURL.localizedDescription
            return
        }
        await refreshWeather()
        let body = DashboardFeedBody(
            events: await withTravel(upcomingEvents()), weather: weather,
            phoneBattery: batteryPercent(), phoneCharging: charging()
        )
        shown = body
        if !force, body == lastBody, Date().timeIntervalSince(lastSent) < Self.heartbeat { return }
        do {
            let count = try await relay.saveDashboard(body)
            lastBody = body
            lastSent = Date()
            let time = Date().formatted(date: .omitted, time: .shortened)
            let calendarPart = calendarEnabled ? "\(count) calendar \(count == 1 ? "entry" : "entries")" : "no calendar"
            let weatherPart = !weatherEnabled ? "no weather" : (weather == nil ? "weather unavailable: \(weatherProblem.isEmpty ? "location access is off" : weatherProblem)" : "weather")
            status = "Sent at \(time): \(calendarPart), \(weatherPart)."
            await RemindersBridge.shared.sync()
        } catch {
            if let words = RelayCall.problem(error) { status = words }
        }
    }

    /// Entries from now through the end of tomorrow, soonest first. Empty when the calendar part is off.
    private func upcomingEvents() -> [DashboardEvent] {
        guard calendarEnabled, EKEventStore.authorizationStatus(for: .event) == .fullAccess else { return [] }
        let now = Date()
        let calendar = Calendar.current
        guard let end = calendar.date(byAdding: .day, value: 2, to: calendar.startOfDay(for: now)) else { return [] }
        let predicate = store.predicateForEvents(withStart: now, end: end, calendars: nil)
        let formatter = ISO8601DateFormatter()
        return store.events(matching: predicate)
            .filter { $0.status != .canceled }
            .sorted { $0.startDate < $1.startDate }
            .prefix(20)
            .compactMap { event in
                guard let title = event.title?.trimmingCharacters(in: .whitespacesAndNewlines), !title.isEmpty,
                      let start = event.startDate, let finish = event.endDate else { return nil }
                let place = event.location?.trimmingCharacters(in: .whitespacesAndNewlines)
                return DashboardEvent(
                    title: title,
                    start: formatter.string(from: start),
                    end: formatter.string(from: finish),
                    allDay: event.isAllDay,
                    location: (place?.isEmpty ?? true) ? nil : place
                )
            }
    }

    /// The timed ones among them, as an app that may see the calendar gets them.
    private func entriesForApps() -> [HostedSandbox.Entry] {
        let formatter = ISO8601DateFormatter()
        return upcomingEvents().filter { !$0.allDay }.compactMap { event in
            guard let start = formatter.date(from: event.start), let end = formatter.date(from: event.end) else { return nil }
            return .init(title: event.title, start: start.timeIntervalSince1970 * 1000, end: end.timeIntervalSince1970 * 1000)
        }
    }

    /// Asks Apple Weather for current conditions where the phone is. Keeps the last reading if this one fails.
    private func refreshWeather() async {
        guard weatherEnabled, locationAllowed else {
            weather = nil
            return
        }
        guard Date().timeIntervalSince(weatherFetched) >= Self.weatherInterval else { return }
        guard let place = await currentCoordinate() else {
            weatherProblem = "the phone could not find where it is"
            return
        }
        do {
            let location = CLLocation(latitude: place.latitude, longitude: place.longitude)
            let (current, daily, minutes) = try await WeatherService.shared.weather(
                for: location, including: .current, .daily, .minute
            )
            // The first wet minute in the coming hour, and the first dry one after it.
            let wet = { (minute: MinuteWeather) in minute.precipitation != .none && minute.precipitationChance >= 0.5 }
            let hour = (minutes?.forecast ?? []).filter { $0.date.timeIntervalSinceNow < 3600 }
            let rainStart = hour.first(where: wet)?.date
            let rainEnd = rainStart.flatMap { start in hour.first { $0.date > start && !wet($0) }?.date }
            let stamp = ISO8601DateFormatter()
            let unit: UnitTemperature = Locale.current.measurementSystem == .us ? .fahrenheit : .celsius
            let degrees = { (value: Measurement<UnitTemperature>) in Int(value.converted(to: unit).value.rounded()) }
            let today = daily.forecast.first
            weather = DashboardWeather(
                temperature: degrees(current.temperature),
                unit: unit == .fahrenheit ? "F" : "C",
                condition: current.condition.description,
                high: today.map { degrees($0.highTemperature) },
                low: today.map { degrees($0.lowTemperature) },
                symbol: current.symbolName,
                at: stamp.string(from: current.date),
                rainStart: rainStart.map(stamp.string(from:)),
                rainEnd: rainEnd.map(stamp.string(from:)),
                rainBars: Self.rainBars(minutes?.forecast ?? [], from: current.date),
                sunset: today?.sun.sunset.map(stamp.string(from:)),
                place: try? await CLGeocoder().reverseGeocodeLocation(location).first?.locality
            )
            weatherFetched = Date()
            weatherProblem = ""
        } catch {
            let reason = error as NSError
            weatherProblem = "Apple Weather refused (\(reason.domain) \(reason.code))"
            // Usually no network. The last reading stays until the relay drops it as too old.
        }
    }

    /// The hour after `start` in five-minute steps: how hard it rains in each, 0 (dry) to 9
    /// (9 is 10 mm an hour or more, a downpour). Nil where there is no minute forecast.
    private static func rainBars(_ minutes: [MinuteWeather], from start: Date) -> String? {
        guard !minutes.isEmpty else { return nil }
        return (0..<12).map { slot -> String in
            let from = start.addingTimeInterval(Double(slot) * 300)
            let rates = minutes
                .filter { $0.date >= from && $0.date < from.addingTimeInterval(300) && $0.precipitationChance >= 0.5 }
                .map { $0.precipitationIntensity.converted(to: .metersPerSecond).value * 3_600_000 }  // millimetres an hour
            guard let hardest = rates.max(), hardest > 0 else { return "0" }
            // Light rain is under 2.5 mm an hour: a square root keeps it visible beside a downpour.
            return String(min(9, max(1, Int((hardest / 10).squareRoot() * 9))))
        }.joined()
    }

    /// Adds the drive time to the next timed event that has a place and starts within three hours.
    private func withTravel(_ events: [DashboardEvent]) async -> [DashboardEvent] {
        guard travelEnabled, locationAllowed else { return events }
        var events = events
        let formatter = ISO8601DateFormatter()
        guard let index = events.firstIndex(where: { event in
            guard !event.allDay, let place = event.location, !place.contains("://"),
                  let start = formatter.date(from: event.start) else { return false }
            return start > Date() && start.timeIntervalSinceNow < 3 * 3600
        }), let place = events[index].location else { return events }

        let key = "\(events[index].title)|\(events[index].start)|\(place)"
        if let known = travel[key], Date().timeIntervalSince(known.at) < Self.travelInterval {
            events[index].travelMinutes = known.minutes
            return events
        }
        let minutes = await driveMinutes(to: place)
        travel = [key: (minutes, Date())]
        events[index].travelMinutes = minutes
        return events
    }

    /// Apple Maps' estimate of the drive from here to a place named in a calendar entry, or nil if it cannot tell.
    private func driveMinutes(to place: String) async -> Int? {
        do {
            let search = MKLocalSearch.Request()
            search.naturalLanguageQuery = place
            guard let destination = try await MKLocalSearch(request: search).start().mapItems.first else { return nil }
            let route = MKDirections.Request()
            route.source = MKMapItem.forCurrentLocation()
            route.destination = destination
            route.transportType = .automobile
            let seconds = try await MKDirections(request: route).calculateETA().expectedTravelTime
            return Int((seconds / 60).rounded(.up))
        } catch {
            return nil
        }
    }

    /// One location fix, or nil if none arrives within ten seconds.
    private func currentCoordinate() async -> (latitude: Double, longitude: Double)? {
        await withTaskGroup(of: (latitude: Double, longitude: Double)?.self) { group in
            group.addTask {
                do {
                    for try await update in CLLocationUpdate.liveUpdates() {
                        if let coordinate = update.location?.coordinate {
                            return (coordinate.latitude, coordinate.longitude)
                        }
                    }
                } catch {}
                return nil
            }
            group.addTask {
                try? await Task.sleep(for: .seconds(10))
                return nil
            }
            let first = await group.next() ?? nil
            group.cancelAll()
            return first
        }
    }

    private func batteryPercent() -> Int? {
        let level = UIDevice.current.batteryLevel
        return level < 0 ? nil : Int((level * 100).rounded())
    }

    private func charging() -> Bool {
        let state = UIDevice.current.batteryState
        return state == .charging || state == .full
    }
}
