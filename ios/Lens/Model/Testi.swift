import Foundation
import Observation

/// I testi da leggere sugli occhiali: scritti o incollati qui, tenuti su questo telefono, e mandati un pezzo per volta.
/// Di ognuno si sa fin dove si è arrivati, e si riprende da lì. I conti sono in `Leggere`.
@MainActor @Observable
final class Testi {
    static let shared = Testi()

    struct Testo: Codable, Identifiable, Equatable, Hashable {
        var id = UUID()
        var titolo: String
        var testo: String
        var quando = Date()
        var nome: String { titolo.isEmpty ? String(testo.prefix(40).prefix { !$0.isNewline }) : titolo }

        /// Un libro è lungo un milione di lettere: per riconoscerlo basta il suo numero.
        func hash(into hasher: inout Hasher) { hasher.combine(id) }
    }

    private(set) var tutti: [Testo] = []
    /// Fin dove si è arrivati in ognuno.
    private(set) var segni: [UUID: Segnalibro] = [:]
    /// Contate una volta, quando un testo arriva o cambia.
    private(set) var parole: [UUID: Int] = [:]
    /// Quello sugli occhiali.
    private(set) var aperto: UUID?

    /// Parole al minuto.
    var passo: Int = UserDefaults.standard.object(forKey: "testiPasso") as? Int ?? 130 { didSet { UserDefaults.standard.set(passo, forKey: "testiPasso") } }
    /// In pixel della lente.
    var carattere: Int = UserDefaults.standard.object(forKey: "testiCarattere") as? Int ?? 22 { didSet { UserDefaults.standard.set(carattere, forKey: "testiCarattere") } }

    /// Chi lo fa andare avanti sulla lente: il tempo, la rotella o la voce.
    var modo = ElencoTesti.Modo(rawValue: UserDefaults.standard.integer(forKey: "testiModo")) ?? .daSolo {
        didSet {
            UserDefaults.standard.set(modo.rawValue, forKey: "testiModo")
            if modo != oldValue { elenca() }
        }
    }

    /// Dove si manda l'elenco: il ponte con gli occhiali.
    @ObservationIgnored var ponte: ((GlassesBridge.Event) -> Void)?
    /// L'ultimo elenco mandato: gli occhiali scelgono per numero.
    @ObservationIgnored private var elencati: [UUID] = []
    @ObservationIgnored private var elencaPresto: Task<Void, Never>?

    /// Quello che gli occhiali stanno chiedendo a pezzi.
    private struct Mandato {
        var id: UUID
        var numero: UInt32
        var byte: [UInt8]
    }

    /// Lo stesso, sul telefono: se l'app riparte gli occhiali continuano a chiedere col numero di prima.
    private struct Ricordato: Codable {
        var id: UUID
        var numero: UInt32
        var lungo: Int
        var impronta: UInt32
    }

    @ObservationIgnored private var sessione: GlassesSession?
    @ObservationIgnored private var ascolta: Task<Void, Never>?
    @ObservationIgnored private var mandato: Mandato?
    @ObservationIgnored private var turno = 0
    /// Quando gli occhiali hanno chiesto o detto qualcosa di questo testo l'ultima volta.
    @ObservationIgnored private var sentiti = Date.distantPast
    /// Le scritture vanno in fila, fuori dallo schermo: un libro intero ci mette un po'.
    @ObservationIgnored private var scrive: Task<Void, Never>?
    @ObservationIgnored private var letti = false
    private let dove = URL.applicationSupportDirectory.appending(path: "testi.json")
    private let doveSegni = URL.applicationSupportDirectory.appending(path: "testi-segni.json")
    private static let ricordatoKey = "testiSugliOcchiali"

    private init() { leggi() }

    // MARK: Sul telefono

    /// Col telefono appena acceso e mai sbloccato i file ci sono ma non si aprono: si riprova dopo, e intanto non si scrive sopra.
    private func leggi() {
        guard !letti else { return }
        let file = FileManager.default
        if file.fileExists(atPath: dove.path) {
            guard let dati = try? Data(contentsOf: dove) else { return }
            if let vecchi = try? JSONDecoder().decode([Testo].self, from: dati) {
                tutti += vecchi.filter { vecchio in !tutti.contains { $0.id == vecchio.id } }
            } else {
                try? file.moveItem(at: dove, to: dove.appendingPathExtension("rovinato"))
            }
        }
        if let dati = try? Data(contentsOf: doveSegni), let vecchi = try? JSONDecoder().decode([UUID: Segnalibro].self, from: dati) {
            segni.merge(vecchi) { nuovo, _ in nuovo }
        }
        letti = true
        for testo in tutti { conta(testo) }
    }

    private func conta(_ testo: Testo) {
        Task {
            let quante = await Task.detached(priority: .utility) { Leggere.parole(Array(testo.testo.utf8)) }.value
            guard tutti.contains(where: { $0.id == testo.id && $0.testo == testo.testo }) else { return }
            parole[testo.id] = quante
            elenca()
        }
    }

    func salva(_ testo: Testo) {
        leggi()
        let prima = tutti.firstIndex { $0.id == testo.id }
        let cambiato = prima.map { tutti[$0].testo != testo.testo } ?? true
        if let prima { tutti[prima] = testo } else { tutti.insert(testo, at: 0) }
        if cambiato { conta(testo) }
        scriviTesti()
    }

    func togli(_ id: UUID) {
        leggi()
        tutti.removeAll { $0.id == id }
        (segni[id], parole[id]) = (nil, nil)
        if aperto == id { aperto = nil; SeguiVoce.shared.basta() }
        elenca()
        scriviTesti()
        scriviSegni()
    }

    private func scriviTesti() {
        guard letti else { return }
        scrivi(tutti, in: dove)
    }

    private func scriviSegni() {
        guard letti else { return }
        scrivi(segni, in: doveSegni)
    }

    private func scrivi<Cosa: Encodable & Sendable>(_ cosa: Cosa, in dove: URL) {
        let prima = scrive
        scrive = Task.detached(priority: .userInitiated) {
            await prima?.value
            try? FileManager.default.createDirectory(at: dove.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? JSONEncoder().encode(cosa).write(to: dove, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        }
    }

    // MARK: L'elenco sulla lente

    /// I più recenti per primi, con quanto durano o quanto se n'è letto.
    private var elenco: [(nome: String, quanto: String)] {
        tutti.prefix(ElencoTesti.quanti).map { testo in
            let segno = segni[testo.id] ?? Segnalibro()
            if segno.aMeta { return (testo.nome, "\(Int(segno.parte * 100))%") }
            guard let parole = parole[testo.id] else { return (testo.nome, "") }
            return (testo.nome, "\(max(1, Int((Double(parole) / Double(max(1, passo))).rounded(.up)))) min")
        }
    }

    private func titolo(_ testo: Testo) -> String { ElencoTesti.titolo(testo.nome, largo: ElencoTesti.largo(modo, elenco)) }

    /// Cambiato qualcosa: agli occhiali va una volta sola, quando si è fermato.
    func elenca(fra attesa: Duration = .milliseconds(300)) {
        elencaPresto?.cancel()
        elencaPresto = Task {
            try? await Task.sleep(for: attesa)
            guard !Task.isCancelled else { return }
            mandaElenco()
        }
    }

    private func mandaElenco() {
        elencati = tutti.prefix(ElencoTesti.quanti).map(\.id)
        ponte?(.testi(ElencoTesti.riga(modo, elenco)))
    }

    /// Quello che si è scelto sulla lente (`DashboardActionKind::Testo` nel firmware).
    func chiesto(_ azione: GlassesWire.Action) async {
        leggi()
        switch azione.arg {
        case 0: mandaElenco()
        case 1:
            guard elencati.indices.contains(azione.index), let testo = tutti.first(where: { $0.id == elencati[azione.index] }) else { return mandaElenco() }
            do { try await manda(testo) } catch { ponte?(.note(error.localizedDescription)) }
        case 2: if azione.index == 1 { segui() } else { SeguiVoce.shared.basta() }
        case 3:
            modo = modo.dopo
            mandaElenco()
        default: break
        }
    }

    /// Dietro alla voce, dal punto dove si è.
    private func segui() {
        guard let mandato, let sessione else { return }
        let numero = mandato.numero, id = mandato.id, lungo = mandato.byte.count
        SeguiVoce.shared.segui(numero, mandato.byte, da: segni[id]?.byte ?? 0, arrivo: { [weak self] byte in
            guard let self, self.mandato?.numero == numero else { return }
            self.segna(id, byte, su: lungo)
            Task { try? await sessione.mandaTesto(LeggioWire.segui(numero, a: byte)) }
        }, problema: { [weak self] in self?.ponte?(.note($0)) })
    }

    // MARK: Gli occhiali

    func connesso(_ sessione: GlassesSession) {
        leggi()
        self.sessione = sessione
        ascolta?.cancel()
        ascolta = Task { [weak self] in
            for await risposta in sessione.letture { await self?.arriva(risposta, da: sessione) }
        }
    }

    func scollegato() {
        ascolta?.cancel()
        SeguiVoce.shared.basta()
        (sessione, aperto) = (nil, nil)
    }

    nonisolated static func pulito(_ testo: String) -> String { Leggere.pulito(testo) }

    /// I byte come li vedono gli occhiali. Fuori dallo schermo: per un libro intero ci vuole un attimo.
    nonisolated static func pronto(_ testo: String) async -> [UInt8] {
        await Task.detached(priority: .userInitiated) { Array(Leggere.pulito(testo).utf8) }.value
    }

    /// Gli occhiali lo aprono da soli e cominciano: da `da`, o da dove si era rimasti. Finito, riparte dall'inizio.
    /// Un numero nuovo ogni volta: con quello di prima resterebbero dove sono.
    func manda(_ testo: Testo, da: Int? = nil) async throws {
        guard sessione != nil else { throw RNLink.Failure("Gli occhiali non sono collegati.") }
        turno += 1
        let mio = turno
        let byte = await Self.pronto(testo.testo)
        // Premuto due volte in fretta: vale l'ultima.
        guard mio == turno else { return }
        guard !byte.isEmpty else { throw RNLink.Failure("Il testo è vuoto.") }
        guard let sessione else { throw RNLink.Failure("Gli occhiali non sono collegati.") }
        let segno = segni[testo.id] ?? Segnalibro()
        let inizio = Leggere.ripresa(byte, da ?? (segno.finito ? 0 : segno.byte))
        let prima = mandato
        let nuovo = Mandato(id: testo.id, numero: UInt32.random(in: 1...UInt32.max), byte: byte)
        // Prima di mandarlo: possono chiedere il primo pezzo ancora prima che l'invio sia finito.
        mandato = nuovo
        do {
            try await sessione.mandaTesto(LeggioWire.apri(nuovo.numero, lungo: byte.count, da: inizio, titolo: titolo(testo), paroleAlMinuto: passo, carattere: carattere, modo: modo.rawValue))
        } catch {
            if mandato?.numero == nuovo.numero { mandato = prima }
            throw error
        }
        guard mandato?.numero == nuovo.numero else { return }
        (aperto, sentiti) = (testo.id, Date())
        if let dati = try? JSONEncoder().encode(Ricordato(id: testo.id, numero: nuovo.numero, lungo: byte.count, impronta: Leggere.impronta(byte))) {
            UserDefaults.standard.set(dati, forKey: Self.ricordatoKey)
        }
        segna(testo.id, inizio, su: byte.count)
        if modo == .voce { segui() } else { SeguiVoce.shared.basta() }
    }

    /// Passo o grandezza cambiati mentre si legge: il testo riparte dalla frase di adesso con quelli nuovi.
    func riapplica() async throws {
        guard sessione != nil, let id = aperto, Date().timeIntervalSince(sentiti) < 600, segni[id]?.finito != true, let testo = tutti.first(where: { $0.id == id }) else { return }
        try await manda(testo)
    }

    /// Un punto scelto da qui. Se il testo è sugli occhiali ci vanno subito, se no si comincia da lì la prossima volta.
    func vai(_ testo: Testo, a byte: Int, su lungo: Int) async throws {
        if aperto == testo.id, sessione != nil { return try await manda(testo, da: byte) }
        segna(testo.id, byte, su: lungo)
    }

    private func segna(_ id: UUID, _ byte: Int, su lungo: Int) {
        let nuovo = Segnalibro(byte: min(max(0, byte), lungo), lungo: lungo)
        guard segni[id] != nuovo, tutti.contains(where: { $0.id == id }) else { return }
        segni[id] = nuovo
        scriviSegni()
        // Sulla lente adesso c'è il testo, non l'elenco: basta che sia giusto quando ci si torna.
        elenca(fra: .seconds(3))
    }

    private func arriva(_ risposta: LeggioWire.Risposta, da sessione: GlassesSession) async {
        let numero = switch risposta { case .pezzo(let testo, _), .arrivato(let testo, _, _): testo }
        guard let questo = await cercato(numero) else { return }
        (aperto, sentiti) = (tutti.contains { $0.id == questo.id } ? questo.id : nil, Date())
        switch risposta {
        case .pezzo(_, let da):
            if let pezzo = LeggioWire.pezzo(numero, questo.byte, da: da) { try? await sessione.mandaTesto(pezzo) }
            guard mandato?.numero == numero else { return }
            segna(questo.id, Leggere.daRichiesta(da, prima: segni[questo.id]?.byte ?? 0), su: questo.byte.count)
        case .arrivato(_, let da, _):
            segna(questo.id, da, su: questo.byte.count)
            // Dietro alla voce lo dicono solo quando si gira la rotella.
            SeguiVoce.shared.spostato(numero, a: da)
        }
    }

    /// Il testo di cui parlano gli occhiali. Dopo che l'app è ripartita si riprende dal telefono; se intanto è cambiato
    /// quello che hanno non vale più, e si rimanda da dove si era.
    private func cercato(_ numero: UInt32) async -> Mandato? {
        if let mandato, mandato.numero == numero { return mandato }
        guard let dati = UserDefaults.standard.data(forKey: Self.ricordatoKey), let ricordato = try? JSONDecoder().decode(Ricordato.self, from: dati),
              ricordato.numero == numero, let testo = tutti.first(where: { $0.id == ricordato.id }) else { return nil }
        let mio = turno
        let byte = await Self.pronto(testo.testo)
        // Mentre si leggeva dal telefono ne è partito un altro.
        guard mio == turno else { return nil }
        guard byte.count == ricordato.lungo, Leggere.impronta(byte) == ricordato.impronta else {
            try? await manda(testo)
            return nil
        }
        let ripreso = Mandato(id: testo.id, numero: numero, byte: byte)
        mandato = ripreso
        return ripreso
    }
}
