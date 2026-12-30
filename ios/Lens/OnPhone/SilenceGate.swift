import Foundation

/// Lets through only stretches with speech in them, so that nothing is recognised, and next to no
/// battery used, while nobody speaks. Someone is speaking when it is louder than the room has been,
/// by the same measure as `LiveMicrophone`.
struct SilenceGate {
    static let rate = 16_000
    /// The room's level is followed at this pace: 40 ms.
    static let step = 640

    enum Passed: Equatable {
        case nothing
        /// Speech began. The sound starts a moment before it, `at` samples since the start.
        case open([Int16], at: Int)
        case sound([Int16])
        /// The last of it: it has been quiet for long enough.
        case close([Int16])
    }

    /// How long before and after speech is let through.
    var before = Int(0.4 * 16_000)
    var after = Int(0.9 * 16_000)
    /// This many loud steps in a row are speech. One alone is a click.
    var least = 2

    /// Samples taken in so far.
    private(set) var position = 0
    private(set) var isOpen = false
    private var room: Float?
    private var kept: [Int16] = []
    private var loud = 0
    private var still = 0

    mutating func take(_ chunk: [Int16]) -> Passed {
        guard !chunk.isEmpty else { return .nothing }
        let level = Self.level(chunk)
        let floor = min(level, (room ?? level) + 0.02)
        room = floor
        let speaking = level > max(floor + LiveMeasure.aboveRoom, LiveMeasure.faintest)
        position += chunk.count
        guard isOpen else {
            keep(chunk)
            loud = speaking ? loud + 1 : 0
            guard loud >= least else { return .nothing }
            isOpen = true
            still = 0
            defer { kept = [] }
            return .open(kept, at: position - kept.count)
        }
        still = speaking ? 0 : still + chunk.count
        return still >= after ? shut(chunk) : .sound(chunk)
    }

    /// Time in which nothing was recorded. It says nothing about how loud the room is.
    mutating func quiet(_ count: Int) -> Passed {
        guard count > 0 else { return .nothing }
        position += count
        guard isOpen else {
            loud = 0
            keep([Int16](repeating: 0, count: min(count, before)))
            return .nothing
        }
        let rest = max(after - still, 0)
        still += count
        let zeros = [Int16](repeating: 0, count: min(count, rest))
        return still >= after ? shut(zeros) : .sound(zeros)
    }

    /// Ends what is open, whatever is being said.
    mutating func end() -> Passed { isOpen ? shut([]) : .nothing }

    private mutating func shut(_ last: [Int16]) -> Passed {
        isOpen = false
        loud = 0
        kept = []
        return .close(last)
    }

    private mutating func keep(_ chunk: [Int16]) {
        kept += chunk
        if kept.count > before { kept.removeFirst(kept.count - before) }
    }

    static func level(_ chunk: [Int16]) -> Float {
        var sum = 0.0
        for sample in chunk { sum += Double(sample) * Double(sample) }
        return Float(10 * log10(max(sum / Double(max(chunk.count, 1)), 1) / (32768.0 * 32768.0)))
    }
}

/// The two figures of `LiveMicrophone` (`aboveRoom`, `faintest`), written again because the tests are
/// built without it. Change them together.
private enum LiveMeasure {
    static let aboveRoom: Float = 9
    static let faintest: Float = -62
}
