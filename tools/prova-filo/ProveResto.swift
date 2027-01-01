import Foundation

@MainActor func proveResto() async {
    func feed(_ cose: [String]) async {
        var feed = await cervello.feed
        feed.todos = cose.map { .init(title: $0, due: nil) }
        feed.todoCount = cose.count
        await cervello.metti(feed: feed)
        corsa.ponte.post(.refresh)
    }
    await prova("resto: una cosa fatta sulla lente lo è anche sul telefono, e sparisce") {
        await feed(["Comprare il pane", "Chiamare Marta", "Pagare la luce"])
        gesto("todos")
        try await vedo("le tre cose") { $0.ha("Comprare il pane") && $0.ha("Chiamare Marta") }
        gesto("down", "press")
        try await chieste(["fatto:Chiamare Marta"])
        try await vedo("ne restano due") { !$0.ha("Chiamare Marta") && $0.ha("Comprare il pane") && $0.ha("Pagare la luce") }
    }
    await prova("resto: niente da fare lo dice") {
        await feed([])
        gesto("todos")
        try await vedo("vuoto") { $0.count >= 2 && !$0.ha("Comprare") }
    }
    await prova("resto: la traduzione parte da sola, mostra le parole e uscendo si spegne") {
        gesto("traduci")
        try await vedo("ascolta") { $0.ha("Ti ascolto e traduco") }
        guard await bocca.traduce else { throw Sbagliato(che: "il telefono non traduce") }
        await bocca.senti("Wo ist der Bahnhof?", "Dov'è la stazione?")
        try await vedo("la traduzione") { $0.ha("Dov'è la stazione?") }
        gesto("home")
        for _ in 0..<100 { if await !bocca.traduce { return }; try await Task.sleep(for: .milliseconds(20)) }
        throw Sbagliato(che: "il telefono traduce ancora")
    }
    await prova("resto: la pausa chiesta dal Life Log arriva al telefono e si conta sulla lente") {
        gesto("live")
        try await vedo("la voce") { $0.ha("Metti in pausa") }
        gesto("down", "press")
        for _ in 0..<100 { if await !bocca.pause.isEmpty { break }; try await Task.sleep(for: .milliseconds(20)) }
        guard await bocca.pause == [30] else { throw Sbagliato(che: "chiesta \(await bocca.pause)") }
        corsa.ponte.post(.pause(until: Date().addingTimeInterval(1800)))
        try await vedo("in pausa") { $0.ha("Riprendi") }
        corsa.ponte.post(.pause(until: nil))
        try await vedo("finita") { $0.ha("Metti in pausa") }
    }
    await prova("resto: un timer del telefono si vede sulla Home e se ne va se lo si toglie") {
        gesto("home")
        corsa.ponte.post(.timers([.init(end: Date().addingTimeInterval(600), label: "pasta")]))
        try await vedo("il timer") { $0.ha("pasta") || $0.ha("9:") || $0.ha("10:0") }
        corsa.ponte.post(.timers([]))
        try await vedo("tolto") { !$0.ha("pasta") }
    }
    await prova("resto: ogni impostazione si legge, si cambia e si rilegge") {
        let prima = try await corsa.sessione.ownSettings()
        guard prima.luceAuto != nil, prima.accanto != nil, prima.verso != nil, prima.cifre != nil else { throw Sbagliato(che: "mancano: \(prima)") }
        var atteso = prima
        for cambio in [OwnSettings.Change.luceAuto(!prima.luceAuto!), .accanto(1), .accanto(2), .accanto(0), .cifre(2), .cifre(0), .verso(1), .verso(0), .crown(2), .fullMotion(false), .fullMotion(true), .luceAuto(prima.luceAuto!)] {
            atteso = atteso.with(cambio)
            let detto = try await corsa.sessione.ownSettings(cambio), riletto = try await corsa.sessione.ownSettings()
            guard detto == atteso, riletto == atteso else { throw Sbagliato(che: "\(cambio): \(detto), \(riletto)") }
        }
    }
    await prova("resto: cosa sta accanto all'ora cambia subito la Home") {
        gesto("home")
        _ = try await corsa.sessione.ownSettings(.accanto(0))
        try await vedo("il mese") { $0.ha("L | M | M | G") }
        _ = try await corsa.sessione.ownSettings(.accanto(1))
        try await vedo("gli impegni") { !$0.ha("L | M | M | G") }
        _ = try await corsa.sessione.ownSettings(.accanto(0))
        try await vedo("di nuovo il mese") { $0.ha("L | M | M | G") }
    }
    await prova("resto: il menu si riordina dal telefono") {
        guard try await corsa.sessione.filaApp() == VoceMenu.diSerie else { throw Sbagliato(che: "di serie: \(try await corsa.sessione.filaApp())") }
        let nuova: [VoceMenu] = [.calendario, .testi, .notifiche, .impostazioni]
        guard try await corsa.sessione.filaApp(nuova) == nuova else { throw Sbagliato(che: "non tenuta") }
        gesto("home"); gesto("press")
        try await Task.sleep(for: .milliseconds(300))
        try await vedo("il menu nuovo") { $0.ha("Calendario") && $0.ha("Teleprompter") && !$0.ha("Navigatore") && !$0.ha("Home") }
        guard try await corsa.sessione.filaApp([]) == VoceMenu.diSerie else { throw Sbagliato(che: "non torna di serie") }
    }
    await prova("resto: i gesti si cambiano, e un gesto sbagliato non passa") {
        for (quale, tasto) in [(Gesto.doppio, "double"), (.tempia, "tap"), (.clic, "press")] {
            _ = try await corsa.sessione.gesti(quale, .testi)
            gesto("home"); gesto(tasto)
            try await vedo("\(quale)") { $0[0].hasPrefix("Reader") }
            _ = try await corsa.sessione.gesti(quale, .solito)
        }
        gesto("home")
        _ = try await corsa.sessione.gesti(.lungo, .testi)
        gesto("long")
        try await vedo("lungo") { $0[0].hasPrefix("Reader") }
        _ = try await corsa.sessione.gesti(.lungo, .solito)
        _ = try? await corsa.sessione.gesti(.gira, .claude, patience: .milliseconds(300))
        guard try await corsa.sessione.gesti() == Gesti() else { throw Sbagliato(che: "non sono tornati") }
    }
    await prova("resto: girare sulla Home non fa niente") {
        gesto("home")
        let prima = occhiali.lente
        for n in 0..<30 { gesto(n % 3 == 0 ? "up" : "down") }
        let dopo = occhiali.lente
        guard prima[0] == dopo[0], dopo.ha("18°") else { throw Sbagliato(che: "\(prima) -> \(dopo)") }
    }
}
