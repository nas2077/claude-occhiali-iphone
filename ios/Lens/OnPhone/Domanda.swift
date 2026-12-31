import Foundation

/// Quando una domanda fatta a voce è finita. Il volume da solo non basta: in un bar non fa mai silenzio, e chi pensa a come
/// dirlo si ferma. Contano le parole: finita è quando non ne arrivano più. Solo conti: le prove sono in `OnPhoneDomanda.swift`.
struct FineDomanda {
    enum Esito: Equatable {
        case ancora
        case finita
        /// Nessuno ha parlato.
        case niente
    }

    /// Le parole ferme da tanto, e la voce ferma da tanto: finita.
    static let ferme = 1.2, zitto = 0.9
    /// Una frase che finisce con «di», «e», «che» non è finita: si aspetta di più.
    static let sospesa = 1.0
    /// Dove il rumore non finisce mai bastano le parole.
    static let soloParole = 3.0
    static let nessuno = 8.0, massimo = 40.0
    /// Voce sì, ma ancora nessuna parola: il riconoscitore le dirà alla fine.
    static let senzaParole = 1.6, rumore = 12.0

    private var parole = ""
    private var cambiate = 0.0

    /// - Parameters:
    ///   - ora: secondi da quando si ascolta.
    ///   - quiete: secondi dall'ultimo momento in cui qualcuno parlava.
    ///   - parlato: qualcuno ha parlato.
    mutating func passo(ora: Double, parole nuove: String, quiete: Double, parlato: Bool) -> Esito {
        if nuove != parole { (parole, cambiate) = (nuove, ora) }
        if ora >= Self.massimo { return .finita }
        guard !parole.isEmpty else {
            if !parlato { return ora >= Self.nessuno ? .niente : .ancora }
            return quiete >= Self.senzaParole || ora >= Self.rumore ? .finita : .ancora
        }
        let ferma = ora - cambiate, piu = Self.sospesa(parole) ? Self.sospesa : 0
        return ferma >= Self.ferme + piu && quiete >= Self.zitto + piu || ferma >= Self.soloParole + piu ? .finita : .ancora
    }

    private static let legami: Set<String> = [
        "e", "ed", "o", "ma", "di", "a", "da", "in", "con", "su", "per", "tra", "fra", "che", "il", "lo", "la", "i", "gli", "le", "un", "uno", "una",
        "del", "dello", "della", "dei", "degli", "delle", "al", "allo", "alla", "ai", "agli", "alle", "dal", "dalla", "nel", "nella", "sul", "sulla",
        "se", "come", "quando", "perché", "perche", "quindi", "tipo", "cioè", "cioe", "mi", "ti", "si", "è",
    ]

    static func sospesa(_ parole: String) -> Bool {
        guard let ultima = parole.split(whereSeparator: \.isWhitespace).last, let fine = ultima.last else { return false }
        // Un punto o una domanda messi dal riconoscitore dicono che la frase sta in piedi.
        guard fine.isLetter || fine == "'" || fine == "\u{2019}" || fine == "," else { return false }
        return fine == "'" || fine == "\u{2019}" || legami.contains(ultima.lowercased().filter(\.isLetter))
    }
}

/// Le parole di una domanda mentre la si dice. Il suono arriva quando arriva, anche prima che il riconoscitore sia pronto.
final class Diretta: @unchecked Sendable {
    private let lucchetto = NSLock()
    private var attesa: [[Int16]] = []
    private var sessione: (any RecogniserSession)?
    private var sicure = "", provvisorie = ""
    private var basta = false, chiusa = false
    private var compito: Task<Void, Never>?

    init(apri: @escaping @Sendable () async throws -> any RecogniserSession) {
        compito = Task { [weak self] in
            do {
                let nuova = try await apri()
                guard let risultati = self?.consegna(nuova) else { return nuova.cancel() }
                for try await pezzo in risultati {
                    guard let self else { return nuova.cancel() }
                    self.nota(pezzo)
                }
            } catch {}
            self?.finita()
        }
    }

    deinit { compito?.cancel() }

    /// Quello che si è capito finora.
    var parole: String {
        lucchetto.withLock { (sicure + provvisorie).trimmingCharacters(in: .whitespacesAndNewlines) }
    }

    func senti(_ pcm: [Int16]) {
        guard !pcm.isEmpty else { return }
        lucchetto.withLock {
            guard !basta, !chiusa else { return }
            if let sessione { sessione.feed(pcm) } else { attesa.append(pcm) }
        }
    }

    /// Non c'è altro da sentire: le parole di tutta la domanda. Vuote se il riconoscitore non ce l'ha fatta.
    func fine(entro limite: Duration = .seconds(3)) async -> String {
        lucchetto.withLock {
            basta = true
            sessione?.end()
        }
        let da = ContinuousClock.now
        while !lucchetto.withLock({ chiusa }), ContinuousClock.now - da < limite, !Task.isCancelled { try? await Task.sleep(for: .milliseconds(20)) }
        let detto = parole
        lascia()
        return detto
    }

    func lascia() {
        compito?.cancel()
        lucchetto.withLock {
            (basta, chiusa) = (true, true)
            attesa = []
            return sessione
        }?.cancel()
    }

    private func consegna(_ nuova: any RecogniserSession) -> AsyncThrowingStream<Recognised, any Error>? {
        lucchetto.withLock {
            guard !chiusa else { return nil }
            sessione = nuova
            for pezzo in attesa { nuova.feed(pezzo) }
            attesa = []
            if basta { nuova.end() }
            return nuova.results
        }
    }

    private func nota(_ pezzo: Recognised) {
        lucchetto.withLock {
            switch pezzo {
            case .volatile(let parole): provvisorie = parole.map(\.text).joined()
            case .settled(let parole):
                let testo = parole.map(\.text).joined()
                // Due pezzi definitivi di fila possono arrivare senza lo spazio in mezzo.
                if let a = sicure.last, let b = testo.first, !a.isWhitespace, b.isLetter || b.isNumber { sicure += " " }
                sicure += testo
                provvisorie = ""
            }
        }
    }

    private func finita() { lucchetto.withLock { chiusa = true } }
}
