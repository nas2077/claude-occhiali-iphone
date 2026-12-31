import Foundation

/// Quello che l'IA può far fare agli occhiali. Glielo dice una nota in fondo alla domanda, uguale per Claude e per ChatGPT;
/// lei risponde e, se serve, aggiunge un ordine fra parentesi quadre. L'ordine non si legge: lo esegue il telefono.
/// Sono solo cose innocue e che si disfano: la luce, un testo, un timer, la strada, l'ascolto.
enum OrdiniIA {
    static let nota = """


        [Nota dell’app, non detta da Anas: adesso puoi comandare gli occhiali. Solo se è quello che chiede, dopo la frase aggiungi l’ordine in questa forma esatta, scegliendo fra questi: \
        [occhiali: luminosità al 40] [occhiali: alza lo schermo] [occhiali: abbassa lo schermo] [occhiali: leggi il testo TITOLO] [occhiali: timer di 10 minuti] \
        [occhiali: portami in INDIRIZZO, CITTÀ] [occhiali: ferma la navigazione] [occhiali: non ascoltare per 30 minuti] [occhiali: rispondi a voce] [occhiali: rispondi in silenzio]. \
        Un posto trovato da te va scritto con l’indirizzo intero. Se non serve nessun ordine non parlarne.]
        """

    /// Le parole da mostrare e gli ordini, nell'ordine in cui sono scritti. Mai più di tre.
    static func separa(_ risposta: String) -> (parole: String, ordini: [String]) {
        guard let regola = try? NSRegularExpression(pattern: "\\[+\\s*occhiali\\s*:\\s*([^\\[\\]\\n]{2,160}?)\\s*(?:\\]+|$)", options: [.caseInsensitive, .anchorsMatchLines]) else { return (risposta, []) }
        let tutta = NSRange(risposta.startIndex..., in: risposta)
        let ordini = regola.matches(in: risposta, range: tutta).compactMap { Range($0.range(at: 1), in: risposta).map { String(risposta[$0]) } }
        let parole = regola.stringByReplacingMatches(in: risposta, range: tutta, withTemplate: "")
            .replacingOccurrences(of: " {2,}", with: " ", options: .regularExpression)
            .replacingOccurrences(of: " +([.,;!?])", with: "$1", options: .regularExpression)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        return (parole, Array(ordini.prefix(3)))
    }
}
