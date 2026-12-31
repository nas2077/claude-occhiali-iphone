import Foundation

/// I comandi che gli occhiali eseguono da soli, i limiti dell'IA e le chat riaperte.
@MainActor func comandiTests() async {
    await test("comandi: le frasi dette apposta") {
        let casi: [(String, Comando)] = [
            ("Luminosità al 40", .luce(40)), ("Metti la luminosità al 40%.", .luce(40)), ("porta la luminosità al 5 per cento per favore", .luce(5)),
            ("Luminosità al massimo", .luce(100)), ("metti la luce degli occhiali al minimo", .luce(5)), ("Alza la luminosità", .piuLuce(20)),
            ("abbassa un po’ la luminosità", .piuLuce(-20)), ("Puoi abbassare la luminosità", .piuLuce(-20)), ("Alza lo schermo", .altezza(su: true)), ("sposta in basso le scritte", .altezza(su: false)),
            ("Leggimi il testo discorso di Marco", .leggi(titolo: "discorso di marco")), ("Apri il libro dei Promessi Sposi", .leggi(titolo: "dei promessi sposi")),
            ("Smetti di ascoltare", .pausa(30)), ("non ascoltare per 10 minuti", .pausa(10)), ("Smetti di ascoltare per un'ora", .pausa(60)), ("Riprendi ad ascoltare", .riprendi),
            ("Rispondi a voce", .voce(true)), ("Rispondi in silenzio.", .voce(false)),
        ]
        for (detto, voluto) in casi { try same(Comando(detto), voluto, detto) }
    }

    await test("comandi: quello che è per l'IA va all'IA") {
        for detto in ["Abbassa la luce in salotto", "Alza la luce", "Che libro mi consigli?", "Leggimi le email", "Leggi il messaggio di Marco", "Com'è la luminosità del Sole?", "Luminosità al 400",
                      "Apri il cancello", "Quanto dura un testo di dieci pagine?", "Smetti di ascoltare quel cantante, è bravo?", ""] {
            try expect(Comando(detto) == nil, "«\(detto)» è diventato \(String(describing: Comando(detto)))")
        }
    }

    await test("comandi: il testo giusto fra tanti, o nessuno") {
        let nomi = ["Discorso per Marco", "Ricetta del tiramisù", "I promessi sposi", "Lezione 3"]
        try same(["dei promessi sposi", "discorso", "tiramisu", "lezione 3", "carbonara", "di"].map { Comando.scegli($0, fra: nomi) }, [2, 0, 1, 3, nil, nil])
    }

    await test("limiti: di serie nessuno, e quello scelto vale per un giorno") {
        var limiti = Limiti()
        let oggi = Date(timeIntervalSince1970: 1_800_000_000), domani = oggi.addingTimeInterval(86_400)
        for _ in 0..<500 { limiti.conta(oggi) }
        try same(limiti.basta(oggi), nil)
        limiti = Limiti()
        limiti.alGiorno = 2
        limiti.conta(oggi); limiti.conta(oggi)
        try same(limiti.basta(oggi), nil, "la seconda è ancora buona")
        limiti.conta(oggi)
        try expect(limiti.basta(oggi)?.contains("2") == true, "la terza no")
        try same(limiti.basta(domani), nil, "domani si ricomincia")
        limiti.conta(domani)
        try same(limiti.fatteOggi(domani), 1)
    }

    await test("limiti: quelli salvati da un'app di prima si leggono ancora") {
        let vecchio = try JSONDecoder().decode(PhoneSetup.Kept.self, from: Data(#"{"account":true,"ai":{"provider":"anthropic","models":{},"baseURL":"","search":false,"quickEffort":"","maxInput":0},"cards":false,"language":"it-IT"}"#.utf8))
        try same(vecchio.limiti, nil)
    }

    await test("ordini: l'IA li scrive fra parentesi, e sulla lente non si vedono") {
        let casi: [(String, String, [String])] = [
            ("Fatto, è più bassa. [occhiali: luminosità al 40]", "Fatto, è più bassa.", ["luminosità al 40"]),
            ("La più vicina è Da Michele [occhiali: portami in Via Roma 3, Milano], a 400 metri.", "La più vicina è Da Michele, a 400 metri.", ["portami in Via Roma 3, Milano"]),
            ("[[Occhiali: rispondi a voce]]", "", ["rispondi a voce"]),
            ("Ecco.\n[occhiali: timer di 10 minuti", "Ecco.", ["timer di 10 minuti"]),
            ("Gli occhiali [quelli nuovi] sono leggeri.", "Gli occhiali [quelli nuovi] sono leggeri.", []),
            ("a [occhiali: uno] b [occhiali: due] c [occhiali: tre] d [occhiali: quattro]", "a b c d", ["uno", "due", "tre"]),
        ]
        for (risposta, parole, ordini) in casi {
            let r = OrdiniIA.separa(risposta)
            try same(r.parole, parole, risposta); try same(r.ordini, ordini, risposta)
        }
    }

    await test("ordini: ognuno di quelli insegnati all'IA è un comando vero") {
        let insegnati = OrdiniIA.nota.components(separatedBy: "[occhiali: ").dropFirst().compactMap { $0.components(separatedBy: "]").first }
        try same(insegnati.count, 10)
        // Il timer e la strada li capiscono le regole comuni (prompts.json), gli altri `Comando`.
        for ordine in insegnati where !ordine.hasPrefix("timer") && !ordine.hasPrefix("portami") && !ordine.hasPrefix("ferma") {
            try expect(Comando(ordine) != nil, "«\(ordine)» non è un comando")
        }
    }

    await test("limiti: comandare gli occhiali è di serie, anche in quelli salvati prima") {
        try expect(Limiti().comanda, "di serie")
        let prima = try JSONDecoder().decode(Limiti.self, from: Data(#"{"impegni":true,"luogo":false,"fatte":3,"giorno":"2026-12-30"}"#.utf8))
        try expect(prima.comanda && !prima.luogo, "letti male")
    }

    await test("comandi: una chat riaperta si racconta a Claude con la prossima domanda") {
        try same(PhoneMind.conPrima([], "E domani?"), "E domani?")
        let intera = PhoneMind.conPrima([Battuta(domanda: "Che tempo fa?", risposta: "Piove.")], "E domani?")
        try expect(intera.contains("Io: Che tempo fa?\nTu: Piove.") && intera.hasSuffix("E domani?"), intera)
    }
}
