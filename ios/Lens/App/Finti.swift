#if targetEnvironment(simulator)
import Foundation

/// Una giornata di prova, solo per le foto delle pagine sull'iPhone finto (`-foto YES`).
@MainActor enum Finti {
    static func metti() {
        GlassesLink.shared.fingi()
        let radice = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("giornata", isDirectory: true)
        let mattina = Calendar.current.startOfDay(for: Date())
        func momento(_ ora: Double, _ minuti: Double, _ titolo: String, _ breve: String, _ ricorda: [String], _ righe: [(Momento.Chi, String)]) {
            let da = mattina.addingTimeInterval(ora * 3600)
            var uno = Momento(id: "finto-\(Int(ora * 100))", da: da, a: da.addingTimeInterval(minuti * 60))
            (uno.titolo, uno.breve, uno.ricorda, uno.fermo, uno.riassunto) = (titolo, breve, ricorda.map { .init(testo: $0) }, true, true)
            uno.righe = righe.enumerated().map { .init(t: da.addingTimeInterval(Double($0.offset) * 20), chi: $0.element.0, testo: $0.element.1) }
            try? Cassetto(radice).salva(uno)
        }
        momento(0.1, 9, "Visita dal dentista", "Il controllo si fa giovedì alle quattro.", ["Dentista giovedì alle 16"], [(.altri, "Le va bene giovedì alle quattro?"), (.tu, "Sì, giovedì alle quattro va benissimo.")])
        momento(1.2, 24, "Viaggio a Torino", "Si parte sabato presto, con il treno delle otto.", ["Biglietti per sabato"], [(.tu, "Prendiamo il treno delle otto?"), (.altri, "Va bene, i biglietti li fai tu?"), (.tu, "Li faccio stasera.")])
        GiornataViva.shared.rileggi()
        if Testi.shared.tutti.isEmpty {
            Testi.shared.salva(.init(titolo: "Brindisi di fine anno", testo: "Buonasera a tutti. Quest'anno ci siamo visti poco, e stasera siamo di nuovo tutti qui. Alziamo i bicchieri: a chi c'è, a chi è lontano, e a quello che viene."))
            Testi.shared.salva(.init(titolo: "Pane fatto in casa", testo: "Cinquecento grammi di farina, trecento di acqua, dieci di sale. Impasta, poi lascia riposare due ore."))
        }
        if let meta = UserDefaults.standard.string(forKey: "vai") { Task { await Navigator.shared.start(meta) } }
        if UserDefaults.standard.string(forKey: "apri") == "traduci" {
            TranslateSaid.shared.comincia()
            TranslateSaid.shared.riga("Where are you from?", "Di dove sei?", numero: 1)
            TranslateSaid.shared.riga("The station is right behind the square.", "La stazione è proprio dietro la piazza.", numero: 2)
        }
    }
}
#endif
