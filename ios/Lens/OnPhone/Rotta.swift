import Foundation

/// Il percorso fatto di punti, e dove ci si trova sopra. Solo conti: né posizione, né mappe. Lo usa `Navigator`.
///
/// Si cerca vicino all'ultimo posto e poi più in là, perché un giro ad anello passa due volte dallo stesso punto: cercando su tutto
/// il percorso, alla partenza si risultava già arrivati.
struct Rotta: Sendable {
    struct Punto: Sendable, Equatable {
        var lat: Double
        var lon: Double
    }

    struct Posto: Sendable, Equatable {
        /// Metri dall'inizio, lungo il percorso.
        var lungo = 0.0
        /// Metri fuori dal percorso.
        var fuori = Double.infinity
        /// Il punto da cui comincia il tratto.
        var indice = 0
        /// Verso dove va il tratto, in gradi da nord.
        var direzione = 0.0
    }

    let punti: [Punto]
    /// La distanza dall'inizio a ogni punto.
    let lungo: [Double]
    private(set) var ultimo = Posto(fuori: 0)
    private var quando: TimeInterval?
    /// Quante posizioni di fila stanno bene solo molto più avanti o più indietro.
    private var altrove = 0

    var totale: Double { lungo.last ?? 0 }

    init(_ punti: [Punto]) {
        self.punti = punti
        var somma = [0.0]
        for (a, b) in zip(punti, punti.dropFirst()) { somma.append(somma[somma.count - 1] + Self.metri(a, b)) }
        lungo = somma
    }

    static func scarto(_ punto: Punto, da centro: Punto) -> (est: Double, nord: Double) {
        ((punto.lon - centro.lon) * 111_320 * cos(centro.lat * .pi / 180), (punto.lat - centro.lat) * 111_320)
    }

    static func metri(_ a: Punto, _ b: Punto) -> Double {
        let d = scarto(a, da: b)
        return (d.est * d.est + d.nord * d.nord).squareRoot()
    }

    /// Dove si è adesso. `alle` è in secondi, su un orologio qualunque; `precisione` è quella detta dal telefono, in metri.
    mutating func segui(_ qui: Punto, alle t: TimeInterval, precisione: Double = 10) -> Posto {
        guard punti.count >= 2 else { return ultimo }
        let da = quando ?? t
        // Anche se si parte fuori strada: da qui si conta quanto si può essere andati avanti.
        quando = da
        let passati = max(1, t - da)
        let vicino = max(40, min(precisione, 80))
        // Quello che si può aver fatto dall'ultima volta, anche a 160 all'ora.
        let locale = migliore(qui, da: ultimo.lungo - 120, a: ultimo.lungo + min(1500, 150 + 45 * passati))
        if locale.fuori <= vicino { return tieni(locale, t) }
        // Più in là, un po' per volta: una scorciatoia, o la strada ripresa dopo una galleria. Mai più lontano di quanto si possa essere andati.
        let limite = ultimo.lungo + 300 + 60 * passati
        for largo in [1000.0, 4000, .infinity] {
            let altro = migliore(qui, da: ultimo.lungo - largo, a: min(limite, ultimo.lungo + largo))
            guard altro.fuori <= vicino else { continue }
            altrove += 1
            // Tre volte di fila: una posizione sbagliata non fa saltare avanti.
            if altrove >= 3 { return tieni(altro, t) }
            return locale
        }
        altrove = 0
        return locale
    }

    private mutating func tieni(_ posto: Posto, _ t: TimeInterval) -> Posto {
        (ultimo, quando, altrove) = (posto, t, 0)
        return posto
    }

    /// Il posto più vicino fra due distanze dall'inizio. A parità, quello subito avanti: tornare indietro costa di più.
    private func migliore(_ qui: Punto, da: Double, a: Double) -> Posto {
        var scelto = Posto(), costo = Double.infinity
        for i in 0..<(punti.count - 1) where lungo[i + 1] >= da && lungo[i] <= a {
            let verso = Self.scarto(punti[i + 1], da: punti[i]), io = Self.scarto(qui, da: punti[i])
            let lato = verso.est * verso.est + verso.nord * verso.nord, metri = lungo[i + 1] - lungo[i]
            var t = lato == 0 ? 0 : max(0, min(1, (io.est * verso.est + io.nord * verso.nord) / lato))
            if metri > 0 { t = max((da - lungo[i]) / metri, min((a - lungo[i]) / metri, t)) }
            t = max(0, min(1, t))
            let fuori = hypot(io.est - t * verso.est, io.nord - t * verso.nord)
            let qua = lungo[i] + t * metri, avanti = qua - ultimo.lungo
            let conta = fuori + (avanti < 0 ? -avanti * 0.3 : avanti * 0.05)
            guard conta < costo else { continue }
            let gradi = atan2(verso.est, verso.nord) * 180 / .pi
            (scelto, costo) = (Posto(lungo: qua, fuori: fuori, indice: i, direzione: gradi < 0 ? gradi + 360 : gradi), conta)
        }
        return scelto
    }

    /// Arrivati: manca poco sul percorso, e la fine è davvero lì.
    func arrivato(_ posto: Posto, _ qui: Punto, precisione: Double = 10) -> Bool {
        guard let fine = punti.last, totale - posto.lungo < 30 else { return false }
        return Self.metri(qui, fine) <= max(40, min(precisione, 60))
    }

    /// Una posizione da usare: recente e abbastanza precisa. Se da un po' non ne arriva una buona, si accetta anche una così così.
    static func buona(precisione: Double, vecchia: TimeInterval, daUltima: TimeInterval) -> Bool {
        guard precisione >= 0, vecchia < 15 else { return false }
        return precisione <= 65 || (daUltima > 15 && precisione <= 200)
    }

    /// Fuori strada: più lontano di quanto possa sbagliare il telefono.
    static func fuoriStrada(_ posto: Posto, precisione: Double) -> Bool { posto.fuori > max(60, precisione * 1.2) }
}
