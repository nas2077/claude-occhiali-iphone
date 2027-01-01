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
    private(set) var oggi: [Momento] = [] { didSet { sullaLente() } }
    private(set) var giorni: [String] = []
    /// Perché non arrivano i riassunti, quando è così.
    private(set) var problema: String?

    private let cassetto: Cassetto
    private var giorno = Giornata.giorno(Date())
    /// Un riassunto alla volta.
    @ObservationIgnored private var scrive: Task<Void, Never>?
    @ObservationIgnored private var riprova = Attesa(prima: 300, massima: 3600)
    /// Stanno arrivando le frasi tenute dagli occhiali: i riassunti si fanno quando ci sono tutte, una volta sola.
    @ObservationIgnored var recupera = false { didSet { if oldValue, !recupera { riassumi() } } }
    @ObservationIgnored private var orologio: Task<Void, Never>?

    /// Dove si mandano i momenti: il ponte con gli occhiali.
    @ObservationIgnored var ponte: ((GlassesBridge.Event) -> Void)?
    @ObservationIgnored private var manda: Task<Void, Never>?

    /// L'elenco del Life Log sulla lente.
    var perLente: [RecentMeeting] {
        let prima = oggi.count { $0.fermo } < 8 ? giorni.first { $0 < giorno }.map(cassetto.leggi) ?? [] : []
        return Giornata.perLente(oggi, prima: prima, adesso: Date()).map { .init(title: $0.nome, when: $0.quando, summary: $0.breve, actions: $0.cose) }
    }

    /// Una volta sola, quando si è fermato: mentre si parla `oggi` cambia a ogni frase, e il ponte manda solo quello che è diverso.
    private func sullaLente() {
        guard ponte != nil, manda == nil else { return }
        manda = Task { [weak self] in
            try? await Task.sleep(for: .seconds(2))
            guard let self, !Task.isCancelled else { return }
            self.manda = nil
            self.ponte?(.momenti(self.perLente))
        }
    }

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

    /// Una frase capita. Torna se è stata tenuta. `recuperata`: l'avevano tenuta gli occhiali mentre il telefono era lontano.
    @discardableResult
    func sentita(_ testo: String, chi: Momento.Chi, alle t: Date, recuperata: Bool = false) -> Bool {
        guard tiene, ListeningConsent.agreed() else { return false }
        cambiaGiorno(Date())
        let quando = Giornata.giorno(t)
        // Di un giorno già passato: va là, senza toccare quello di oggi.
        if quando < giorno { return sentitaPrima(testo, chi: chi, alle: t, giorno: quando) }
        let fatto = recuperata ? Giornata.inRitardo(&oggi, testo, chi: chi, alle: t) : Giornata.aggiungi(&oggi, testo, chi: chi, alle: t)
        for id in [fatto.chiuso, fatto.toccato] { if let id, let m = oggi.first(where: { $0.id == id }) { tieni(m) } }
        if giorni.first != giorno, !oggi.isEmpty { giorni = cassetto.giorni() }
        if fatto.chiuso != nil { riassumi() }
        return fatto.toccato != nil
    }

    private func sentitaPrima(_ testo: String, chi: Momento.Chi, alle t: Date, giorno: String) -> Bool {
        var passati = cassetto.leggi(giorno)
        guard let id = Giornata.inRitardo(&passati, testo, chi: chi, alle: t).toccato else { return false }
        // Quel giorno è finito: non resta niente di aperto.
        for i in passati.indices where !passati[i].fermo || passati[i].id == id {
            passati[i].fermo = true
            tieni(passati[i])
        }
        if !giorni.contains(giorno) { giorni = cassetto.giorni() }
        return true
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
        riprova.subito()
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

    /// Fa i riassunti che mancano, degli ultimi giorni e di oggi. Se Claude non risponde riprova dopo cinque minuti, poi sempre più di rado.
    /// Un momento che non riesce passa in fondo, e dopo qualche volta resta senza riassunto: non ferma gli altri e non consuma.
    private func riassumi() {
        guard scrive == nil, !recupera, riprova.pronta(), let mente = PhoneBrain.shared.setup.mente else { return }
        let passati = giorni.filter { $0 != giorno }.prefix(3).flatMap { cassetto.leggi($0) }
        let mancano = Giornata.daRiassumere(fra: passati + oggi)
        guard !mancano.isEmpty else { return }
        scrive = Task {
            defer { scrive = nil }
            var storti = false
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
                    riprova.riuscito()
                } catch is CancellationError {
                    return
                } catch {
                    let colpa = Rimandi.colpa(error)
                    LinkJournal.note("day: no summary, \((error as? AIError)?.kind.rawValue ?? "failed")")
                    if colpa.peso > 0, var adesso = momento(m.id, Giornata.giorno(m.da)) {
                        Giornata.fallito(&adesso, peso: colpa.peso, troppi: Rimandi.troppi)
                        rimetti(adesso)
                    }
                    storti = true
                    guard colpa.ferma else { continue }
                    problema = "I riassunti arrivano appena \(mente.nome) risponde. \(error.localizedDescription)"
                    riprova.fallito()
                    return
                }
            }
            // Quelli storti si riprovano fra un po', non al prossimo minuto.
            if storti { riprova.riuscito(riposo: 300) }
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
