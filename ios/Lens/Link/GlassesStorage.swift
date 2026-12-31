import Foundation

/// The glasses' own storage for sound kept while the phone is away: the test that must pass
/// before they write anything to it, and forgetting what they hold.
enum GlassesStorage {
    struct TestResult: Sendable, Equatable {
        let passed: Bool
        /// Why not, in the glasses' words.
        let why: String?
        /// Which block of the chip was used, and how long its erase and a page write took.
        let block: Int
        let eraseMicros: Int?
        let programMicros: Int?
    }

    private static func ask(_ session: GlassesSession, kind: Int, json: String) async throws -> [String: Any] {
        let got = try await session.storage([GlassesBackup.Ask(k: kind, j: json)])
        guard let answer = got.first(where: { $0.kind == kind }),
              let object = try? JSONSerialization.jsonObject(with: answer.json) as? [String: Any] else {
            throw RNLink.Failure("Gli occhiali non hanno risposto. Aggiorna il sistema e riprova.")
        }
        guard (object["ok"] as? Int) == 1 else {
            throw RNLink.Failure("Gli occhiali non sanno ancora farlo. Aggiorna il sistema e riprova.")
        }
        return object
    }

    /// Erases one unused block of the glasses' storage, writes a pattern to it, reads it back
    /// and erases it again. The glasses do it a little at a time and are asked until it is done.
    static func test(_ session: GlassesSession) async throws -> TestResult {
        for _ in 0..<600 {
            let answer = try await ask(session, kind: 24, json: "{}")
            if (answer["done"] as? Int) == 1 {
                return TestResult(
                    passed: (answer["pass"] as? Int) == 1, why: answer["why"] as? String,
                    block: answer["block"] as? Int ?? 0,
                    eraseMicros: answer["eraseUs"] as? Int, programMicros: answer["programUs"] as? Int)
            }
        }
        throw RNLink.Failure("La prova della memoria non è finita.")
    }

    /// Erases every block of sound the glasses are holding.
    static func forget(_ session: GlassesSession) async throws {
        for _ in 0..<700 {
            if (try await ask(session, kind: 26, json: "{}")["done"] as? Int) == 1 { return }
        }
        throw RNLink.Failure("Gli occhiali non hanno finito di dimenticare.")
    }

    // MARK: Keeping sound on the glasses

    /// Whether the glasses keep sound on their own storage while the phone is away, and whether
    /// the storage test has passed since they were switched on (it has to, to switch this on).
    /// `chip`: false when the glasses cannot use their storage now; `keep` then says nothing.
    static func keeping(_ session: GlassesSession) async throws -> (keep: Bool, tested: Bool, chip: Bool) {
        let answer = try await ask(session, kind: 27, json: "{}")
        return ((answer["keep"] as? Int) == 1, (answer["tested"] as? Int) == 1, (answer["chip"] as? Int) != 0)
    }

    /// Switch it on or off. On is the step that cannot be undone: the glasses erase the start of
    /// the stock firmware's data area and take the area for sound. Off erases what they hold.
    /// Throws with the glasses' own reason when they will not.
    static func keep(_ session: GlassesSession, on: Bool) async throws {
        for _ in 0..<700 {
            let answer = try await ask(session, kind: 27, json: "{\"set\":\(on ? 1 : 0)}")
            if let why = answer["why"] as? String {
                throw RNLink.Failure("Gli occhiali non l'hanno fatto: \(why).")
            }
            if (answer["done"] as? Int) == 1, ((answer["keep"] as? Int) == 1) == on { return }
        }
        throw RNLink.Failure("Gli occhiali non hanno finito.")
    }

    // MARK: Keeping sound without being asked

    /// Where Lens notes what the wearer chose in Maintenance. Nothing stored means they have
    /// not chosen, and sound is kept: that is how it comes, for a new install and for one from
    /// before this was the default alike. "off" is a deliberate off, and is left alone.
    static let keepChoiceKey = "glassesKeepSound"

    static func wantsKeep(in defaults: UserDefaults = .standard) -> Bool {
        defaults.string(forKey: keepChoiceKey) != "off"
    }

    static func noteKeepChoice(_ on: Bool, in defaults: UserDefaults = .standard) {
        defaults.set(on ? "on" : "off", forKey: keepChoiceKey)
    }

    /// Agreed that the glasses may take the maker's data area. Also set when the glasses are found
    /// to keep sound already, so that an install where it is on is never asked.
    static let areaAgreedKey = "glassesAreaAgreed"
    /// The question was answered, with yes or with not now: it does not come up by itself again.
    static let areaAskedKey = "glassesAreaAsked"

    /// Whether the area may be taken without asking: agreed, or the switch was used in an earlier Lens.
    static func mayTakeArea(in defaults: UserDefaults = .standard) -> Bool {
        defaults.bool(forKey: areaAgreedKey) || defaults.object(forKey: keepChoiceKey) != nil
    }

    static func answerArea(_ yes: Bool, in defaults: UserDefaults = .standard) {
        defaults.set(true, forKey: areaAskedKey)
        if yes { defaults.set(true, forKey: areaAgreedKey) }
    }

    /// Switch keeping on: the storage test first if it has not passed since the glasses were
    /// switched on (one unused block erased, written, read back and erased again), then the
    /// step that takes the stock firmware's data area for good. Does nothing if it is on.
    static func switchKeepOn(_ session: GlassesSession) async throws {
        let now = try await keeping(session)
        if now.keep { return }
        if !now.tested {
            let test = try await test(session)
            guard test.passed else {
                throw RNLink.Failure("La prova della memoria non è riuscita: \(test.why ?? "motivo non detto"). Sugli occhiali non si conserva niente.")
            }
        }
        try await keep(session, on: true)
    }

    enum KeepOutcome: Sendable, Equatable {
        /// The glasses were keeping sound already.
        case alreadyOn
        /// They were not, and now are.
        case switchedOn
        /// The wearer switched it off in Maintenance: nothing was asked of the glasses' storage.
        case leftOff
        /// They keep none, and taking the maker's data area was not agreed to: nothing was written.
        case notAgreed
        /// It should be on and could not be switched on now (the glasses' reason): try again later.
        case notYet(String)
    }

    /// Each time the glasses connect: make sure they keep sound, unless the wearer has
    /// switched that off or has not agreed to it yet. The glasses remember it themselves from then on (it is a mark on
    /// their storage chip), so after a restart they keep sound before the phone is back.
    static func keepByDefault(_ session: GlassesSession, defaults: UserDefaults = .standard) async -> KeepOutcome {
        guard wantsKeep(in: defaults) else { return .leftOff }
        do {
            let now = try await keeping(session)
            if now.keep {
                if !defaults.bool(forKey: areaAgreedKey) { defaults.set(true, forKey: areaAgreedKey) }
                return .alreadyOn
            }
            guard mayTakeArea(in: defaults) else {
                return now.chip ? .notAgreed : .notYet("gli occhiali adesso non possono usare la memoria")
            }
            try await switchKeepOn(session)
            return .switchedOn
        } catch {
            return .notYet(error.localizedDescription)
        }
    }

    // MARK: Fetching what was kept

    /// Phone time (milliseconds since 1970) when the clock of each start of the glasses read 0,
    /// as the glasses' storage says it, for starts this phone never saw. `sure` is false when
    /// the phone had not set the glasses' clock during that start: the time is then the earliest
    /// it can have been.
    struct Times: Codable, Sendable, Equatable {
        var offsets: [String: Int64] = [:]
        var unsure: [String] = []

        static func url(in folder: URL) -> URL { folder.appendingPathComponent("stored-times.json") }

        static func read(in folder: URL) -> Times {
            (try? Data(contentsOf: url(in: folder))).flatMap { try? JSONDecoder().decode(Times.self, from: $0) } ?? Times()
        }

        func write(in folder: URL) {
            guard let data = try? JSONEncoder().encode(self) else { return }
            try? data.write(to: Times.url(in: folder), options: .atomic)
        }
    }

    /// The offset for a start of the glasses that the phone only knows from their storage.
    static func offset(of boot: UInt32, in folder: URL) -> Int64? {
        Times.read(in: folder).offsets[GlassesAudio.Store.key(boot)]
    }

    /// A page comes in five pieces: the most the glasses put in one answer is 448 bytes.
    private static let pieces = [0, 448, 896, 1344, 1792]

    /// Fetches every block the glasses have kept on their storage, oldest first, into the same
    /// folder the live reader keeps older blocks in, and tells the glasses what it has so they
    /// can erase it. Also tells the glasses what the phone's clock reads, which is what lets
    /// them place sound recorded after this. Returns how many blocks came.
    static func drain(
        _ session: GlassesSession, store: GlassesAudio.Store,
        wall: @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) }
    ) async throws -> Int {
        var times = Times.read(in: store.folder)
        var at: UInt32 = 0
        var ack: UInt32?
        var count = 0, tries = 0
        func word(_ object: [String: Any], _ name: String) -> UInt32 { (object[name] as? Int).flatMap { UInt32(exactly: $0) } ?? 0 }
        while true {
            try Task.checkCancellation()
            let now = wall()
            let first = "\"ws\":\(now / 1000),\"wm\":\(now % 1000)" + (ack.map { ",\"ack\":\($0)" } ?? "")
            // Where the oldest is has to be asked before its pieces can be.
            let offs = at == 0 ? [0] : pieces
            let asks = offs.enumerated().map { index, off in
                GlassesBackup.Ask(k: 28, j: "{\"c\":\(at),\"off\":\(off)" + (index == 0 ? "," + first : "") + "}")
            }
            let got = try await session.storage(asks).filter { $0.kind == 28 }
            let answers = got.compactMap { answer -> ([String: Any], Data)? in
                guard let object = try? JSONSerialization.jsonObject(with: answer.json) as? [String: Any],
                      (object["ok"] as? Int) == 1 else { return nil }
                return (object, answer.data)
            }
            guard answers.count == asks.count, let head = answers.first?.0 else {
                // Firmware from before this, or busy: nothing to fetch now.
                return count
            }
            let here = word(head, "c"), next = word(head, "next")
            if here == 0 {
                // Nothing at or after `at`, or a run of pages that are gone: go on from `next`.
                if next == 0 || next == at { break }
                at = next
                continue
            }
            if here != at {
                at = here
                continue
            }
            var page = Data()
            for (object, data) in answers where word(object, "c") == at && Int(word(object, "off")) == page.count && Int(word(object, "size")) == data.count {
                page.append(data)
            }
            if page.count != GlassesAudio.blockBytes, tries < 2 {
                tries += 1
                continue
            }
            tries = 0
            // A page torn by a power cut fails the block's own check and is passed over.
            if page.count == GlassesAudio.blockBytes, let block = GlassesAudio.Block(page) {
                let key = GlassesAudio.Store.key(block.boot)
                let known = word(head, "w"), sure = (head["sure"] as? Int) == 1
                let offset = Int64(known) * 1000 + Int64(word(head, "wm"))
                let wasUnsure = times.unsure.contains(key)
                if known != 0, times.offsets[key] == nil || (wasUnsure && (sure || times.offsets[key] != offset)) {
                    times.offsets[key] = offset
                    times.unsure.removeAll { $0 == key }
                    if !sure { times.unsure.append(key) }
                    times.write(in: store.folder)
                }
                try store.keep(block, live: false)
                count += 1
            }
            ack = next != 0 ? next : at + 1
            if next == 0 { break }
            at = next
        }
        if let ack {
            // The last of it is on the phone: the glasses may let it go.
            _ = try? await session.storage([GlassesBackup.Ask(k: 28, j: "{\"c\":\(ack),\"off\":0,\"ack\":\(ack)}")])
        }
        // Starts whose blocks have all gone on are forgotten.
        let waiting = Set(store.waiting().map { GlassesAudio.Store.key($0.boot) })
        if times.offsets.keys.contains(where: { !waiting.contains($0) }) {
            times.offsets = times.offsets.filter { waiting.contains($0.key) }
            times.unsure = times.unsure.filter { waiting.contains($0) }
            times.write(in: store.folder)
        }
        return count
    }

    /// How many blocks of sound the glasses hold, and whether their storage has passed its test.
    static func status(_ session: GlassesSession) async throws -> (tested: Bool, blocksHeld: Int, pagesLost: Int) {
        let answer = try await ask(session, kind: 25, json: "{}")
        return ((answer["tested"] as? Int) == 1, answer["used"] as? Int ?? 0, answer["lost"] as? Int ?? 0)
    }
}
