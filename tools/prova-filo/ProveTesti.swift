import Foundation

/// Al posto di `SeguiVoce`: i conti sono quelli veri (`Seguito`), chi parla è la prova.
@MainActor final class SeguiVoce {
    static let shared = SeguiVoce()
    private(set) var numero: UInt32 = 0
    private var seguito: Seguito?
    private var arrivo: (Int) -> Void = { _ in }
    private var ora = 0.0
    var segue: Bool { seguito != nil }
    var byte: Int { seguito?.byte ?? -1 }
    func segui(_ numero: UInt32, _ byte: [UInt8], da: Int, arrivo: @escaping (Int) -> Void, problema: @escaping (String) -> Void) {
        (self.numero, self.arrivo) = (numero, arrivo)
        seguito = Seguito(byte, lingua: "it-IT", da: da)
    }
    func spostato(_ numero: UInt32, a byte: Int) { if numero == self.numero, seguito?.byte != byte { seguito?.vai(a: byte) } }
    func basta() { seguito = nil }
    func dico(_ frase: String) async throws {
        ora += 20
        var detta = ""
        for parola in frase.split(separator: " ") {
            detta += " " + parola.lowercased().filter { $0.isLetter || $0.isNumber || $0 == "'" }
            _ = seguito?.senti(detta, sicuro: false, ora: ora)
            if let punto = seguito?.daDire() { arrivo(punto) }
            try await Task.sleep(for: .milliseconds(25))
        }
        _ = seguito?.senti(detta, sicuro: true, ora: ora)
        if let punto = seguito?.daDire() { arrivo(punto) }
    }
}

private let brindisi = "Buonasera a tutti. Quest'anno ci siamo visti poco, e stasera siamo di nuovo tutti qui. Alziamo i bicchieri: a chi c'è, a chi è lontano, e a quello che viene. Marco ha portato il vino, Giulia ha cucinato per tre giorni, e la nonna ha fatto finta di non essere stanca. Adesso però basta parole: mangiamo, beviamo, e che l'anno nuovo sia più leggero."
private let libro = (1...900).map { "Questa è la frase numero \($0) del libro." }.joined(separator: " ")

/// La riga da dire è quella accesa: di lì si capisce a che punto è la lente. Qui basta sapere il punto dal telefono.
@MainActor private func parte(_ nome: String) -> Double { Testi.shared.tutti.first { $0.nome == nome }.flatMap { Testi.shared.segni[$0.id]?.parte } ?? -1 }
@MainActor private func aspetta(_ che: String, entro: Double = 6, _ vero: () -> Bool) async throws {
    let fine = Date().addingTimeInterval(entro)
    while Date() < fine { if vero() { return }; try await Task.sleep(for: .milliseconds(15)) }
    throw Sbagliato(che: "\(che): non è successo. Lente: \(occhiali.lente)")
}

@MainActor private func metti(_ modo: ElencoTesti.Modo) async throws {
    let testi = Testi.shared
    for testo in testi.tutti { testi.togli(testo.id) }
    testi.passo = 240
    testi.modo = modo
    testi.salva(.init(titolo: "Libro lungo", testo: libro))
    testi.salva(.init(titolo: "Brindisi, di fine anno", testo: brindisi))
    gesto("prompter")
    try await vedo("l'elenco") { $0.ha("Brindisi di fine anno") && $0.ha("Libro lungo") && $0.ha("1 min") }
}

@MainActor func proveTesti() async {
    await prova("testi: senza testi dice cosa fare") {
        for testo in Testi.shared.tutti { Testi.shared.togli(testo.id) }
        gesto("prompter")
        try await vedo("vuoto") { $0.ha("Nessun testo") }
    }
    await prova("testi: scelto dalla lente si apre, va da solo e arriva in fondo") {
        try await metti(.daSolo)
        gesto("press")
        try await vedo("il testo") { $0.ha("Buonasera a tutti.") }
        try await aspetta("avanti da solo", entro: 12) { parte("Brindisi, di fine anno") > 0.2 }
        try await aspetta("in fondo", entro: 40) { parte("Brindisi, di fine anno") >= 1 }
        try await vedo("la fine") { $0.ha("Fine") }
        gesto("press")
        try await vedo("l'elenco di nuovo") { $0.ha("Libro lungo") }
    }
    await prova("testi: un clic ferma, un altro riparte") {
        try await metti(.daSolo)
        gesto("press")
        try await vedo("il testo") { $0.ha("Buonasera") }
        try await aspetta("va", entro: 12) { parte("Brindisi, di fine anno") > 0.1 }
        gesto("press")
        try await Task.sleep(for: .milliseconds(300))
        let qui = parte("Brindisi, di fine anno")
        try await Task.sleep(for: .milliseconds(1500))
        guard abs(parte("Brindisi, di fine anno") - qui) < 0.03 else { throw Sbagliato(che: "non si è fermato: \(qui) \(parte("Brindisi, di fine anno"))") }
        gesto("press")
        try await aspetta("riparte", entro: 12) { parte("Brindisi, di fine anno") > qui + 0.1 }
    }
    await prova("testi: un libro arriva a pezzi, e si riprende da dove si era") {
        try await metti(.aMano)
        gesto("down", "press")
        try await vedo("il libro") { $0.ha("Questa è la frase numero 1 ") }
        for _ in 0..<60 { gesto("down"); try await Task.sleep(for: .milliseconds(12)) }
        let l = try await vedo("più avanti") { !$0.ha("numero 1 del") && $0.ha("frase numero") }
        gesto("home")
        try await Task.sleep(for: .milliseconds(500))
        guard parte("Libro lungo") > 0.02 else { throw Sbagliato(che: "punto non segnato: \(parte("Libro lungo")) \(l)") }
        // Come se l'app fosse ripartita: gli occhiali l'hanno ancora, e si continua.
        gesto("prompter")
        try await vedo("in elenco a metà") { $0.ha("%") }
        gesto("down", "press")
        try await vedo("riprende") { !$0.ha("numero 1 del") && $0.ha("frase numero") }
    }
    await prova("testi: dietro alla voce") {
        try await metti(.voce)
        gesto("press")
        try await vedo("il testo") { $0.ha("Buonasera a tutti.") }
        try await aspetta("ascolta") { SeguiVoce.shared.segue }
        try await mai("va da solo", per: 1) { !$0.ha("Buonasera a tutti.") }
        guard parte("Brindisi, di fine anno") < 0.01 else { throw Sbagliato(che: "si è mosso da solo") }
        try await SeguiVoce.shared.dico("Buonasera a tutti Quest'anno ci siamo visti poco e stasera siamo di nuovo tutti qui Alziamo i bicchieri")
        try await aspetta("segue") { parte("Brindisi, di fine anno") > 0.25 }
        try await vedo("la lente va dietro") { !$0.ha("Buonasera a tutti.") || $0.ha("Alziamo i") }
        try await SeguiVoce.shared.dico("scusate mi squilla il telefono un secondo che arrivo")
        let qui = parte("Brindisi, di fine anno")
        guard qui < 0.35 else { throw Sbagliato(che: "le chiacchiere l'hanno mosso: \(qui)") }
        try await SeguiVoce.shared.dico("a chi c'è a chi è lontano e a quello che viene Marco ha portato il vino Giulia ha cucinato per tre giorni e la nonna ha fatto finta di non essere stanca Adesso però basta parole mangiamo beviamo e che l'anno nuovo sia più leggero")
        try await aspetta("in fondo") { parte("Brindisi, di fine anno") >= 1 }
        try await vedo("la fine") { $0.ha("Fine") }
    }
    await prova("testi: con la voce la rotella torna indietro e si riprende di lì") {
        try await metti(.voce)
        gesto("press")
        try await vedo("il testo") { $0.ha("Buonasera") }
        try await aspetta("ascolta") { SeguiVoce.shared.segue }
        try await SeguiVoce.shared.dico("Buonasera a tutti Quest'anno ci siamo visti poco e stasera siamo di nuovo tutti qui Alziamo i bicchieri a chi c'è")
        try await aspetta("segue") { parte("Brindisi, di fine anno") > 0.28 }
        for _ in 0..<8 { gesto("up") }
        try await aspetta("il telefono lo sa") { SeguiVoce.shared.byte == 0 }
        try await SeguiVoce.shared.dico("Buonasera a tutti")
        try await aspetta("riprende dall'inizio") { SeguiVoce.shared.byte > 10 && SeguiVoce.shared.byte < 40 }
    }
    await prova("testi: con la voce fermare e uscire spengono l'ascolto") {
        try await metti(.voce)
        gesto("press")
        try await vedo("il testo") { $0.ha("Buonasera") }
        try await aspetta("ascolta") { SeguiVoce.shared.segue }
        gesto("press")
        try await aspetta("fermo") { !SeguiVoce.shared.segue }
        gesto("press")
        try await aspetta("di nuovo") { SeguiVoce.shared.segue }
        gesto("home")
        try await aspetta("uscito") { !SeguiVoce.shared.segue }
    }
    await prova("testi: chi li fa andare avanti si cambia dalla lente") {
        try await metti(.daSolo)
        gesto("down", "down")
        for (modo, parola) in [(ElencoTesti.Modo.aMano, "a mano"), (.voce, "voce"), (.daSolo, "da solo")] {
            gesto("press")
            try await aspetta("\(modo)") { Testi.shared.modo == modo }
            try await vedo(parola) { $0.ha(parola) }
        }
    }
    await prova("testi: aperto dal telefono compare da solo, e il titolo è lo stesso dell'elenco") {
        try await metti(.aMano)
        gesto("home")
        try await Testi.shared.manda(Testi.shared.tutti[1])
        try await vedo("il libro") { $0.ha("Questa è la frase numero 1 ") }
        gesto("home"); gesto("prompter")
        let l = try await vedo("una volta sola") { $0.ha("Libro lungo") }
        guard l.tutto.components(separatedBy: "Libro lungo").count == 2 else { throw Sbagliato(che: "doppio: \(l)") }
    }
    await prova("testi: il telefono si scollega e torna mentre si legge") {
        try await metti(.aMano)
        gesto("down", "press")
        try await vedo("il libro") { $0.ha("frase numero 1 ") }
        await riparti()
        try await Task.sleep(for: .milliseconds(600))
        // Molto più in là del pezzo che avevano già: il resto deve arrivare dal telefono tornato.
        for _ in 0..<320 { gesto("down"); try await Task.sleep(for: .milliseconds(6)) }
        try await vedo("il seguito arriva ancora", entro: 10) { l in (380...600).contains { l.ha("numero \($0) ") } }
    }
    await prova("testi: Claude sopra il teleprompter, e poi si continua") {
        try await metti(.voce)
        gesto("press")
        try await vedo("il testo") { $0.ha("Buonasera") }
        try await aspetta("ascolta") { SeguiVoce.shared.segue }
        await cervello.metti { _ in "Fatto." }
        await bocca.di("Che ore sono", ogni: .milliseconds(60))
        gesto("double")
        try await vedo("la risposta") { $0.ha("Fatto.") }
        gesto("press")
        try await vedo("di nuovo il testo") { !$0.ha("Fatto.") && $0.ha("Buonasera") }
        guard SeguiVoce.shared.segue else { throw Sbagliato(che: "non segue più la voce") }
        try await SeguiVoce.shared.dico("Buonasera a tutti Quest'anno ci siamo visti poco")
        try await aspetta("segue ancora") { parte("Brindisi, di fine anno") > 0.1 }
    }
}

/// Su Windows non c'è: ogni prova ha la sua cartella, vuota.
extension URL {
    static let applicationSupportDirectory = FileManager.default.temporaryDirectory.appendingPathComponent("filo-\(ProcessInfo.processInfo.processIdentifier)")
}
