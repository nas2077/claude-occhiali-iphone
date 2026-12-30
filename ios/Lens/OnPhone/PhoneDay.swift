import Foundation

/// What the phone itself knows of the day: the weather, the calendar and Reminders, and the lines the glasses' dashboard shows of
/// them. The relay makes the same lines in relay/server.mjs (`weatherLine`, `agenda`, `dueWords`, `nextEvent`, `nextReminder`).
/// Of all this only the weather and the town ever go with a question; calendar and reminders stay on the phone.
struct PhoneDay: Sendable, Equatable {
    struct Weather: Sendable, Equatable {
        var temperature: Int
        /// "F" or "C".
        var unit: String
        var condition = ""
        var high: Int?
        var low: Int?
        var at: Date
        var rainStart: Date?
        var rainEnd: Date?
        /// How hard it rains in each five minutes of the hour after `at`, a digit 0 to 9 for each.
        var rainBars: String?
        var sunset: Date?
        var place = ""
    }

    struct Event: Sendable, Equatable {
        var title: String
        var start: Date
        var end: Date
        var allDay = false
        var travelMinutes: Int?
    }

    var weather: Weather?
    var events: [Event] = []
    /// { title, due } as Reminders has them, `due` ISO 8601 or null.
    var reminders: [JSONValue] = []

    /// Weather older than this would be wrong more often than right.
    private static let stale: TimeInterval = 3 * 3600
    /// To get out of the door.
    private static let margin: TimeInterval = 5 * 60

    /// Where the wearer is and the weather there, to go after a question that may need it.
    func place(_ now: Date, _ rules: BrainRules) -> String {
        guard let weather = fresh(now) else { return "" }
        let number = { (value: Int?) in value.map(JSONValue.int) ?? .null }
        return rules.text("whereSaid", ["place": .string(weather.place), "temperature": .int(weather.temperature), "unit": .string(weather.unit),
                                        "condition": .string(weather.condition), "high": number(weather.high), "low": number(weather.low)])
    }

    private func fresh(_ now: Date) -> Weather? { weather.flatMap { now.timeIntervalSince($0.at) <= Self.stale ? $0 : nil } }

    /// `/api/glance` of the relay, as far as the phone can fill it.
    func glance(last: JSONValue, _ now: Date) -> JSONValue {
        let weather = fresh(now)
        let ahead = events.filter { $0.end > now }.sorted { $0.start < $1.start }
        let open = reminders.map { (title: $0["title"]?.string ?? "", due: $0["due"]?.string.flatMap(Self.date)) }
            .sorted { ($0.due ?? .distantFuture) < ($1.due ?? .distantFuture) }
        var made: [String: JSONValue] = [
            "weather": .string(weather.map { Self.line($0, now) } ?? ""), "place": .string(weather?.place ?? ""),
            "sunset": .string(weather?.sunset.map(PhoneMind.stamp) ?? ""),
            "agenda": .array(ahead.filter { !$0.allDay && Calendar.current.isDate($0.start, inSameDayAs: now) }.prefix(6).map { event in
                ["title": .string(event.title), "start": .string(PhoneMind.stamp(event.start)), "end": .string(PhoneMind.stamp(event.end)),
                 "leaveBy": event.travelMinutes.map { .string(PhoneMind.stamp(event.start - Double($0) * 60 - Self.margin)) } ?? .null]
            }),
            "nextEvent": .string(ahead.first { !$0.allDay }.map { Self.next($0, now) } ?? ""),
            "nextReminder": .string(Self.next(open.filter { $0.due.map { $0 > now - 3600 } ?? true }, now)),
            "todos": .array(open.prefix(12).map { item in
                ["title": .string(item.title), "due": .string(item.due.map { Self.dayTime($0) } ?? ""), "dueShort": .string(item.due.map { Self.short($0, now) } ?? "")]
            }),
            "todoCount": .int(open.count),
        ]
        if let weather, let bars = weather.rainBars, bars.contains(where: { $0 != "0" }) { made["rain"] = ["at": .string(PhoneMind.stamp(weather.at)), "bars": .string(bars)] }
        if let answer = last["answer"] { (made["lastAnswer"], made["lastQuestion"], made["lastAt"]) = (answer, last["question"], last["at"]) }
        return .object(made)
    }

    static func date(_ text: String) -> Date? {
        (try? Date(text, strategy: .iso8601)) ?? (try? Date(text, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true)))
    }

    // MARK: Lines

    private static func written(_ date: Date, _ form: String) -> String {
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = form
        return format.string(from: date)
    }
    private static func clock(_ date: Date) -> String { written(date, "h:mm a") }
    private static func dayTime(_ date: Date) -> String { written(date, "EEE h:mm a") }

    private static func line(_ weather: Weather, _ now: Date) -> String {
        let minutes = { (date: Date) in max(1, Int((date.timeIntervalSince(now) / 60).rounded(.up))) }
        let degrees = "\(weather.temperature)\u{B0}\(weather.unit)"
        // Rain on the way matters more than the day's range, so it takes that place on the line.
        if let start = weather.rainStart, start > now, start.timeIntervalSince(now) <= 3600 { return "Pioggia tra \(minutes(start)) min \u{B7} \(degrees)" }
        if let start = weather.rainStart, start <= now, let end = weather.rainEnd, end > now { return "Smette di piovere tra \(minutes(end)) min \u{B7} \(degrees)" }
        var range = ""
        if let high = weather.high, let low = weather.low { range = " \u{B7} H \(high)\u{B0} L \(low)\u{B0}" }
        return degrees + (weather.condition.isEmpty ? "" : " " + weather.condition) + range
    }

    private static func next(_ event: Event, _ now: Date) -> String {
        if event.start <= now { return "Ora: \(event.title) fino alle \(clock(event.end))" }
        if let travel = event.travelMinutes {
            let leave = Int(((event.start.timeIntervalSince(now) - Double(travel) * 60 - margin) / 60).rounded(.up))
            if leave <= 0 { return "Parti ora \u{B7} \(event.title) alle \(clock(event.start))" }
            if leave <= 60 { return "Parti tra \(leave) min \u{B7} \(event.title)" }
        }
        return "Next: \(event.title) \u{B7} \(Calendar.current.isDate(event.start, inSameDayAs: now) ? clock(event.start) : dayTime(event.start))"
    }

    private static func next(_ open: [(title: String, due: Date?)], _ now: Date) -> String {
        guard let first = open.first else { return "" }
        return "Next: \(first.title)" + (first.due.map { " \u{B7} " + dayTime($0) } ?? "") + (open.count > 1 ? " (+\(open.count - 1))" : "")
    }

    /// When something is due, in a word or two.
    static func short(_ due: Date, _ now: Date) -> String {
        let late = Int((now.timeIntervalSince(due) / 60).rounded(.down))
        if late >= 1440 { return "overdue \(late / 1440)d" }
        if late >= 60 { return "overdue \(late / 60)h" }
        if late > 0 { return "overdue \(late)m" }
        let calendar = Calendar.current
        switch calendar.dateComponents([.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: due)).day ?? 0 {
        case 0: return clock(due)
        case 1: return "tmrw"
        case 2..<7: return written(due, "EEE")
        default: return written(due, "MMM d")
        }
    }
}
