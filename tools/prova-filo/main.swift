import Foundation

// Il ponte del telefono (`GlassesBridge`) e il firmware vero (`rnlink_stdio`), collegati da un tubo invece che dal Bluetooth.
// Finti solo il microfono e l'IA. Il tempo degli occhiali va quattro volte più veloce.

setvbuf(stdout, nil, _IONBF, 0)
let sha = SHA256.hash(data: Data("abc".utf8)).map { String(format: "%02x", $0) }.joined()
precondition(sha == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")

final class Occhiali: @unchecked Sendable {
    private let lucchetto = NSLock()
    private let processo = Process(), dentro = Pipe(), fuori = Pipe()
    private var resto = [UInt8]()
    private var ascolta: AsyncStream<Data>.Continuation?
    private(set) var collegati = false

    init(_ programma: String) throws {
        processo.executableURL = URL(fileURLWithPath: programma)
        (processo.standardInput, processo.standardOutput) = (dentro, fuori)
        try processo.run()
    }
    func spegni() { processo.terminate() }

    private func riga() -> String? {
        while true {
            if let fine = resto.firstIndex(of: 10) {
                let r = String(decoding: resto[..<fine], as: UTF8.self)
                resto.removeSubrange(...fine)
                return r.trimmingCharacters(in: .whitespacesAndNewlines)
            }
            let nuovi = fuori.fileHandleForReading.availableData
            if nuovi.isEmpty { return nil }
            resto += nuovi
        }
    }

    @discardableResult
    func comando(_ testo: String) -> [String] {
        lucchetto.withLock {
            dentro.fileHandleForWriting.write(Data((testo + "\n").utf8))
            var risposte: [String] = []
            while let r = riga(), r != "." {
                if r.hasPrefix("N ") { if collegati { ascolta?.yield(Self.bytes(String(r.dropFirst(2)))) } } else { risposte.append(r) }
            }
            return risposte
        }
    }

    static func bytes(_ hex: String) -> Data {
        var fuori = Data(), i = hex.startIndex
        while let j = hex.index(i, offsetBy: 2, limitedBy: hex.endIndex), i < j { fuori.append(UInt8(hex[i..<j], radix: 16) ?? 0); i = j }
        return fuori
    }

    /// Quello che si legge sulla lente, riga per riga; la prima dice quale pagina è.
    var lente: [String] {
        String(decoding: Self.bytes(String(comando("S").first?.dropFirst(2) ?? "")), as: UTF8.self).components(separatedBy: "\n")
    }

    func collega() -> Filo {
        comando("B"); comando("C 1")
        let (flusso, capo) = AsyncStream<Data>.makeStream()
        lucchetto.withLock { (ascolta, collegati) = (capo, true) }
        return Filo(occhiali: self, flusso: flusso)
    }
    func scollega() {
        lucchetto.withLock { ascolta?.finish(); (ascolta, collegati) = (nil, false) }
        comando("C 0")
    }
}

struct Filo: LinkTransport {
    let occhiali: Occhiali
    let flusso: AsyncStream<Data>
    func pairingInfo() async throws -> Data { Occhiali.bytes(String(occhiali.comando("P").first?.dropFirst(2) ?? "")) }
    func send(_ data: Data) async throws {
        guard occhiali.collegati else { throw RNLink.Failure("Gli occhiali si sono scollegati.") }
        var resto = data
        while !resto.isEmpty {
            occhiali.comando("W " + resto.prefix(182).map { String(format: "%02x", $0) }.joined())
            resto = resto.dropFirst(182)
        }
    }
    func notifications() -> AsyncStream<Data> { flusso }
}

actor Cervello: GlassesBackend {
    var chieste: [String] = []
    var feed = GlanceFeed()
    var risposta: @Sendable (String) -> String = { "Risposta a: \($0)" }
    var attesa = Duration.milliseconds(300)
    var guasto: String?
    func metti(_ r: @escaping @Sendable (String) -> String) { risposta = r }
    func aspetta(_ d: Duration) { attesa = d }
    func rompi(_ g: String?) { guasto = g }
    func metti(feed: GlanceFeed) { self.feed = feed }
    func prese() -> [String] { defer { chieste = [] }; return chieste }
    var ia: String { "claude\u{1f}Anas" }
    func glance() async throws -> GlanceFeed { feed }
    func agents() async throws -> [AgentInfo] { [] }
    var momenti: [RecentMeeting] = []
    func metti(momenti: [RecentMeeting]) { self.momenti = momenti }
    func recent() async throws -> [RecentMeeting] { momenti }
    func todoDone(title: String) async throws {
        chieste.append("fatto:\(title)")
        feed.todos?.removeAll { $0.title == title }
    }
    func agentSummary(pane: String) async throws -> AgentSummary { AgentSummary(text: "") }
    func agentAnswer(pane: String, choice: String, mark: String) async throws {}
    func agentOutput(pane: String) async throws -> String { "" }
    func agentPrompt(pane: String, text: String) async throws {}
    func ask(_ question: String) async throws -> String {
        chieste.append(question)
        try await Task.sleep(for: attesa)
        if let guasto { throw RNLink.Failure(guasto) }
        return risposta(question)
    }
}

/// Uno che parla: le parole escono una alla volta, poi silenzio e la frase è finita.
actor Bocca: GlassesVoice {
    var frase = "", passo = Duration.milliseconds(120)
    private var turno = 0, ferma = false, annulla = false
    private(set) var ascolta = false
    func di(_ f: String, ogni: Duration = .milliseconds(120)) { (frase, passo) = (f, ogni) }
    func listen(parole: @escaping @Sendable (String) -> Void) async throws -> String {
        turno += 1
        let mio = turno
        (ferma, annulla, ascolta) = (false, false, true)
        defer { if mio == turno { ascolta = false } }
        var dette: [String] = []
        for p in frase.split(separator: " ") {
            try await Task.sleep(for: passo)
            if mio != turno || annulla { throw CancellationError() }
            if ferma { break }
            dette.append(String(p))
            parole(dette.joined(separator: " "))
        }
        for _ in 0..<6 where !ferma && !annulla { try await Task.sleep(for: .milliseconds(50)) }
        if mio != turno || annulla { throw CancellationError() }
        return dette.isEmpty ? "" : dette.joined(separator: " ") + "?"
    }
    func stop() async { ferma = true }
    func cancel() async { annulla = true }
    private var riga: (@Sendable (String, String) -> Void)?
    private(set) var pause: [Int] = []
    var traduce: Bool { riga != nil }
    func senti(_ detto: String, _ tradotto: String) { riga?(detto, tradotto) }
    func startTranslating(line: @escaping @Sendable (String, String) -> Void) async throws { riga = line }
    func stopTranslating() async { riga = nil }
    func pauseListening(minutes: Int) async { pause.append(minutes) }
}

struct Sbagliato: Error { let che: String }
let occhiali = try Occhiali(CommandLine.arguments[1])
let filtro = CommandLine.arguments.dropFirst(2).first
/// Solo i nomi delle prove, per farle partire una per una.
let elenco = filtro == "--elenco"
let cervello = Cervello(), bocca = Bocca()
nonisolated(unsafe) var passate = 0, fallite = 0

final class Corsa: @unchecked Sendable {
    let ponte: GlassesBridge
    let sessione: GlassesSession
    let compito: Task<Void, Never>
    @MainActor init() {
        let sessione = GlassesSession(transport: occhiali.collega(), phone: Data([2, 0, 0, 0, 0, 2]), timeout: .seconds(5))
        let ponte = GlassesBridge(session: sessione, backend: cervello, voice: bocca, noteTime: .milliseconds(1500), altro: { azione in
            Task { @MainActor in if azione.kind == .testo { await Testi.shared.chiesto(azione) } else { mappa.chiesto(azione) } }
        }, cerca: { try await mappa.cerca($0) })
        (self.ponte, self.sessione) = (ponte, sessione)
        Testi.shared.ponte = { ponte.post($0) }
        mappa.ponte = { ponte.post($0) }
        mappa.manda()
        compito = Task {
            try? await ponte.run(ready: { await Testi.shared.connesso(sessione); await Testi.shared.elenca(fra: .zero) })
            await Testi.shared.scollegato()
        }
    }
}
let mappa = MappaFinta()
nonisolated(unsafe) var corsa = Corsa()
@MainActor func riparti() async {
    occhiali.scollega()
    await corsa.compito.value
    corsa = Corsa()
}
let orologio = Thread { while true { occhiali.comando("T 80"); Thread.sleep(forTimeInterval: 0.02) } }
orologio.start()

func gesto(_ g: String...) { for uno in g { occhiali.comando("I " + uno) } }

/// Aspetta che sulla lente ci sia quello che si vuole.
@discardableResult @MainActor
func vedo(_ che: String, entro: Double = 6, _ vuole: ([String]) -> Bool) async throws -> [String] {
    var ultima: [String] = []
    let fine = Date().addingTimeInterval(entro)
    while Date() < fine {
        ultima = occhiali.lente
        if vuole(ultima) { return ultima }
        try await Task.sleep(for: .milliseconds(15))
    }
    throw Sbagliato(che: "\(che): sulla lente c'è \(ultima)")
}
extension [String] {
    /// Le parole di tutta la lente di fila: una frase può andare a capo.
    var tutto: String { dropFirst().joined(separator: " ") }
    func ha(_ s: String) -> Bool { tutto.contains(s) }
}
@MainActor func chieste(_ vuole: [String]) async throws {
    var prese: [String] = []
    for _ in 0..<150 {
        prese += await cervello.prese()
        if prese == vuole { return }
        try await Task.sleep(for: .milliseconds(20))
    }
    throw Sbagliato(che: "chieste \(prese), volute \(vuole)")
}
/// Per un po' non deve comparire quello che non deve.
@MainActor func mai(_ che: String, per: Double, _ male: ([String]) -> Bool) async throws {
    let fine = Date().addingTimeInterval(per)
    while Date() < fine {
        let l = occhiali.lente
        if male(l) { throw Sbagliato(che: "\(che): sulla lente c'è \(l)") }
        try await Task.sleep(for: .milliseconds(15))
    }
}
@MainActor func prova(_ nome: String, _ corpo: @MainActor () async throws -> Void) async {
    if elenco { return print(nome) }
    if let filtro, nome != filtro { return }
    do {
        // Collegati e pronti, come quando si portano da un po'.
        try await vedo("il cruscotto") { $0.ha("18°") }
        try await corpo()
        passate += 1
        print("ok   \(nome)")
    } catch {
        fallite += 1
        print("FAIL \(nome)\n     \((error as? Sbagliato)?.che ?? "\(error)")")
    }
    // Si torna all'ora, e niente resta per la prossima.
    gesto("home")
    _ = await cervello.prese()
    await cervello.rompi(nil)
    await cervello.aspetta(.milliseconds(300))
    try? await Task.sleep(for: .milliseconds(700))
}

await proveClaude()
await proveTesti()
await proveMappa()
await proveVita()
await proveResto()
if !elenco { print("\(passate) passate" + (fallite > 0 ? ", \(fallite) NO" : "")) }
occhiali.spegni()
exit(fallite > 0 ? 1 : 0)
