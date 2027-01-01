import Foundation

/// I gesti degli occhiali e cosa fanno (`Gesti` in `io-local-protocol/src/system.rs`). I numeri sono quelli sul filo: non cambiano mai.
enum Azione: UInt8, CaseIterable, Sendable, Identifiable {
    case solito = 0, claude, ora, app, strada, testi, traduci, daFare, giornata, pannello, spegni, niente, luce, altezza

    var id: UInt8 { rawValue }

    /// Girare muove, regola o non fa niente; premere e toccare aprono.
    static let perGirare: [Azione] = [.solito, .luce, .altezza, .niente]
    static let perPremere: [Azione] = [.solito, .claude, .ora, .app, .strada, .testi, .traduci, .daFare, .giornata, .pannello, .spegni, .niente]

    func nome(per gesto: Gesto) -> String {
        switch self {
        case .solito: gesto.solito
        case .claude: "Chiama l’IA"
        case .ora: "Home"
        case .app: "Menu"
        case .strada: "Navigatore"
        case .testi: "Teleprompter"
        case .traduci: "Traduci"
        case .daFare: "Da fare"
        case .giornata: "Calendario"
        case .pannello: "Pannello rapido"
        case .spegni: "Spegni lo schermo"
        case .niente: "Niente"
        case .luce: "Luce"
        case .altezza: "Altezza dello schermo"
        }
    }

    var segno: String {
        switch self {
        case .solito: "circle.dashed"
        case .claude: "claude"
        case .ora: "clock"
        case .app: "square.grid.2x2"
        case .strada: "location.north.fill"
        case .testi: "text.alignleft"
        case .traduci: "bubble.left.and.bubble.right"
        case .daFare: "checkmark.circle"
        case .giornata: "calendar"
        case .pannello: "slider.horizontal.3"
        case .spegni: "moon"
        case .niente: "nosign"
        case .luce: "sun.max"
        case .altezza: "arrow.up.and.down"
        }
    }
}

enum Gesto: Int, CaseIterable, Sendable, Identifiable {
    case gira, clic, doppio, lungo, tempia

    var id: Int { rawValue }
    var nome: String { ["Gira", "Un clic", "Due clic", "Tieni premuto", "Tocca la tempia"][rawValue] }
    /// Quello che fa di suo.
    var solito: String { ["Niente", "Apre il menu", "Chiama Claude", "Torna alla home o spegne", "Come un clic"][rawValue] }
    /// Dove vale quello che si sceglie: dentro un'app girare, premere e tenere premuto restano i suoi, così se ne esce sempre.
    var ovunque: Bool { self == .doppio || self == .tempia }
    var scelte: [Azione] { self == .gira ? Azione.perGirare : Azione.perPremere }
}

struct Gesti: Sendable, Equatable {
    private var azioni = [Azione](repeating: .solito, count: Gesto.allCases.count)

    subscript(gesto: Gesto) -> Azione {
        get { azioni[gesto.rawValue] }
        set { azioni[gesto.rawValue] = newValue }
    }

    init() {}

    // MARK: Sul filo

    static let tag: UInt8 = 0x08
    private static let lascia: UInt8 = 0xFF

    /// Un gesto da cambiare, o nessuno per sapere solo come stanno. Gli occhiali rispondono sempre con tutti e cinque.
    static func messaggio(_ gesto: Gesto? = nil, _ azione: Azione = .solito) -> Data {
        var valori = [UInt8](repeating: lascia, count: Gesto.allCases.count)
        if let gesto { valori[gesto.rawValue] = azione.rawValue }
        return Data([1, tag, 1] + valori)
    }

    init?(_ payload: Data) {
        let b = [UInt8](payload)
        guard b.count >= 8, b[0] == 1, b[1] == Self.tag else { return nil }
        let lette = b[3..<8].compactMap(Azione.init(rawValue:))
        guard lette.count == 5 else { return nil }
        azioni = lette
    }

    /// Torna al sistema originale di RayNeo. La parola in coda evita che un messaggio rovinato lo faccia da solo.
    static let tornaOriginale = Data([1, 0x09] + Array("RN!".utf8))
}

/// Una voce nel menu degli occhiali (`OrdineMenu` in `system.rs`). I numeri sono quelli sul filo: 0, 3 e 9 non si usano più.
enum VoceMenu: UInt8, CaseIterable, Sendable, Identifiable {
    case testi = 6, strada = 5, vita = 2, calendario = 4, daFare = 1, notifiche = 11, traduci = 10, app = 7, impostazioni = 8

    var id: UInt8 { rawValue }

    /// Com'è di serie: come `MENU_ITEMS` in `io-local-app-hub`.
    static let diSerie = allCases

    /// Impostazioni resta l'ultima: da lì si rimette tutto a posto.
    var ferma: Bool { self == .impostazioni }

    var nome: String {
        switch self {
        case .testi: "Teleprompter"
        case .strada: "Navigatore"
        case .vita: "Life Log"
        case .calendario: "Calendario"
        case .daFare: "Da fare"
        case .notifiche: "Notifiche"
        case .traduci: "Traduci"
        case .app: "Le mie app"
        case .impostazioni: "Impostazioni"
        }
    }

    var segno: String {
        switch self {
        case .testi: "text.alignleft"
        case .strada: "location.north.fill"
        case .vita: "waveform"
        case .calendario: "calendar"
        case .daFare: "checkmark.circle"
        case .notifiche: "bell"
        case .traduci: "bubble.left.and.bubble.right"
        case .app: "square.grid.2x2"
        case .impostazioni: "slider.horizontal.3"
        }
    }

    // MARK: Sul filo

    static let tag: UInt8 = 0x0A

    /// `nil` chiede solo com'è adesso.
    static func messaggio(_ fila: [VoceMenu]?) -> Data {
        guard let fila else { return Data([1, tag, 1, 0xFF]) }
        return Data([1, tag, 1, UInt8(fila.count)] + fila.map(\.rawValue))
    }

    static func fila(_ payload: Data) -> [VoceMenu]? {
        let b = [UInt8](payload)
        guard b.count >= 4, b[0] == 1, b[1] == tag, b[3] != 0xFF, b.count >= 4 + Int(b[3]) else { return nil }
        let voci = b[4..<(4 + Int(b[3]))].compactMap(VoceMenu.init(rawValue:))
        return voci.isEmpty ? diSerie : voci
    }
}

/// Un testo da leggere ad alta voce, mandato agli occhiali (`io-local-protocol/src/reader.rs`): loro chiedono un pezzo per volta e
/// dicono dove si è arrivati.
enum LeggioWire {
    enum Risposta: Sendable, Equatable {
        case pezzo(testo: UInt32, da: Int)
        case arrivato(testo: UInt32, da: Int, mille: Int)
    }

    private static let testa: [UInt8] = [1, 3]
    /// Gli occhiali ne tengono 360 byte per messaggio.
    static let pezzo = 340

    private static func quattro(_ n: UInt32) -> [UInt8] { (0..<4).map { UInt8(n >> ($0 * 8) & 255) } }
    private static func parole(_ testo: String, _ massimo: Int) -> [UInt8] {
        let b = Array(taglia(testo, massimo).utf8)
        return [UInt8(b.count & 255), UInt8(b.count >> 8)] + b
    }

    /// Le lettere intere che stanno in `massimo` byte.
    static func taglia(_ testo: String, _ massimo: Int) -> String {
        var fuori = "", pieni = 0
        for lettera in testo {
            pieni += lettera.utf8.count
            guard pieni <= massimo else { break }
            fuori.append(lettera)
        }
        return fuori
    }

    static func apri(_ id: UInt32, lungo: Int, da: Int = 0, titolo: String, paroleAlMinuto: Int, carattere: Int, modo: Int = 0) -> Data {
        let passo = UInt16(clamping: paroleAlMinuto)
        return Data(testa + [1] + quattro(id) + quattro(UInt32(lungo)) + quattro(UInt32(da)) + parole(titolo, 64) + parole("", 48)
            + [UInt8(passo & 255), UInt8(passo >> 8), UInt8(clamping: carattere), UInt8(clamping: modo)])
    }

    /// La voce è arrivata qui: la prossima parola da dire comincia a questo byte.
    static func segui(_ id: UInt32, a byte: Int) -> Data { Data(testa + [5] + quattro(id) + quattro(UInt32(clamping: byte))) }

    /// Il pezzo che comincia a `da`, tagliato fra una lettera e l'altra. Nil oltre la fine.
    static func pezzo(_ id: UInt32, _ tutto: [UInt8], da: Int) -> Data? {
        guard da >= 0, da < tutto.count else { return nil }
        var a = min(tutto.count, da + pezzo)
        while a > da, a < tutto.count, tutto[a] & 0xC0 == 0x80 { a -= 1 }
        let b = Array(tutto[da..<a])
        return Data(testa + [2] + quattro(id) + quattro(UInt32(da)) + [UInt8(b.count & 255), UInt8(b.count >> 8)] + b)
    }

    static func risposta(in frame: RNLink.Frame) -> Risposta? {
        let b = [UInt8](frame.payload)
        guard frame.business == RNLink.Business.nativeApp.rawValue, b.count >= 11, b.starts(with: testa) else { return nil }
        func n(_ i: Int) -> UInt32 { (0..<4).reduce(0) { $0 | UInt32(b[i + $1]) << ($1 * 8) } }
        switch (b[2], b.count) {
        case (4, 11): return .pezzo(testo: n(3), da: Int(n(7)))
        case (3, 13): return .arrivato(testo: n(3), da: Int(n(7)), mille: Int(b[11]) | Int(b[12]) << 8)
        default: return nil
        }
    }
}
