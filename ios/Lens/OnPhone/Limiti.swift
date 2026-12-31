import Foundation

/// Le sicure dell'IA. Di serie le domande sono libere; ogni voce si può cambiare o togliere.
struct Limiti: Codable, Sendable, Equatable {
    /// Domande al giorno. nil: senza limite.
    var alGiorno: Int?
    /// ChatGPT può leggere gli impegni quando la domanda parla di loro.
    var impegni = true
    /// ChatGPT può sapere in che città si è.
    var luogo = true
    /// L'IA può comandare gli occhiali (`OrdiniIA`). nil, com'è in quelli salvati prima che ci fosse: sì.
    var ordini: Bool?
    var comanda: Bool {
        get { ordini ?? true }
        set { ordini = newValue }
    }
    private(set) var fatte = 0
    private(set) var giorno = ""

    static func oggi(_ adesso: Date) -> String {
        let p = Calendar.current.dateComponents([.year, .month, .day], from: adesso)
        return "\(p.year ?? 0)-\(p.month ?? 0)-\(p.day ?? 0)"
    }

    mutating func conta(_ adesso: Date) {
        if giorno != Self.oggi(adesso) { (giorno, fatte) = (Self.oggi(adesso), 0) }
        fatte += 1
    }

    func fatteOggi(_ adesso: Date = Date()) -> Int { giorno == Self.oggi(adesso) ? fatte : 0 }

    /// Cosa dire quando le domande di oggi sono finite.
    func basta(_ adesso: Date) -> String? {
        guard let alGiorno, fatteOggi(adesso) > alGiorno else { return nil }
        return "Hai finito le \(alGiorno) domande di oggi. Il limite si cambia nell’app, in IA."
    }
}
