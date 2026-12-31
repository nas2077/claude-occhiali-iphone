import Foundation

/// Names and limits of what Lens sends to the dashboard on the glasses, and what the glasses send back.
/// The other half of this is `io-local-bt/src/dashboard_wire.rs` and `io-local-app-dashboard/src/board.rs`.
enum GlassesWire {
    /// The glasses refuse a value longer than this.
    static let maxValueBytes = 384
    static let separator = "\u{1F}"

    enum Field: String, Sendable, CaseIterable {
        case nextEvent, weather, nextReminder, agents, heard, lastQuestion, lastAnswer
        case draft, status, voice, translation, quickReplies, mode, tally, highlight
        case nav, navPose, navRoute, agenda, rain, sun, place
        /// One new line for the Live page (see `live(seq:kind:seconds:words:)`). The glasses add it
        /// to the lines they keep; they are never sent the whole page.
        case live
        /// Until when the phone keeps and sends nothing it hears (see `pause(until:)`), or empty.
        case pause
        /// The timers running on this phone (see `timers(_:now:)`), or empty.
        case timers
        /// Chi risponde, per il suo logo: `chatgpt` o `claude`.
        case ia
        /// I testi da leggere (`ElencoTesti`); i posti dove andare e con che mezzo (`Posti`).
        case testi = "texts"
        case navPlaces, navMezzo

        /// Fields added after the first firmware with a dashboard. Glasses that do not know one
        /// yet refuse it, and that is not an error.
        var isExtra: Bool {
            switch self {
            case .agenda, .rain, .sun, .place, .live, .pause, .timers, .ia, .testi, .navPlaces, .navMezzo: true
            default: false
            }
        }

        /// How many bytes the glasses keep.
        var capacity: Int {
            switch self {
            case .nextEvent, .weather, .nextReminder, .lastQuestion: 128
            case .agents: 160
            case .heard, .lastAnswer, .draft, .translation, .highlight: 240
            case .status: 96
            case .voice: 16
            case .quickReplies: 124
            case .mode: 48
            case .tally: 64
            case .nav: 240
            case .navPose, .sun, .pause: 8
            case .agenda: 256
            case .rain: 24
            case .place: 32
            case .navRoute: 256
            case .live: liveBytes + 16
            case .timers: timersBytes
            case .ia: 40
            case .testi: 240
            case .navPlaces: 256
            case .navMezzo: 8
            }
        }
    }

    enum List: String, Sendable {
        case todo, meeting, agent, agentOutput, navRoad, notifyApp
        var capacity: Int {
            switch self {
            case .notifyApp: 24
            case .todo: 12
            case .meeting: 8
            // Glasses on older firmware keep the first eight and ignore the rest.
            case .agent: 16
            case .agentOutput, .navRoad: 60
            }
        }
    }

    /// What a line on the glasses' Live page is: something heard, an answer or fact that came up by
    /// itself, a task someone took on, or something to remember.
    /// `more` is the rest of the card, task or reminder in the line before, which was too long for
    /// one line. Glasses that do not know it show it as one more card under the first.
    enum LiveKind: String, Sendable { case heard = "h", card = "c", task = "t", reminder = "r", more = "+" }
    enum Voice: String, Sendable { case idle, listening, thinking, translating }

    /// The end of a pause as the glasses take it: the minute after midnight on this phone's
    /// clock, which theirs follows, so they count it down without being told again. Empty when
    /// nothing is paused. The longest they believe is twelve hours.
    static func pause(until: Date?, now: Date = Date(), calendar: Calendar = .current) -> String {
        guard let until, until > now else { return "" }
        let parts = calendar.dateComponents([.hour, .minute], from: until)
        return String((parts.hour ?? 0) * 60 + (parts.minute ?? 0))
    }

    /// A timer as the glasses are told of it: when it ends, and what it is for.
    struct Timer: Sendable, Equatable {
        let end: Date
        let label: String
    }

    /// The most timers the glasses count down, and the most bytes they take all of them in.
    static let maxTimers = 3
    static let timersBytes = 48

    /// The running timers as the glasses take them: this phone's time of day in seconds, then
    /// for each timer the time of day in seconds at which it ends, a space and what it is for.
    /// They take the difference as what is left and count it down by their own clock, so theirs
    /// need not agree with this one, and they are not told again as it runs. The soonest three
    /// are sent; one that is over, or a day or more off, is left out. Empty when none is running.
    static func timers(_ running: [Timer], now: Date = Date(), calendar: Calendar = .current) -> String {
        let whole = { (date: Date) in Int(date.timeIntervalSince1970.rounded(.down)) }
        let second = { (date: Date) -> Int in
            let parts = calendar.dateComponents([.hour, .minute, .second], from: date)
            return (parts.hour ?? 0) * 3600 + (parts.minute ?? 0) * 60 + (parts.second ?? 0)
        }
        let sent = running.filter { (1..<86_400).contains(whole($0.end) - whole(now)) }
            .sorted { $0.end < $1.end }.prefix(maxTimers)
        guard !sent.isEmpty else { return "" }
        // What is left of the bytes after the times, shared between the labels.
        let room = min(16, (timersBytes - 5 - sent.count * 7) / sent.count)
        let rows = sent.map { timer -> String in
            var label = ""
            for character in text(timer.label, bytes: 64) {
                if label.utf8.count + String(character).utf8.count > room { break }
                label.append(character)
            }
            // By the difference, not the clock's own reading: an hour that the clocks skip or
            // repeat that night must not lengthen or shorten the timer.
            let end = (second(now) + whole(timer.end) - whole(now)) % 86_400
            return "\(end) \(label.trimmingCharacters(in: .whitespaces))"
        }
        return ([String(second(now))] + rows).joined(separator: separator)
    }

    /// The answers to an agent that is waiting, by the number each has on the wire.
    static let answers = ["yes", "continue", "no", "stop"]
    /// The most bytes of what an agent is waiting on that the glasses keep.
    static let needsBytes = 240
    /// The row name of what an agent is waiting on. Glasses that do not know it refuse it.
    static let agentNeeds = "agentNeeds"

    /// What an agent is waiting on, as the glasses take it: a number 0-63 that comes back with the
    /// answer, the answers that can be given, and the command or question itself.
    static func needs(tag: Int, options: [String], words: String) -> String {
        let known = answers.filter { options.contains($0) }
        return ["\(tag % 64)", known.joined(separator: ","), text(words, bytes: needsBytes)].joined(separator: separator)
    }

    /// The most bytes of words in one line of the Live page. The glasses cut anything longer.
    static let liveBytes = 120
    /// The most bytes of one card, task or reminder: what the glasses' banner shows whole, on five
    /// lines at most. A longer one ends in "...".
    static let cardBytes = 180

    /// One line for the Live page as the glasses take it: a number 0-255 that goes up by one a
    /// line, so a repeat can be told and ignored, what kind of line it is, this phone's time of day
    /// in seconds, which is what rewinding steps through, and the words.
    static func live(seq: Int, kind: LiveKind, seconds: Int, words: String) -> String {
        ["\(seq % 256)", kind.rawValue, "\(seconds)", words].joined(separator: separator)
    }

    /// Words for the Live page, made plain and cut to what a line holds. Anything longer goes on
    /// in further lines, broken between words: something heard so that rewinding loses none of
    /// it, and a card (up to `cardBytes`, then it ends in "...") so that the glasses can show all
    /// of it. The lines after a card's first are sent as `more` (see `liveKind`).
    static func liveLines(_ raw: String, kind: LiveKind) -> [String] {
        // Something heard is never cut, however long a breath it was said in: only made plain.
        let whole = text(raw, bytes: kind == .heard ? Int.max : cardBytes)
        var lines: [String] = []
        var current = ""
        for word in whole.split(separator: " ") {
            if current.isEmpty {
                current = String(word)
            } else if current.utf8.count + 1 + word.utf8.count <= liveBytes {
                current += " " + word
            } else {
                lines.append(current)
                current = String(word)
            }
        }
        if !current.isEmpty { lines.append(current) }
        return lines.map { text($0, bytes: liveBytes) }
    }

    /// The kind that line `index` of `liveLines` is sent as: after the first, a card, task or
    /// reminder goes on as `more`, which the glasses join to the line before. Something heard
    /// stays `heard` line after line.
    static func liveKind(_ kind: LiveKind, line index: Int) -> LiveKind {
        index == 0 || kind == .heard ? kind : .more
    }

    struct Action: Sendable, Equatable {
        enum Kind: String, Sendable {
            case refresh, todoDone, agentOpen, agentReply, listen, stopListening, sendDraft, discardDraft, translate
            /// `pause`: keep nothing heard for `arg` minutes, or with 0 listen again. `approve`: answer what
            /// agent `index` is waiting on; `arg` is its number times four plus the answer's (see `answers`).
            case pause, approve
            /// Il teleprompter e il navigatore: vanno a chi li tiene sul telefono (vedi `DashboardActionKind` nel firmware).
            case testo, mappa
        }
        let kind: Kind
        let index: Int
        let rev: Int
        let arg: Int
    }

    static func action(from envelope: RNLink.Envelope) -> Action? {
        guard envelope.kind == 7, let name = envelope.json["action"]?.string, let kind = Action.Kind(rawValue: name),
              let index = envelope.json["index"]?.int, let rev = envelope.json["rev"]?.int, let arg = envelope.json["arg"]?.int
        else { return nil }
        return Action(kind: kind, index: index, rev: rev, arg: arg)
    }

    /// Text the way the glasses can show it: one line of spaces, plain punctuation, and no longer than
    /// Terminal output as lines the glasses can show: plain ASCII, at most `width` characters each,
    /// broken at a space where there is one, and only the last `keep` of them.
    static func lines(_ raw: String, width: Int = 58, keep: Int = 60) -> [String] {
        var out: [String] = []
        for line in raw.split(separator: "\n", omittingEmptySubsequences: false) {
            var rest = String(String.UnicodeScalarView(line.unicodeScalars.map { scalar in
                scalar == "\t" ? " " : (scalar.value >= 0x20 && scalar.value < 0x7F ? scalar : "?")
            }))
            while rest.last == " " { rest.removeLast() }
            if rest.allSatisfy({ $0 == "?" || $0 == " " }) { continue }
            while rest.count > width {
                let head = rest.prefix(width)
                let cut = head.lastIndex(of: " ").map { head.distance(from: head.startIndex, to: $0) } ?? 0
                let take = cut > width / 2 ? cut : width
                out.append(String(rest.prefix(take)))
                rest = String(rest.dropFirst(take).drop { $0 == " " })
            }
            out.append(rest)
        }
        return Array(out.suffix(keep))
    }

    /// An ISO 8601 time as minutes after midnight on this phone's clock, which the glasses' clock follows.
    static func minute(_ iso: String, calendar: Calendar = .current) -> Int? {
        guard let date = ISO8601DateFormatter().date(from: iso) ?? fractional.date(from: iso) else { return nil }
        let parts = calendar.dateComponents([.hour, .minute], from: date)
        return (parts.hour ?? 0) * 60 + (parts.minute ?? 0)
    }

    private static var fractional: ISO8601DateFormatter {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return formatter
    }

    /// Today's timed entries as the glasses take them: `start end leave title` a line, the times
    /// in minutes after midnight and `leave` a `-` when there is no drive. At most six.
    static func agenda(_ entries: [GlanceFeed.Entry], calendar: Calendar = .current) -> String {
        entries.prefix(6).compactMap { entry -> String? in
            guard let start = minute(entry.start, calendar: calendar), var end = minute(entry.end, calendar: calendar) else { return nil }
            // One that runs past midnight ends, for today, at the end of the day.
            if end < start { end = 1439 }
            let leave = entry.leaveBy.flatMap { minute($0, calendar: calendar) }.map(String.init) ?? "-"
            let title = text(entry.title, bytes: 26).replacingOccurrences(of: "\n", with: " ")
            return title.isEmpty ? nil : "\(start) \(end) \(leave) \(title)"
        }.joined(separator: "\n")
    }

    /// `bytes` in UTF-8, cut between characters and ending in "..." when something was cut.
    /// The weather line. Its two halves are parted by " \u{b7} ", which the glasses split it at,
    /// so that one mark is kept where `text` would turn it into a dash.
    static func weather(_ raw: String) -> String {
        raw.components(separatedBy: " \u{b7} ").map { text($0, bytes: Field.weather.capacity) }
            .joined(separator: " \u{b7} ").trimmingCharacters(in: .whitespaces)
    }

    static func text(_ raw: String, bytes: Int) -> String {
        var folded = ""
        for scalar in raw.unicodeScalars {
            switch scalar {
            case "\u{2018}", "\u{2019}", "\u{201A}", "\u{2032}": folded += "'"
            case "\u{201C}", "\u{201D}", "\u{201E}", "\u{2033}": folded += "\""
            case "\u{2010}"..."\u{2015}", "\u{2212}", "\u{00B7}", "\u{2022}": folded += "-"
            case "\u{2026}": folded += "..."
            case "\u{00A0}", "\u{2000}"..."\u{200A}", "\u{202F}", "\n", "\r", "\t": folded += " "
            case "\u{1F}", "\u{0}"..."\u{1E}", "\u{7F}", "\u{200B}"..."\u{200F}", "\u{FE0F}": break
            // Plain and accented Latin letters are all the glasses' font draws; a music note, an
            // emoji or another script would show as an empty square, so it is left out.
            case "\u{20}"..."\u{7E}", "\u{A1}"..."\u{17F}", "\u{20AC}": folded.unicodeScalars.append(scalar)
            default: break
            }
        }
        let words = folded.split(separator: " ", omittingEmptySubsequences: true).joined(separator: " ")
        guard words.utf8.count > bytes else { return words }
        var cut = ""
        for character in words {
            if cut.utf8.count + String(character).utf8.count > bytes - 3 { break }
            cut.append(character)
        }
        return cut.trimmingCharacters(in: .whitespaces) + "..."
    }
}
