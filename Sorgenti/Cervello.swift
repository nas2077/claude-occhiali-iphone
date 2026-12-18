import Foundation
import Combine
import MediaPlayer

/// Tiene insieme tutto: il collegamento a Claude (Claude Code sul server, con i connettori dell'account),
/// la voce che entra dagli occhiali, la voce che esce e il collegamento Bluetooth che tiene viva l'app.
final class Cervello: ObservableObject {
    static let condiviso = Cervello()
    @Published var fase = "attesa"          // attesa, ascolto, pensa, conferma
    @Published var tu = ""
    @Published var risposta = ""
    @Published var cosa = ""
    @Published var inLinea = false
    @Published var occhiali = false
    @Published var ultimaAttesa: Double? = nil   // secondi dalla domanda al primo testo

    let motore = Motore()
    let voce = Voce()
    let orecchio = Orecchio()
    let ponte = Occhiali()
    let schermo = Schermo()
    private var avviato = false
    private var chiestaIl: Date? = nil

    func avvia() {
        if !avviato {
            avviato = true
            motore.arriva = { [weak self] m in self?.arriva(m) }
            motore.stato = { [weak self] su in self?.inLinea = su }
            orecchio.parziale = { [weak self] t in self?.tu = t; self?.motore.manda(["t": "parziale", "testo": t]) }
            orecchio.finito = { [weak self] t in self?.detto(t) }
            ponte.stato = { [weak self] su in self?.occhiali = su }
            ponte.avvia()
            schermo.avvia()
            comandiAudio()
        }
        motore.collega()
    }

    /// Il tocco sugli occhiali (play/pausa delle cuffie) e il tasto del telefono aprono l'ascolto.
    private func comandiAudio() {
        let c = MPRemoteCommandCenter.shared()
        for cmd in [c.togglePlayPauseCommand, c.playCommand, c.pauseCommand] {
            cmd.isEnabled = true
            cmd.addTarget { [weak self] _ in DispatchQueue.main.async { self?.tocco() }; return .success }
        }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = [MPMediaItemPropertyTitle: "Claude", MPNowPlayingInfoPropertyPlaybackRate: 0.0]
    }

    func tocco() {
        switch fase {
        case "conferma": conferma(true)
        case "ascolto": orecchio.chiudi()
        case "pensa": voce.zitto(); motore.manda(["t": "premi"])   // premere mentre lavora = ferma
        default: ascolta()
        }
    }

    func ascolta() {
        voce.zitto(); schermo.ferma()
        tu = ""; fase = "ascolto"
        motore.manda(["t": "premi"])
        orecchio.inizia()
    }

    func scrivi(_ testo: String) { let t = testo.trimmingCharacters(in: .whitespacesAndNewlines); if !t.isEmpty { motore.manda(["t": "premi"]); detto(t) } }

    private func detto(_ t: String) {
        guard !t.isEmpty else { fase = "attesa"; return }
        tu = t; risposta = ""; cosa = ""; fase = "pensa"; chiestaIl = Date(); ultimaAttesa = nil
        voce.nuova()
        schermo.mostra("«\(t)» …", titolo: "Claude ti ha sentito")
        motore.manda(["t": "detto", "testo": t])
    }

    func conferma(_ si: Bool) { motore.manda(["t": si ? "premi" : "no"]); fase = "pensa" }

    private func arriva(_ m: [String: Any]) {
        let t = m["t"] as? String ?? ""
        let testo = m["testo"] as? String ?? ""
        switch t {
        case "claude":
            if !testo.isEmpty, let c = chiestaIl, ultimaAttesa == nil { ultimaAttesa = Date().timeIntervalSince(c) }
            risposta = testo
            voce.segui(testo, fine: (m["fine"] as? Bool) == true)
            if (m["fine"] as? Bool) == true { fase = "attesa"; cosa = ""; schermo.mostra(testo) }
        case "stato":
            if let s = m["s"] as? String, ["attesa", "ascolto", "pensa", "conferma"].contains(s) {
                if s == "ascolto" && orecchio.attivo { return }
                fase = s
            }
        case "cosa": cosa = testo
        case "tu": if !testo.isEmpty && testo != "Dimmi…" { tu = testo }
        case "conferma": fase = "conferma"; risposta = testo; voce.nuova(); voce.segui(testo + ". Confermi?", fine: true); schermo.mostra(testo + "\nTocca per confermare.", titolo: "Claude chiede conferma")
        case "chi": motore.ciao()
        default: break
        }
    }
}
