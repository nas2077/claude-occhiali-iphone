import Foundation

/// The settings the glasses keep themselves, which the wearer also changes in the glasses' own Settings list.
///
/// They are saved on the glasses and nowhere else. Lens asks for them, changes one at a time and
/// shows what the glasses answer; it never keeps a copy and never sends one by itself, so a
/// connection cannot undo what was chosen on the glasses.
struct OwnSettings: Sendable, Equatable {
    var lookAround: Bool
    /// True is Full, false Reduced.
    var fullMotion: Bool
    /// 0 Light, 1 Medium, 2 Firm.
    var crown: Int
    var holdToOpen: Bool
    /// The clock of the extra memory is kept on.
    var extraMemory: Bool
    /// How that stands, in the glasses' number (`Keep::note` in `psram_keep.rs`).
    var memoryNote: Int
    /// Il disegno dei numeri: 0 Alti, 1 Pieni, 2 Tondi. Nil: un firmware che non lo sa cambiare.
    var cifre: Int?
    /// Il verso della rotella: 0 naturale, 1 inverso. Nil: un firmware che non lo sa cambiare.
    var verso: Int?
    /// La luce segue quella intorno. Nil: un firmware che non lo sa fare.
    var luceAuto: Bool?
    /// Cosa c'è accanto all'ora: 0 il mese, 1 gli impegni, 2 niente. Nil: un firmware che non lo sa cambiare.
    var accanto: Int?

    enum Memory: Sendable, Equatable {
        case off, ready
        /// Not checked yet, or let go for the time being.
        case notNow
        /// Step 5 of Maintenance has its pattern in it.
        case testing
        /// The glasses switched it off: the check at an earlier start never ended.
        case cutShort
        /// Until the glasses next start, and why, in the glasses' word.
        case notAvailable(String)
    }

    var memory: Memory {
        guard extraMemory else { return memoryNote == 3 ? .cutShort : .off }
        switch memoryNote {
        case 1: return .ready
        case 4: return .testing
        case 16...: return .notAvailable(memoryNote - 16 < Self.whys.count ? Self.whys[memoryNote - 16] : "\(memoryNote)")
        // Just switched on, the glasses may still answer with how it stood before.
        default: return .notNow
        }
    }

    /// `Why` in the firmware's `psram_trial.rs`, in its order.
    private static let whys = [
        "early", "latch", "update", "folded", "battery", "warm", "busy", "order", "held", "nothold", "silent", "unclocked", "setup",
        "plloff", "pllon", "unseen", "word", "nomark",
    ]

    /// The line under the switch; nil when there is nothing to say.
    var memoryWords: String? {
        switch memory {
        case .off: nil
        case .ready: "Pronta: controllata dall'accensione degli occhiali."
        case .notNow: "Ora non è pronta. Gli occhiali la controllano una volta, 75 secondi o più dopo l'accensione, con almeno il 20% di batteria. La lasciano andare quando sono chiusi, a riposo, in aggiornamento, troppo caldi o freddi, o sotto il 10%."
        case .testing: "In uso dalla prova in Manutenzione. Torna pronta quando il suo modello è stato riletto."
        case .cutShort: "Spenta: l'ultimo controllo non è finito, quindi gli occhiali l'hanno spenta. Accendila per riprovare."
        case .notAvailable(let why): "Non disponibile fino alla prossima accensione degli occhiali. " + ExtraMemory.refusal(why)
        }
    }

    enum Change: Sendable, Equatable {
        case lookAround(Bool), fullMotion(Bool), crown(Int), holdToOpen(Bool), extraMemory(Bool), cifre(Int), verso(Int), luceAuto(Bool), accanto(Int)
    }

    func with(_ change: Change) -> OwnSettings {
        var changed = self
        switch change {
        case .lookAround(let on): changed.lookAround = on
        case .fullMotion(let on): changed.fullMotion = on
        case .crown(let level): changed.crown = min(2, max(0, level))
        case .holdToOpen(let on): changed.holdToOpen = on
        case .extraMemory(let on): changed.extraMemory = on
        case .cifre(let n): changed.cifre = min(2, max(0, n))
        case .verso(let n): changed.verso = min(1, max(0, n))
        case .luceAuto(let on): changed.luceAuto = on
        case .accanto(let n): changed.accanto = min(2, max(0, n))
        }
        return changed
    }

    // MARK: On the link (`io-local-protocol/src/system.rs`, `OwnSettings`)

    static let tag: UInt8 = 0x07
    /// Which settings there are. Later firmware may add more after these.
    private static let revision: UInt8 = 4
    /// In place of a value: leave this one as it is.
    private static let leave: UInt8 = 0xFF

    /// One change, or with none only the question. The glasses answer both with every setting.
    static func message(_ change: Change?, tag: UInt8 = tag) -> Data {
        var values = [leave, leave, leave, leave, leave], cifre = leave, verso = leave, luce = leave, accanto = leave
        switch change {
        case .lookAround(let on): values[0] = on ? 1 : 0
        case .fullMotion(let on): values[1] = on ? 1 : 0
        case .crown(let level): values[2] = UInt8(min(2, max(0, level)))
        case .holdToOpen(let on): values[3] = on ? 1 : 0
        case .extraMemory(let on): values[4] = on ? 1 : 0
        case .cifre(let n): cifre = UInt8(min(2, max(0, n)))
        case .verso(let n): verso = UInt8(min(1, max(0, n)))
        case .luceAuto(let on): luce = on ? 1 : 0
        case .accanto(let n): accanto = UInt8(min(2, max(0, n)))
        case nil: break
        }
        // The byte after the five is the glasses' to fill in; the others came later, after it.
        return Data([1, tag, revision] + values + [0, cifre, verso, luce, accanto])
    }

    /// Read an answer. `nil` if it is not one.
    init?(_ payload: Data) {
        let bytes = [UInt8](payload)
        guard bytes.count >= 9, bytes[0] == 1, bytes[1] == Self.tag, bytes[2] >= 1,
              bytes[3] <= 1, bytes[4] <= 1, bytes[5] <= 2, bytes[6] <= 1, bytes[7] <= 1 else { return nil }
        lookAround = bytes[3] == 1
        fullMotion = bytes[4] == 1
        crown = Int(bytes[5])
        holdToOpen = bytes[6] == 1
        extraMemory = bytes[7] == 1
        memoryNote = Int(bytes[8])
        verso = bytes[2] >= 3 && bytes.count >= 11 && bytes[10] <= 1 ? Int(bytes[10]) : nil
        luceAuto = bytes[2] >= 4 && bytes.count >= 13 && bytes[11] <= 1 ? bytes[11] == 1 : nil
        accanto = bytes[2] >= 4 && bytes.count >= 13 && bytes[12] <= 2 ? Int(bytes[12]) : nil
        cifre = bytes[2] >= 2 && bytes.count >= 10 && bytes[9] <= 2 ? Int(bytes[9]) : nil
    }
}

/// What Lens shows of them. A change shows at once; what the glasses answer then takes its place,
/// and if they do not answer, what they last said comes back.
struct OwnSettingsShown: Sendable, Equatable {
    private(set) var values: OwnSettings?
    /// What the glasses last said.
    private var told: OwnSettings?
    /// Whether these glasses have them; nil until they have been asked on this connection.
    private(set) var has: Bool?
    /// Counts the changes, so that the answer to an earlier one does not undo a later one.
    private(set) var turn = 0

    /// A new connection: nothing is known of these glasses until they answer.
    mutating func connected() {
        has = nil
    }

    mutating func changing(_ change: OwnSettings.Change) {
        turn += 1
        values = values?.with(change)
    }

    /// The glasses answered what was sent when `turn` was as given.
    mutating func answered(_ settings: OwnSettings, turn: Int) {
        has = true
        told = settings
        if turn == self.turn { values = settings }
    }

    /// A question was not answered: this firmware does not know it. Not asked again until the
    /// next connection.
    mutating func unknown() {
        has = false
        told = nil
        values = nil
    }

    /// A change was not answered.
    mutating func failed(turn: Int) {
        if turn == self.turn { values = told }
    }

    /// Whether the section is there at all: not on glasses that do not have these settings, and
    /// not before connected ones have said that they do.
    func offered(connected: Bool) -> Bool {
        connected ? has == true || (has == nil && values != nil) : has != false
    }

    /// Whether the controls can be used.
    func usable(connected: Bool) -> Bool { connected && has == true }
}
