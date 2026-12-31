import Foundation

/// A che punto è un aggiornamento mandato agli occhiali a pezzi (`GlassesSession.install`). Gli occhiali tengono quello che hanno già:
/// dopo una risposta persa si riprende da lì, e si ricomincia solo se se ne sono dimenticati.
struct InvioAPezzi: Sendable, Equatable {
    enum Mossa: Equatable, Sendable {
        case manda(Range<Int>, vuoleRisposta: Bool)
        case chiudi
    }

    enum Seguito: Equatable, Sendable { case avanti, daCapo, basta }

    let lungo: Int
    let pezzo: Int
    let finestra: Int
    private(set) var da = 0
    /// Quello che gli occhiali hanno detto di avere.
    private(set) var sicuri = 0
    private var senzaRisposta = 0
    private var ricadute = 0
    private var guasti = 0
    private var inizi = 0

    init(lungo: Int, pezzo: Int, finestra: Int) {
        (self.lungo, self.pezzo, self.finestra) = (lungo, min(max(pezzo, 32), 200), min(max(finestra, 1), 16))
    }

    var parte: Double { lungo > 0 ? Double(sicuri) / Double(lungo) : 1 }

    func prossima() -> Mossa {
        guard da < lungo else { return .chiudi }
        let a = min(da + pezzo, lungo)
        return .manda(da..<a, vuoleRisposta: senzaRisposta + 1 >= finestra || a == lungo)
    }

    /// Partito un pezzo che non vuole risposta.
    mutating func partito() {
        da = min(da + pezzo, lungo)
        senzaRisposta += 1
    }

    /// Gli occhiali dicono da quale byte vogliono continuare.
    mutating func risposta(prossimo: Int?, errore: String?) -> Seguito {
        senzaRisposta = 0
        if errore == "not_active" { return ricomincia() }
        guard let prossimo, (0...lungo).contains(prossimo) else { return .basta }
        if prossimo != min(da + pezzo, lungo) {
            ricadute += 1
            guard ricadute < 200 else { return .basta }
        }
        if prossimo > sicuri { guasti = 0 }
        (da, sicuri) = (prossimo, prossimo)
        return .avanti
    }

    /// Una risposta non è arrivata, e il collegamento c'è ancora. Quanti secondi aspettare prima di riprendere dall'ultimo punto sicuro; nil se basta così.
    mutating func guasto() -> Double? {
        guasti += 1
        guard guasti <= 5 else { return nil }
        (da, senzaRisposta) = (sicuri, 0)
        return min(8, 0.5 * pow(2, Double(guasti - 1)))
    }

    private mutating func ricomincia() -> Seguito {
        inizi += 1
        guard inizi <= 2 else { return .basta }
        (da, sicuri, senzaRisposta, guasti) = (0, 0, 0, 0)
        return .daCapo
    }
}
