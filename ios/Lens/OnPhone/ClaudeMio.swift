import Foundation

/// Il Claude di Anas: lo stesso che risponde dappertutto, col suo abbonamento, i suoi connettori, la memoria e il web.
/// Vive dietro la porta su Cloudflare (`claude-occhiali/nuvola`), che parla come OpenAI più qualche evento in più.
/// La conversazione resta aperta finché si continua a parlare: dopo cinque minuti di silenzio ne comincia una nuova.
struct ClaudeMio: Sendable {
    var base: String
    var key: SecretKey
    var transport: URLSessionConfiguration = AITransport.plain

    /// Quello che arriva mentre risponde.
    enum Pezzo: Sendable, Equatable {
        /// Cosa sta facendo: «Leggo le email…».
        case intanto(String)
        case testo(String)
        /// Una scheda da tenere sulle lenti: titolo e al massimo tre righe.
        case scheda(titolo: String, righe: [String])
    }

    /// La risposta intera. `intanto` riceve i pezzi appena arrivano.
    /// Con un `sistema` è una funzione dell'app che scrive e non Anas che parla: Claude risponde senza strumenti, senza memoria e fuori dalla conversazione.
    func chiedi(_ domanda: String, sistema: String? = nil, _ intanto: @Sendable (Pezzo) -> Void = { _ in }) async throws -> String {
        guard let url = URL(string: base + "/chat/completions") else { throw AIError(kind: .settings, message: "L'indirizzo di Claude non va bene.") }
        var http = URLRequest(url: url, timeoutInterval: 90)
        http.httpMethod = "POST"
        http.setValue("application/json", forHTTPHeaderField: "content-type")
        http.setValue("Bearer \(key.value)", forHTTPHeaderField: "authorization")
        http.setValue("1", forHTTPHeaderField: "x-spare-protocol")
        let messaggi: [JSONValue] = (sistema.map { [["role": "system", "content": .string($0)]] } ?? []) + [["role": "user", "content": .string(domanda)]]
        // Senza un testo di sistema: è così che la porta sa che parla Anas e non una funzione dell'app.
        http.httpBody = (["model": "claude", "stream": true, "messages": .array(messaggi)] as JSONValue).data
        let session = URLSession(configuration: transport)
        defer { session.finishTasksAndInvalidate() }
        do {
            let (righe, risposta) = try await session.bytes(for: http)
            let stato = (risposta as? HTTPURLResponse)?.statusCode ?? 0
            guard (200..<300).contains(stato) else {
                throw AIError(kind: stato == 401 ? .key : .server, message: stato == 401 ? "La chiave di Claude non è giusta." : "Claude non risponde (\(stato)).")
            }
            var lettore = Lettore()
            for try await riga in righe.lines {
                if let pezzo = try lettore.leggi(riga) { intanto(pezzo) }
                if lettore.finita { break }
            }
            let tutto = lettore.testo.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !tutto.isEmpty else { throw AIError(kind: .cut, message: "Claude non ha risposto. Riprova.") }
            return tutto
        } catch let error as URLError {
            if error.code == .cancelled { throw CancellationError() }
            throw AIError(kind: error.code == .timedOut ? .timeout : .reach, message: "Claude non si raggiunge: controlla la connessione.")
        }
    }

    /// Legge riga per riga quello che manda la porta (`text/event-stream`).
    struct Lettore {
        private(set) var testo = ""
        private(set) var finita = false
        private var evento = ""

        mutating func leggi(_ riga: String) throws -> Pezzo? {
            if riga.hasPrefix("event:") {
                evento = riga.dropFirst(6).trimmingCharacters(in: .whitespaces)
                return nil
            }
            guard riga.hasPrefix("data:") else { return nil }
            defer { evento = "" }
            let corpo = riga.dropFirst(5).trimmingCharacters(in: .whitespaces)
            if corpo == "[DONE]" {
                finita = true
                return nil
            }
            guard let dato = JSONValue(corpo) else { return nil }
            if let errore = dato["error"], !errore.isNothing {
                throw AIError(kind: .server, message: errore["message"]?.string ?? "Claude non ha risposto. Riprova.")
            }
            if evento == "spare.action" {
                switch dato["type"]?.string {
                case "progress": return dato["text"]?.string.map { .intanto($0) }
                case "show_card":
                    return .scheda(titolo: dato["title"]?.string ?? "", righe: (dato["rows"]?.array ?? []).compactMap(\.string))
                default: return nil
                }
            }
            guard let nuovo = dato["choices"]?[0]?["delta"]?["content"]?.string, !nuovo.isEmpty else { return nil }
            testo += nuovo
            return .testo(nuovo)
        }
    }
}

/// Dove sta il Claude di Anas e con quale chiave: il file `porta.json` dentro l'app. Il file lo mette il PC di Anas
/// prima di firmarla, così la chiave non passa da nessun altro posto.
struct Porta: Decodable, Sendable {
    var indirizzo: String
    var chiave: String

    static func nelPacco(_ bundle: Bundle = .main) -> Porta? {
        guard let url = bundle.url(forResource: "porta", withExtension: "json"), let dati = try? Data(contentsOf: url) else { return nil }
        return try? JSONDecoder().decode(Porta.self, from: dati)
    }
}

/// Claude dorme dopo un quarto d'ora e per svegliarsi ci mette venti secondi. Lo si chiama appena si apre l'app,
/// si collegano gli occhiali o si comincia a parlare, così alla domanda è già sveglio.
actor Sveglia {
    static let claude = Sveglia()
    private var ultima = Date.distantPast

    nonisolated static func suona() { Task.detached { await claude.chiama() } }

    private func chiama() async {
        guard Date().timeIntervalSince(ultima) > 300, let porta = Porta.nelPacco(), let url = URL(string: porta.indirizzo + "/spare/agent") else { return }
        ultima = Date()
        var http = URLRequest(url: url, timeoutInterval: 15)
        http.setValue("Bearer \(porta.chiave)", forHTTPHeaderField: "authorization")
        guard let (_, risposta) = try? await URLSession.shared.data(for: http), (risposta as? HTTPURLResponse)?.statusCode == 200 else {
            ultima = .distantPast
            return
        }
    }
}

extension PhoneSetup {
    /// Mette Claude al suo posto, con l'italiano. Si può chiamare a ogni avvio: quello che Anas ha cambiato a mano resta.
    func apri(_ porta: Porta) {
        guard let chiave = SecretKey(porta.chiave), AISettings.address(porta.indirizzo) != nil else { return }
        var nuovo = kept
        if nuovo.mio == nil {
            nuovo.mio = true
            nuovo.account = true
            nuovo.language = "it-IT"
            nuovo.ai = AISettings(provider: .compatible, models: ["smart": "claude"], baseURL: porta.indirizzo)
        }
        if nuovo.mio == true { nuovo.ai.baseURL = porta.indirizzo }
        if nuovo != kept { kept = nuovo }
        let nome = nuovo.ai.keyName
        if nuovo.mio == true, (try? keys.key(nome)) != chiave { try? keys.keep(chiave, as: nome) }
    }

    /// Il Claude di Anas, se è quello scelto.
    var claude: ClaudeMio? {
        let kept = kept
        guard kept.account, kept.mio == true, kept.ai.problem == nil, let key = try? keys.key(kept.ai.keyName) else { return nil }
        return ClaudeMio(base: kept.ai.base, key: key)
    }
}
