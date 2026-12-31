import Foundation
import Observation

/// Il life log acceso: prende le frasi capite dal telefono, le mette nei momenti, le scrive sul telefono e chiede a Claude
/// i riassunti. I conti sono in `Giornata`, i file in `Cassetto`.
@MainActor
@Observable
final class GiornataViva {
    static let shared = GiornataViva()
    private static let chiave = "giornataAttiva"

    /// Acceso da Anas nella pagina Giornata. Spento, niente di quello che si sente resta da nessuna parte.
    var attiva: Bool = UserDefaults.standard.bool(forKey: GiornataViva.chiave) {
        didSet {
            guard attiva != oldValue else { return }
            UserDefaults.standard.set(attiva, forKey: Self.chiave)
            if attiva { ProactiveCards.shared.switchOn() } else { chiudiTutto() }
        }
    }

    /// Il pezzo che si sta trascrivendo adesso col tasto, se c'è.
    private(set) var registrazione: String?
    /// Si è premuto Ferma e si aspettano le ultime parole.
    private(set) var finisce = false
    /// Quello che si sente va tenuto.
    var tiene: Bool { attiva || registrazione != nil }

    /// I momenti di oggi, dal primo.
    private(set) var oggi: [Momento] = []
    private(set) var giorni: [String] = []
    /// Perché non arrivano i riassunti, quando è così.
    private(set) var problema: String?

    private let cassetto: Cassetto
    private var giorno = Giornata.giorno(Date())
    /// Un riassunto alla volta.
    @ObservationIgnored private var scrive: Task<Void, Never>?
    @ObservationIgnored private var riprova = Date.distantPast
    @ObservationIgnored private var orologio: Task<Void, Never>?

    private init() {
        let radice = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("giornata", isDirectory: true)
        cassetto = Cassetto(radice)
        oggi = cassetto.leggi(giorno)
        // Un «Trascrivi» rimasto aperto quando l'app si è chiusa finisce lì.
        for i in oggi.indices where oggi[i].registrata && !oggi[i].fermo {
            oggi[i].fermo = true
            tieni(oggi[i])
        }
        giorni = cassetto.giorni()
    }

    /// All'apertura dell'app: chiude quello che è rimasto aperto e fa i riassunti che mancano.
    func parti() {
        guard orologio == nil else { return }
        orologio = Task { [weak self] in
            while !Task.isCancelled {
                self?.giro()
                try? await Task.sleep(for: .seconds(60))
            }
        }
    }

    #if targetEnvironment(simulator)
    func rileggi() { (oggi, giorni, attiva) = (cassetto.leggi(giorno), cassetto.giorni(), true) }
    #endif

    private func giro() {
        cambiaGiorno(Date())
        if let id = Giornata.chiudi(&oggi, adesso: Date()), let m = oggi.first(where: { $0.id == id }) { tieni(m) }
        riassumi()
    }

    private func cambiaGiorno(_ adesso: Date) {
        let nuovo = Giornata.giorno(adesso)
        guard nuovo != giorno, registrazione == nil else { return }
        if let i = oggi.indices.last, !oggi[i].fermo {
            oggi[i].fermo = true
            tieni(oggi[i])
        }
        giorno = nuovo
        oggi = cassetto.leggi(nuovo)
        giorni = cassetto.giorni()
    }

    // MARK: Dal microfono

    /// Una frase capita. Torna se è stata tenuta.
    func sentita(_ testo: String, chi: Momento.Chi, alle t: Date) -> Bool {
        guard tiene, ListeningConsent.agreed() else { return false }
        cambiaGiorno(t)
        let fatto = Giornata.aggiungi(&oggi, testo, chi: chi, alle: t)
        for id in [fatto.chiuso, fatto.toccato] { if let id, let m = oggi.first(where: { $0.id == id }) { tieni(m) } }
        if giorni.first != giorno, !oggi.isEmpty { giorni = cassetto.giorni() }
        if fatto.chiuso != nil { riassumi() }
        return fatto.toccato != nil
    }

    // MARK: Trascrivi

    /// Comincia a trascrivere. Se l'ascolto non è mai stato accettato, prima lo chiede e non comincia.
    func trascrivi() {
        guard registrazione == nil, ProactiveCards.shared.switchOn() else { return }
        cambiaGiorno(Date())
        let r = Giornata.comincia(&oggi, alle: Date())
        registrazione = r.nuovo
        if let id = r.chiuso, let m = oggi.first(where: { $0.id == id }) { tieni(m) }
    }

    /// Torna l'`id` di quello che si è trascritto, se si è detto qualcosa.
    @discardableResult
    func basta() async -> String? {
        guard let id = registrazione, !finisce else { return nil }
        finisce = true
        defer { finisce = false }
        // L'ultima frase è ancora per strada: prima si aspetta che la voce si chiuda, poi che la coda si svuoti.
        try? await Task.sleep(for: .milliseconds(1500))
        for _ in 0..<150 where ProactiveCards.shared.inCoda { try? await Task.sleep(for: .milliseconds(200)) }
        guard registrazione == id else { return nil }
        registrazione = nil
        guard Giornata.finisci(&oggi, id), let m = oggi.first(where: { $0.id == id }) else { return nil }
        tieni(m)
        riprova = .distantPast
        riassumi()
        return id
    }

    private func chiudiTutto() {
        guard registrazione == nil, let i = oggi.indices.last, !oggi[i].fermo else { return }
        oggi[i].fermo = true
        tieni(oggi[i])
        riassumi()
    }

    // MARK: Leggere e cambiare

    func momenti(_ quale: String) -> [Momento] { quale == giorno ? oggi : cassetto.leggi(quale) }
    func momento(_ id: String, _ quale: String) -> Momento? { momenti(quale).first { $0.id == id } }
    var oggiGiorno: String { giorno }

    func spunta(_ m: Momento, _ i: Int) {
        guard var nuovo = momento(m.id, Giornata.giorno(m.da)), nuovo.ricorda.indices.contains(i) else { return }
        nuovo.ricorda[i].fatta.toggle()
        rimetti(nuovo)
    }

    func dimentica(_ m: Momento) {
        if registrazione == m.id { registrazione = nil }
        oggi.removeAll { $0.id == m.id }
        cassetto.togli(m)
        giorni = cassetto.giorni()
    }

    func dimenticaTutto() {
        registrazione = nil
        oggi = []
        cassetto.svuota()
        giorni = []
    }

    private func rimetti(_ m: Momento) {
        if let i = oggi.firstIndex(where: { $0.id == m.id }) { oggi[i] = m }
        tieni(m)
    }

    private func tieni(_ m: Momento) {
        // Un «Trascrivi» senza parole non va sul disco.
        guard !m.righe.isEmpty else { return }
        do { try cassetto.salva(m) } catch {
            problema = "Non riesco a scrivere sul telefono: \(error.localizedDescription)"
            LinkJournal.note("day: a moment was not written, \((error as NSError).domain) \((error as NSError).code)")
        }
    }

    // MARK: Con Claude

    /// Fa i riassunti che mancano, degli ultimi giorni e di oggi. Se Claude non risponde riprova dopo cinque minuti.
    private func riassumi() {
        guard scrive == nil, Date() >= riprova, let mente = PhoneBrain.shared.setup.mente else { return }
        let passati = giorni.filter { $0 != giorno }.prefix(3).flatMap { cassetto.leggi($0) }
        let mancano = (passati + oggi).filter { $0.fermo && !$0.riassunto && !$0.righe.isEmpty }
        guard !mancano.isEmpty else { return }
        scrive = Task {
            defer { scrive = nil }
            for m in mancano {
                guard m.parole >= Giornata.minimoParole else {
                    if var corto = momento(m.id, Giornata.giorno(m.da)) {
                        corto.riassunto = true
                        rimetti(corto)
                    }
                    continue
                }
                do {
                    let scritto = try await mente.chiedi(Giornata.daRiassumere(m), sistema: Giornata.comeRiassumere)
                    // Intanto può essere stato cancellato o cambiato: si scrive su quello che c'è adesso.
                    guard var adesso = momento(m.id, Giornata.giorno(m.da)) else { continue }
                    guard Giornata.riassumi(&adesso, con: scritto) else { throw AIError(kind: .garbled, message: "\(mente.nome) ha scritto un riassunto che non si legge.") }
                    rimetti(adesso)
                    problema = nil
                } catch {
                    problema = "I riassunti arrivano appena \(mente.nome) risponde. \(error.localizedDescription)"
                    riprova = Date().addingTimeInterval(300)
                    LinkJournal.note("day: no summary, \((error as? AIError)?.kind.rawValue ?? "failed")")
                    return
                }
            }
        }
    }

    /// Una domanda su quello che si è detto nelle ultime due settimane.
    func chiedi(_ domanda: String) async throws -> String {
        guard let mente = PhoneBrain.shared.setup.mente else { throw AIError(kind: .settings, message: "Collega prima Claude o ChatGPT nella scheda IA.") }
        let tutti = giorni.filter { $0 != giorno }.prefix(14).reversed().flatMap { cassetto.leggi($0) } + oggi
        guard !tutti.isEmpty else { return "Non ho ancora sentito niente." }
        return try await mente.chiedi(Giornata.perDomanda(tutti, domanda, adesso: Date()), sistema: Giornata.comeRispondere)
    }

    /// La stessa, chiesta a voce. Nil se il life log è spento e non c'è niente: allora risponde Claude come sempre.
    func perVoce(_ domanda: String) async -> String? {
        guard attiva || !giorni.isEmpty else { return nil }
        return try? await chiedi(domanda)
    }
}
