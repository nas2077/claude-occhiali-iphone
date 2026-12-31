import Foundation

extension Comando {
    /// Lo fa, e dice in poche parole cos'è successo. nil: non c'è un testo con quel nome, e la domanda va all'IA.
    @MainActor func esegui() async -> String? {
        switch self {
        case .luce(let quanto): return await schermo { $0.brightness = Self.luce(quanto) } ?? "Luce al \(quanto)%"
        case .piuLuce(let quanto):
            var arrivo = 0
            return await schermo {
                arrivo = min(100, max(5, Int((Double($0.brightness) / 2.55).rounded()) + quanto))
                $0.brightness = Self.luce(arrivo)
            } ?? "Luce al \(arrivo)%"
        case .altezza(let su): return await schermo { $0.row = $0.row.map { min(60, max(0, $0 + (su ? -8 : 8))) } } ?? (su ? "Un po’ più su" : "Un po’ più giù")
        case .leggi(let titolo):
            let testi = Testi.shared
            guard let i = Self.scegli(titolo, fra: testi.tutti.map(\.nome)) else { return nil }
            do {
                try await testi.manda(testi.tutti[i])
                return "Apro \(testi.tutti[i].nome)"
            } catch { return error.localizedDescription }
        case .pausa(let minuti):
            ListeningPause.shared.pause(minutes: minuti)
            return "Non ascolto per \(minuti == 1 ? "un minuto" : "\(minuti) minuti")"
        case .riprendi:
            ListeningPause.shared.resume()
            return "Ti ascolto di nuovo"
        case .voce(let accesa):
            LetturaVoce.shared.accesa = accesa
            return accesa ? "Rispondo anche a voce" : "Rispondo in silenzio"
        }
    }

    private static func luce(_ quanto: Int) -> Int { Int((Double(quanto) * 2.55).rounded()) }

    /// Cambia l'immagine sulle lenti. nil se è andata, altrimenti cosa dire.
    @MainActor private func schermo(_ cambia: (inout GlassesLink.Picture) -> Void) async -> String? {
        let schermo = Schermo.shared
        await schermo.leggi()
        guard var adesso = schermo.immagine else { return "Gli occhiali non sono collegati." }
        cambia(&adesso)
        do {
            (schermo.scelte, schermo.immagine) = try await GlassesLink.shared.write(schermo.scelte, picture: adesso)
            return nil
        } catch { return "Non ci sono riuscito. Riprova." }
    }
}
