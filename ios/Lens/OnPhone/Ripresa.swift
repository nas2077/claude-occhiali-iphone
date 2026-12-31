import Foundation

// Come si riprova quando qualcosa va storto. Solo conti, provati in `OnPhoneHarness/OnPhoneGiro.swift`.

/// Un'attesa che si allunga a ogni fallimento e torna corta quando va bene.
struct Attesa: Sendable, Equatable {
    let prima: TimeInterval
    let massima: TimeInterval
    private(set) var falliti = 0
    private var dal: Date?

    init(prima: TimeInterval, massima: TimeInterval) { (self.prima, self.massima) = (prima, massima) }

    func pronta(_ adesso: Date = Date()) -> Bool { dal.map { adesso >= $0 } ?? true }

    mutating func fallito(_ adesso: Date = Date()) {
        dal = adesso.addingTimeInterval(min(massima, prima * pow(2, Double(min(falliti, 20)))))
        falliti += 1
    }

    /// Andata bene; `riposo` è quanto lasciar passare comunque.
    mutating func riuscito(_ adesso: Date = Date(), riposo: TimeInterval = 0) {
        (falliti, dal) = (0, riposo > 0 ? adesso.addingTimeInterval(riposo) : nil)
    }

    mutating func subito() { dal = nil }
}

/// L'audio che gli occhiali hanno tenuto mentre il telefono era lontano.
enum Arretrati {
    /// Dove tagliare un pezzo in frasi: dove si sta zitti per otto decimi, o nel punto più quieto se uno non si ferma mai.
    static func frasi(_ suono: [Int16], ritmo: Int, massimo: Double = 24) -> [Range<Int>] {
        let passo = ritmo / 50, zitto = 40
        guard passo > 0, !suono.isEmpty else { return [] }
        let forza = stride(from: 0, to: suono.count, by: passo).map { da in
            suono[da..<min(da + passo, suono.count)].reduce(0) { max($0, abs(Int($1))) }
        }
        var trovate: [Range<Int>] = [], da: Int?, ultima = 0
        func chiudi() {
            guard let inizio = da else { return }
            da = nil
            // Un attimo di silenzio prima e dopo: la prima lettera non si perde.
            let a = min(forza.count, ultima + 11), prima = max(trovate.last?.upperBound ?? 0, inizio - 10)
            if ultima - inizio >= 12 { trovate.append(prima..<a) }
        }
        for i in forza.indices {
            if forza[i] > 60 {
                if da == nil { da = i }
                ultima = i
            } else if da != nil, i - ultima > zitto { chiudi() }
            if let inizio = da, Double(i - inizio) / 50 >= massimo {
                let taglio = ((inizio + i) / 2...i).min { forza[$0] < forza[$1] } ?? i
                ultima = taglio
                chiudi()
                (da, ultima) = (taglio + 1, i)
            }
        }
        chiudi()
        return trovate.map { ($0.lowerBound * passo)..<min($0.upperBound * passo, suono.count) }.filter { !$0.isEmpty }
    }

    enum Esito: Equatable, Sendable { case riprova(TimeInterval), lascia }

    /// Un pezzo che non si è riusciti a capire. Se manca un permesso non è colpa sua: si aspetta, ma non per sempre.
    static func dopoErrore(tentativi: Int, mancaPermesso: Bool, vecchio: TimeInterval) -> Esito {
        if mancaPermesso { return vecchio < 3 * 86_400 ? .riprova(600) : .lascia }
        return tentativi < 5 ? .riprova(30 * pow(2, Double(max(0, tentativi - 1)))) : .lascia
    }
}

/// I riassunti che non riescono.
enum Rimandi {
    /// Quanto pesa un fallimento sul momento, e se conviene fermarsi con tutti gli altri.
    struct Colpa: Equatable, Sendable { var peso: Int; var ferma: Bool }

    static let troppi = 6

    static func colpa(_ errore: any Error) -> Colpa {
        guard let errore = errore as? AIError else { return errore is URLError ? Colpa(peso: 0, ferma: true) : Colpa(peso: 2, ferma: false) }
        switch errore.kind {
        // Non c'entra il momento, e non è costato niente.
        case .noKey, .key, .credit, .rate, .model, .cap, .settings, .reach, .noWeb: return Colpa(peso: 0, ferma: true)
        // Può essere il servizio, può essere il momento.
        case .server, .timeout: return Colpa(peso: 1, ferma: true)
        case .blocked, .length, .request, .cut, .garbled: return Colpa(peso: 2, ferma: false)
        }
    }
}

/// Da quale lingua si traduce quando non è mai stata scelta.
enum LinguaDaTradurre {
    static func valida(_ salvata: String?, telefono: Bool, note: Set<String>) -> String {
        guard telefono else { return salvata ?? "auto" }
        guard let salvata, let prima = salvata.split(separator: "-").first.map(String.init), prima != "it", note.contains(prima) else { return "en-it" }
        return salvata
    }
}

/// Il ritorno al sistema di RayNeo: gli occhiali non rispondono, si riavviano e basta.
enum RitornoRayNeo: Equatable, Sendable {
    case fermo, aspetta, riavviati, perso
    static let scadenza: TimeInterval = 60

    /// Cosa si sa dopo `passati` secondi. Se si scollegano, il messaggio è arrivato.
    func dopo(_ passati: TimeInterval, collegati: Bool) -> RitornoRayNeo {
        guard self == .aspetta else { return self }
        if !collegati { return .riavviati }
        return passati >= Self.scadenza ? .perso : .aspetta
    }
}
