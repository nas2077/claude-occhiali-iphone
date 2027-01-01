import Foundation

private let saluto = "Ciao Anas, parla pure"

@MainActor func proveClaude() async {
    await cervello.metti(feed: GlanceFeed(weather: "18°C Clear", lastAt: ISO8601DateFormatter().string(from: Date()), lastQuestion: "Domanda vecchia?", lastAnswer: "Risposta vecchia."))
    await prova("claude: chiedo, le parole compaiono, parte da sola, risponde e se ne va") {
        await cervello.metti { _ in "Otto." }
        await bocca.di("Qual è il numero atomico dell'ossigeno")
        gesto("double")
        try await vedo("il saluto") { $0.ha(saluto) }
        try await vedo("le prime parole mentre parla") { $0.ha("Qual è il") && !$0.ha("ossigeno") }
        try await vedo("tutta la domanda") { $0.ha("numero atomico dell'ossigeno") }
        try await chieste(["Qual è il numero atomico dell'ossigeno?"])
        let l = try await vedo("la risposta") { $0.ha("Otto.") }
        guard l.ha("Qual è il numero atomico") else { throw Sbagliato(che: "senza la domanda sopra: \(l)") }
        try await vedo("se n'è andata") { !$0.ha("Otto.") && !$0.ha("Qual è") && !$0.ha("Ciao") }
        try await mai("ricompare da sola", per: 2) { $0.ha("Otto.") || $0.ha("Qual è") || $0.ha("vecchia") }
    }
    await prova("claude: quello che si era chiesto prima non torna mai, nemmeno ricollegandosi") {
        try await mai("prima", per: 0.5) { $0.ha("vecchia") }
        await riparti()
        corsa.ponte.post(.refresh)
        try await mai("dopo il ricollegamento", per: 2) { $0.ha("vecchia") || $0.ha("Otto") }
        for pagina in ["todos", "live", "day", "home"] {
            gesto(pagina)
            try await mai(pagina, per: 0.3) { $0.ha("vecchia") || $0.ha("Otto") }
        }
    }
    await prova("claude: due domande uguali con la stessa risposta") {
        await cervello.metti { _ in "Sono le otto." }
        await bocca.di("Che ore sono")
        for _ in 0..<2 {
            gesto("double")
            try await vedo("il saluto") { $0.ha(saluto) && !$0.ha("Sono le otto") }
            try await vedo("la risposta") { $0.ha("Sono le otto.") }
            try await chieste(["Che ore sono?"])
            gesto("press")
            try await vedo("chiusa") { !$0.ha("Sono le otto.") }
        }
    }
    await prova("claude: un clic mentre parlo vuol dire basta così") {
        await bocca.di("Metti un timer di dieci minuti e poi ricordami la pasta", ogni: .milliseconds(200))
        gesto("double")
        try await vedo("le prime parole") { $0.ha("Metti un timer") }
        gesto("press")
        for _ in 0..<100 where await cervello.chieste.isEmpty { try await Task.sleep(for: .milliseconds(20)) }
        let prese = await cervello.prese()
        guard prese.count == 1, prese[0].hasPrefix("Metti un timer"), !prese[0].contains("pasta") else { throw Sbagliato(che: "\(prese)") }
    }
    await prova("claude: girare la rotella annulla, e non parte niente") {
        await bocca.di("Lascia stare questa domanda che non serve", ogni: .milliseconds(150))
        gesto("double")
        try await vedo("le prime parole") { $0.ha("Lascia stare") }
        gesto("down")
        try await vedo("chiusa") { !$0.ha("Lascia") && !$0.ha("Ciao") }
        try await mai("torna", per: 1.5) { $0.ha("Lascia") }
        try await chieste([])
        guard await !bocca.ascolta else { throw Sbagliato(che: "il telefono ascolta ancora") }
    }
    await prova("claude: nessuno parla") {
        await bocca.di("")
        gesto("double")
        try await vedo("lo dice") { $0.ha("Non ho") }
        try await vedo("e se ne va") { !$0.ha("Non ho") && !$0.ha("Ciao") }
        try await chieste([])
    }
    await prova("claude: l'IA non risponde, dice perché") {
        await cervello.rompi("Claude è pieno. Riprova tra un'ora.")
        await bocca.di("Ciao come stai")
        gesto("double")
        try await vedo("il motivo") { $0.ha("Claude è pieno.") }
        try await vedo("e se ne va") { !$0.ha("pieno") }
    }
    await prova("claude: pensa a lungo") {
        await cervello.aspetta(.seconds(5))
        await cervello.metti { _ in "Ci ho pensato." }
        await bocca.di("Dimmi una cosa difficile")
        gesto("double")
        try await vedo("la domanda resta") { $0.ha("cosa difficile?") }
        try await mai("sparisce o dice altro", per: 3) { !$0.ha("cosa difficile?") || $0.ha("Nessuna") || $0.ha("otto") }
        try await vedo("la risposta") { $0.ha("Ci ho pensato.") }
    }
    await prova("claude: una nuova domanda prende il posto di quella che sta pensando") {
        await cervello.aspetta(.milliseconds(1500))
        await cervello.metti { "Dico \($0.prefix(5))" }
        await bocca.di("Prima domanda")
        gesto("double")
        try await vedo("la prima") { $0.ha("Prima domanda?") }
        await bocca.di("Seconda domanda", ogni: .milliseconds(500))
        gesto("double")
        try await mai("la risposta alla prima sulla seconda", per: 2.6) { $0.ha("Dico Prima") }
        try await vedo("la risposta giusta") { $0.ha("Dico Secon") }
    }
    await prova("claude: il telefono si scollega mentre pensa") {
        await cervello.aspetta(.seconds(2))
        await bocca.di("Ci sei ancora")
        gesto("double")
        try await vedo("la domanda") { $0.ha("Ci sei ancora?") }
        occhiali.scollega()
        try await vedo("lo dice") { $0.ha("scollegato") || $0.ha("non collegato") }
        try await vedo("e se ne va") { !$0.ha("collegato") && !$0.ha("Ci sei") }
        await corsa.compito.value
        corsa = Corsa()
        try await mai("ricompare", per: 2.5) { $0.ha("Ci sei") || $0.ha("Dico") }
        await cervello.metti { _ in "Eccomi." }
        await cervello.aspetta(.milliseconds(100))
        gesto("double")
        try await vedo("dopo funziona") { $0.ha("Eccomi.") }
    }
    await prova("claude: il telefono si scollega mentre parlo") {
        await bocca.di("Una frase molto lunga che non finisce prima che cada il collegamento", ogni: .milliseconds(200))
        gesto("double")
        try await vedo("le parole") { $0.ha("Una frase") }
        await riparti()
        try await vedo("chiusa") { !$0.ha("Una frase") && !$0.ha("Ciao") }
        try await mai("torna", per: 1.5) { $0.ha("Una frase") }
    }
    await prova("claude: senza telefono lo dice subito") {
        occhiali.scollega()
        await corsa.compito.value
        gesto("double")
        try await vedo("lo dice") { $0.ha("Telefono non collegato") }
        corsa = Corsa()
        try await vedo("e se ne va") { !$0.ha("collegato") }
    }
    await prova("claude: una risposta lunga si legge tutta e resta una scheda") {
        let lunga = "La Luna dista in media trecentottantaquattromila chilometri dalla Terra, ma la distanza cambia durante il mese perché l'orbita non è un cerchio perfetto e quindi a volte sembra più grande."
        await cervello.metti { _ in lunga }
        await bocca.di("Quanto dista la Luna")
        gesto("double")
        let l = try await vedo("l'inizio") { $0.ha("La Luna dista") }
        guard l.count <= 14 else { throw Sbagliato(che: "troppe righe: \(l)") }
        for _ in 0..<6 { gesto("down") }
        try await vedo("la fine, girando") { $0.ha("più grande.") }
        gesto("press")
        try await vedo("chiusa") { !$0.ha("grande") }
    }
    await prova("claude: sopra ogni pagina, e la pagina resta quella") {
        await cervello.metti { _ in "Fatto." }
        await bocca.di("Ciao Claude", ogni: .milliseconds(60))
        for pagina in ["prompter", "nav", "live", "day", "todos", "notifiche", "traduci", "settings"] {
            gesto(pagina)
            try await Task.sleep(for: .milliseconds(300))
            let prima = occhiali.lente[0]
            gesto("double")
            try await vedo("\(pagina): risponde") { $0.ha("Fatto.") }
            gesto("press")
            try await vedo("\(pagina): chiusa") { !$0.ha("Fatto.") }
            guard occhiali.lente[0] == prima else { throw Sbagliato(che: "\(pagina): era \(prima), ora \(occhiali.lente[0])") }
        }
    }
    await prova("claude: duecento gesti a caso mentre parlo e pensa") {
        await cervello.metti { "Dico \($0)" }
        var chiuse = 0
        for giro in 0..<200 {
            await cervello.aspetta(.milliseconds(Int.random(in: 0...250)))
            await bocca.di(["Che ore sono", "", "Dimmi domani che tempo fa", "Ciao"].randomElement()!, ogni: .milliseconds(Int.random(in: 5...60)))
            gesto(["double", "double", "double", "press", "down", "up", "home"].randomElement()!)
            try await Task.sleep(for: .milliseconds(Int.random(in: 0...160)))
            if giro % 40 == 39 { await riparti(); chiuse += 1 }
        }
        gesto("home")
        // Chi pensa e chi legge ha il suo tempo: poi non c'è più niente.
        try await vedo("tutto tranquillo", entro: 12) { !$0.ha("Dico") && !$0.ha("Ciao") && !$0.ha("Che ore") }
        try await mai("ricompare", per: 2) { $0.ha("Dico") || $0.ha("Ciao Anas") }
        _ = await cervello.prese()
        gesto("double")
        await bocca.di("Funzioni ancora")
        try await vedo("funziona ancora", entro: 10) { l in if !l.ha("Ciao") && !l.ha("Funzioni") && !l.ha("Dico") { gesto("double") }; return l.ha("Dico Funzioni ancora?") }
    }
}
