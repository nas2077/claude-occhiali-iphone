import Foundation

/// What the glasses' compass keeps from one start to the next, as Lens holds a copy of it: the
/// glasses' own magnetism (the centre and radius of the fitted sphere, tenths of a microtesla)
/// and the way the head faces in the sensors' axes (thousandths), once the set-up has been done.
/// Whole numbers, as they travel.
struct CompassKept: Codable, Equatable, Sendable {
    var centre: [Int]
    var radius: Int
    var forward: [Int]?

    /// Whether these can be a calibration at all: the same limits the glasses check.
    var valid: Bool {
        guard centre.count == 3, centre.allSatisfy({ (-3000...3000).contains($0) }), (200...700).contains(radius) else { return false }
        guard let forward else { return true }
        guard forward.count == 3 else { return false }
        let length = forward.map { Double($0) / 1000 }.map { $0 * $0 }.reduce(0, +).squareRoot()
        return (0.9...1.1).contains(length)
    }

    /// The request that hands it to the glasses.
    var json: String {
        var parts = ["\"cx\":\(centre[0])", "\"cy\":\(centre[1])", "\"cz\":\(centre[2])", "\"cr\":\(radius)"]
        if let forward { parts += ["\"fx\":\(forward[0])", "\"fy\":\(forward[1])", "\"fz\":\(forward[2])"] }
        return "{" + parts.joined(separator: ",") + "}"
    }

    init(centre: [Int], radius: Int, forward: [Int]?) {
        self.centre = centre
        self.radius = radius
        self.forward = forward
    }

    /// From a link that puts a known calibration back without the set-up being done again:
    /// `lens://compass-restore?c=-55,-225,-5&r=508&f=-360,828,-429` (`c` and `r` in tenths of a
    /// microtesla, `f` in thousandths, all as the glasses' log gives them). `nil` for any
    /// other link, or numbers that cannot be a calibration.
    init?(link: URL) {
        guard link.scheme == "lens", link.host == "compass-restore",
              let items = URLComponents(url: link, resolvingAgainstBaseURL: false)?.queryItems else { return nil }
        func numbers(_ name: String, _ count: Int) -> [Int]? {
            guard let text = items.first(where: { $0.name == name })?.value else { return nil }
            let list = text.split(separator: ",", omittingEmptySubsequences: false).map { Int($0) }
            return list.count == count && !list.contains(nil) ? list.compactMap { $0 } : nil
        }
        guard let centre = numbers("c", 3), let radius = numbers("r", 1), let forward = numbers("f", 3) else { return nil }
        self.init(centre: centre, radius: radius[0], forward: forward)
        guard valid else { return nil }
    }

    /// The set-up's own error in degrees, if the link gives it (`&e=70`, tenths of a degree).
    static func error(link: URL) -> Double? {
        let items = URLComponents(url: link, resolvingAgainstBaseURL: false)?.queryItems
        guard let tenths = items?.first(where: { $0.name == "e" })?.value.flatMap({ Int($0) }), (0...1800).contains(tenths) else { return nil }
        return Double(tenths) / 10
    }

    /// The same calibration, give or take what rounding on the way there and back changes.
    func same(as other: CompassKept) -> Bool {
        func near(_ a: [Int], _ b: [Int]) -> Bool { a.count == b.count && zip(a, b).allSatisfy { abs($0 - $1) <= 2 } }
        guard near(centre, other.centre), abs(radius - other.radius) <= 2 else { return false }
        switch (forward, other.forward) {
        case (nil, nil): return true
        case let (mine?, theirs?): return near(mine, theirs)
        default: return false
        }
    }
}

/// A `lens://compass-restore` link. Any web page or message can hold one, so nothing is replaced
/// before the wearer has said so.
enum CompassLink: Equatable, Sendable {
    case calibration(CompassKept, error: Double?)
    /// The numbers are missing, or cannot be a calibration.
    case nonsense

    /// `nil` for any other link.
    init?(_ link: URL) {
        guard link.scheme?.lowercased() == "lens", link.host?.lowercased() == "compass-restore" else { return nil }
        let error = CompassKept.error(link: link)
        let saysError = URLComponents(url: link, resolvingAgainstBaseURL: false)?.queryItems?.contains { $0.name == "e" } ?? false
        guard let kept = CompassKept(link: link), error != nil || !saysError else {
            self = .nonsense
            return
        }
        self = .calibration(kept, error: error)
    }

    static let refused = "I numeri in questo link non possono essere una regolazione della bussola. Non è cambiato niente."

    /// What is asked before `new` takes the place of `held`.
    static func question(new: CompassKept, error: Double?, held: Bool, heldError: Double?) -> String {
        func tenths(_ value: Int) -> String { String(format: "%.1f", Double(value) / 10) }
        func about(_ error: Double?) -> String { error.map { String(format: ", errore circa %.0f\u{b0}", max(1, $0.rounded(.up))) } ?? "" }
        let now = held
            ? "La regolazione che app e occhiali hanno ora\(about(heldError)) viene sostituita."
            : "L'app non conosce nessuna regolazione. Se gli occhiali ne hanno una, viene sostituita."
        return now + " Dal link: centro \(new.centre.map(tenths).joined(separator: ", ")), campo \(tenths(new.radius)) \u{b5}T\(about(error))."
            + " Numeri sbagliati rendono sbagliata la bussola degli occhiali finché non la regoli di nuovo. Sostituiscila solo se sai da dove viene il link."
    }
}

/// Keeping the glasses and Lens in step about the compass, each time they meet.
enum CompassSync {
    /// What Lens holds.
    struct Held: Equatable, Sendable {
        var kept: CompassKept?
        /// How far magnetic north is from true north where the phone is, degrees; `nil`: not known.
        var declination: Double?
        /// The correction found by walking; `nil`: Lens has none of its own and takes the glasses'.
        var trim: Double?
        /// Lens's copy was put in by hand (the restore link) and is to replace whatever the
        /// glasses hold, once.
        var force = false
    }

    struct Plan: Equatable, Sendable {
        /// A calibration of the glasses' that Lens does not hold yet: to be kept.
        var keep: CompassKept?
        /// The glasses' trim, for a Lens that had none.
        var trim: Double?
        /// What to send the glasses, if anything.
        var send: String?
        /// Lens's copy is going back to glasses that had lost theirs.
        var restoring = false
    }

    /// `state`: how the glasses say the compass stands.
    static func plan(_ state: CompassSetup.State, held: Held) -> Plan {
        var plan = Plan()
        var parts: [String] = []
        if held.force, let mine = held.kept, mine.valid, state.phase == .idle {
            if state.kept.map({ !$0.same(as: mine) }) ?? true {
                parts.append(String(mine.json.dropFirst().dropLast()))
                plan.restoring = true
            }
        } else if let theirs = state.kept, theirs.forward != nil {
            // Set up on the glasses: theirs is the newer truth.
            if held.kept.map({ !$0.same(as: theirs) }) ?? true { plan.keep = theirs }
        } else if let mine = held.kept, mine.forward != nil, mine.valid, state.phase == .idle {
            // The glasses are not set up and Lens holds a set-up: it goes back.
            parts.append(String(mine.json.dropFirst().dropLast()))
            plan.restoring = true
        }
        if let declination = held.declination, abs(declination) <= 40,
           state.declination.map({ abs($0 - declination) > 1 }) ?? true {
            parts.append("\"decl\":\(Int((declination * 10).rounded()))")
        }
        if let trim = held.trim {
            if abs(trim - state.trim) >= 0.05, abs(trim) <= 15 { parts.append("\"trim\":\(Int((trim * 10).rounded()))") }
        } else {
            plan.trim = state.trim
        }
        if !parts.isEmpty { plan.send = "{" + parts.joined(separator: ",") + "}" }
        return plan
    }
}

/// The compass checked against the way the wearer walks.
///
/// Walking in a straight line, a person faces the way they go, near enough. The phone knows
/// that way (its course over the ground, from its satellite fixes, whichever way the phone
/// itself is held), and the glasses know which way the head faces. Each stretch of eight
/// seconds of steady walking gives one pair, a "walk". Twenty walks are taken after a set-up
/// and then the check stops. Only sums are kept: how many walks, and the difference between
/// heading and course, by the eighth of the compass walked towards. No places, no times.
///
/// Looking sideways is kept out three ways: the heading must hold still through the eight
/// seconds (a glance does not); a pair more than thirty degrees apart is not a walk at all
/// (talking to someone beside you, looking at a view); and nothing is corrected unless the
/// twenty walks agree with each other.
struct WalkCheck: Codable, Equatable, Sendable {
    /// One second of walking: when (seconds, any clock), the phone's speed (m/s), course and
    /// its accuracy (degrees), and the glasses' heading from true north.
    struct Sample: Equatable, Sendable {
        var time: Double
        var speed: Double
        var course: Double
        var courseAccuracy: Double
        var heading: Double
    }

    static let wanted = 20
    static let seconds = 8.0
    /// Walking pace: faster is a run, a bicycle or a car.
    static let speeds = 1.0...2.7
    static let courseWithin = 5.0
    static let headingWithin = 8.0
    static let courseAccuracyAtMost = 30.0
    /// Further apart than this the wearer was not looking where they went.
    static let sideways = 30.0
    /// A new walk no sooner than this after the last, so one long street is not all twenty.
    static let apart = 20.0
    /// The walks agree if they scatter no more than this (degrees, standard deviation),
    static let agree = 6.0
    /// and a correction is at most this, and not made at all under two degrees.
    static let trimAtMost = 15.0

    /// By eighth of the compass walked towards (0: north, 1: north-east ...): walks, and the
    /// sum and sum of squares of heading minus course.
    private(set) var counts = [Int](repeating: 0, count: 8)
    private(set) var sums = [Double](repeating: 0, count: 8)
    private(set) var squares = [Double](repeating: 0, count: 8)
    private var lastWalk: Double?
    private var window: [Sample] = []

    private enum CodingKeys: String, CodingKey { case counts, sums, squares }

    var walks: Int { counts.reduce(0, +) }
    var done: Bool { walks >= Self.wanted }

    /// The glasses' heading minus the way walked, over all walks; `nil` before the first.
    var mean: Double? { walks == 0 ? nil : sums.reduce(0, +) / Double(walks) }

    var spread: Double? {
        guard walks >= 2, let mean else { return nil }
        return max(0, squares.reduce(0, +) / Double(walks) - mean * mean).squareRoot()
    }

    /// Once the twenty are in and agree: how much to turn the glasses' heading by. `nil` if
    /// they are not in, do not agree, or are right as they are.
    var correction: Double? {
        guard done, let mean, let spread, spread <= Self.agree, abs(mean) >= 2 else { return nil }
        return max(-Self.trimAtMost, min(Self.trimAtMost, -mean))
    }

    static func wrap(_ degrees: Double) -> Double {
        let wrapped = degrees.truncatingRemainder(dividingBy: 360)
        return wrapped > 180 ? wrapped - 360 : (wrapped < -180 ? wrapped + 360 : wrapped)
    }

    /// The middle of some directions, and how far the furthest of them is from it.
    static func middle(_ degrees: [Double]) -> (mean: Double, furthest: Double) {
        let east = degrees.map { sin($0 * .pi / 180) }.reduce(0, +)
        let north = degrees.map { cos($0 * .pi / 180) }.reduce(0, +)
        let mean = atan2(east, north) * 180 / .pi
        return (mean, degrees.map { abs(wrap($0 - mean)) }.max() ?? 0)
    }

    /// One more second. Returns the difference when this second completed a walk.
    @discardableResult
    mutating func feed(_ sample: Sample) -> Double? {
        guard !done else { return nil }
        // Anything that is not steady walking starts the eight seconds again.
        guard Self.speeds.contains(sample.speed), (0...Self.courseAccuracyAtMost).contains(sample.courseAccuracy),
              sample.course >= 0, window.last.map({ sample.time - $0.time <= 2.5 && sample.time > $0.time }) ?? true else {
            window = []
            return nil
        }
        window.append(sample)
        window.removeAll { sample.time - $0.time > Self.seconds }
        guard let first = window.first, sample.time - first.time >= Self.seconds - 1, window.count >= 6,
              lastWalk.map({ sample.time - $0 >= Self.apart || sample.time < $0 }) ?? true else { return nil }
        let course = Self.middle(window.map(\.course)), heading = Self.middle(window.map(\.heading))
        guard course.furthest <= Self.courseWithin, heading.furthest <= Self.headingWithin else { return nil }
        let difference = Self.wrap(heading.mean - course.mean)
        // Looking aside the whole time: not a walk, and the next try starts afresh.
        window = []
        guard abs(difference) <= Self.sideways else { return nil }
        let eighth = Int(((course.mean + 360).truncatingRemainder(dividingBy: 360) / 45).rounded()) % 8
        counts[eighth] += 1
        sums[eighth] += difference
        squares[eighth] += difference * difference
        lastWalk = sample.time
        return difference
    }

    /// For Maintenance: "Checked while walking: off by about 4° (12 walks)".
    var words: String {
        guard let mean else { return "Non ancora controllata camminando." }
        let walked = "\(walks) \(walks == 1 ? "camminata" : "camminate")"
        return String(format: "Controllata camminando: scarto di circa %.0f° (%@)", abs(mean).rounded(), walked)
    }

    /// For the journal: the sums only. "walks 20, mean -3.1, spread 2.4; N 4: -2.8, E 6: -3.5 ..."
    var summary: String {
        let names = ["N", "NE", "E", "SE", "S", "SO", "W", "NO"]
        let each = (0..<8).filter { counts[$0] > 0 }.map { at -> String in
            let mean = sums[at] / Double(counts[at])
            let spread = max(0, squares[at] / Double(counts[at]) - mean * mean).squareRoot()
            return String(format: "%@ %d: %.1f ±%.1f", names[at], counts[at], mean, spread)
        }
        return String(format: "walks %d, mean %.1f, spread %.1f; ", walks, mean ?? 0, spread ?? 0) + each.joined(separator: ", ")
    }
}
