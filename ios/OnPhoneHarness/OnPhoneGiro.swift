import Foundation

/// Il giro dei difetti piccoli: quello che si riprova, da dove si riprende, dove si è sul percorso. Niente rete e niente Apple: gira anche sul PC.
@MainActor func giroTests() async {
    var c = Calendar(identifier: .gregorian)
    c.timeZone = TimeZone(identifier: "Europe/Rome") ?? .current
    let cal = c
    let nove = cal.date(from: DateComponents(year: 2026, month: 12, day: 31, hour: 9)) ?? Date()
    func dopo(_ secondi: Double) -> Date { nove.addingTimeInterval(secondi) }

    // MARK: L'audio tenuto dagli occhiali

    await test("giro: una frase in ritardo senza niente intorno fa nascere un momento, al suo posto") {
        var m: [Momento] = []
        Giornata.aggiungi(&m, "colazione", chi: .tu, alle: nove, cal)
        Giornata.aggiungi(&m, "pranzo", chi: .tu, alle: dopo(4 * 3600), cal)
        let r = Giornata.aggiungi(&m, "in palestra", chi: .altri, alle: dopo(2 * 3600), cal)
        try same(m.map { $0.righe[0].testo }, ["colazione", "in palestra", "pranzo"])
        try same(r.toccato, m[1].id); try expect(m[1].fermo && !m[2].fermo, "chiusi male")
        // Quella dopo entra lì, e non ne nasce un altro.
        Giornata.inRitardo(&m, "ancora due serie", chi: .altri, alle: dopo(2 * 3600 + 20), cal)
        try same(m.map(\.righe.count), [1, 2, 1])
    }
    await test("giro: fra due momenti vicini una frase va nel più vicino") {
        var m: [Momento] = []
        Giornata.aggiungi(&m, "uno", chi: .tu, alle: nove, cal)
        Giornata.aggiungi(&m, "due", chi: .tu, alle: dopo(900), cal)
        Giornata.inRitardo(&m, "vicino al primo", chi: .tu, alle: dopo(330), cal)
        try same(m.map(\.righe.count), [2, 1])
    }
    await test("giro: un pezzo riprovato non mette due volte le stesse frasi e non rifà il riassunto") {
        var m: [Momento] = []
        for _ in 0..<2 { for i in 0..<5 { Giornata.inRitardo(&m, "frase numero \(i) del pezzo", chi: .altri, alle: dopo(Double(i) * 7), cal) }; m[0].riassunto = true }
        try same(m.count, 1); try same(m[0].righe.count, 5); try expect(m[0].riassunto, "riassunto da rifare per niente")
    }
    await test("giro: le frasi tenute, anche dopo l'ultima, chiudono quello aperto e stanno in ordine") {
        var m: [Momento] = []
        Giornata.aggiungi(&m, "prima di uscire", chi: .tu, alle: nove, cal)
        let r = Giornata.inRitardo(&m, "al mercato", chi: .altri, alle: dopo(3600), cal)
        try same(r.chiuso, m[0].id); try expect(!m[1].fermo, "l'ultimo si chiude da sé")
        try same(Giornata.aggiungi(&m, "a casa", chi: .tu, alle: dopo(9000), cal).chiuso, m[1].id)
        try same(m.map(\.da), m.map(\.da).sorted())
        try same(Giornata.inRitardo(&m, "  ", chi: .tu, alle: nove, cal).toccato, nil)
    }
    await test("giro: un «Trascrivi» aperto prende le frasi perse mentre il telefono era lontano, e non quelle di prima") {
        var m: [Momento] = []
        let r = Giornata.comincia(&m, alle: nove)
        Giornata.aggiungi(&m, "si comincia", chi: .altri, alle: dopo(5), cal)
        Giornata.inRitardo(&m, "un'ora dopo, da lontano", chi: .altri, alle: dopo(3600), cal)
        Giornata.inRitardo(&m, "prima del tasto", chi: .altri, alle: dopo(-60), cal)
        try same(m.count, 2); try same(m[1].id, r.nuovo); try same(m[1].righe.count, 2); try expect(!m[1].fermo, "chiuso da solo")
    }
    await test("giro: un pezzo d'audio si taglia dove si sta zitti") {
        let ritmo = 16_000
        func parla(_ s: Double) -> [Int16] { (0..<Int(s * 16_000)).map { Int16(4000 * sin(Double($0) / 9)) } }
        func zitto(_ s: Double) -> [Int16] { [Int16](repeating: 0, count: Int(s * 16_000)) }
        let suono = zitto(1) + parla(2) + zitto(0.4) + parla(1) + zitto(2) + parla(3) + zitto(1)
        let frasi = Arretrati.frasi(suono, ritmo: ritmo)
        try same(frasi.count, 2)
        try expect(abs(Double(frasi[0].lowerBound) / 16_000 - 0.8) < 0.05 && abs(Double(frasi[1].lowerBound) / 16_000 - 6.2) < 0.05, "\(frasi)")
        try expect(frasi.allSatisfy { $0.lowerBound % 320 == 0 }, "i segni di chi parla vanno a passi da 320")
        let lunghe = Arretrati.frasi(parla(60), ritmo: ritmo)
        try expect(lunghe.count >= 3 && lunghe.allSatisfy { $0.count <= 25 * ritmo }, "uno che non si ferma mai: \(lunghe)")
        try expect(zip(lunghe, lunghe.dropFirst()).allSatisfy { $1.lowerBound - $0.upperBound <= 640 && $1.lowerBound >= $0.upperBound }, "buchi o doppioni: \(lunghe)")
        try same(Arretrati.frasi(zitto(5), ritmo: ritmo), []); try same(Arretrati.frasi([], ritmo: ritmo), []); try same(Arretrati.frasi(zitto(1) + parla(0.1) + zitto(1), ritmo: ritmo), [])
    }
    await test("giro: un pezzo che non si capisce si riprova cinque volte, senza permesso si aspetta tre giorni") {
        try same((1...5).map { Arretrati.dopoErrore(tentativi: $0, mancaPermesso: false, vecchio: 60) }, [.riprova(30), .riprova(60), .riprova(120), .riprova(240), .lascia])
        try same(Arretrati.dopoErrore(tentativi: 99, mancaPermesso: true, vecchio: 86_400), .riprova(600))
        try same(Arretrati.dopoErrore(tentativi: 1, mancaPermesso: true, vecchio: 4 * 86_400), .lascia)
    }

    // MARK: I riassunti

    await test("giro: un riassunto che non riesce mai passa in fondo e poi si lascia, senza fermare gli altri") {
        var m = (0..<3).map { Momento(id: "m\($0)", da: dopo(Double($0) * 3600), a: dopo(Double($0) * 3600), righe: [.init(t: nove, chi: .tu, testo: "sei parole dette una dietro l'altra")], fermo: true) }
        var chieste: [String] = []
        // Il primo è storto, gli altri vanno.
        for _ in 0..<10 {
            for uno in Giornata.daRiassumere(fra: m) {
                chieste.append(uno.id)
                guard let i = m.firstIndex(where: { $0.id == uno.id }) else { continue }
                if i == 0 { Giornata.fallito(&m[i], peso: Rimandi.colpa(AIError(kind: .garbled, message: "")).peso, troppi: Rimandi.troppi) } else { _ = Giornata.riassumi(&m[i], con: "{\"titolo\":\"Bene\"}") }
            }
        }
        try same(chieste, ["m0", "m1", "m2", "m0", "m0"]); try same(m.map(\.titolo), ["", "Bene", "Bene"])
        // Se arrivano parole nuove ci si riprova.
        Giornata.inRitardo(&m, "una cosa nuova", chi: .tu, alle: dopo(30), cal)
        try same(Giornata.daRiassumere(fra: m).map(\.id), ["m0"])
    }
    await test("giro: senza rete o senza credito il momento non ha colpa") {
        for k in [AIError.Kind.reach, .credit, .rate, .noKey, .key, .cap, .settings] { try same(Rimandi.colpa(AIError(kind: k, message: "")), .init(peso: 0, ferma: true), k.rawValue) }
        try same(Rimandi.colpa(AIError(kind: .timeout, message: "")), .init(peso: 1, ferma: true)); try same(Rimandi.colpa(URLError(.timedOut)), .init(peso: 0, ferma: true))
        try same(Rimandi.colpa(AIError(kind: .blocked, message: "")), .init(peso: 2, ferma: false))
    }
    await test("giro: un momento scritto prima si legge ancora, e i falliti restano sul telefono") {
        let vecchio = "{\"id\":\"m1\",\"da\":0,\"a\":0,\"titolo\":\"\",\"breve\":\"\",\"ricorda\":[],\"righe\":[],\"fermo\":true,\"riassunto\":false,\"registrata\":false}"
        var m = try JSONDecoder().decode(Momento.self, from: Data(vecchio.utf8))
        try same(m.falliti, nil)
        Giornata.fallito(&m, peso: 2, troppi: 6)
        try same(try JSONDecoder().decode(Momento.self, from: JSONEncoder().encode(m)).falliti, 2)
    }
    await test("giro: l'attesa si allunga, ha un tetto e torna corta") {
        var a = Attesa(prima: 5, massima: 60), ora = nove, attese: [Double] = []
        try expect(a.pronta(ora), "ferma prima di cominciare")
        for _ in 0..<6 {
            a.fallito(ora)
            var quanto = 0.0
            while !a.pronta(ora) { ora += 1; quanto += 1 }
            attese.append(quanto)
        }
        try same(attese, [5, 10, 20, 40, 60, 60])
        a.riuscito(ora); try expect(a.pronta(ora), "ancora ferma"); a.fallito(ora); try expect(a.pronta(ora + 5), "non è tornata corta")
        a.riuscito(ora, riposo: 10); try expect(!a.pronta(ora + 9) && a.pronta(ora + 10), "riposo")
    }

    // MARK: Traduci e ritorno a RayNeo

    await test("giro: senza aver mai scelto si traduce dall'inglese, e col computer decide lui") {
        let note: Set<String> = ["en", "es", "it", "de"]
        try same([nil, "auto", "", "xx-it", "it", "es-it", "de-en", "en"].map { LinguaDaTradurre.valida($0, telefono: true, note: note) }, ["en-it", "en-it", "en-it", "en-it", "en-it", "es-it", "de-en", "en"])
        try same([nil, "auto", "hi-en"].map { LinguaDaTradurre.valida($0, telefono: false, note: note) }, ["auto", "auto", "hi-en"])
    }
    await test("giro: tornando a RayNeo, scollegati vuol dire arrivato, un minuto ancora qui vuol dire perso") {
        try same(RitornoRayNeo.aspetta.dopo(5, collegati: false), .riavviati); try same(RitornoRayNeo.aspetta.dopo(59, collegati: true), .aspetta)
        try same(RitornoRayNeo.aspetta.dopo(60, collegati: true), .perso); try same(RitornoRayNeo.fermo.dopo(90, collegati: false), .fermo)
    }

    // MARK: Strada

    let casa = Rotta.Punto(lat: 45.4642, lon: 9.19)
    func punto(_ est: Double, _ nord: Double) -> Rotta.Punto { .init(lat: casa.lat + nord / 111_320, lon: casa.lon + est / (111_320 * cos(casa.lat * .pi / 180))) }
    // Un giro ad anello di due chilometri, che finisce dove comincia.
    let anello = Rotta([punto(0, 0), punto(500, 0), punto(500, 500), punto(0, 500), punto(0, 5)])

    await test("giro: su un anello non si è arrivati alla partenza, e lo si è alla fine") {
        var r = anello, arrivi: [Double] = [], prima = -1.0
        let passi = stride(from: 0.0, through: 1995, by: 10)
        for (i, s) in passi.enumerated() {
            // Con dieci metri di errore, una volta di qua e una di là.
            let e = i % 2 == 0 ? 8.0 : -8
            let qui = s <= 500 ? punto(s, e) : s <= 1000 ? punto(500 + e, s - 500) : s <= 1500 ? punto(1500 - s, 500 + e) : punto(e, 2000 - s)
            let posto = r.segui(qui, alle: Double(i))
            try expect(abs(posto.lungo - s) < 25, "a \(s) metri dice \(posto.lungo)")
            try expect(posto.lungo > prima - 20, "torna indietro a \(s)"); prima = posto.lungo
            if r.arrivato(posto, qui) { arrivi.append(s) }
        }
        try expect((arrivi.first ?? 0) > 1940, "arrivato a \(arrivi)")
    }
    await test("giro: fermo alla partenza dell'anello, con la posizione che balla, non si arriva mai") {
        var r = anello
        for i in 0..<300 {
            let qui = punto(Double(i * 7 % 41) - 25, Double(i * 13 % 47) - 20)
            let posto = r.segui(qui, alle: Double(i), precisione: 30)
            try expect(!r.arrivato(posto, qui, precisione: 30), "arrivato dopo \(i) secondi, a \(posto.lungo)")
        }
    }
    await test("giro: andata e ritorno sulla stessa via si seguono senza saltare") {
        var r = Rotta([punto(0, 0), punto(1000, 0), punto(1000, 3), punto(0, 3)])
        for i in 0..<200 {
            let s = Double(i) * 10, qui = s <= 1000 ? punto(s, 0) : punto(2003 - s, 3)
            let posto = r.segui(qui, alle: Double(i))
            try expect(abs(posto.lungo - s) < 45, "a \(s) metri dice \(posto.lungo)")
        }
    }
    await test("giro: dopo una galleria si riprende più avanti, ma una posizione sbagliata sola non basta") {
        var r = Rotta((0...60).map { punto(Double($0) * 100, Double($0 % 2) * 10) })
        _ = r.segui(punto(100, 5), alle: 0)
        // Un solo salto impossibile: tre chilometri in un secondo.
        try expect(r.segui(punto(3100, 5), alle: 1).lungo < 500, "saltato avanti")
        try expect(abs(r.segui(punto(130, 5), alle: 2).lungo - 131) < 10, "perso il posto")
        var ultimo = Rotta.Posto()
        for i in 0..<4 { ultimo = r.segui(punto(4100 + Double(i) * 20, 5), alle: 200 + Double(i)) }
        try expect(abs(ultimo.lungo - 4180) < 60, "dopo la galleria dice \(ultimo.lungo)")
    }
    await test("giro: fuori strada, posizioni imprecise e arrivo vero") {
        var r = Rotta([punto(0, 0), punto(1000, 0)])
        let lontano = r.segui(punto(200, 100), alle: 0)
        try expect(Rotta.fuoriStrada(lontano, precisione: 10) && !Rotta.fuoriStrada(lontano, precisione: 100), "\(lontano)")
        let quasi = r.segui(punto(980, 60), alle: 60)
        try expect(!r.arrivato(quasi, punto(980, 60)), "sessanta metri di lato non è la meta")
        let li = r.segui(punto(985, 10), alle: 61)
        try expect(r.arrivato(li, punto(985, 10)), "è lì: \(li)")
        try expect(Rotta.buona(precisione: 10, vecchia: 1, daUltima: 1) && !Rotta.buona(precisione: 120, vecchia: 1, daUltima: 3), "una imprecisa")
        try expect(Rotta.buona(precisione: 120, vecchia: 1, daUltima: 20) && !Rotta.buona(precisione: 2000, vecchia: 1, daUltima: 60), "meglio di niente")
        try expect(!Rotta.buona(precisione: -1, vecchia: 0, daUltima: 99) && !Rotta.buona(precisione: 5, vecchia: 40, daUltima: 99), "senza senso o vecchia")
        var vuota = Rotta([]); try same(vuota.segui(casa, alle: 0).lungo, 0); try expect(!vuota.arrivato(.init(), casa), "arrivato senza strada")
    }

    // MARK: Testi

    let righe = (1...4000).map { "Questa è la frase numero \($0), perché c'è sempre un'altra città da vedere. «Davvero?» chiese lei." }
    let libro = Array(Leggere.pulito(righe.enumerated().map { ($0.offset % 200 == 0 ? "\n\nCapitolo \($0.offset / 200 + 1)\n\n" : "") + $0.element }.joined(separator: " ")).utf8)

    await test("giro: si riprende sempre all'inizio di una frase e mai a metà di una lettera") {
        for da in stride(from: 1, to: 60_000, by: 7) {
            let a = Leggere.ripresa(libro, da)
            try expect(a <= da && da - a <= 320, "da \(da) torna a \(a)")
            let resto = String(decoding: libro[a..<(a + 40)], as: UTF8.self)
            try expect(resto.hasPrefix("Questa è") || resto.hasPrefix("«Davvero") || resto.hasPrefix("Capitolo") || resto.hasPrefix("chiese"), "a \(a): \(resto.prefix(30))")
        }
        try same(Leggere.ripresa(libro, 0), 0); try same(Leggere.ripresa(libro, libro.count), 0); try same(Leggere.ripresa([], 5), 0)
        let senza = Array(String(repeating: "è", count: 900).utf8)
        try same(Leggere.ripresa(senza, 777), 776)
    }
    await test("giro: avanti e indietro di mezzo minuto, senza uscire dal testo") {
        let avanti = Leggere.salto(libro, 10_000, secondi: 60, passo: 130), dietro = Leggere.salto(libro, 10_000, secondi: -30, passo: 130)
        try expect((10_845...11_200).contains(avanti) && (9_200...9_580).contains(dietro), "\(avanti) e \(dietro)")
        try same(Leggere.salto(libro, 100, secondi: -30, passo: 130), 0)
        let fine = Leggere.salto(libro, libro.count - 50, secondi: 60, passo: 130)
        try expect(fine < libro.count && fine > libro.count - 400, "\(fine) di \(libro.count)")
        var qui = 0, volte = 0
        while qui < libro.count - 2000, volte < 2000 { let poi = Leggere.salto(libro, qui, secondi: 60, passo: 60); try expect(poi > qui, "fermo a \(qui)"); qui = poi; volte += 1 }
    }
    await test("giro: la posizione viene anche da quello che gli occhiali chiedono, e non torna indietro da sola") {
        try same(Leggere.daRichiesta(0, prima: 0), 0); try same(Leggere.daRichiesta(5000, prima: 1000), 4580); try same(Leggere.daRichiesta(5000, prima: 4900), 4900)
        let meta = Segnalibro(byte: 500, lungo: 1000), fine = Segnalibro(byte: 1000, lungo: 1000)
        try expect(meta.aMeta && meta.parte == 0.5 && fine.finito && !fine.aMeta && !Segnalibro().finito && Segnalibro().parte == 0, "segnalibro")
        let segni = [UUID(): meta]
        try same(try JSONDecoder().decode([UUID: Segnalibro].self, from: JSONEncoder().encode(segni)), segni)
    }
    await test("giro: i capitoli, scritti in tanti modi") {
        let testo = """
        Prologo

        Era notte. Capitolo 3 della sua vita, diceva.
        Capitolo 1
        Il bosco

        Capitolo 2 racconta la fuga, disse il maestro.
        CAPITOLO III. La fuga
        Parte di lui rimase lì.

        LA CITTÀ PERDUTA

        NO, NON ADESSO,
        Chapter 4: The end
        Parte seconda

        IV

        Capitolo quinto - Ritorno
        MILANO era grigia.

        Epilogo
        Fine.
        """
        let byte = Array(testo.utf8), indice = Leggere.indice(byte)
        try same(indice.capitoli.map(\.titolo), ["Prologo", "Capitolo 1, Il bosco", "CAPITOLO III. La fuga", "LA CITTÀ PERDUTA", "Chapter 4: The end", "Parte seconda", "IV", "Capitolo quinto - Ritorno", "Epilogo"])
        for uno in indice.capitoli { try expect(Leggere.brano(byte, uno.byte, lungo: 400).hasPrefix(uno.titolo.split(separator: ",")[0]), "\(uno)") }
        try same(indice.capitolo(a: 0)?.titolo, "Prologo"); try same(Leggere.Indice().capitolo(a: 9), nil)
        try same(indice.parole, testo.split(whereSeparator: \.isWhitespace).count)
    }
    await test("giro: l'indice del libro e la testata delle pagine non sono capitoli") {
        let sotto = String(repeating: "Parole su parole del racconto. ", count: 30)
        let testo = "Indice\nCapitolo 1 Il bosco ....... 7\nCapitolo 2 Il mare ....... 90\nCapitolo 3 Il cielo ..... 120\n\n" + (1...3).map { "Capitolo \($0)\n\n\(sotto)\n\nIL MIO LIBRO\n\n\(sotto)\n\n" }.joined()
        let capitoli = Leggere.indice(Array(testo.utf8)).capitoli
        try same(capitoli.map(\.titolo), ["Indice", "Capitolo 1", "Capitolo 2", "Capitolo 3"])
        try expect(Leggere.brano(Array(testo.utf8), capitoli[1].byte, lungo: 40).hasPrefix("Capitolo 1\n\nParole"), "è quello dell'indice")
    }
    await test("giro: un libro da un mega si guarda in fretta") {
        var grande = libro
        while grande.count < 1_000_000 { grande += libro }
        let inizio = Date()
        let indice = Leggere.indice(grande)
        try expect(indice.capitoli.count >= 20, "\(indice.capitoli.count) capitoli")
        try expect(Date().timeIntervalSince(inizio) < 4, "ci ha messo \(Date().timeIntervalSince(inizio)) secondi")
        try expect(Leggere.impronta(grande) != Leggere.impronta(Array(grande.dropLast())), "impronta uguale")
        try same([1, 130, 60 * 130, 135 * 130, 120 * 130].map { Leggere.durata(parole: $0, passo: 130) }, ["1 min", "1 min", "1 ora", "2 ore e 15 min", "2 ore"])
    }

    // MARK: Aggiornamento

    /// Gli occhiali di carta: tengono i pezzi in ordine e dicono da dove vogliono continuare, come il firmware.
    struct Carta { var avuti: [UInt8] = []; var attivi = true }
    func manda(_ tutto: [UInt8], perse: Set<Int> = [], dimentica: Int? = nil) -> (arrivato: [UInt8]?, richieste: Int, primi: [Int]) {
        var invio = InvioAPezzi(lungo: tutto.count, pezzo: 200, finestra: 8), carta = Carta(), n = 0, primi: [Int] = []
        while n < 20_000 {
            n += 1
            switch invio.prossima() {
            case .chiudi: return (carta.avuti, n, primi)
            case .manda(let range, let vuole):
                if n == dimentica { carta = Carta(attivi: false) }
                let persa = perse.contains(n)
                if carta.attivi, !persa, range.lowerBound == carta.avuti.count { carta.avuti += tutto[range] }
                guard vuole else { invio.partito(); continue }
                if persa {
                    guard invio.guasto() != nil else { return (nil, n, primi) }
                    if case .manda(let da, _) = invio.prossima() { primi.append(da.lowerBound) }
                    continue
                }
                switch invio.risposta(prossimo: carta.attivi ? carta.avuti.count : nil, errore: carta.attivi ? nil : "not_active") {
                case .avanti: break
                case .daCapo: carta = Carta()
                case .basta: return (nil, n, primi)
                }
            }
        }
        return (nil, n, primi)
    }
    let firmware = (0..<50_003).map { UInt8(truncatingIfNeeded: $0 &* 31) }

    await test("giro: l'aggiornamento arriva intero, anche perdendo pezzi e risposte") {
        try same(manda(firmware).arrivato, firmware)
        let r = manda(firmware, perse: [3, 40, 77, 78, 80, 120, 251])
        try same(r.arrivato, firmware)
        // La risposta 40 è persa: si riprende dall'ultimo punto sicuro, non da zero.
        try expect(!r.primi.isEmpty && r.primi.allSatisfy { $0 > 0 }, "\(r.primi)")
        try expect(r.richieste < 330, "ne ha rimandati troppi: \(r.richieste)")
    }
    await test("giro: se gli occhiali se ne dimenticano si ricomincia, e senza risposte ci si ferma") {
        try same(manda(firmware, dimentica: 100).arrivato, firmware)
        try same(manda(firmware, perse: Set(100...20_000)).arrivato, nil)
        var invio = InvioAPezzi(lungo: 1000, pezzo: 200, finestra: 1)
        try same((0..<6).map { _ in invio.guasto() }, [0.5, 1, 2, 4, 8, nil])
        try same(invio.risposta(prossimo: 2000, errore: nil), .basta); try same(invio.risposta(prossimo: nil, errore: "unsupported"), .basta)
        try same((0..<3).map { _ in invio.risposta(prossimo: nil, errore: "not_active") }, [.daCapo, .daCapo, .basta])
    }
}
