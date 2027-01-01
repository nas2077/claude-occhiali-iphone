import Foundation

/// Il life log messo alla prova coi casi brutti. Gira sul Mac con le altre e da solo sul PC (`tools/prova-giornata.sh`).
@MainActor func giornataTests() async {
    var c = Calendar(identifier: .gregorian)
    c.timeZone = TimeZone(identifier: "Europe/Rome") ?? .current
    let cal = c
    let nove = cal.date(from: DateComponents(year: 2026, month: 12, day: 31, hour: 9)) ?? Date()
    func dopo(_ secondi: Double) -> Date { nove.addingTimeInterval(secondi) }

    await test("giornata: frasi vicine, un momento solo") {
        var m: [Momento] = []
        for i in 0..<20 { Giornata.aggiungi(&m, "frase numero \(i)", chi: i % 2 == 0 ? .tu : .altri, alle: dopo(Double(i) * 60), cal) }
        try same(m.count, 1); try same(m[0].righe.count, 20)
    }
    await test("giornata: dopo dieci minuti zitti ne comincia un altro") {
        var m: [Momento] = []
        Giornata.aggiungi(&m, "uno", chi: .tu, alle: nove, cal)
        try same(Giornata.aggiungi(&m, "due", chi: .tu, alle: dopo(540), cal).chiuso, nil)
        let r = Giornata.aggiungi(&m, "tre", chi: .tu, alle: dopo(1200), cal)
        try same(m.count, 2); try same(r.chiuso, m[0].id); try expect(m[0].fermo && !m[1].fermo, "chiusi male")
    }
    await test("giornata: la stessa frase ridata resta una, la più lunga") {
        var m: [Momento] = []
        Giornata.aggiungi(&m, "Domani passo a prendere la bici", chi: .tu, alle: nove, cal)
        Giornata.aggiungi(&m, "domani passo a prendere la bici alle nove.", chi: .tu, alle: dopo(2), cal)
        try same(m[0].righe.map(\.testo), ["domani passo a prendere la bici alle nove."])
        Giornata.aggiungi(&m, "Sì", chi: .tu, alle: dopo(20), cal)
        Giornata.aggiungi(&m, "Sì", chi: .tu, alle: dopo(40), cal)
        Giornata.aggiungi(&m, "Sì", chi: .altri, alle: dopo(41), cal)
        try same(m[0].righe.count, 4)
    }
    await test("giornata: una frase in ritardo va al suo posto e fa rifare il riassunto") {
        var m: [Momento] = []
        Giornata.aggiungi(&m, "prima", chi: .tu, alle: nove, cal)
        Giornata.aggiungi(&m, "terza", chi: .tu, alle: dopo(120), cal)
        m[0].riassunto = true
        Giornata.aggiungi(&m, "seconda", chi: .altri, alle: dopo(60), cal)
        try same(m[0].righe.map(\.testo), ["prima", "seconda", "terza"]); try expect(!m[0].riassunto, "il riassunto è vecchio")
    }
    await test("giornata: a mezzanotte comincia un altro giorno, anche col cambio dell'ora") {
        var m: [Momento] = []
        let quasi = cal.date(from: DateComponents(year: 2026, month: 12, day: 31, hour: 23, minute: 59, second: 30)) ?? Date()
        Giornata.aggiungi(&m, "dieci nove otto", chi: .tu, alle: quasi, cal)
        Giornata.aggiungi(&m, "auguri", chi: .altri, alle: quasi.addingTimeInterval(60), cal)
        try same(m.count, 2); try same(Giornata.giorno(m[1].da, cal), "2027-01-01")
        let ottobre = cal.date(from: DateComponents(year: 2026, month: 10, day: 25, hour: 1, minute: 58)) ?? Date()
        var n: [Momento] = []
        for i in 0..<90 { Giornata.aggiungi(&n, "parola \(i)", chi: .tu, alle: ottobre.addingTimeInterval(Double(i) * 20), cal) }
        try same(n.reduce(0) { $0 + $1.righe.count }, 90)
    }
    await test("giornata: vuoto e spazi non lasciano niente") {
        var m: [Momento] = []
        Giornata.aggiungi(&m, "  \n ", chi: .tu, alle: nove, cal)
        try same(m.count, 0); try same(Giornata.chiudi(&m, adesso: nove), nil)
    }
    await test("giornata: sedici ore, 9.600 frasi, in ordine e in fretta") {
        var m: [Momento] = []
        let inizio = Date(), sei = dopo(-3 * 3600)
        for i in 0..<9600 { Giornata.aggiungi(&m, "parola \(i) di una frase detta a caso", chi: .tu, alle: sei.addingTimeInterval(Double(i) * 6), cal) }
        try same(m.reduce(0) { $0 + $1.righe.count }, 9600)
        let materiale = Giornata.perDomanda(m, "cosa ho detto a caso?", adesso: dopo(50_000), cal)
        try expect(materiale.count <= 24_000, "troppo lungo: \(materiale.count)"); try expect(materiale.hasSuffix("Domanda: cosa ho detto a caso?"), "manca la domanda")
        try expect(Date().timeIntervalSince(inizio) < 5, "ci ha messo \(Date().timeIntervalSince(inizio)) secondi")
    }
    await test("giornata: quello che va sulla lente") {
        func uno(_ t: Date, _ titolo: String, _ breve: String = "", fermo: Bool = true, cose: [Momento.Cosa] = []) -> Momento {
            Momento(id: titolo, da: t, a: t, titolo: titolo, breve: breve, ricorda: cose, righe: [.init(t: t, chi: .tu, testo: "parole dette")], fermo: fermo)
        }
        let oggi = [uno(nove, "Colazione", "Si è parlato del viaggio.", cose: [.init(testo: "Comprare il pane"), .init(testo: "Fatta", fatta: true), .init(testo: "Chiamare Marta")]), uno(dopo(3600), "Riunione"), uno(dopo(7200), "Adesso", fermo: false)]
        let lente = Giornata.perLente(oggi, prima: [uno(dopo(-86_400), "Cena")], adesso: dopo(8000), cal)
        try same(lente.map(\.nome), ["Riunione", "Colazione", "Cena"])
        try same(lente.map(\.quando), ["10:00", "09:00", "ieri 09:00"])
        try same(lente.map(\.breve), ["parole dette", "Si è parlato del viaggio.", "parole dette"])
        try same(lente[1].cose, "Comprare il pane; Chiamare Marta")
        try same(Giornata.perLente((0..<20).map { uno(dopo(Double($0) * 900), "\($0)") }, adesso: dopo(20_000), cal).map(\.nome), (12..<20).reversed().map(String.init))
    }
    await test("giornata: «Trascrivi» resta un pezzo solo anche con mezz'ora zitti, e vuoto non lascia niente") {
        var m: [Momento] = []
        Giornata.aggiungi(&m, "prima", chi: .tu, alle: nove, cal)
        let r = Giornata.comincia(&m, alle: dopo(60))
        try same(r.chiuso, m[0].id)
        Giornata.aggiungi(&m, "detta un attimo prima del tasto", chi: .altri, alle: dopo(59), cal)
        Giornata.aggiungi(&m, "dopo mezz'ora", chi: .altri, alle: dopo(1900), cal)
        try same(m.count, 2); try same(m[1].righe.count, 2); try same(Giornata.chiudi(&m, adesso: dopo(9000)), nil)
        try expect(Giornata.finisci(&m, r.nuovo), "non finita")
        Giornata.aggiungi(&m, "poi", chi: .tu, alle: dopo(1950), cal)
        try same(m.count, 3)
        let v = Giornata.comincia(&m, alle: dopo(2000))
        try expect(!Giornata.finisci(&m, v.nuovo), "è rimasta vuota"); try same(m.count, 3)
    }
    await test("giornata: si cerca senza accenti e con più parole") {
        var m: [Momento] = []
        Giornata.aggiungi(&m, "Martedì alle nove dal dentista", chi: .tu, alle: nove, cal)
        try same(Giornata.cerca(m, "martedi DENTISTA").count, 1); try same(Giornata.cerca(m, "martedì mare").count, 0); try same(Giornata.cerca(m, " ").count, 1)
    }
    await test("giornata: la domanda porta prima le parole giuste") {
        var m: [Momento] = []
        Giornata.aggiungi(&m, "Il dentista ha spostato a martedì", chi: .altri, alle: nove, cal)
        Giornata.aggiungi(&m, "La bici è pronta sabato", chi: .altri, alle: dopo(3600), cal)
        let parole = Giornata.perDomanda(m, "quando ho il dentista?", adesso: dopo(7200), cal).components(separatedBy: "Parole:")[1]
        try expect(parole.range(of: "dentista ha")!.lowerBound < parole.range(of: "bici è")!.lowerBound, "ordine sbagliato")
    }
    await test("giornata: chi parla, dal segno degli occhiali") {
        try same(Giornata.chi(nil), .ignoto); try same(Giornata.chi("8.ff"), .tu); try same(Giornata.chi("8.00"), .altri)
        try same(Giornata.chi("8.e0"), .tu); try same(Giornata.chi("8.c0"), .altri); try same(Giornata.chi("rotto"), .ignoto); try same(Giornata.chi("0."), .ignoto)
    }
    await test("giornata: il riassunto di Claude, anche con parole intorno, e le spunte restano") {
        var m: [Momento] = []
        Giornata.aggiungi(&m, "Compra il vino e chiama la zia", chi: .altri, alle: nove, cal)
        try expect(!Giornata.riassumi(&m[0], con: "Non posso aiutarti."), "preso per buono"); try expect(!Giornata.riassumi(&m[0], con: "{\"titolo\": \" \"}"), "titolo vuoto")
        try expect(Giornata.riassumi(&m[0], con: "Ecco:\n```json\n{\"titolo\":\"Cena\",\"breve\":\"Si cena.\",\"ricorda\":[\"Comprare il vino\",\"Chiamare la zia\"]}\n```"), "non letto")
        try same(m[0].titolo, "Cena"); m[0].ricorda[0].fatta = true
        _ = Giornata.riassumi(&m[0], con: "{\"titolo\":\"Cena da mamma\",\"ricorda\":[\"comprare il vino.\",\"Portare il pane\"]}")
        try same(m[0].ricorda, [.init(testo: "comprare il vino.", fatta: true), .init(testo: "Portare il pane")])
    }
    await test("giornata: riconosce le domande sul passato") {
        for d in ["Cosa mi ha detto Marta?", "quando avevo detto che passavo", "di cosa abbiamo parlato ieri?", "cosa dicevamo del viaggio"] { try expect(Giornata.chiedeIlPassato(d), d) }
        for d in ["che ore sono", "quanto è alta la torre Eiffel", "portami in via Torino", "ricordami di comprare il pane", "che tempo fa domani"] { try expect(!Giornata.chiedeIlPassato(d), d) }
    }
    await test("giornata: sul disco torna uguale, e un file rotto non porta via gli altri") {
        let dove = FileManager.default.temporaryDirectory.appendingPathComponent("giornata-prova-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dove) }
        let cassetto = Cassetto(dove)
        var m: [Momento] = []
        Giornata.aggiungi(&m, "Perché no? «Sì», è così 🙂", chi: .tu, alle: nove.addingTimeInterval(0.123), cal)
        Giornata.aggiungi(&m, "due", chi: .altri, alle: dopo(3600), cal)
        for uno in m { try cassetto.salva(uno, cal) }
        try same(cassetto.giorni(), ["2026-12-31"])
        let tornati = cassetto.leggi("2026-12-31")
        try same(tornati.map(\.righe).flatMap { $0 }.map(\.testo), ["Perché no? «Sì», è così 🙂", "due"]); try same(tornati.map(\.id), m.map(\.id))
        try expect(abs(tornati[0].da.timeIntervalSince(m[0].da)) < 0.002, "l'ora è cambiata")
        try Data("{\"id\":".utf8).write(to: dove.appendingPathComponent("2026-12-31/m1.json"))
        try same(cassetto.leggi("2026-12-31").count, 2)
        try FileManager.default.removeItem(at: dove.appendingPathComponent("2026-12-31/m1.json"))
        for uno in m { cassetto.togli(uno, cal) }
        try same(cassetto.giorni(), [])
    }
}
