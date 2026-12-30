import Foundation

/// The messages between Lens and the glasses about dashboards made in Lens. The other side is
/// `io-local-layout/src/link.rs`; the numbers and limits here must stay the same as there.
enum DashboardWire {
    static let slots = 8, partBytes = 440
    private static let head: [UInt8] = [1, 5]

    /// One place on the glasses that holds a dashboard.
    struct Slot: Sendable, Equatable, Identifiable {
        /// 1 to 8. 0 is the built-in dashboard, which is in no slot.
        var id: Int
        var name: String
        var length: Int, crc: UInt32
    }

    /// Half of what the glasses say of themselves: one frame carries four slots.
    struct Half: Sendable, Equatable {
        var part: Int
        /// The slot that is the home page, 0 for the built-in one.
        var home: Int
        var flags: UInt8
        /// The slot something is being stored in now, or 0.
        var busy: Int
        var slots: [Slot]
    }

    struct State: Sendable, Equatable {
        var home = 0, busy = 0
        var flags: UInt8 = 0
        var slots: [Slot] = []

        var previewing: Bool { flags & 1 != 0 }
        /// Newly made home, and not yet drawn for long enough to be trusted.
        var onTrial: Bool { flags & 2 != 0 }
        /// The glasses went back to the built-in one because this one was too slow or stopped them.
        var switchedOff: Bool { flags & 4 != 0 }
        /// The crown was held while the temples opened.
        var heldBack: Bool { flags & 8 != 0 }
        var storeFailed: Bool { flags & 16 != 0 }
        var oldSound: Bool { flags & 32 != 0 }

        func slot(_ id: Int) -> Slot? { slots.first { $0.id == id } }
        mutating func take(_ half: Half) {
            (home, busy, flags) = (half.home, half.busy, half.flags)
            slots = (slots.filter { ($0.id - 1) / 4 != half.part } + half.slots).sorted { $0.id < $1.id }
        }
    }

    enum Outcome: UInt8, Sendable { case done = 0, refused, busy, again, noSuch }
    struct Answer: Sendable, Equatable {
        var to: UInt8, id: UInt8
        var outcome: Outcome
        /// Why a dashboard was refused, in the glasses' number, and the widget it is about.
        var why: Int
        var widget: Int?

        var words: String {
            switch outcome {
            case .done: "Fatto."
            case .refused:
                "Gli occhiali non l'hanno accettata: " + (Answer.whys.indices.contains(why - 1) ? Answer.whys[why - 1] : "motivo \(why)")
                    + (widget.map { " (riquadro \($0 + 1))" } ?? "") + "."
            case .busy: "Gli occhiali stanno ancora salvando qualcosa. Riprova tra poco."
            case .again: "Non è arrivata intera. Riprova."
            case .noSuch: "Questa schermata non c'è sugli occhiali."
            }
        }

        /// `Why::words` in the firmware's `io-local-layout/src/lib.rs`, in its order.
        private static let whys = [
            "è troppo grande", "non è una schermata", "è di un'altra versione", "le sue parti non combaciano", "il nome non è valido",
            "ha troppe parti", "un testo non è valido", "una condizione non è valida", "una pagina non è valida", "manca la pagina iniziale",
            "un tipo di riquadro è sconosciuto", "uno stile non è valido", "un riquadro ha qualcosa che non può avere", "un riquadro non può mostrare quel campo",
            "un numero è fuori dai limiti", "un riquadro è fuori posto", "un riquadro copre i segnali",
        ]
    }

    // MARK: To the glasses

    enum Ask: UInt8, Sendable { case list = 1, part, preview, going, over, store, delete, rename, use }

    static func message(_ ask: Ask, _ rest: [UInt8] = []) -> Data { Data(head + [ask.rawValue] + rest) }

    static func parts(_ layout: Data, id: UInt8) -> [Data] {
        let bytes = [UInt8](layout), count = (bytes.count + partBytes - 1) / partBytes
        return (0..<count).map { index in
            let from = index * partBytes
            return message(.part, [id, UInt8(index), UInt8(count), UInt8(bytes.count & 0xFF), UInt8(bytes.count >> 8)] + bytes[from..<min(from + partBytes, bytes.count)])
        }
    }

    /// What is asked about a dashboard whose parts have been sent.
    static func about(_ layout: Data, id: UInt8, _ ask: Ask, _ value: Int) -> Data {
        let crc = HostedZip.crc32([UInt8](layout))
        return message(ask, [id] + (0..<4).map { UInt8(truncatingIfNeeded: crc >> ($0 * 8)) } + [UInt8(clamping: value)])
    }

    // MARK: From the glasses

    private static func body(_ frame: RNLink.Frame, _ kind: UInt8, _ size: Int) -> [UInt8]? {
        let b = [UInt8](frame.payload)
        return frame.business == RNLink.Business.nativeApp.rawValue && b.count == size && b.starts(with: head + [kind]) ? b : nil
    }

    static func half(in frame: RNLink.Frame) -> Half? {
        guard let b = body(frame, 0x81, 114), b[3] <= 1, b[4] >= 1, Int(b[6]) <= slots, Int(b[8]) <= slots else { return nil }
        let held = (0..<4).compactMap { at -> Slot? in
            let s = Array(b[(10 + at * 26)..<(36 + at * 26)]), length = Int(s[0]) | Int(s[1]) << 8
            guard length > 0 else { return nil }
            let name = String(decoding: s[6...].prefix { $0 != 0 }, as: UTF8.self)
            return Slot(id: Int(b[3]) * 4 + at + 1, name: name, length: length, crc: (0..<4).reduce(0) { $0 | UInt32(s[2 + $1]) << ($1 * 8) })
        }
        return Half(part: Int(b[3]), home: Int(b[6]), flags: b[7], busy: Int(b[8]), slots: held)
    }

    static func answer(in frame: RNLink.Frame) -> Answer? {
        guard let b = body(frame, 0x82, 8), let outcome = Outcome(rawValue: b[5]) else { return nil }
        return Answer(to: b[3], id: b[4], outcome: outcome, why: Int(b[6]), widget: b[7] == 255 ? nil : Int(b[7]))
    }
}

/// One connection's dashboards: shows one while it is made, stores it, and says what the glasses
/// have. The glasses give the home page back by themselves if this goes quiet for a minute.
actor DashboardDesk: DashboardGlasses {
    private let session: GlassesSession
    /// How often the glasses are told that the preview is still wanted.
    private let keepalive: Duration
    private var sent: UInt8 = 0
    private var going: Task<Void, Never>?
    /// Counts the ends, so that a preview still on its way when the page closed is taken back.
    private var ends = 0

    init(session: GlassesSession, keepalive: Duration = .seconds(20)) {
        self.session = session
        self.keepalive = keepalive
    }

    /// `nil` when the glasses do not answer: their firmware has no such dashboards.
    func state(patience: Duration = .seconds(3)) async -> DashboardWire.State? {
        var state = DashboardWire.State()
        for part in 0..<2 {
            guard let half = try? await session.dashboards(part: part, patience: patience) else { return nil }
            state.take(half)
        }
        return state
    }

    func canPreview() async -> Bool { await state() != nil }

    func preview(_ layout: Data) async throws { try await preview(layout, page: 0) }

    /// `page`: 0 the home page, 1 the left one, 2 the right one.
    func preview(_ layout: Data, page: Int) async throws {
        let ends = ends
        try await hand(layout, .preview, page)
        guard ends == self.ends else {
            _ = try? await session.dashboard(.over)
            return
        }
        guard going == nil else { return }
        going = Task { [session, keepalive] in
            while !Task.isCancelled {
                try? await Task.sleep(for: keepalive)
                if !Task.isCancelled { try? await session.postHosted([DashboardWire.message(.going)]) }
            }
        }
    }

    /// Home comes back. Nothing is sent when nothing was shown.
    func endPreview() async {
        ends += 1
        guard let going else { return }
        going.cancel()
        self.going = nil
        _ = try? await session.dashboard(.over)
    }

    func use(_ layout: Data, name: String) async throws {
        let free = try await known().slots.map(\.id)
        guard let slot = (1...DashboardWire.slots).first(where: { !free.contains($0) }) else { throw DashboardFiles.Problem(words: "Gli occhiali tengono \(DashboardWire.slots) schermate. Scegline una da sostituire.") }
        try await store(layout, in: slot)
        try await use(slot)
    }

    /// Keep it in a slot, and wait until the glasses have read it back. In the first 75 seconds
    /// after they start they write nothing, so that can take over a minute.
    func store(_ layout: Data, in slot: Int, progress: @Sendable (Double) -> Void = { _ in }) async throws {
        try await hand(layout, .store, slot) { progress($0 * 0.7) }
        let state = try await settled(slot)
        guard !state.storeFailed, state.slot(slot)?.crc == HostedZip.crc32([UInt8](layout)) else {
            throw DashboardFiles.Problem(words: state.oldSound
                ? "Gli occhiali hanno ancora audio nel posto delle schermate. Lascia che l'app lo scarichi, poi riprova."
                : "Gli occhiali non sono riusciti a salvarla. Possono farlo solo dopo aver tenuto dell'audio: vedi Manutenzione.")
        }
        progress(1)
    }

    /// Make a slot the home page; 0 is the built-in one.
    func use(_ slot: Int) async throws { try await plain(.use, [UInt8(clamping: slot)]) }

    func delete(_ slot: Int) async throws {
        try await plain(.delete, [UInt8(clamping: slot)])
        guard try await settled(slot).slot(slot) == nil else { throw DashboardFiles.Problem(words: "Gli occhiali non sono riusciti a eliminarla.") }
    }

    func rename(_ slot: Int, to name: String) async throws {
        guard DashboardFiles.isName(name) else { throw DashboardFiles.Problem(words: "Un nome ha da 1 a \(DashboardFiles.maxName) lettere semplici.") }
        try await plain(.rename, [UInt8(clamping: slot), UInt8(name.utf8.count)] + Array(name.utf8))
        guard try await settled(slot).slot(slot)?.name == name else { throw DashboardFiles.Problem(words: "Gli occhiali non sono riusciti a rinominarla.") }
    }

    private func known() async throws -> DashboardWire.State {
        guard let state = await state() else { throw DashboardFiles.Problem(words: NoCustomDashboards.words) }
        return state
    }

    /// Wait until nothing is being stored any more.
    private func settled(_ slot: Int) async throws -> DashboardWire.State {
        let until = ContinuousClock.now + .seconds(100)
        while ContinuousClock.now < until {
            let state = try await known()
            if state.busy == 0 { return state }
            try await Task.sleep(for: .milliseconds(250))
        }
        throw DashboardFiles.Problem(words: "Gli occhiali non sono ancora pronti a salvarla. Riprova tra un minuto.")
    }

    private func plain(_ ask: DashboardWire.Ask, _ rest: [UInt8]) async throws {
        for _ in 0..<20 {
            let answer = try await session.dashboard(ask, rest)
            if answer.outcome == .done { return }
            guard answer.outcome == .busy else { throw DashboardFiles.Problem(words: answer.words) }
            try await Task.sleep(for: .milliseconds(250))
        }
        throw DashboardFiles.Problem(words: DashboardWire.Answer(to: 0, id: 0, outcome: .busy, why: 0, widget: nil).words)
    }

    /// Send the parts and say what they are for. Sent once more if a part was lost, and asked
    /// again while the glasses are busy.
    private func hand(_ layout: Data, _ ask: DashboardWire.Ask, _ value: Int, progress: @Sendable (Double) -> Void = { _ in }) async throws {
        var last: DashboardWire.Answer?
        for _ in 0..<12 {
            sent = sent &+ 1
            let id = sent, parts = DashboardWire.parts(layout, id: id)
            for (at, part) in parts.enumerated() {
                try await session.postHosted([part])
                progress(Double(at + 1) / Double(parts.count))
            }
            let answer = try await session.dashboard(ask, DashboardWire.about(layout, id: id, ask, value), id: id)
            if answer.outcome == .done { return }
            last = answer
            guard answer.outcome == .busy || answer.outcome == .again else { break }
            try await Task.sleep(for: .milliseconds(250))
        }
        throw DashboardFiles.Problem(words: last?.words ?? "Gli occhiali non hanno risposto.")
    }
}
