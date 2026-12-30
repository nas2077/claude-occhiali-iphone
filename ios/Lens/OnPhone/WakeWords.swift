import Foundation

/// "Hey Claude, ..." found in a line of what was heard, by the rule the relay follows too (`BrainRules`: `wake`, `checkPhrase`).
/// Speech recognition writes the name several ways, so near-misses count. A question cut in two by the end of a piece
/// of sound is finished from the start of the next piece.
enum WakeWords {
    static let usual = "Hey Claude"

    /// What an earlier piece left unfinished.
    struct Waiting: Equatable, Sendable {
        var said: String
        var at: Date
    }

    struct Heard: Equatable, Sendable {
        /// What to answer; empty for nothing.
        var question = ""
        var waiting: Waiting?
    }

    enum Checked: Equatable, Sendable {
        case phrase(String)
        case refused(String)
    }

    /// `text` is one piece as transcribed, `waiting` what the piece before left unfinished, and `phrase`
    /// what calls it, as `check` gave it.
    static func wake(_ text: String, waiting: Waiting? = nil, now: Date = Date(), phrase: String = usual) -> Heard {
        let before: JSONValue = waiting.map { ["said": .string($0.said), "at": .time($0.at)] } ?? .null
        let made = BrainRules.shared("wake", .string(text), before, .time(now), .string(phrase))
        return Heard(question: made["question"]?.string ?? "", waiting: made["waiting"]?["said"]?.string.map { Waiting(said: $0, at: now) })
    }

    /// The phrase to use, tidied, or why it cannot be.
    static func check(_ given: String) -> Checked {
        let made = BrainRules.shared("checkPhrase", .string(given))
        if let phrase = made["phrase"]?.string { return .phrase(phrase) }
        return .refused(made["reason"]?.string ?? "Questa frase non si può usare.")
    }
}
