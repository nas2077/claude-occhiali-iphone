import Foundation
import Observation

/// Le conversazioni scritte nell'app, tenute su questo telefono e da nessun'altra parte.
@MainActor @Observable
final class Chat {
    static let shared = Chat()

    struct Detto: Codable, Identifiable, Equatable {
        var id = UUID()
        var mia: Bool
        var testo: String
    }

    struct Una: Codable, Identifiable, Equatable {
        var id = UUID()
        var quando = Date()
        var ia: String
        var detti: [Detto] = []
        var titolo: String { detti.first { $0.mia }.map { String($0.testo.prefix(80)) } ?? "Nuova chat" }
    }

    private(set) var tutte: [Una] = []
    var aperta: UUID?
    /// Quella aperta va raccontata di nuovo all'IA, che nel frattempo l'ha dimenticata.
    private(set) var daRiprendere = false

    private static let massimo = 200
    private let dove = URL.applicationSupportDirectory.appending(path: "chat.json")

    private init() {
        if let dati = try? Data(contentsOf: dove), let lette = try? JSONDecoder().decode([Una].self, from: dati) { tutte = lette }
    }

    var adesso: [Detto] { tutte.first { $0.id == aperta }?.detti ?? [] }

    func apri(_ una: Una) {
        aperta = una.id
        daRiprendere = true
    }

    func nuova() { (aperta, daRiprendere) = (nil, false) }

    /// Le ultime battute da raccontare, se serve: a chat riaperta, o dopo i cinque minuti in cui l'IA la ricorda da sola.
    func prima() -> [Battuta] {
        guard let una = tutte.first(where: { $0.id == aperta }), daRiprendere || Date().timeIntervalSince(una.quando) > 300 else { return [] }
        var fuori: [Battuta] = [], domanda: String?
        for detto in una.detti {
            if detto.mia { domanda = detto.testo } else if let mia = domanda { fuori.append(Battuta(domanda: mia, risposta: detto.testo)); domanda = nil }
        }
        return fuori.suffix(6)
    }

    func aggiungi(mia: Bool, _ testo: String, ia: String, in quale: UUID? = nil) {
        let detto = Detto(mia: mia, testo: testo)
        if let i = tutte.firstIndex(where: { $0.id == quale ?? aperta }) {
            var una = tutte.remove(at: i)
            una.detti.append(detto)
            (una.quando, una.ia) = (Date(), ia)
            tutte.insert(una, at: 0)
        } else if quale == nil {
            let una = Una(ia: ia, detti: [detto])
            tutte.insert(una, at: 0)
            aperta = una.id
        }
        daRiprendere = false
        tutte = Array(tutte.prefix(Self.massimo))
        scrivi()
    }

    func togli(_ id: UUID) {
        tutte.removeAll { $0.id == id }
        if aperta == id { nuova() }
        scrivi()
    }

    func toglile() {
        tutte = []
        nuova()
        scrivi()
    }

    private func scrivi() {
        try? FileManager.default.createDirectory(at: dove.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? JSONEncoder().encode(tutte).write(to: dove, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }
}
