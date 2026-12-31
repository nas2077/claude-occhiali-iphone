import Foundation
import Security

/// ChatGPT col conto di Anas: entrare, tenere i gettoni, rinnovarli, chiedere. La rete è finta, la firma è vera.
@MainActor func contoTests() async {
    let coppia = SecKeyCreateRandomKey([kSecAttrKeyType: kSecAttrKeyTypeRSA, kSecAttrKeySizeInBits: 2048] as CFDictionary, nil)!
    // La chiave pubblica in DER: 30 .. 02 .. n 02 .. e.
    let der = [UInt8](SecKeyCopyExternalRepresentation(SecKeyCopyPublicKey(coppia)!, nil)! as Data)
    func pezzo(_ da: Int) -> (Data, Int) {
        var i = da + 1, lungo = Int(der[i])
        i += 1
        if lungo > 0x80 { let quanti = lungo & 0x7F; lungo = der[i..<(i + quanti)].reduce(0) { $0 << 8 | Int($1) }; i += quanti }
        return (Data(der[i..<(i + lungo)]), i + lungo)
    }
    let (n, dopo) = pezzo(4), (e, _) = pezzo(dopo)
    let chiavi: JSONValue = ["keys": [["kid": "k1", "kty": "RSA", "alg": "RS256", "n": .string(ContoChatGPT.base64(n.drop { $0 == 0 })), "e": .string(ContoChatGPT.base64(e))]]]
    let modelli: JSONValue = ["models": [["slug": "nascosto", "visibility": "hide"], ["slug": "gpt-buono", "display_name": "GPT Buono", "visibility": "list"], ["slug": "gpt-svelto", "display_name": "GPT Svelto", "visibility": "list"]]]

    func identita(_ unico: String, per cliente: String = "oaiapp_1", scade: Int = 9_999_999_999) -> String {
        let testa = ContoChatGPT.base64((["alg": "RS256", "kid": "k1"] as JSONValue).data)
        let corpo = ContoChatGPT.base64((["iss": "https://auth.openai.com", "aud": [.string(cliente)], "nonce": .string(unico), "exp": .int(scade), "sub": "u1", "email": "a@b.it"] as JSONValue).data)
        let firma = SecKeyCreateSignature(coppia, .rsaSignatureMessagePKCS1v15SHA256, Data("\(testa).\(corpo)".utf8) as CFData, nil)! as Data
        return "\(testa).\(corpo).\(ContoChatGPT.base64(firma))"
    }
    func gettoni(_ unico: String, scope: String = ContoChatGPT.ambiti) -> JSONValue {
        ["access_token": "accesso-1", "refresh_token": "rinnovo-1", "id_token": .string(identita(unico)), "expires_in": 3600, "scope": .string(scope)]
    }
    func voci(_ url: URL) -> [String: String] { (URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []).reduce(into: [:]) { $0[$1.name] = $1.value } }
    func modulo(_ testo: String) -> [String: String] { voci(URL(string: "http://x/?" + testo)!) }
    final class Ora: @unchecked Sendable { var adesso = Date() }
    func banco(_ ora: Ora = Ora()) -> (setup: PhoneSetup, conto: ContoChatGPT, defaults: UserDefaults) {
        let web = AITransport.plain
        web.protocolClasses = [Stub.self]
        // UserDefaults si può usare da ogni filo, ma il compilatore non lo sa.
        nonisolated(unsafe) let defaults = UserDefaults(suiteName: "lens-onphone-\(UUID().uuidString)")!
        let keys = KeysInMemory([:])
        let setup = PhoneSetup(defaults: defaults, keys: keys, meter: freshMeter(), phone: nil, transport: web)
        return (setup, ContoChatGPT(keys: keys, defaults: defaults, transport: web, adesso: { ora.adesso }), defaults)
    }
    func torna(_ t: ContoChatGPT.Tentativo, _ altro: String = "&code=c1&client_id=oaiapp_1", stato: String? = nil) -> URL { URL(string: t.ritorno + "?state=\(stato ?? t.stato)" + altro)! }
    func entra(_ conto: ContoChatGPT) async throws {
        let t = await conto.comincia(porta: 1455)
        Stub.lay(.json(gettoni(t.unico)), .json(chiavi), .json(modelli))
        try await conto.finisci(t, torna(t))
    }
    func risposta(_ testo: String) -> Stub.Answer {
        .events([["type": "response.output_text.delta", "delta": .string(testo)], ["type": "response.completed", "response": Say.openai(testo)]])
    }

    await test("conto: la pagina da aprire è quella scritta da OpenAI, e si torna solo dentro il telefono") {
        let (_, conto, _) = banco()
        let t = await conto.comincia(porta: 1455), v = voci(t.pagina)
        try expect(t.pagina.absoluteString.hasPrefix("https://auth.openai.com/api/accounts/authorize?"), t.pagina.absoluteString)
        try same([v["client_id"], v["redirect_uri"], v["resource"], v["response_type"], v["code_challenge_method"], v["agent_name_hint"]],
                 ["dynamic_agent_client", "http://127.0.0.1:1455/auth/callback", "https://api.openai.com/v1", "code", "S256", "Occhiali"])
        try same(v["scope"], "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct")
        try expect(v["ext_agent_host_id"]?.hasPrefix("urn:uuid:") == true && v["code_challenge"]?.count == 43 && v["code_challenge"] != t.verifica, "\(v)")
        let altro = await conto.comincia(porta: 1455)
        try expect(altro.stato != t.stato && altro.unico != t.unico && altro.verifica != t.verifica && voci(altro.pagina)["ext_agent_host_id"] == v["ext_agent_host_id"], "i numeri a caso si ripetono")
    }

    await test("conto: si entra, si tengono i gettoni nel portachiavi e la volta dopo si torna con lo stesso nome") {
        let (setup, conto, defaults) = banco()
        try await entra(conto)
        let m = modulo(Stub.asked[0].testo)
        try same([m["grant_type"], m["client_id"], m["code"], m["redirect_uri"], m["resource"]], ["authorization_code", "oaiapp_1", "c1", "http://127.0.0.1:1455/auth/callback", "https://api.openai.com/v1"])
        try same(Stub.asked.map(\.url), [ContoChatGPT.gettoni, "https://auth.openai.com/.well-known/jwks.json", "https://api.openai.com/v1/models"])
        try same([conto.tenuto?.email, conto.modello], ["a@b.it", "gpt-buono"])
        try same(conto.elenco.map(\.nome), ["GPT Buono", "GPT Svelto"])
        try expect(!"\(defaults.dictionaryRepresentation())".contains("accesso-1") && !"\(defaults.dictionaryRepresentation())".contains("rinnovo-1"), "un gettone fuori dal portachiavi")
        let v = voci(await conto.comincia(porta: 5000).pagina)
        try same([v["client_id"], v["login_hint"], v["agent_name_hint"], v["redirect_uri"]], ["oaiapp_1", "a@b.it", nil, "http://127.0.0.1:5000/auth/callback"])
        try same(voci(await conto.comincia(porta: 5000, nuovo: true).pagina)["client_id"], "dynamic_agent_client")
        setup.scegli(.chatgpt, porta: nil)
        try same([setup.quale?.nome, setup.name, setup.mente?.nome], ["ChatGPT", "ChatGPT", "ChatGPT"])
    }

    await test("conto: una risposta di un altro accesso, senza permesso, o con la firma sbagliata non entra") {
        for caso in ["stato", "negato", "permesso", "numero", "cliente"] {
            let (_, conto, _) = banco()
            let t = await conto.comincia(porta: 1455)
            Stub.lay(.json(gettoni(caso == "numero" ? "un altro" : t.unico, scope: caso == "permesso" ? "openid email" : ContoChatGPT.ambiti)), .json(chiavi), .json(modelli))
            let url = caso == "stato" ? torna(t, stato: "falso") : caso == "negato" ? torna(t, "&error=access_denied") : caso == "cliente" ? torna(t, "&code=c1") : torna(t)
            _ = try await failure { try await conto.finisci(t, url) }
            try expect(!conto.collegato, caso)
            if ["stato", "negato", "cliente"].contains(caso) { try same(Stub.asked.count, 0, caso) }
        }
        let (_, conto, _) = banco()
        let t = await conto.comincia(porta: 1455)
        var finto = gettoni(t.unico).object!
        finto["id_token"] = .string(identita(t.unico).split(separator: ".").dropLast().joined(separator: ".") + "." + ContoChatGPT.base64(Data(repeating: 7, count: 256)))
        Stub.lay(.json(.object(finto)), .json(chiavi), .json(modelli))
        _ = try await failure { try await conto.finisci(t, torna(t)) }
        try expect(!conto.collegato, "firma falsa")
    }

    await test("conto: il gettone si rinnova da solo, una volta sola anche con tante domande insieme") {
        let ora = Ora(), (_, conto, _) = banco(ora)
        try await entra(conto)
        Stub.lay()
        try same(try await conto.chiave().value, "accesso-1")
        try same(Stub.asked.count, 0)
        ora.adesso += 3550
        Stub.lay(.json(["access_token": "accesso-2", "refresh_token": "rinnovo-2", "expires_in": 3600]))
        let tutte = try await withThrowingTaskGroup(of: String.self) { g in
            for _ in 0..<6 { g.addTask { try await conto.chiave().value } }
            var viste = Set<String>()
            for try await una in g { viste.insert(una) }
            return viste
        }
        try same(tutte, ["accesso-2"])
        try same(Stub.asked.count, 1)
        let m = modulo(Stub.asked[0].testo)
        try same([m["grant_type"], m["client_id"], m["refresh_token"], m["scope"]], ["refresh_token", "oaiapp_1", "rinnovo-1", nil])
        try same(conto.tenuto?.rinnovo, "rinnovo-2")
        // Senza rete resta tutto com'è; col gettone finito si esce.
        ora.adesso += 3600
        Stub.lay(.json([:], 503))
        _ = try await failure { _ = try await conto.chiave() }
        try expect(conto.collegato, "un guasto loro ha buttato i gettoni")
        Stub.lay(.json(["error": "invalid_grant"], 400))
        try same(try await failure { _ = try await conto.chiave() }.kind, .key)
        try expect(!conto.collegato, "il gettone finito è rimasto")
    }

    await test("conto: la domanda va come vuole OpenAI, coi pezzi appena arrivano e quello che ci si è detti prima") {
        let (setup, conto, _) = banco()
        try await entra(conto)
        setup.scegli(.chatgpt, porta: nil)
        Stub.lay(risposta("Parigi."), risposta("Due milioni."))
        let pezzi = Domande2()
        try same(try await setup.mente!.chiedi("La capitale della Francia?", sistema: nil) { if case .testo(let t) = $0 { pezzi.segna(t) } }, "Parigi.")
        try same(pezzi.tutte, ["Parigi."])
        let b = Stub.asked[0].body
        try same([b["model"], b["store"], b["stream"]], ["gpt-buono", false, true])
        for tolto in ["max_output_tokens", "max_tool_calls", "temperature", "metadata", "user", "previous_response_id", "truncation"] { try expect(b[tolto] == nil, tolto) }
        try same(b["tools"], [["type": "web_search"]])
        try same(Stub.asked[0].headers["authorization"], "Bearer accesso-1")
        _ = try await setup.mente!.chiedi("E quanti ci abitano?")
        try same(Stub.asked[1].body["input"]?.array?.map { $0["role"]?.string }, ["user", "assistant", "user"])
        try same(Stub.asked[1].body["input"]?[1]?["content"], "Parigi.")
        // Una funzione dell'app che scrive: con le sue regole, senza web e fuori dalla conversazione.
        Stub.lay(risposta("Fatto."))
        _ = try await setup.mente!.chiedi("Riassumi", sistema: "REGOLE")
        try same([Stub.asked[0].body["instructions"], Stub.asked[0].body["tools"]], ["REGOLE", nil])
        try same(Stub.asked[0].body["input"]?.array?.count, 1)
    }

    await test("conto: rifiutato si rinnova e riprova; senza web risponde lo stesso; i limiti si dicono in italiano") {
        let (setup, conto, _) = banco()
        try await entra(conto)
        setup.scegli(.chatgpt, porta: nil)
        Stub.lay(.json(["error": ["code": "invalid_token"]], 401), .json(["access_token": "accesso-2", "refresh_token": "rinnovo-2", "expires_in": 3600]), risposta("Eccomi."))
        try same(try await setup.mente!.chiedi("Ci sei?"), "Eccomi.")
        try same(Stub.asked.last?.headers["authorization"], "Bearer accesso-2")
        Stub.lay(.json(["error": ["code": "subscription_sharing_unsupported_capability", "param": "tools", "message": "web_search is not available"]], 400), risposta("Senza web."))
        try same(try await setup.mente!.chiedi("Che tempo fa?"), "Senza web.")
        for (codice, stato, parola) in [("subscription_sharing_user_not_eligible", 403, "Plus o Pro"), ("subscription_sharing_usage_limit_exceeded", 429, "Hai finito")] {
            Stub.lay(.json(["error": ["code": .string(codice)]], stato))
            let detto = try await failure { _ = try await setup.mente!.chiedi("Uno") }.message
            try expect(detto.contains(parola), detto)
        }
    }

    await test("conto: da ChatGPT a Claude e ritorno, e uscire butta tutto") {
        let (setup, conto, _) = banco(), porta = Porta(indirizzo: "https://claude.example/v1", chiave: "chiave-di-prova")
        setup.apri(porta)
        try same(setup.quale, .claude)
        try await entra(conto)
        setup.scegli(.chatgpt, porta: porta)
        setup.apri(porta)
        try same(setup.quale, .chatgpt, "riaprendo l'app torna Claude da solo")
        setup.scegli(.claude, porta: porta)
        try same([setup.quale?.nome, setup.claude?.base], ["Claude", "https://claude.example/v1"])
        Stub.lay(.json([:]))
        try expect(await conto.esci(), "OpenAI ha confermato")
        try same(modulo(Stub.asked[0].testo)["token"], "rinnovo-1")
        try expect(!conto.collegato && !conto.ospite.isEmpty, "non è uscito")
        setup.scegli(.chatgpt, porta: porta)
        try expect(setup.mente == nil, "risponde senza conto")
    }

    await test("conto: a ChatGPT gli impegni vanno solo se si parla di impegni") {
        let (setup, conto, _) = banco()
        try await entra(conto)
        setup.scegli(.chatgpt, porta: nil)
        let mind = PhoneMind(.init(recogniser: { try await OnPhoneSpeech.recogniser(for: $0) }, ai: { setup.ai() }, translation: FakeTranslation(), settings: { setup.mind(phrase: nil) }, day: { .init() },
                                   claude: { setup.mente }, impegni: { ["- domani alle 16: Dentista"] }))
        Stub.lay(risposta("Alle 16 il dentista."), risposta("Azzurro."))
        try same(try await mind.answer("Cosa ho domani?")["answer"], "Alle 16 il dentista.")
        _ = try await mind.answer("Di che colore è il cielo?")
        let testi = Stub.asked.map { $0.body["input"]?.array?.last?["content"]?.string ?? "" }
        try expect(testi[0].contains("Dentista") && testi[0].contains("Adesso:") && !testi[1].contains("Dentista"), "\(testi)")
    }
}

private final class Domande2: @unchecked Sendable {
    private let lock = NSLock()
    private var fatte: [String] = []
    func segna(_ una: String) { lock.withLock { fatte.append(una) } }
    var tutte: [String] { lock.withLock { fatte } }
}
