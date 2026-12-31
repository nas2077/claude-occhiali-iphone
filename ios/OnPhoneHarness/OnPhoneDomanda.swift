import Foundation

/// Un riconoscitore finto: dice quello che gli si fa dire.
private final class Finto: RecogniserSession, @unchecked Sendable {
    let results: AsyncThrowingStream<Recognised, any Error>
    let di: AsyncThrowingStream<Recognised, any Error>.Continuation
    private let lucchetto = NSLock()
    private var _sentiti = 0, _finita = false, _via = false
    /// Le parole che escono solo alla fine.
    var alla: [HeardWord]
    init(alla: [HeardWord] = []) {
        (results, di) = AsyncThrowingStream.makeStream()
        self.alla = alla
    }
    var sentiti: Int { lucchetto.withLock { _sentiti } }
    var finita: Bool { lucchetto.withLock { _finita } }
    var via: Bool { lucchetto.withLock { _via } }
    func feed(_ pcm: [Int16]) { lucchetto.withLock { _sentiti += pcm.count } }
    func end() {
        lucchetto.withLock { _finita = true }
        if !alla.isEmpty { di.yield(.settled(alla)) }
        di.finish()
    }
    func cancel() { lucchetto.withLock { _via = true }; di.finish() }
}

private func parola(_ testo: String) -> HeardWord { HeardWord(text: testo, start: 0, end: 0) }

/// Passa il tempo a decimi: a ogni istante le parole capite e se qualcuno sta parlando. Dà quando finisce e come.
private func scorri(fino: Double = 60, _ mondo: (Double) -> (parole: String, parla: Bool)) -> (quando: Double, esito: FineDomanda.Esito) {
    var fine = FineDomanda(), quiete = 0.0, parlato = false
    for decimo in 1...Int(fino * 10) {
        let ora = Double(decimo) / 10, adesso = mondo(ora)
        if adesso.parla { (quiete, parlato) = (0, true) } else { quiete += 0.1 }
        let esito = fine.passo(ora: ora, parole: adesso.parole, quiete: quiete, parlato: parlato)
        if esito != .ancora { return (ora, esito) }
    }
    return (fino, .ancora)
}

@MainActor func domandaTests() async {
    let frase = ["Qual", "è", "il", "numero", "atomico", "dell'ossigeno"]
    /// Una parola ogni 0,35 secondi da mezzo secondo in poi, capita `ritardo` dopo.
    func dette(_ ora: Double, _ parole: [String], ritardo: Double = 0.4) -> String {
        parole.prefix(max(0, Int((ora - 0.5 - ritardo) / 0.35) + ((ora - 0.5 - ritardo) >= 0 ? 1 : 0))).joined(separator: " ")
    }

    await test("domanda: parte da sola poco dopo l'ultima parola") {
        let fine = 0.5 + 0.35 * Double(frase.count)
        let r = scorri { ora in (dette(ora, frase), ora >= 0.5 && ora < fine) }
        try same(r.esito, .finita)
        try expect(r.quando > fine + 0.8 && r.quando < fine + 1.8, "finita a \(r.quando), l'ultima parola a \(fine)")
    }
    await test("domanda: una pausa per pensare non la taglia") {
        // «Quanto dista la Luna… dalla Terra»: 0,8 secondi zitto a metà.
        let r = scorri { ora in
            let prima = "Quanto dista la Luna", seconda = ora > 3.2
            return (ora < 0.9 ? "" : ora < 2 ? "Quanto dista" : seconda ? prima + " dalla Terra" : prima, ora > 0.5 && ora < 2 || ora > 2.8 && ora < 3.6)
        }
        try same(r.esito, .finita)
        try expect(r.quando > 4.3, "tagliata a \(r.quando)")
    }
    await test("domanda: finisce con «di», si aspetta di più") {
        let r = scorri { ora in ("Qual è la capitale di", ora > 0.5 && ora < 2) }
        let intera = scorri { ora in ("Qual è la capitale", ora > 0.5 && ora < 2) }
        try expect(r.quando >= intera.quando + 0.9, "\(r.quando) contro \(intera.quando)")
        for (parole, sospesa) in [("dimmi l'", true), ("che ore sono?", false), ("vai a", true), ("vai a casa", false), ("pane, latte e", true), ("", false), ("quando.", false)] {
            try same(FineDomanda.sospesa(parole), sospesa, parole)
        }
    }
    await test("domanda: nel rumore, dove non fa mai silenzio, bastano le parole") {
        let r = scorri { ora in (dette(ora, frase), ora > 0.2) }
        try same(r.esito, .finita)
        try expect(r.quando < 7, "finita solo a \(r.quando)")
    }
    await test("domanda: nessuno parla") {
        let r = scorri { _ in ("", false) }
        try same(r.esito, .niente)
        try expect(abs(r.quando - 8) < 0.2, "\(r.quando)")
    }
    await test("domanda: si sente parlare ma le parole non arrivano") {
        let r = scorri { ora in ("", ora > 0.5 && ora < 2) }
        try same(r.esito, .finita)
        try expect(r.quando < 4, "\(r.quando)")
        let rumore = scorri { _ in ("", true) }
        try expect(rumore.quando <= 12.1, "\(rumore.quando)")
    }
    await test("domanda: non dura per sempre") {
        let r = scorri { ora in (String(repeating: "ancora ", count: Int(ora * 3)), true) }
        try expect(r.quando <= 40.1, "\(r.quando)")
    }
    await test("domanda: mille ritmi diversi, mai tagliata a metà parola") {
        var caso = SystemRandomNumberGenerator()
        for _ in 0..<1000 {
            let quante = Int.random(in: 1...14, using: &caso), passo = Double.random(in: 0.22...0.6, using: &caso), ritardo = Double.random(in: 0.1...0.9, using: &caso)
            let parole = (0..<quante).map { _ in ["casa", "sole", "dimmi", "domani", "strada", "quanto"].randomElement(using: &caso)! }
            let fine = 0.5 + passo * Double(quante)
            let r = scorri { ora in
                let capite = max(0, min(quante, Int((ora - 0.5 - ritardo) / passo) + 1))
                return (ora < 0.5 + ritardo ? "" : parole.prefix(capite).joined(separator: " "), ora > 0.5 && ora < fine)
            }
            try expect(r.esito == .finita && r.quando >= fine + 0.5, "\(quante) parole ogni \(passo), ritardo \(ritardo): finita a \(r.quando), parlava fino a \(fine)")
            try expect(r.quando <= fine + 2.4, "troppo tardi: \(r.quando) dopo \(fine)")
        }
    }
    await test("diretta: le parole crescono mentre si parla") {
        let finto = Finto(alla: [parola(" dell'ossigeno?")])
        let diretta = Diretta { finto }
        diretta.senti([1, 2, 3])
        finto.di.yield(.volatile([parola("Qual")]))
        try await finche { diretta.parole == "Qual" }
        finto.di.yield(.volatile([parola("Qual"), parola(" è il numero")]))
        try await finche { diretta.parole == "Qual è il numero" }
        finto.di.yield(.settled([parola("Qual è il numero")]))
        finto.di.yield(.volatile([parola(" atomico")]))
        try await finche { diretta.parole == "Qual è il numero atomico" }
        finto.di.yield(.settled([parola("atomico")]))
        try await finche { diretta.parole == "Qual è il numero atomico" }
        try same(await diretta.fine(), "Qual è il numero atomico dell'ossigeno?")
        try same(finto.sentiti, 3)
        diretta.senti([4])
        try same(finto.sentiti, 3, "dopo la fine")
    }
    await test("diretta: il suono detto prima che sia pronto non si perde") {
        let finto = Finto(alla: [parola("Ciao")])
        let diretta = Diretta { try await Task.sleep(for: .milliseconds(150)); return finto }
        for _ in 0..<5 { diretta.senti([Int16](repeating: 7, count: 640)) }
        try same(await diretta.fine(), "Ciao")
        try same(finto.sentiti, 3200)
    }
    await test("diretta: se si rompe, le parole prese restano, e chi aspetta non resta appeso") {
        let finto = Finto()
        let diretta = Diretta { finto }
        finto.di.yield(.volatile([parola("Che ore")]))
        try await finche { diretta.parole == "Che ore" }
        finto.di.finish(throwing: SpeechFailure.behind)
        try same(await diretta.fine(), "Che ore")
        let mai = Diretta { throw SpeechFailure.behind }
        try same(await mai.fine(), "")
        let lenta = Diretta { try await Task.sleep(for: .seconds(60)); return Finto() }
        let da = ContinuousClock.now
        try same(await lenta.fine(entro: .milliseconds(200)), "")
        try expect(ContinuousClock.now - da < .seconds(2), "è rimasta appesa")
    }
    await test("diretta: annullata, il riconoscitore si ferma") {
        let finto = Finto()
        let diretta = Diretta { finto }
        diretta.senti([1])
        try await finche { finto.sentiti == 1 }
        diretta.lascia()
        try expect(finto.via, "ancora acceso")
    }
}

private func finche(_ vero: @Sendable () -> Bool) async throws {
    for _ in 0..<200 {
        if vero() { return }
        try await Task.sleep(for: .milliseconds(5))
    }
    throw Wrong(what: "non è mai successo")
}
