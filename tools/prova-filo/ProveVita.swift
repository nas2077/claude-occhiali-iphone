import Foundation

@MainActor func proveVita() async {
    let riunione = RecentMeeting(title: "Riunione", when: "15:00", summary: "Si è deciso il prezzo nuovo.", actions: "Mandare il preventivo; Chiamare Marta")
    let cena = RecentMeeting(title: "Cena", when: "ieri 20:30", summary: "Si è parlato del viaggio in Giappone.", actions: "")
    /// Come fa `GiornataViva` quando cambia qualcosa.
    func manda(_ momenti: [RecentMeeting]) async {
        await cervello.metti(momenti: momenti)
        corsa.ponte.post(.momenti(momenti))
    }
    await prova("vita: vuoto c'è la diretta e la pausa") {
        gesto("live")
        try await vedo("le due voci") { $0.ha("In diretta") && $0.ha("Metti in pausa") }
    }
    await prova("vita: i momenti si leggono, con le cose da fare") {
        await manda([riunione, cena])
        gesto("live")
        try await vedo("l'elenco") { $0.ha("Riunione") && $0.ha("15:00") && $0.ha("Cena") && $0.ha("ieri") }
        gesto("down", "press")
        try await vedo("aperto") { $0.ha("Si è deciso il prezzo nuovo.") && $0.ha("Da fare") && $0.ha("Chiamare Marta") }
        gesto("press")
        try await vedo("di nuovo l'elenco") { $0.ha("In diretta") }
    }
    await prova("vita: ne arriva uno nuovo mentre se ne legge un altro") {
        await manda([riunione, cena])
        gesto("live")
        try await vedo("l'elenco") { $0.ha("Cena") }
        gesto("down", "down", "press")
        try await vedo("la cena") { $0.ha("viaggio in Giappone") }
        await manda([RecentMeeting(title: "Telefonata", when: "16:10", summary: "Ha chiamato Sara.", actions: ""), riunione, cena])
        try await mai("cambia pagina", per: 1.5) { !$0.ha("viaggio in Giappone") }
        gesto("press")
        try await vedo("c'è anche quello nuovo") { $0.ha("Telefonata") }
    }
    await prova("vita: una cosa spuntata sul telefono sparisce anche dalla lente") {
        await manda([riunione])
        gesto("live")
        try await vedo("l'elenco") { $0.ha("Riunione") }
        gesto("down", "press")
        try await vedo("da fare") { $0.ha("Mandare il preventivo") }
        var fatta = riunione
        fatta.actions = "Chiamare Marta"
        await manda([fatta])
        try await vedo("resta l'altra") { !$0.ha("Mandare il preventivo") && $0.ha("Chiamare Marta") }
    }
    await prova("vita: in diretta le frasi compaiono, e i momenti restano ricollegandosi") {
        await manda([riunione])
        gesto("live", "press")
        corsa.ponte.post(.live(kind: .heard, text: "Ci vediamo domani alle otto"))
        try await vedo("la frase") { $0.ha("Ci vediamo domani alle otto") }
        await riparti()
        gesto("live")
        try await vedo("i momenti") { $0.ha("Riunione") }
    }
}
