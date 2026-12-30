import Foundation

/// What the driving screen on the glasses is given. `text` empty means no route is running.
/// The other half of this is `FIELD_NAV*` in `io-local-bt/src/dashboard_wire.rs`.
struct NavFrame: Sendable, Equatable {
    var text = ""
    var pose = ""
    var route = ""
    var roads: [String] = []

    static let off = NavFrame()
}

/// Turning positions on the earth into the small map the glasses draw: 5 m steps east and north
/// of an anchor, 0...255 with the anchor at 128, so the map reaches 640 m each way.
enum NavMap {
    struct Place: Sendable, Equatable {
        var lat: Double
        var lon: Double
    }

    static let step = 5.0
    static let reach = 640.0

    /// Metres east and north of `anchor`. Flat-earth maths, which is exact enough over a kilometre.
    static func metres(_ place: Place, from anchor: Place) -> (east: Double, north: Double) {
        let north = (place.lat - anchor.lat) * 111_320
        let east = (place.lon - anchor.lon) * 111_320 * cos(anchor.lat * .pi / 180)
        return (east, north)
    }

    static func distance(_ a: Place, _ b: Place) -> Double {
        let d = metres(a, from: b)
        return (d.east * d.east + d.north * d.north).squareRoot()
    }

    /// Compass bearing from `a` to `b` in degrees.
    static func bearing(_ a: Place, _ b: Place) -> Double {
        let d = metres(b, from: a)
        let degrees = atan2(d.east, d.north) * 180 / .pi
        return degrees < 0 ? degrees + 360 : degrees
    }

    /// One map coordinate, or nil when it is off the map.
    static func unit(_ metres: Double) -> UInt8? {
        let value = (metres / step).rounded() + 128
        return (0...255).contains(value) ? UInt8(value) : nil
    }

    private static func hex(_ east: Double, _ north: Double) -> String? {
        guard let x = unit(east), let y = unit(north) else { return nil }
        return String(format: "%02x%02x", x, y)
    }

    static func pose(_ place: Place, heading: Double, anchor: Place) -> String {
        let d = metres(place, from: anchor)
        let radians = heading * .pi / 180
        let signed = { (value: Double) in UInt8(bitPattern: Int8((value * 127).rounded())) }
        return (hex(d.east, d.north) ?? "8080") + String(format: "%02x%02x", signed(cos(radians)), signed(sin(radians)))
    }

    /// The route from `from` on, for as long as it stays on the map, thinned to at most `limit` points.
    static func route(_ points: [Place], from: Int, anchor: Place, limit: Int = 64) -> String {
        var kept: [String] = []
        var last: Place?
        for point in points.dropFirst(max(0, from)) {
            if let last, distance(last, point) < 2 * step { continue }
            let d = metres(point, from: anchor)
            guard let text = hex(d.east, d.north) else { break }
            kept.append(text)
            last = point
            if kept.count == limit { break }
        }
        return kept.joined()
    }

    /// One road as the desktop gives it (metres east and north of `centre`), moved onto the map
    /// around `anchor`. Points off the map end the road there. Nil when fewer than two points are left.
    static func road(kind: Int, metres points: [[Int]], centre: Place, anchor: Place, limit: Int = 32) -> String? {
        let shift = metres(centre, from: anchor)
        var kept: [String] = []
        for point in points where point.count == 2 {
            guard let text = hex(Double(point[0]) + shift.east, Double(point[1]) + shift.north) else {
                if kept.count >= 2 { break }
                kept.removeAll()
                continue
            }
            if kept.last != text { kept.append(text) }
            if kept.count == limit { break }
        }
        return kept.count >= 2 ? "\(min(3, max(0, kind)))" + kept.joined() : nil
    }

    /// "670 ft" or "1.2 mi"; "200 m" or "1.9 km".
    static func length(_ metres: Double, imperial: Bool) -> String {
        if imperial {
            let feet = metres * 3.28084
            if feet < 1000 { return "\(max(10, Int((feet / 10).rounded()) * 10)) ft" }
            let miles = metres / 1609.344
            return miles < 10 ? String(format: "%.1f mi", miles) : "\(Int(miles.rounded())) mi"
        }
        if metres < 1000 { return "\(max(10, Int((metres / 10).rounded()) * 10)) m" }
        let km = metres / 1000
        return km < 10 ? String(format: "%.1f km", km) : "\(Int(km.rounded())) km"
    }

    /// Which arrow to draw, read from the words of Apple's instruction.
    static func turn(_ instruction: String) -> String {
        let words = instruction.lowercased()
        // Il telefono è in italiano; le parole inglesi restano per chi lo tiene in inglese.
        let has = { (any: [String]) in any.contains { words.contains($0) } }
        if has(["roundabout", "rotary", "rotonda", "rotatoria"]) { return "roundabout" }
        if has(["u-turn", "inversione"]) { return "uturn" }
        if has(["destination", "arrive", "destinazione", "arrivo", "arrivat"]) { return "arrive" }
        // Vale la prima delle due: «svolta a destra in via della Sinistra» gira a destra.
        let whole = words.split { !$0.isLetter }
        for word in whole {
            if word == "left" || word == "sinistra" { return "left" }
            if word == "right" || word == "destra" { return "right" }
        }
        return "straight"
    }

    /// The words beside the map. `then` is the instruction after this one, if any. `walking`:
    /// only on foot, the bearing of the way to go, degrees from true north; the glasses set it
    /// against the way the head faces and turn their arrow to it. It is a seventh part, which
    /// glasses that do not know it leave unread; the instruction gives up four bytes for it so
    /// that the whole still fits the 240 the glasses keep.
    static func text(
        toTurn: Double, instruction: String, remaining: Double, seconds: Double, arrival: String,
        then: String, destination: String, imperial: Bool, walking: Double? = nil
    ) -> String {
        let minutes = max(1, Int((seconds / 60).rounded()))
        let totals = "\(length(remaining, imperial: imperial)) - \(minutes) min - arrivo \(arrival)"
        var next = then
        for start in ["turn ", "svolta ", "gira "] where next.lowercased().hasPrefix(start) { next = String(next.dropFirst(start.count)) }
        var parts = [
            (length(toTurn, imperial: imperial), 12), (instruction, walking == nil ? 96 : 92), (totals, 40), (next, 48),
            (destination.isEmpty ? "" : "verso " + destination, 28), (turn(instruction), 10),
        ]
        if let walking, walking.isFinite {
            parts.append(("\((Int(walking.rounded()) % 360 + 360) % 360)", 3))
        }
        return parts.map { GlassesWire.text($0.0, bytes: $0.1) }.joined(separator: GlassesWire.separator)
    }

    /// Telling walking from riding, from the phone's speed alone. On foot until a speed no
    /// walker reaches is seen; after that, in a vehicle until three minutes have passed without
    /// one (a car stands at lights, a walker does not do 20 km/h).
    struct OnFoot: Equatable, Sendable {
        static let vehicle = 6.0
        static let walker = 2.7
        static let calm = 180.0
        private var rodeAt: Double?

        /// `speed` in m/s (below zero: not known), `time` in seconds on any clock.
        mutating func walking(speed: Double, time: Double) -> Bool {
            if speed >= Self.vehicle { rodeAt = time }
            if let rodeAt, time - rodeAt < Self.calm, time >= rodeAt { return false }
            return speed < Self.walker
        }
    }

    /// The bearing to walk: towards the route `ahead` metres on from the nearest place on it,
    /// so that a walker beside the route is led back to it and a corner is shown a little
    /// early. `path` and `along` as the navigator keeps them (the route, and the distance
    /// along it to each point). Close to that point the route's own direction there is used.
    static func walkBearing(from here: Place, path: [Place], along: [Double], at: Double, routeBearing: Double, ahead: Double = 20) -> Double {
        guard path.count >= 2, path.count == along.count else { return routeBearing }
        let wanted = min(at + ahead, along[along.count - 1])
        guard let next = along.firstIndex(where: { $0 >= wanted }), next > 0 else { return routeBearing }
        let a = path[next - 1], b = path[next]
        let span = along[next] - along[next - 1]
        let t = span > 0 ? (wanted - along[next - 1]) / span : 0
        let target = Place(lat: a.lat + (b.lat - a.lat) * t, lon: a.lon + (b.lon - a.lon) * t)
        return distance(here, target) < 8 ? routeBearing : bearing(here, target)
    }
}
