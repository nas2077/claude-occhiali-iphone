import Foundation

/// Al posto di `Navigator`, che ha bisogno di Mappe: posti e strade finti, messaggi veri.
@MainActor final class MappaFinta {
    var ponte: ((GlassesBridge.Event) -> Void)?
    var chieste: [String] = []
    var mezzo = "bici", viaggio = "", aperta = false, guasto: String?
    var trovati: [(nome: String, metri: Double?)] = [("Farmacia Centrale", 120), ("Farmacia Bovisa", 1240)]
    private let noti = ["Casa", "Via Imbriani 12", "Stazione Centrale"]
    private var mostrati: [String] = []
    nonisolated init() {}

    func manda() {
        mostrati = noti
        ponte?(.posti(Posti.riga(cercato: "", noti.map { ($0, nil) }), mezzo: mezzo))
    }
    func strada(_ dove: String, metri: Double = 200) {
        viaggio = dove
        ponte?(.nav(NavFrame(text: NavMap.text(toTurn: metri, instruction: "Svolta a destra in Via Dante", remaining: 3200, seconds: 700, arrival: "21:40", then: "Svolta a sinistra in Corso Como", destination: dove, imperial: false),
                             pose: "80807f00", route: "80808a80", roads: ["170708a90", "360809080"])))
    }
    func chiesto(_ a: GlassesWire.Action) {
        chieste.append("\(a.arg):\(a.index)")
        switch a.arg {
        case 0: aperta = false
        case 1:
            aperta = true
            manda()
            if viaggio.isEmpty { ponte?(.nav(NavFrame(pose: "80807f00", roads: ["170708a90", "360809080"]))) }
        case 2: mezzo = ["bici": "piedi", "piedi": "auto", "auto": "bici"][mezzo]!; manda()
        case 3: if mostrati.indices.contains(a.index) { strada(mostrati[a.index]) }
        case 4: viaggio = ""; ponte?(.nav(.off))
        default: break
        }
    }
    func cerca(_ detto: String) async throws -> String {
        if let guasto { throw RNLink.Failure(guasto) }
        try await Task.sleep(for: .milliseconds(200))
        mostrati = trovati.map(\.nome)
        return Posti.riga(cercato: Posti.cercato(detto), trovati)
    }
}

@MainActor func proveMappa() async {
    func apri() async throws {
        gesto("nav")
        try await vedo("il navigatore") { $0[0].hasPrefix("Nav") && $0.ha("Dove vuoi andare?") }
    }
    await prova("mappa: si apre senza chiedere niente, con la mappa di dove si è") {
        try await apri()
        let fine = Date().addingTimeInterval(2)
        while !mappa.aperta, Date() < fine { try await Task.sleep(for: .milliseconds(20)) }
        guard mappa.aperta else { throw Sbagliato(che: "il telefono non sa che è aperta") }
        try await mai("Claude", per: 1) { $0.ha("Ciao") || $0.ha("Dove andiamo") }
        gesto("home")
        try await Task.sleep(for: .milliseconds(300))
        guard !mappa.aperta else { throw Sbagliato(che: "il telefono non sa che è chiusa: \(mappa.chieste)") }
    }
    await prova("mappa: un posto di sempre, parte la strada, e si finisce") {
        try await apri()
        gesto("press")
        try await vedo("l'elenco") { $0.ha("Cerca un posto") && $0.ha("Casa") && $0.ha("Via Imbriani 12") }
        gesto("down", "down", "press")
        try await vedo("la strada") { $0.ha("200 m") && $0.ha("Svolta a destra in Via Dante") && $0.ha("21:40") }
        guard mappa.viaggio == "Via Imbriani 12" else { throw Sbagliato(che: "va a \(mappa.viaggio)") }
        gesto("press")
        try await vedo("si può finire") { $0.ha("Fine del percorso") }
        gesto("press")
        try await vedo("finita") { !$0.ha("Via Dante") && $0.ha("Dove vuoi andare?") }
    }
    await prova("mappa: cercato a voce, senza confermare") {
        try await apri()
        gesto("press")
        try await vedo("l'elenco") { $0.ha("Cerca un posto") }
        await bocca.di("Cercami una farmacia", ogni: .milliseconds(150))
        gesto("press")
        try await vedo("chiede dove") { $0.ha("Dimmi dove") }
        try await vedo("le parole") { $0.ha("Cercami una") }
        try await vedo("i trovati") { $0.ha("Farmacia Centrale") && $0.ha("120 m") && $0.ha("1,2 km") }
        gesto("down", "press")
        try await vedo("la strada") { $0.ha("Via Dante") }
        guard mappa.viaggio == "Farmacia Bovisa" else { throw Sbagliato(che: "va a \(mappa.viaggio)") }
        guard await cervello.prese().isEmpty else { throw Sbagliato(che: "l'ha chiesto all'IA") }
    }
    await prova("mappa: non trova, o Mappe non risponde") {
        mappa.trovati = []
        try await apri()
        await bocca.di("Un posto che non esiste", ogni: .milliseconds(40))
        gesto("press", "press")
        try await vedo("lo dice") { $0.ha("Non ho trovato niente") }
        gesto("home")
        mappa.guasto = "Mappe non risponde."
        try await apri()
        gesto("press", "press")
        try await vedo("il motivo") { $0.ha("Mappe non risponde.") }
        try await vedo("e torna alla mappa", entro: 8) { $0.ha("Dove vuoi andare?") }
    }
    await prova("mappa: con che cosa ci si muove") {
        try await apri()
        gesto("press")
        try await vedo("l'elenco") { $0.ha("Cerca un posto") }
        for _ in 0..<6 { gesto("down") }
        for mezzo in ["a piedi", "in auto", "in bici"] {
            gesto("press")
            try await vedo(mezzo) { $0.ha(mezzo) }
        }
    }
    await prova("mappa: Claude sopra la strada, la svolta resta") {
        mappa.strada("Duomo")
        gesto("nav")
        try await vedo("la strada") { $0.ha("Via Dante") }
        await cervello.metti { _ in "Sette gradi." }
        await bocca.di("Che tempo fa", ogni: .milliseconds(80))
        gesto("double")
        let l = try await vedo("la risposta") { $0.ha("Sette gradi.") }
        guard l.ha("200 m") else { throw Sbagliato(che: "coperta la svolta: \(l)") }
        mappa.strada("Duomo", metri: 50)
        try await vedo("la strada va avanti sotto") { $0.ha("50 m") }
        gesto("press")
        try await vedo("di nuovo tutta") { !$0.ha("Sette") && $0.ha("Via Dante") }
    }
    await prova("mappa: la strada resta se il telefono si stacca e torna") {
        mappa.strada("Duomo")
        gesto("nav")
        try await vedo("la strada") { $0.ha("Via Dante") }
        await riparti()
        mappa.strada("Duomo", metri: 90)
        try await vedo("riprende") { $0.ha("90 m") }
    }
}
