import Foundation
import Observation

/// I testi da leggere sugli occhiali: scritti o incollati qui, tenuti su questo telefono, e mandati un pezzo per volta.
@MainActor @Observable
final class Testi {
    static let shared = Testi()

    struct Testo: Codable, Identifiable, Equatable, Hashable {
        var id = UUID()
        var titolo: String
        var testo: String
        var quando = Date()
        var nome: String { titolo.isEmpty ? String(testo.prefix { !$0.isNewline }.prefix(40)) : titolo }
        var parole: Int { testo.split(whereSeparator: \.isWhitespace).count }
    }

    private(set) var tutti: [Testo] = []
    /// Quello sugli occhiali, e fin dove si è letto, da 0 a 1.
    private(set) var aperto: UUID?
    private(set) var letto = 0.0

    /// Parole al minuto.
    var passo: Int = UserDefaults.standard.object(forKey: "testiPasso") as? Int ?? 130 { didSet { UserDefaults.standard.set(passo, forKey: "testiPasso") } }
    /// In pixel della lente.
    var carattere: Int = UserDefaults.standard.object(forKey: "testiCarattere") as? Int ?? 22 { didSet { UserDefaults.standard.set(carattere, forKey: "testiCarattere") } }

    @ObservationIgnored private var sessione: GlassesSession?
    @ObservationIgnored private var ascolta: Task<Void, Never>?
    @ObservationIgnored private var numero: UInt32 = 0
    @ObservationIgnored private var byte: [UInt8] = []
    private let dove = URL.applicationSupportDirectory.appending(path: "testi.json")

    private init() {
        if let dati = try? Data(contentsOf: dove), let letti = try? JSONDecoder().decode([Testo].self, from: dati) { tutti = letti }
    }

    func salva(_ testo: Testo) {
        if let i = tutti.firstIndex(where: { $0.id == testo.id }) { tutti[i] = testo } else { tutti.insert(testo, at: 0) }
        scrivi()
    }

    func togli(_ id: UUID) {
        tutti.removeAll { $0.id == id }
        scrivi()
    }

    private func scrivi() {
        try? FileManager.default.createDirectory(at: dove.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? JSONEncoder().encode(tutti).write(to: dove, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    func connesso(_ sessione: GlassesSession) {
        self.sessione = sessione
        ascolta?.cancel()
        ascolta = Task { [weak self] in
            for await risposta in sessione.letture { await self?.arriva(risposta, da: sessione) }
        }
    }

    func scollegato() {
        ascolta?.cancel()
        (sessione, aperto) = (nil, nil)
    }

    /// Gli occhiali lo aprono da soli e cominciano. Un numero nuovo ogni volta, così riparte dall'inizio.
    func manda(_ testo: Testo) async throws {
        guard let sessione else { throw RNLink.Failure("Gli occhiali non sono collegati.") }
        byte = Array(Self.pulito(testo.testo).utf8)
        guard !byte.isEmpty else { throw RNLink.Failure("Il testo è vuoto.") }
        numero = UInt32.random(in: 1...UInt32.max)
        (aperto, letto) = (testo.id, 0)
        try await sessione.mandaTesto(LeggioWire.apri(numero, lungo: byte.count, titolo: testo.nome, paroleAlMinuto: passo, carattere: carattere))
    }

    /// Le lettere che gli occhiali sanno disegnare, senza righe vuote in fila.
    static func pulito(_ testo: String) -> String {
        var fuori = testo.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\t", with: " ").replacingOccurrences(of: "\u{a0}", with: " ")
        while fuori.contains("\n\n\n") { fuori = fuori.replacingOccurrences(of: "\n\n\n", with: "\n\n") }
        return fuori.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func arriva(_ risposta: LeggioWire.Risposta, da sessione: GlassesSession) async {
        switch risposta {
        case .pezzo(numero, let da):
            if let pezzo = LeggioWire.pezzo(numero, byte, da: da) { try? await sessione.mandaTesto(pezzo) }
        case .arrivato(numero, _, let mille):
            letto = Double(mille) / 1000
        default: break
        }
    }
}
