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
            case .read: "1 Leggi orologio e valori della memoria"
            case .hold: "2 Tieni acceso l'orologio della memoria"
            case .words: "3 Prova sei parole"
            case .all: "4 Controlla tutti i 64 MB"
            case .retain: "5 La memoria tiene il contenuto con l'orologio spento?"
            }
        }

        var explained: String {
            switch self {
            case .read: "Solo lettura: lo schermo mostra un messaggio, poi gli occhiali aspettano fino a mezzo minuto che resti fermo."
            case .hold: "Ancora niente tocca la memoria; lascialo acceso dieci minuti per vedere quanto costa alle batterie."
            case .words: "Questo è il primo vero contatto con la memoria. Se gli occhiali non rispondono più, tieni premuta la rotella per 10 secondi."
            case .retain: "Scrive un modello su 1 MB, spegne l'orologio per il tempo scelto, poi lo rilegge. Intanto usa gli occhiali, chiudili o chiudi l'app come vuoi: contano solo il tempo con l'orologio spento, e tengono il risultato finché non si riavviano. Scegli Finché non chiedo per lasciarlo una notte, chiusi. 30 secondi è una prova debole. Se gli occhiali non rispondono più, tieni premuta la rotella per 10 secondi."
            case .all: "Dura qualche minuto con gli occhiali aperti accanto al telefono. Se non rispondono più, tieni premuta la rotella per 10 secondi."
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
            case .untilAsked: "Finché non chiedo"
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
            throw RNLink.Failure("Gli occhiali non hanno risposto. Forse il loro firmware non ha questa funzione: aggiorna gli occhiali e riprova.")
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
            throw RNLink.Failure(number == checkNumber && word == "order" ? "Negli occhiali non c'è nessun modello in attesa. Forse si sono riavviati; rifai il passo 5." : refusal(word))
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
                throw RNLink.Failure("Gli occhiali hanno smesso di rispondere durante il passo \(step.rawValue). Se anche lo schermo è morto, tieni premuta la rotella per 10 secondi. Quando tornano, leggi il loro registro: le righe che iniziano con [LAST] dicono dove è arrivato.")
            }
        }
        guard let words = words(state, step) else {
            note("extra memory: the glasses restarted during step \(step.rawValue)")
            throw RNLink.Failure("Gli occhiali si sono riavviati durante il passo \(step.rawValue). Leggi il loro registro: le righe che iniziano con [LAST] dicono dove è arrivato.")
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
            case .all: return "In corso: \(state.percent)%."
            case .retain:
                guard state.waiting else { return "In corso." }
                let soFar = "Il modello è in memoria. L'orologio è spento da \(time(state.offSeconds))"
                return state.wantSeconds == 0 ? soFar + "; controllalo quando vuoi."
                    : soFar + " su \(time(state.wantSeconds)). Poi gli occhiali lo controllano da soli, quando sono aperti."

            default: return "In corso."
            }
        case .failed: return "Non superato: " + reason(state, step)
        case .stopped: return "Fermato prima della fine: " + reason(state, step)
        case .passed:
            switch step {
            case .read: return "Superato: la memoria è configurata, e il suo orologio si accende e spegne con lo schermo."
            case .hold: return state.held ? "Superato: l'orologio resta acceso." : "Superato; da allora l'orologio è stato lasciato andare."
            case .words: return "Superato: sei parole scritte, rilette e rimesse a posto."
            case .retain:
                return state.changed == 0 ? "Superato: tutto 1 MB era ancora com'era scritto dopo \(time(state.offSeconds)) con l'orologio spento."
                    : "Non conservato: \(state.changed) parole su 262144 (\(state.flipped) bit) cambiate in \(time(state.offSeconds)) con l'orologio spento."
            case .all:
                let speeds = "\(state.wrote / 1024) MB al secondo in scrittura, \(state.read / 1024) in lettura."
                return "Superato: \(state.kilobytes / 1024) MB, tutti scritti e riletti. \(speeds)"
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
        guard let why = step == .retain ? state.retainWhy : state.why else { return "gli occhiali non hanno detto perché." }
        if why == "word", let address = state.address { return "la parola a \(address) non è tornata uguale." }
        return refusal(why)
    }

    /// The glasses' word for why not, in plain words.
    static func refusal(_ word: String) -> String {
        switch word {
        case "early": "Gli occhiali si sono accesi da meno di 75 secondi. Riprova tra un minuto."
        case "latch": "Un riavvio adesso farebbe partire il software originale degli occhiali, quindi non si prova niente."
        case "update": "Gli occhiali si stanno aggiornando. Riprova quando hanno finito."
        case "folded": "Gli occhiali sono chiusi o a riposo. Aprili e riprova."
        case "battery": "Una batteria è sotto il 20%, o non è ancora stata letta. Prima carica gli occhiali."
        case "warm": "Le batterie sono troppo calde, o non sono ancora state lette. Riprova più tardi."
        case "busy": "C'è ancora un passo in corso."
        case "order": "Prima deve riuscire il passo precedente, dall'ultima accensione degli occhiali."
        case "held": "L'orologio viene tenuto acceso. Prima lascialo andare."
        case "nothold": "L'orologio della memoria non è tenuto acceso. Prima fai il passo 2."
        case "silent": "Non si è potuto leggere uno dei valori."
        case "unclocked": "Il controller della memoria non ha orologio, quindi non si prova altro."
        case "setup": "La memoria non è configurata come previsto, quindi non si prova altro."
        case "plloff": "L'orologio della memoria era spento quando doveva essere acceso, quindi la memoria non è stata più toccata."
        case "pllon": "L'orologio della memoria resta acceso con lo schermo fermo, e non era previsto. Non si prova altro."
        case "unseen": "Lo schermo non ha disegnato, o non si è fermato, in tempo. Riprova dalla schermata principale."
        case "nomark": "Gli occhiali non sono riusciti a salvare prima un appunto, quindi la memoria non è stata toccata."
        case "word": "Una parola non è tornata uguale."
        default: "Gli occhiali hanno detto no (\(word))."
        }
    }
}
