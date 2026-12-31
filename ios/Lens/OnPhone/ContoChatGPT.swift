import CryptoKit
import Foundation
import Security

/// Il conto ChatGPT di Anas: si entra una volta dalla pagina di OpenAI e poi l'app usa il suo abbonamento, senza chiavi.
/// È la via ufficiale per i programmi aperti: developers.openai.com/siwc/token-sharing-open-source.
/// I gettoni stanno solo nel portachiavi di questo telefono e non finiscono mai nel registro.
actor ContoChatGPT {
    static let risorsa = "https://api.openai.com/v1"
    static let emittente = "https://auth.openai.com"
    static let gettoni = emittente + "/api/accounts/oauth/token"
    static let permesso = "chatgpt.tokens.use.direct"
    static let ambiti = "openid profile email offline_access resource.invoke \(permesso)"
    static let prima = "dynamic_agent_client"
    static let nomeChiave = AISettings.Provider.chatgpt.rawValue
    static let scaduto = AIError(kind: .key, message: "L’accesso a ChatGPT è scaduto. Rientra dalla scheda IA.")

    struct Tenuto: Codable, Sendable, Equatable {
        var cliente: String
        var chi: String
        var email: String
        var identita: String
        var accesso: String
        var rinnovo: String
        var scade: Date
    }

    struct Modello: Codable, Sendable, Equatable, Identifiable {
        var id: String
        var nome: String
    }

    /// Un tentativo di entrare: i numeri a caso che devono tornare indietro uguali.
    struct Tentativo: Sendable {
        var cliente: String
        var stato: String
        var unico: String
        var verifica: String
        var ritorno: String
        var pagina: URL
    }

    private let keys: any KeyStore
    nonisolated(unsafe) private let defaults: UserDefaults
    private let session: URLSession
    private let adesso: @Sendable () -> Date
    private var rinnova: Task<Tenuto, any Error>?

    init(keys: any KeyStore, defaults: UserDefaults = .standard, transport: URLSessionConfiguration = AITransport.plain, adesso: @escaping @Sendable () -> Date = { Date() }) {
        (self.keys, self.defaults, self.adesso) = (keys, defaults, adesso)
        session = URLSession(configuration: transport)
    }

    // MARK: Quello che si ricorda

    private static let chiaveOspite = "chatgptOspite", chiaveCliente = "chatgptCliente", chiaveModelli = "chatgptModelli", chiaveModello = "chatgptModello"

    /// Il nome di questo telefono per OpenAI: a caso, e sempre lo stesso.
    nonisolated var ospite: String {
        if let gia = defaults.string(forKey: Self.chiaveOspite) { return gia }
        let nuovo = "urn:uuid:\(UUID().uuidString.lowercased())"
        defaults.set(nuovo, forKey: Self.chiaveOspite)
        return nuovo
    }

    nonisolated var tenuto: Tenuto? {
        guard let chiave = try? keys.key(Self.nomeChiave), let dati = Data(base64Encoded: chiave.value) else { return nil }
        return try? JSONDecoder().decode(Tenuto.self, from: dati)
    }

    nonisolated var collegato: Bool { tenuto != nil }

    private func tieni(_ nuovo: Tenuto?) throws {
        try keys.keep(nuovo.flatMap { SecretKey((try? JSONEncoder().encode($0))?.base64EncodedString() ?? "") }, as: Self.nomeChiave)
        for segreto in [nuovo?.accesso, nuovo?.rinnovo, nuovo?.identita].compactMap({ $0 }) { OnPhoneLog.hide(segreto) }
    }

    /// I modelli dell'ultima volta, e quello scelto: se nessuno, il primo che dà OpenAI.
    nonisolated var elenco: [Modello] { defaults.data(forKey: Self.chiaveModelli).flatMap { try? JSONDecoder().decode([Modello].self, from: $0) } ?? [] }
    nonisolated var modello: String? {
        let tutti = elenco
        if let scelto = defaults.string(forKey: Self.chiaveModello), tutti.contains(where: { $0.id == scelto }) { return scelto }
        return tutti.first?.id
    }
    nonisolated func usa(_ modello: String) { defaults.set(modello, forKey: Self.chiaveModello) }

    // MARK: Entrare

    /// La pagina da aprire. Chi è già entrato una volta su questo telefono torna col nome che gli ha dato OpenAI, salvo `nuovo`.
    func comincia(porta: UInt16, nuovo: Bool = false) -> Tentativo {
        let salvato = nuovo ? nil : defaults.dictionary(forKey: Self.chiaveCliente) as? [String: String]
        let cliente = salvato?["cliente"] ?? Self.prima
        let (stato, unico, verifica) = (Self.aCaso(24), Self.aCaso(24), Self.aCaso(48))
        let ritorno = "http://127.0.0.1:\(porta)/auth/callback"
        var voci = [
            "client_id": cliente, "ext_agent_host_id": ospite, "response_type": "code", "redirect_uri": ritorno, "scope": Self.ambiti, "resource": Self.risorsa,
            "state": stato, "nonce": unico, "code_challenge_method": "S256", "code_challenge": Self.base64(Data(SHA256.hash(data: Data(verifica.utf8)))),
        ]
        if cliente == Self.prima { voci["agent_name_hint"] = "Occhiali" }
        if let email = salvato?["email"], !email.isEmpty { voci["login_hint"] = email }
        let pagina = URL(string: Self.emittente + "/api/accounts/authorize?" + Self.modulo(voci))!
        return Tentativo(cliente: cliente, stato: stato, unico: unico, verifica: verifica, ritorno: ritorno, pagina: pagina)
    }

    /// Quello che torna dalla pagina di OpenAI: `risposta` è l'indirizzo chiamato, con le sue voci.
    func finisci(_ tentativo: Tentativo, _ risposta: URL) async throws {
        let voci = (URLComponents(url: risposta, resolvingAgainstBaseURL: false)?.queryItems ?? []).reduce(into: [String: String]()) { $0[$1.name] = $1.value }
        guard voci["state"] == tentativo.stato else { throw AIError(kind: .garbled, message: "La risposta di ChatGPT non è di questo accesso. Riprova.") }
        if let errore = voci["error"] {
            throw errore == "access_denied" ? AIError(kind: .settings, message: "Non hai dato il permesso, quindi ChatGPT resta scollegato.")
                : AIError(kind: .server, message: "ChatGPT non ti ha fatto entrare. Riprova.")
        }
        guard let codice = voci["code"], !codice.isEmpty else { throw AIError(kind: .garbled, message: "ChatGPT non ha dato il codice. Riprova.") }
        let cliente: String
        if tentativo.cliente == Self.prima {
            guard let dato = voci["client_id"], !dato.isEmpty, dato != Self.prima else { throw AIError(kind: .garbled, message: "ChatGPT non ha finito la registrazione. Riprova.") }
            cliente = dato
        } else {
            guard voci["client_id"] == nil || voci["client_id"] == tentativo.cliente else { throw AIError(kind: .garbled, message: "ChatGPT ha risposto per un altro conto. Riprova.") }
            cliente = tentativo.cliente
        }
        let dati = try await manda([
            "grant_type": "authorization_code", "client_id": cliente, "code": codice, "code_verifier": tentativo.verifica,
            "redirect_uri": tentativo.ritorno, "resource": Self.risorsa,
        ])
        guard let accesso = dati["access_token"]?.string, let rinnovo = dati["refresh_token"]?.string, let identita = dati["id_token"]?.string else {
            throw AIError(kind: .garbled, message: "ChatGPT ha risposto a metà. Riprova.")
        }
        let chi = try await controlla(identita, cliente: cliente, unico: tentativo.unico)
        guard (dati["scope"]?.string ?? "").split(separator: " ").contains(Substring(Self.permesso)) else {
            throw AIError(kind: .settings, message: "Sei entrato, ma senza il permesso di usare il tuo abbonamento. Riprova e lascialo acceso.")
        }
        try tieni(Tenuto(cliente: cliente, chi: chi.chi, email: chi.email, identita: identita, accesso: accesso, rinnovo: rinnovo,
                         scade: adesso().addingTimeInterval(Double(dati["expires_in"]?.int ?? 3600))))
        defaults.set(["cliente": cliente, "email": chi.email], forKey: Self.chiaveCliente)
        OnPhoneLog.note("chatgpt: entrato")
        _ = try await modelli()
    }

    /// La firma, chi l'ha fatto, per chi, fino a quando e il numero a caso: tutto deve tornare.
    private func controlla(_ gettone: String, cliente: String, unico: String) async throws -> (chi: String, email: String) {
        let sbagliato = AIError(kind: .garbled, message: "Non riesco a controllare che sia davvero ChatGPT. Riprova.")
        let parti = gettone.split(separator: ".", omittingEmptySubsequences: false).map(String.init)
        guard parti.count == 3, let testa = Self.dati(parti[0]).flatMap({ JSONValue($0) }), let corpo = Self.dati(parti[1]).flatMap({ JSONValue($0) }),
              let firma = Self.dati(parti[2]), testa["alg"]?.string == "RS256", let kid = testa["kid"]?.string else { throw sbagliato }
        let chiavi = try await prendi(Self.emittente + "/.well-known/jwks.json", nil)
        guard let jwk = chiavi["keys"]?.array?.first(where: { $0["kid"]?.string == kid }), let n = jwk["n"]?.string.flatMap(Self.dati), let e = jwk["e"]?.string.flatMap(Self.dati),
              let chiave = SecKeyCreateWithData(Self.der(n, e) as CFData, [kSecAttrKeyType: kSecAttrKeyTypeRSA, kSecAttrKeyClass: kSecAttrKeyClassPublic] as CFDictionary, nil),
              SecKeyVerifySignature(chiave, .rsaSignatureMessagePKCS1v15SHA256, Data("\(parti[0]).\(parti[1])".utf8) as CFData, firma as CFData, nil) else { throw sbagliato }
        let per = corpo["aud"]?.array?.compactMap(\.string) ?? [corpo["aud"]?.string ?? ""]
        guard corpo["iss"]?.string == Self.emittente, per.contains(cliente), corpo["nonce"]?.string == unico,
              Double(corpo["exp"]?.int ?? 0) > adesso().timeIntervalSince1970 - 60, let chi = corpo["sub"]?.string, !chi.isEmpty else { throw sbagliato }
        return (chi, corpo["email"]?.string ?? "")
    }

    /// Una chiave RSA come la vuole iOS: i due numeri, uno dopo l'altro, in DER.
    static func der(_ n: Data, _ e: Data) -> Data {
        func lungo(_ quanto: Int) -> [UInt8] { quanto < 128 ? [UInt8(quanto)] : quanto < 256 ? [0x81, UInt8(quanto)] : [0x82, UInt8(quanto >> 8), UInt8(quanto & 255)] }
        func numero(_ d: Data) -> [UInt8] {
            var b = Array(d.drop { $0 == 0 })
            if (b.first ?? 0) >= 0x80 { b.insert(0, at: 0) }
            return [0x02] + lungo(b.count) + b
        }
        let dentro = numero(n) + numero(e)
        return Data([0x30] + lungo(dentro.count) + dentro)
    }

    // MARK: Usarlo

    /// La chiave buona adesso. `invece` è quella appena rifiutata: allora si rinnova anche se sembrava ancora valida.
    func chiave(invece vecchia: SecretKey? = nil) async throws -> SecretKey {
        guard let tenuto else { throw AIError(kind: .noKey, message: "ChatGPT non è collegato. Entra dalla scheda IA.") }
        let buono = tenuto.scade.timeIntervalSince(adesso()) > 120 && tenuto.accesso != vecchia?.value ? tenuto : try await rinnovato(tenuto)
        guard let chiave = SecretKey(buono.accesso) else { throw Self.scaduto }
        return chiave
    }

    /// Uno alla volta: ogni rinnovo cambia anche il gettone per rinnovare.
    private func rinnovato(_ vecchio: Tenuto) async throws -> Tenuto {
        if let rinnova { return try await rinnova.value }
        let lavoro = Task { () throws -> Tenuto in
            let dati: JSONValue
            do {
                dati = try await self.manda(["grant_type": "refresh_token", "client_id": vecchio.cliente, "refresh_token": vecchio.rinnovo, "resource": Self.risorsa])
            } catch let errore as AIError where errore.kind == .key {
                try? self.tieni(nil)
                throw Self.scaduto
            }
            var nuovo = vecchio
            guard let accesso = dati["access_token"]?.string else { throw Self.scaduto }
            nuovo.accesso = accesso
            nuovo.rinnovo = dati["refresh_token"]?.string ?? vecchio.rinnovo
            nuovo.identita = dati["id_token"]?.string ?? vecchio.identita
            nuovo.scade = self.adesso().addingTimeInterval(Double(dati["expires_in"]?.int ?? 3600))
            try self.tieni(nuovo)
            return nuovo
        }
        rinnova = lavoro
        defer { rinnova = nil }
        return try await lavoro.value
    }

    /// Quelli che questo conto può usare, nell'ordine di OpenAI.
    @discardableResult
    func modelli() async throws -> [Modello] {
        let dati = try await prendi(Self.risorsa + "/models", try await chiave())
        let trovati = (dati["models"]?.array ?? []).compactMap { uno -> Modello? in
            guard uno["visibility"]?.string == "list", let id = uno["slug"]?.string else { return nil }
            return Modello(id: id, nome: uno["display_name"]?.string ?? id)
        }
        guard !trovati.isEmpty else { throw AIError(kind: .garbled, message: "ChatGPT non ha detto quali modelli puoi usare. Riprova.") }
        defaults.set(try? JSONEncoder().encode(trovati), forKey: Self.chiaveModelli)
        return trovati
    }

    /// Esce: prima lo dice a OpenAI, poi butta i gettoni. Falso se OpenAI non ha confermato.
    @discardableResult
    func esci() async -> Bool {
        guard let tenuto else { return true }
        var detto = false
        for prova in 0..<2 where !detto {
            if prova > 0 { try? await Task.sleep(for: .seconds(1)) }
            detto = (try? await manda(["token": tenuto.rinnovo, "token_type_hint": "refresh_token", "client_id": tenuto.cliente], a: Self.emittente + "/api/accounts/oauth/revoke")) != nil
        }
        try? tieni(nil)
        return detto
    }

    // MARK: La rete

    private func manda(_ voci: [String: String], a indirizzo: String = gettoni) async throws -> JSONValue {
        var http = URLRequest(url: URL(string: indirizzo)!, timeoutInterval: 25)
        http.httpMethod = "POST"
        http.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "content-type")
        http.httpBody = Data(Self.modulo(voci).utf8)
        return try await esegui(http)
    }

    private func prendi(_ indirizzo: String, _ chiave: SecretKey?) async throws -> JSONValue {
        var http = URLRequest(url: URL(string: indirizzo)!, timeoutInterval: 25)
        if let chiave { http.setValue("Bearer \(chiave.value)", forHTTPHeaderField: "authorization") }
        return try await esegui(http)
    }

    private func esegui(_ http: URLRequest) async throws -> JSONValue {
        do {
            let (dati, risposta) = try await session.data(for: http)
            let stato = (risposta as? HTTPURLResponse)?.statusCode ?? 0
            guard (200..<300).contains(stato) else {
                let detto = JSONValue(dati)
                OnPhoneLog.note("chatgpt: \(http.url?.lastPathComponent ?? "") \(stato)")
                // Un gettone finito non torna buono; un guasto loro invece passa.
                if stato == 400 || stato == 401 { throw AIError(kind: .key, message: Self.scaduto.message) }
                throw WireFailure.from("ChatGPT", "", status: stato, said: detto?["error"] ?? .null).error
            }
            return JSONValue(dati) ?? .null
        } catch let errore as URLError {
            if errore.code == .cancelled { throw CancellationError() }
            throw AIError(kind: errore.code == .timedOut ? .timeout : .reach, message: "ChatGPT non si raggiunge: controlla la connessione.")
        }
    }

    // MARK: Lettere e numeri

    static func modulo(_ voci: [String: String]) -> String {
        let buone = CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")
        return voci.sorted { $0.key < $1.key }.map { "\($0.key)=\($0.value.addingPercentEncoding(withAllowedCharacters: buone) ?? "")" }.joined(separator: "&")
    }

    private static func aCaso(_ quanti: Int) -> String {
        var g = SystemRandomNumberGenerator()
        return base64(Data((0..<quanti).map { _ in UInt8.random(in: 0...255, using: &g) }))
    }

    static func base64(_ dati: Data) -> String {
        dati.base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
    }

    static func dati(_ testo: String) -> Data? {
        let pieno = testo.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        return Data(base64Encoded: pieno + String(repeating: "=", count: (4 - pieno.count % 4) % 4))
    }
}

/// Le ultime cose dette con ChatGPT. Dopo cinque minuti di silenzio si ricomincia, come con Claude.
actor Filo {
    private var battute: [Battuta] = []
    private var ultima = Date.distantPast

    func finora(_ adesso: Date = Date()) -> [Battuta] {
        if adesso.timeIntervalSince(ultima) > 300 { battute = [] }
        return battute
    }

    func aggiungi(_ battuta: Battuta, _ adesso: Date = Date()) {
        battute = (finora(adesso) + [battuta]).suffix(8)
        ultima = adesso
    }

    func dimentica() { battute = [] }

    /// Una chat riaperta dall'app.
    func riprendi(_ prima: [Battuta], _ adesso: Date = Date()) { (battute, ultima) = (prima.suffix(8), adesso) }
}

/// ChatGPT che risponde ad Anas o scrive per l'app, col suo abbonamento.
struct ChatGPTMio: MenteMia {
    var client: ProviderClient
    var filo: Filo
    var nome: String { "ChatGPT" }

    static let regole = """
        Rispondi ad Anas, che ti legge su un paio di occhiali con poche righe di spazio. Scrivi in italiano semplice, la risposta per prima, di solito in una o due frasi, \
        senza elenchi, titoli, grassetti, faccine, link o fonti. Se serve sapere una cosa di oggi, cercala sul web. Se non sai una cosa, dillo.
        """

    func chiedi(_ domanda: String, sistema: String?, _ intanto: @escaping @Sendable (ClaudeMio.Pezzo) -> Void) async throws -> String {
        let prima = sistema == nil ? await filo.finora() : []
        var richiesta = AIRequest(purpose: .ask, tier: .smart, system: sistema ?? Self.regole, user: domanda, prima: prima, maxTokens: 8000,
                                  webSearches: sistema == nil && client.can.contains(.web) ? 2 : 0, timeout: .seconds(sistema == nil ? 60 : 180), retries: 1)
        let risposta: AIReply
        do { risposta = try await senti(richiesta, intanto) } catch let errore as AIError where errore.kind == .noWeb {
            richiesta.webSearches = 0
            risposta = try await senti(richiesta, intanto)
        }
        let testo = try risposta.words(from: nome).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !testo.isEmpty else { throw AIError(kind: .cut, message: "ChatGPT non ha risposto. Riprova.") }
        if sistema == nil { await filo.aggiungi(Battuta(domanda: domanda, risposta: testo)) }
        return testo
    }

    private func senti(_ richiesta: AIRequest, _ intanto: @escaping @Sendable (ClaudeMio.Pezzo) -> Void) async throws -> AIReply {
        for try await pezzo in client.stream(richiesta) {
            switch pezzo {
            case .text(let nuovo): intanto(.testo(nuovo))
            case .done(let intera): return intera
            }
        }
        throw AIError(kind: .cut, message: "ChatGPT si è fermato a metà. Riprova.")
    }
}
