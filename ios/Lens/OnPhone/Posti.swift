import Foundation

/// I posti fra cui scegliere sulla lente: di sempre, o trovati cercando a voce. Solo testo; le prove sono in `OnPhoneSegui.swift`.
enum Posti {
    static let quanti = 6, byte = 240

    /// Quello che si è cercato (vuoto: sono quelli di sempre), poi «Nome, 350 m». Con la ricerca e nessun nome non si è trovato niente.
    static func riga(cercato: String, _ posti: [(nome: String, metri: Double?)]) -> String {
        let posti = posti.prefix(quanti)
        func scritta(_ largo: Int) -> String {
            ([cercato.isEmpty ? "" : ElencoTesti.titolo(cercato, largo: 40)] + posti.map { posto in
                ElencoTesti.titolo(posto.nome, largo: largo) + (posto.metri.map { ", " + lontano($0) } ?? "")
            }).joined(separator: "\u{1F}")
        }
        return scritta((10...40).reversed().first { scritta($0).utf8.count <= byte } ?? 10)
    }

    /// «350 m», «1,2 km», «14 km».
    static func lontano(_ metri: Double) -> String {
        guard metri >= 995 else { return "\(max(10, Int((metri / 10).rounded()) * 10)) m" }
        let km = metri / 1000
        return km < 9.95 ? String(format: "%.1f", km).replacingOccurrences(of: ".", with: ",") + " km" : "\(Int(km.rounded())) km"
    }

    /// Di un indirizzo intero basta la prima parte, col numero civico: «Via Roma 12, Milano, Italia» è «Via Roma 12».
    static func corto(_ indirizzo: String) -> String {
        let parti = indirizzo.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        guard let prima = parti.first else { return "" }
        if parti.count > 1, parti[1].count <= 6, parti[1].first?.isNumber == true { return "\(prima) \(parti[1])" }
        return prima
    }

    /// «Voglio andare in farmacia» cerca «farmacia».
    static func cercato(_ detto: String) -> String {
        var parole = detto.trimmingCharacters(in: CharacterSet.whitespacesAndNewlines.union(.punctuationCharacters))
        let inizio = "^(?:(?:ehi|ciao|allora|ok|senti|per favore|voglio|vorrei|devo|dobbiamo|vogliamo|fammi|mi|puoi|potresti|andiamo|andare|vai|portami|porta|cercami|cerca|cercare|trovami|trova|trovare|dimmi|dov'è|dove si trova|come arrivo)\\s+)+"
        let verso = "^(?:(?:verso|fino|a|al|allo|alla|ai|alle|all'|in|nel|nella|da|dal|dalla|il|lo|la|un|uno|una|l'|un')\\s*(?<=[\\s']))+"
        for regola in [inizio, verso] {
            let resto = parole.replacingOccurrences(of: regola, with: "", options: [.regularExpression, .caseInsensitive])
            if !resto.isEmpty { parole = resto }
        }
        return parole
    }
}
