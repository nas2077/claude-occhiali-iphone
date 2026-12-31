import Foundation

/// A che punto di un testo è arrivato chi lo legge ad alta voce, contato in byte come lo contano gli occhiali.
/// Le parole le riconosce `ScriptAligner`; qui si passa dalle parole ai byte e ritorno. Le prove sono in `OnPhoneSegui.swift`.
struct Seguito {
    private var trova: ScriptAligner
    /// Dove comincia ogni parola.
    private let inizi: [Int]
    private let lungo: Int
    /// L'ultimo punto detto agli occhiali.
    private var detto: Int

    let nomi: [String]
    var parole: Int { inizi.count }
    var finito: Bool { trova.position >= inizi.count }
    /// Il punto della parola che si dice adesso; oltre l'ultima, la fine.
    var byte: Int { finito ? lungo : inizi[trova.position] }

    init(_ byte: [UInt8], lingua: String, da: Int = 0) {
        let parole = ScriptAligner.words(of: byte)
        var inizi: [Int] = [], dentro = false
        for (n, b) in byte.enumerated() {
            let spazio = b == 0x20 || (0x09...0x0D).contains(b) && b != 0x0B
            if !spazio, !dentro { inizi.append(n) }
            dentro = !spazio
        }
        trova = ScriptAligner(words: parole, language: lingua)
        nomi = ScriptAligner.names(in: parole)
        (self.inizi, lungo, detto) = (inizi, byte.count, da)
        vai(a: da)
    }

    /// Spostato con la rotella: quello che si era sentito prima non conta più.
    mutating func vai(a byte: Int) {
        trova.move(to: inizi.lastIndex { $0 <= max(0, byte) } ?? 0)
        detto = self.byte
    }

    /// Quello che il riconoscitore capisce. Vero se si sta leggendo il testo.
    mutating func senti(_ testo: String, sicuro: Bool, ora: Double) -> Bool { trova.hear(testo, settled: sicuro, at: ora) == .reading }

    /// Il punto nuovo da dire agli occhiali, una volta sola.
    mutating func daDire() -> Int? {
        guard byte != detto else { return nil }
        detto = byte
        return byte
    }
}

/// L'elenco dei testi come lo leggono gli occhiali: chi li fa andare avanti, poi «Nome, 3 min» o «Nome, 40%».
enum ElencoTesti {
    /// Chi fa andare avanti un testo. I numeri sono quelli sul filo.
    enum Modo: Int, CaseIterable, Sendable {
        case daSolo = 0, aMano, voce

        var parola: String { ["auto", "mano", "voce"][rawValue] }
        var nome: String { ["Da solo", "A mano", "Con la voce"][rawValue] }
        var dopo: Modo { Modo(rawValue: (rawValue + 1) % Modo.allCases.count)! }
    }

    static let quanti = 8, byte = 240, nome = 40

    /// Il titolo com'è negli occhiali, dovunque si mandi: loro riconoscono da quello il testo che hanno già.
    static func titolo(_ nome: String, largo: Int = Self.nome) -> String {
        var fuori = "", pieni = 0
        for lettera in nome.precomposedStringWithCanonicalMapping.unicodeScalars {
            let una: Unicode.Scalar = switch lettera {
            case "\u{2018}", "\u{2019}": "'"
            case "\u{201C}", "\u{201D}": "\""
            case "\u{2013}", "\u{2014}": "-"
            case ",": " "
            default: lettera.properties.isWhitespace ? " " : lettera
            }
            guard (0x20..<0x7F).contains(una.value) || (0xC0...0xFF).contains(una.value) else { continue }
            if una == " ", fuori.isEmpty || fuori.hasSuffix(" ") { continue }
            pieni += UTF8.width(una)
            guard pieni <= largo else {
                // Meglio una parola in meno che una tagliata.
                if una != " ", let spazio = fuori.lastIndex(of: " "), fuori.distance(from: spazio, to: fuori.endIndex) < fuori.count / 2 { fuori = String(fuori[..<spazio]) }
                break
            }
            fuori.unicodeScalars.append(una)
        }
        let pulito = fuori.trimmingCharacters(in: .whitespaces)
        return pulito.isEmpty ? "Testo" : pulito
    }

    /// Quanto possono essere lunghi i titoli perché ci stiano tutti.
    static func largo(_ modo: Modo, _ testi: [(nome: String, quanto: String)]) -> Int {
        (8...nome).reversed().first { scritta(modo, testi, $0).utf8.count <= byte } ?? 8
    }

    static func riga(_ modo: Modo, _ testi: [(nome: String, quanto: String)]) -> String { scritta(modo, testi, largo(modo, testi)) }

    private static func scritta(_ modo: Modo, _ testi: [(nome: String, quanto: String)], _ largo: Int) -> String {
        ([modo.parola] + testi.prefix(quanti).map { titolo($0.nome, largo: largo) + ($0.quanto.isEmpty ? "" : ", \($0.quanto)") }).joined(separator: "\u{1F}")
    }
}
