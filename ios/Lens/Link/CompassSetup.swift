import Foundation

/// Setting up the glasses' compass, step by step.
///
/// The glasses do the measuring and the sums (`mag_setup.rs` and `compass.rs` in the firmware).
/// Lens only says which step the wearer has reached and reads back how it went: first the
/// glasses are turned every way in the hand, so that their own magnetism can be told from the
/// earth's; then the wearer faces north, east, south and west, and from those four the glasses
/// work out which way the head faces. Lens does not use the phone's own compass or location for
/// this: the wearer reads the Compass app themself.
enum CompassSetup {
    /// The kind of this request on the diagnostics business.
    static let kind = 50

    /// What can be asked of the glasses; the numbers are the firmware's.
    enum Step: Int, Sendable, CaseIterable {
        case north = 1, east, south, west, down, tilt, tumbleStart, tumbleEnd, clear

        /// The six poses, in the order they are asked for.
        static let poses: [Step] = [.north, .east, .south, .west, .down, .tilt]

        var isPose: Bool { rawValue <= Step.tilt.rawValue }

        /// What the wearer is asked to do for a pose.
        var instruction: String {
            switch self {
            case .north: return "Guarda a NORD, stai fermo, poi premi"
            case .east: return "Guarda a EST, stai fermo, poi premi"
            case .south: return "Guarda a SUD, stai fermo, poi premi"
            case .west: return "Guarda a OVEST, stai fermo, poi premi"
            case .down: return "Guarda a NORD e abbassa gli occhi sul pavimento qualche passo avanti, stai fermo, poi premi"
            case .tilt: return "Guarda a NORD e piega la testa verso la spalla destra, stai fermo, poi premi"
            case .tumbleStart, .tumbleEnd, .clear: return ""
            }
        }
    }

    /// The glasses' own magnetism as they measured it.
    struct Fit: Sendable, Equatable {
        /// Microtesla: the offset on each axis, the strength of the earth's field, and how far
        /// the readings were from fitting.
        let centre: [Double]
        let radius: Double
        let rms: Double
        /// Readings used, of how many kept.
        let used: Int
        let kept: Int
        let believed: Bool
    }

    /// Which way the head faces, as the glasses worked it out from the four directions.
    struct Map: Sendable, Equatable {
        let believed: Bool
        /// The largest error among north, east, south and west, in degrees, and each one's.
        let worst: Double
        let residuals: [Double]
        /// The angle of the earth's field below the horizon, and how much the marks differ in it.
        let dip: Double
        let dipSpread: Double
        /// The way the head faces in the sensors' own axes.
        let forward: [Double]
        let mirrored: Bool
        /// How far from north the glasses read while looking down and while leaning, in
        /// degrees; `nil` for one not done.
        let checks: [Double?]
    }

    /// Which two directions look swapped; the numbers are the firmware's. `either`: one pair
    /// or the other, the glasses cannot tell which until the look-down step has been done.
    enum Swap: Int, Sendable {
        case eastWest = 1, northSouth, either

        /// The poses to do again.
        var poses: [Step] {
            switch self {
            case .eastWest: return [.east, .west]
            case .northSouth: return [.north, .south]
            case .either: return [.north, .east, .south, .west]
            }
        }

        var words: String {
            switch self {
            case .eastWest: return "Est e ovest sembrano invertiti. Guarda di nuovo ogni direzione con la Bussola del telefono e premi."
            case .northSouth: return "Nord e sud sembrano invertiti. Guarda di nuovo ogni direzione con la Bussola del telefono e premi."
            case .either: return "Due direzioni sembrano invertite: est e ovest, oppure nord e sud. Rifai tutte e quattro con la Bussola del telefono e premi."
            }
        }
    }

    enum Phase: Int, Sendable {
        case idle, measuring, tumbling
    }

    struct State: Sendable, Equatable {
        let phase: Phase
        /// The pose being measured or the last one measured (0: none), and how that last one
        /// went: 0 not yet, 1 kept, 2 not held still.
        let pose: Int
        let result: Int
        /// Which poses are kept: bit 0 for north up to bit 5 for the lean.
        let have: Int
        /// Seconds the glasses have been turned in the hand so far.
        let turningSeconds: Int
        let fit: Fit?
        let map: Map?
        /// How much the last pose's readings scattered: the field in microtesla, the
        /// accelerometer in g.
        let fieldScatter: Double?
        let accelScatter: Double?
        /// Two directions that look as if they were faced the wrong way round, if any.
        let swap: Swap?
        /// The way the head faces now, whole degrees right of north; `nil` when the compass is
        /// not set up or has not been read in the last three seconds. `trueNorth`: counted
        /// from true north (the glasses have the declination), else from magnetic north.
        var heading: Int? = nil
        var trueNorth = false
        /// The declination the glasses hold (`nil`: none) and the trim, degrees.
        var declination: Double? = nil
        var trim = 0.0
        /// The calibration the glasses keep, if any, and where it came from: 1 their saved
        /// settings, 2 the phone, 3 a set-up since they started.
        var kept: CompassKept? = nil
        var keptFrom = 0

        func kept(_ pose: Step) -> Bool { pose.isPose && have & (1 << (pose.rawValue - 1)) != 0 }
        var allDirections: Bool { have & 0b1111 == 0b1111 }
    }

    /// Read an answer. `nil` if it is not one. Throws the plain reason when the glasses say
    /// they have no compass to set up.
    static func state(json: Data, data: Data) throws -> State? {
        guard let object = try? JSONSerialization.jsonObject(with: json) as? [String: Any] else { return nil }
        if (object["ok"] as? Int) == 0, object["err"] as? String == "none" {
            throw RNLink.Failure("La bussola degli occhiali non è attiva. Riavvia gli occhiali e riprova; se resta così, il loro registro dice perché.")
        }
        guard (object["ok"] as? Int) == 1,
              let phase = (object["st"] as? Int).flatMap(Phase.init(rawValue:)) else { return nil }
        let more = (try? JSONSerialization.jsonObject(with: data) as? [String: Any]) ?? [:]
        func numbers(_ name: String, _ count: Int) -> [Int]? {
            guard let list = more[name] as? [Int], list.count >= count else { return nil }
            return list
        }
        let fit = numbers("fit", 8).map { f in
            Fit(centre: f[0...2].map { Double($0) / 10 }, radius: Double(f[3]) / 10, rms: Double(f[4]) / 10,
                used: f[5], kept: f[7], believed: f[6] == 1)
        }
        let map = numbers("map", 14).map { m in
            Map(believed: m[0] == 1, worst: Double(m[1]) / 10, residuals: m[8...11].map { Double($0) / 10 },
                dip: Double(m[2]) / 10, dipSpread: Double(m[3]) / 10, forward: m[4...6].map { Double($0) / 1000 },
                mirrored: m[7] == 1, checks: m[12...13].map { $0 == 9999 ? nil : Double($0) / 10 })
        }
        let scatter = numbers("sd", 2)
        let kept = numbers("cal", 8)
        let headed = object["hd"] as? Int ?? -1
        let declination = object["dc"] as? Int ?? 9999
        return State(
            phase: phase, pose: object["pose"] as? Int ?? 0, result: object["res"] as? Int ?? 0,
            have: object["have"] as? Int ?? 0, turningSeconds: object["t"] as? Int ?? 0, fit: fit, map: map,
            fieldScatter: scatter.map { Double($0[0]) / 10 }, accelScatter: scatter.map { Double($0[1]) / 1000 },
            swap: (more["swap"] as? Int).flatMap(Swap.init(rawValue:)),
            heading: headed >= 0 ? headed : nil, trueNorth: (object["tn"] as? Int) == 1,
            declination: declination == 9999 ? nil : Double(declination) / 10, trim: Double(object["tr"] as? Int ?? 0) / 10,
            kept: kept.map { CompassKept(centre: Array($0[0...2]), radius: $0[3], forward: $0[4...6].allSatisfy { $0 == 0 } ? nil : Array($0[4...6])) },
            keptFrom: kept?[7] ?? 0)
    }

    /// Send the glasses a piece of JSON for the compass (`CompassKept.json`, `{"decl":D}`,
    /// `{"trim":T}`, `{"live":1}`; several keys may go together) and read how it stands.
    static func send(_ session: GlassesSession, _ json: String, patience: Duration = .seconds(4)) async throws -> State {
        let got = try await session.storage([GlassesBackup.Ask(k: kind, j: json)], patience: patience)
        guard let answer = got.first(where: { $0.kind == kind }),
              let state = try state(json: answer.json, data: answer.data) else {
            throw RNLink.Failure("Gli occhiali non hanno risposto. Il loro firmware non ha ancora la bussola: aggiorna gli occhiali e riprova.")
        }
        return state
    }

    /// Ask for a step (`nil`: only how things stand). Glasses whose firmware has no such set-up
    /// do not answer at all; that is said plainly once `patience` has run out.
    static func ask(_ session: GlassesSession, _ step: Step?, patience: Duration = .seconds(4), kind: Int = kind) async throws -> State {
        let got = try await session.storage(
            [GlassesBackup.Ask(k: kind, j: step.map { "{\"mark\":\($0.rawValue)}" } ?? "{}")], patience: patience)
        guard let answer = got.first(where: { $0.kind == kind }),
              let state = try state(json: answer.json, data: answer.data) else {
            throw RNLink.Failure("Gli occhiali non hanno risposto. Il loro firmware non sa ancora regolare la bussola: aggiorna gli occhiali e riprova.")
        }
        return state
    }

    /// A whole step: asked, and for the ones that take time, waited for. A pose takes two
    /// seconds of holding still; the end of the turning needs a moment for the sums.
    static func perform(
        _ session: GlassesSession, _ step: Step, pause: Duration = .milliseconds(400), settle: Duration = .milliseconds(1500)
    ) async throws -> State {
        let begun = try await ask(session, step)
        if step == .tumbleEnd {
            try await Task.sleep(for: settle)
            return try await ask(session, nil)
        }
        guard step.isPose else { return begun }
        // Two seconds as a rule; six if the glasses got few readings; ten is the end of patience.
        let until = ContinuousClock.now + .seconds(10)
        var now = begun
        while ContinuousClock.now < until {
            if now.phase != .measuring, now.pose == step.rawValue, now.result != 0 { return now }
            try await Task.sleep(for: pause)
            now = try await ask(session, nil)
        }
        throw RNLink.Failure("Gli occhiali non hanno finito di misurare. Riprova.")
    }

    /// How the turning in the hand went, in plain words.
    static func fitWords(_ state: State) -> String {
        guard let fit = state.fit, fit.believed else {
            return "Non hai coperto abbastanza direzioni. Rifai questo passo girando del tutto gli occhiali, anche sottosopra, per circa mezzo minuto."
        }
        if fit.rms <= 1.5 {
            return String(format: "Bene: il magnetismo degli occhiali è misurato pulito (%d direzioni, campo terrestre %.0f µT).", fit.used, fit.radius)
        }
        return String(format: "Misurato, ma in modo irregolare (scarto %.1f µT). Va bene. Per un risultato migliore rifai il passo lontano da metallo ed elettronica.", fit.rms)
    }

    /// How a pose went.
    static func markWords(_ state: State) -> String {
        state.result == 1 ? "Salvato" : "Stai fermo e riprova"
    }

    /// The end result, once north, east, south and west are kept; `nil` before.
    static func resultWords(_ state: State) -> String? {
        guard state.allDirections, let map = state.map else { return nil }
        if let swap = state.swap { return swap.words }
        guard map.believed else { return "Le direzioni non concordavano: riprova lontano dal metallo." }
        var words = String(format: "Bussola regolata: errore circa %.0f gradi.", max(1, map.worst.rounded(.up)))
        let checks = map.checks.compactMap { $0 }.map(abs)
        if let most = checks.max(), most > 15 {
            words += String(format: " Guardare in basso o piegare la testa cambia la lettura fino a %.0f gradi.", most)
        }
        return words
    }
}
