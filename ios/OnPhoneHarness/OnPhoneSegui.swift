import Foundation

private let brindisi = "Buonasera a tutti. Quest'anno ci siamo visti poco, e stasera siamo di nuovo tutti qui. Alziamo i bicchieri: a chi c'è, a chi è lontano, e a quello che viene. Nel 2026 abbiamo lavorato tanto, e io vi voglio ringraziare uno per uno. Marco ha portato il vino, Giulia ha cucinato per tre giorni, e la nonna ha fatto finta di non essere stanca. Adesso però basta parole: mangiamo, beviamo, e che l'anno nuovo sia più leggero di questo."

@MainActor func seguiTests() async {
    let byte = Array(brindisi.utf8)
    let parole = brindisi.split(separator: " ").map(String.init)

    /// Legge `parole` una alla volta come le dà un riconoscitore: la frase che cresce, e ogni tanto definitiva. Dà i punti detti.
    func leggi(_ seguito: inout Seguito, _ parole: [String], ogni: Int = 7, da ora: Double = 0) -> [Int] {
        var frase: [String] = [], detti: [Int] = []
        for (n, parola) in parole.enumerated() {
            frase.append(parola.lowercased().filter { $0.isLetter || $0.isNumber || $0 == "'" })
            let sicuro = frase.count == ogni || n == parole.count - 1
            _ = seguito.senti(frase.joined(separator: " "), sicuro: sicuro, ora: ora + Double(n) * 0.35)
            if let punto = seguito.daDire() { detti.append(punto) }
            if sicuro { frase = [] }
        }
        return detti
    }

    await test("segui: letto tutto, si arriva in fondo e mai indietro") {
        var seguito = Seguito(byte, lingua: "it-IT")
        let detti = leggi(&seguito, parole)
        try expect(seguito.finito, "fermo a \(seguito.byte) di \(byte.count)")
        try same(detti.last, byte.count)
        try expect(zip(detti, detti.dropFirst()).allSatisfy { $0 < $1 }, "indietro: \(detti)")
        try expect(detti.count > parole.count / 2, "solo \(detti.count) passi per \(parole.count) parole")
    }
    await test("segui: ogni punto detto è l'inizio di una parola") {
        var seguito = Seguito(byte, lingua: "it-IT")
        for punto in leggi(&seguito, parole) where punto < byte.count {
            try expect(byte[punto] != 0x20 && (punto == 0 || byte[punto - 1] == 0x20), "\(punto)")
        }
    }
    await test("segui: chiacchiere che non c'entrano non lo muovono") {
        var seguito = Seguito(byte, lingua: "it-IT")
        _ = leggi(&seguito, Array(parole.prefix(9)))
        let qui = seguito.byte
        try same(leggi(&seguito, "scusate un attimo che mi squilla il telefono pronto sì ti richiamo dopo grazie".split(separator: " ").map(String.init), da: 10), [])
        try same(seguito.byte, qui)
        let dopo = leggi(&seguito, Array(parole[9..<16]), da: 20)
        try expect((dopo.last ?? 0) > qui, "non riparte")
    }
    await test("segui: parole saltate e capite male") {
        var seguito = Seguito(byte, lingua: "it-IT")
        var storte = parole
        storte[4] = "zanno"
        storte[12] = "tuttiqui"
        storte.removeSubrange(20...21)
        _ = leggi(&seguito, storte)
        try expect(seguito.finito, "fermo a \(seguito.byte)")
    }
    await test("segui: la rotella lo sposta, e da lì riprende") {
        var seguito = Seguito(byte, lingua: "it-IT")
        _ = leggi(&seguito, Array(parole.prefix(30)))
        let inizio = brindisi.utf8.count - brindisi[brindisi.range(of: "Marco ha")!.lowerBound...].utf8.count
        seguito.vai(a: inizio)
        try same(seguito.byte, inizio)
        try same(seguito.daDire(), nil, "lo sanno già")
        let detti = leggi(&seguito, ["Marco", "ha", "portato", "il", "vino"], da: 30)
        try expect(!detti.isEmpty && detti.allSatisfy { $0 > inizio && $0 < inizio + 40 }, "\(detti)")
        seguito.vai(a: 0)
        _ = leggi(&seguito, Array(parole.prefix(5)), da: 60)
        try expect(seguito.byte > 0 && seguito.byte < 60, "\(seguito.byte)")
    }
    await test("segui: accenti, a capo e lettere strane contano i byte giusti") {
        let strano = Array("Perché è così?\n\n«Già», disse\u{a0}l'uomo — e andò via.".utf8)
        var seguito = Seguito(strano, lingua: "it-IT")
        try same(leggi(&seguito, "Perché è così Già disse l'uomo e andò via".split(separator: " ").map(String.init)).last, strano.count)
    }
    await test("segui: un libro intero non rallenta") {
        let libro = Array(String(repeating: brindisi + "\n", count: 1200).utf8)
        let da = ContinuousClock.now
        var seguito = Seguito(libro, lingua: "it-IT", da: libro.count / 2)
        let pronto = ContinuousClock.now - da
        _ = leggi(&seguito, parole)
        let tutto = ContinuousClock.now - da
        // Dirle dura mezzo minuto. Il Mac del server è lento, divide la macchina e questa prova non è ottimizzata.
        try expect(pronto < .seconds(2) && tutto - pronto < .seconds(3), "pronto in \(pronto), \(parole.count) parole in \(tutto - pronto)")
    }
    await test("elenco testi: come lo leggono gli occhiali") {
        try same(ElencoTesti.riga(.daSolo, []), "auto")
        try same(ElencoTesti.riga(.voce, [("Brindisi", "1 min"), ("Ricetta, pane", "40%")]), "voce\u{1F}Brindisi, 1 min\u{1F}Ricetta pane, 40%")
        let lunghi = (1...12).map { (nome: "Capitolo numero \($0) di un libro dal titolo davvero lunghissimo", quanto: "\($0 * 10) min") }
        let riga = ElencoTesti.riga(.aMano, lunghi)
        try expect(riga.utf8.count <= 240, "\(riga.utf8.count) byte")
        try same(riga.split(separator: "\u{1F}").count, 9)
        // Quello che si apre ha lo stesso titolo che c'è nell'elenco.
        let titolo = ElencoTesti.titolo(lunghi[2].nome, largo: ElencoTesti.largo(.aMano, lunghi))
        try expect(riga.contains("\u{1F}\(titolo), 30 min"), "\(titolo) non è in \(riga)")
        try same(ElencoTesti.titolo("  Ciao 😀 «mondo»\n‘bello’ "), "Ciao mondo 'bello'")
        try same(ElencoTesti.titolo("😀"), "Testo")
        try same(ElencoTesti.Modo.voce.dopo, .daSolo)
    }
    await test("posti: come li leggono gli occhiali") {
        try same(Posti.riga(cercato: "", [("Casa", nil), ("Duomo", 350)]), "\u{1F}Casa\u{1F}Duomo, 350 m")
        try same(Posti.riga(cercato: "farmacia", []), "farmacia")
        try same([4, 126, 994, 995, 1234, 9_940, 14_400].map(Posti.lontano), ["10 m", "130 m", "990 m", "1,0 km", "1,2 km", "9,9 km", "14 km"])
        try same(["Via Roma 12, Milano, Italia", "Via Roma, 12, Milano", "Duomo", ""].map(Posti.corto), ["Via Roma 12", "Via Roma 12", "Duomo", ""])
        let tanti = (1...9).map { (nome: "Farmacia comunale numero \($0) di Milano centro storico", metri: Double($0) * 1700) }
        let riga = Posti.riga(cercato: "una farmacia aperta adesso qui vicino per favore", tanti.map { ($0.nome, $0.metri) })
        try expect(riga.utf8.count <= 240 && riga.split(separator: "\u{1F}").count == 7, riga)
    }
    await test("posti: da come si dice a cosa si cerca") {
        for (detto, cerca) in [
            ("Voglio andare in farmacia", "farmacia"), ("Una farmacia.", "farmacia"), ("Via Imbriani 12", "Via Imbriani 12"), ("portami alla stazione centrale", "stazione centrale"),
            ("Cerca un bar", "bar"), ("all'aeroporto di Linate", "aeroporto di Linate"), ("Duomo", "Duomo"), ("L'Esselunga più vicina", "Esselunga più vicina"), ("Casa", "Casa"), ("Lainate", "Lainate"), ("Inter Store", "Inter Store"), ("Alassio", "Alassio"),
        ] { try same(Posti.cercato(detto), cerca, detto) }
    }
}
