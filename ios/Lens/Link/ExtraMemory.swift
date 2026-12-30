import Foundation

/// The trial of the glasses' extra memory, from Maintenance (diagnostics kind 38,
/// `extra_memory.rs` in the firmware): five steps, each made once when its button is pressed and never by
/// itself. The glasses decide whether a step may be made and say why when it may not; Lens
/// keeps nothing. What they find is in their own log, as lines that begin `[XMEM]`.
enum ExtraMemory {
    /// The kind of this request on the diagnostics business.
    static let kind = 38

    enum Step: Int, CaseIterable, Sendable {
        case read = 1, hold, words, all, retain

        var title: String {
            switch self {
            case .read: "1 Read the clock and memory values"
            case .hold: "2 Keep the memory's clock on"
            case .words: "3 Try six words"
            case .all: "4 Test all 64 MB"
            case .retain: "5 Does the memory keep its contents with the clock off?"
            }
        }

        var explained: String {
            switch self {
            case .read: "Only reads: the display shows a message, and then the glasses wait up to half a minute for it to stand still."
            case .hold: "Nothing touches the memory yet; leave it on for ten minutes to see what it costs the batteries."
            case .words: "This is the first real touch of the memory. If the glasses stop responding, hold the crown for 10 seconds."
            case .retain: "Writes a pattern to 1 MB, lets the clock go for the time chosen, then reads it back. Meanwhile use the glasses, fold them or close Lens as you like: they count only the time the clock is off, and keep the result until they restart. Choose Until I ask to leave it for a night, folded. 30 seconds is weak proof. If the glasses stop responding, hold the crown for 10 seconds."
            case .all: "Takes a few minutes with the glasses open beside the phone. If they stop responding, hold the crown for 10 seconds."
            }
        }
    }

    /// How long step 5 leaves the clock off, by the number the glasses know it by.
    enum OffTime: Int, CaseIterable, Sendable {
        case halfMinute = 5, tenMinutes, hour, untilAsked

        var title: String {
            switch self {
            case .halfMinute: "30 s"
            case .tenMinutes: "10 min"
            case .hour: "1 h"
            case .untilAsked: "Until I ask"
            }
        }
    }

    /// The number that has step 5's pattern read back now.
    private static let checkNumber = 9

    enum Outcome: Int, Sendable {
        case notMade, going, passed, failed, stopped
    }

    struct State: Sendable, Equatable {
        /// How each of the five steps stands, since the glasses started.
        let outcomes: [Outcome]
        /// The memory's clock is kept on.
        let held: Bool
        /// Step 4: how far it is, the size found, and KB a second written and read.
        let percent: Int
        let kilobytes: Int
        let wrote: Int
        let read: Int
        /// Why the step that did not pass did not, and the address of a wrong word.
        let why: String?
        let address: String?
        /// Step 5: the pattern lies there now; the seconds the clock was off, so far, and asked for (0:
        /// until asked); the words of 262,144 and the bits that changed; why it did not come to an end.
        let waiting: Bool
        let offSeconds: Int
        let wantSeconds: Int
        let changed: Int
        let flipped: Int
        let retainWhy: String?
        /// Why what was just asked for is refused.
        let refused: String?

        func outcome(_ step: Step) -> Outcome { outcomes[step.rawValue - 1] }
        var running: Step? { Step.allCases.first { outcome($0) == .going } }
    }

    /// Read an answer. `nil` if it is not one.
    static func state(json: Data) -> State? {
        guard let object = try? JSONSerialization.jsonObject(with: json) as? [String: Any], (object["ok"] as? Int) == 1,
              let numbers = object["st"] as? [Int], numbers.count == Step.allCases.count - 1, let held = object["hold"] as? Int else { return nil }
        // Step 5 comes by itself, and only from firmware that has it, once it has been asked for.
        let outcomes = (numbers + [object["r5"] as? Int ?? 0]).compactMap(Outcome.init)
        guard outcomes.count == Step.allCases.count else { return nil }
        let number = { (name: String) in object[name] as? Int ?? 0 }
        return State(
            outcomes: outcomes, held: held == 1, percent: number("pct"), kilobytes: number("kib"), wrote: number("wr"), read: number("rd"),
            why: object["why"] as? String, address: object["at"] as? String, waiting: number("lies") == 1, offSeconds: number("off"), wantSeconds: number("want"),
            changed: number("chg"), flipped: number("flip"), retainWhy: object["w5"] as? String, refused: object["no"] as? String)
    }

    /// Ask how things stand (`{}`), or for something. Glasses without the trial do not answer.
    static func ask(_ session: GlassesSession, _ json: String = "{}", patience: Duration = .seconds(4), kind: Int = kind) async throws -> State {
        let got = try await session.storage([GlassesBackup.Ask(k: kind, j: json)], patience: patience)
        guard let answer = got.first(where: { $0.kind == kind }), let state = state(json: answer.json) else {
            throw RNLink.Failure("The glasses did not answer. Their firmware may not have this: update the glasses, then try again.")
        }
        return state
    }

    /// Make one step and wait for its end; step 5 only until its pattern lies in the memory, unless it
    /// is over sooner. The phone's log has the step before the glasses are asked,
    /// so that it is known should they never answer again.
    static func make(
        _ session: GlassesSession, _ step: Step, off: OffTime = .halfMinute, pause: Duration = .seconds(1), note: @Sendable (String) -> Void,
        progress: @Sendable (State) -> Void = { _ in }
    ) async throws -> State {
        note("extra memory: asking for step \(step.rawValue)")
        return try await follow(session, step, number: step == .retain ? off.rawValue : step.rawValue, pause: pause, note: note, progress: progress)
    }

    /// Have step 5's pattern read back now, however long it has lain there.
    static func checkNow(_ session: GlassesSession, pause: Duration = .seconds(1), note: @Sendable (String) -> Void) async throws -> State {
        note("extra memory: asking for the pattern of step 5 to be read back")
        return try await follow(session, .retain, number: checkNumber, pause: pause, note: note, progress: { _ in })
    }

    private static func follow(
        _ session: GlassesSession, _ step: Step, number: Int, pause: Duration, note: @Sendable (String) -> Void,
        progress: @Sendable (State) -> Void
    ) async throws -> State {
        var state = try await ask(session, "{\"step\":\(number)}")
        if let word = state.refused {
            note("extra memory: step \(step.rawValue) refused (\(word))")
            throw RNLink.Failure(number == checkNumber && word == "order" ? "No pattern is waiting in the glasses. They may have restarted; do step 5 again." : refusal(word))
        }
        // Asked to check, the glasses may take some seconds to begin; folded meanwhile, they go on waiting.
        var looks = 0
        while state.outcome(step) == .going, !(state.waiting && (number != checkNumber || looks >= 15)) {
            looks += 1
            progress(state)
            try await Task.sleep(for: pause)
            do {
                state = try await ask(session, patience: .seconds(8))
            } catch is CancellationError {
                throw CancellationError()
            } catch {
                note("extra memory: no answer during step \(step.rawValue)")
                throw RNLink.Failure("The glasses stopped answering during step \(step.rawValue). If the display is dead too, hold the crown for 10 seconds. Once they are back, read their log: the lines that begin [LAST] say how far it got.")
            }
        }
        guard let words = words(state, step) else {
            note("extra memory: the glasses restarted during step \(step.rawValue)")
            throw RNLink.Failure("The glasses restarted during step \(step.rawValue). Read their log: the lines that begin [LAST] say how far it got.")
        }
        note("extra memory: step \(step.rawValue): \(words)")
        return state
    }

    /// Let the memory's clock go.
    static func release(_ session: GlassesSession, note: @Sendable (String) -> Void) async throws -> State {
        let state = try await ask(session, "{\"release\":1}")
        note("extra memory: clock \(state.held ? "still held" : "let go")\(state.refused.map { " (\($0))" } ?? "")")
        if let word = state.refused { throw RNLink.Failure(refusal(word)) }
        return state
    }

    /// How a step came out, in a line; nil when it has not been made.
    static func words(_ state: State, _ step: Step) -> String? {
        switch state.outcome(step) {
        case .notMade: return nil
        case .going:
            switch step {
            case .all: return "Under way: \(state.percent)%."
            case .retain:
                guard state.waiting else { return "Under way." }
                let soFar = "The pattern is in the memory. The clock has been off for \(time(state.offSeconds))"
                return state.wantSeconds == 0 ? soFar + "; check it whenever you like."
                    : soFar + " of \(time(state.wantSeconds)). The glasses then check it by themselves, once they are open."

            default: return "Under way."
            }
        case .failed: return "Did not pass: " + reason(state, step)
        case .stopped: return "Stopped before the end: " + reason(state, step)
        case .passed:
            switch step {
            case .read: return "Passed: the memory is set up, and its clock goes on and off with the display."
            case .hold: return state.held ? "Passed: the clock is kept on." : "Passed; the clock has been let go since."
            case .words: return "Passed: six words were written, read back and put back."
            case .retain:
                return state.changed == 0 ? "Passed: all of 1 MB was still as written after \(time(state.offSeconds)) with the clock off."
                    : "Not kept: \(state.changed) of 262144 words (\(state.flipped) bits) changed in \(time(state.offSeconds)) with the clock off."
            case .all:
                let speeds = "\(state.wrote / 1024) MB a second written, \(state.read / 1024) read."
                return "Passed: \(state.kilobytes / 1024) MB, all of it written and read back. \(speeds)"
            }
        }
    }

    private static func time(_ seconds: Int) -> String {
        switch seconds {
        case ..<120: "\(seconds) s"
        case ..<7200: "\(seconds / 60) min"
        default: "\(seconds / 3600) h \(seconds / 60 % 60) min"
        }
    }

    private static func reason(_ state: State, _ step: Step) -> String {
        guard let why = step == .retain ? state.retainWhy : state.why else { return "the glasses did not say why." }
        if why == "word", let address = state.address { return "the word at \(address) did not read back." }
        return refusal(why)
    }

    /// The glasses' word for why not, in plain words.
    static func refusal(_ word: String) -> String {
        switch word {
        case "early": "The glasses started less than 75 seconds ago. Try again in a minute."
        case "latch": "A restart now would start the glasses' original software, so nothing is tried."
        case "update": "The glasses are being updated. Try again when that is done."
        case "folded": "The glasses are folded or at rest. Open them and try again."
        case "battery": "A battery is below 20%, or not read yet. Charge the glasses first."
        case "warm": "The batteries are too warm, or have not been read yet. Try again later."
        case "busy": "A step is still under way."
        case "order": "The step before this one has to pass first, since the glasses last started."
        case "held": "The clock is being kept on. Let it go first."
        case "nothold": "The memory's clock is not being kept on. Do step 2 first."
        case "silent": "One of the values could not be read."
        case "unclocked": "The memory's controller has no clock, so nothing more is tried."
        case "setup": "The memory is not set up as expected, so nothing more is tried."
        case "plloff": "The memory's clock was off when it had to be on, so the memory was not touched further."
        case "pllon": "The memory's clock stays on with the display still, which was not expected. Nothing more is tried."
        case "unseen": "The display did not draw, or did not come to rest, in time. Try again on the home screen."
        case "nomark": "The glasses could not save a note first, so the memory was not touched."
        case "word": "A word did not read back."
        default: "The glasses would not (\(word))."
        }
    }
}
