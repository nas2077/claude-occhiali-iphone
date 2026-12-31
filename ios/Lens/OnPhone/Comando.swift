import Foundation

/// Quello che si può chiedere agli occhiali a voce e succede subito, senza aspettare nessuna IA e anche senza rete.
/// Vale con Claude, con ChatGPT e con nessuno dei due.
enum Comando: Sendable, Equatable {
    /// Da 0 a 100.
    case luce(Int)
    /// Di quanto, in centesimi: `-20`.
    case piuLuce(Int)
    case altezza(su: Bool)
    case leggi(titolo: String)
    /// Smette di ascoltare per questi minuti.
    case pausa(Int)
    case riprendi
    /// Le risposte anche a voce, nelle cuffie.
    case voce(Bool)

    /// Solo frasi intere dette apposta: una domanda che parla di luce o di libri deve arrivare all'IA.
    init?(_ detto: String) {
        var s = detto.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: Locale(identifier: "it_IT")).lowercased()
            .replacingOccurrences(of: "’", with: "'").trimmingCharacters(in: CharacterSet(charactersIn: " .,!?;:\n"))
        for gentile in ["per favore ", "per piacere ", "puoi ", "mi ", "ok "] where s.hasPrefix(gentile) { s.removeFirst(gentile.count) }
        for gentile in [" per favore", " per piacere", ", grazie", " grazie"] where s.hasSuffix(gentile) { s.removeLast(gentile.count) }
        s = s.trimmingCharacters(in: CharacterSet(charactersIn: " ,"))

        let schermo = "(?:luminosita(?: degli occhiali| delle lenti| della lente| dello schermo)?|luce (?:degli occhiali|delle lenti|della lente|dello schermo))"
        if let m = Self.trova("^(?:metti|imposta|porta|alza|abbassa|aumenta|riduci) (?:la )?\(schermo) al (\\d{1,3})(?: ?%| per cento)?$", s) ?? Self.trova("^\(schermo) al (\\d{1,3})(?: ?%| per cento)?$", s), let n = Int(m[1]), n <= 100 {
            self = .luce(n)
        } else if let m = Self.trova("^(?:(?:metti|imposta|porta) (?:la )?)?\(schermo) al (massimo|minimo)$", s) {
            self = .luce(m[1] == "massimo" ? 100 : 5)
        } else if let m = Self.trova("^(alza|aumenta|abbassa|diminuisci|riduci|alzare|aumentare|abbassare|diminuire|ridurre) (?:un po' |un poco )?(?:la )?\(schermo)(?: un po'| un poco)?$", s) {
            self = .piuLuce((m[1].hasPrefix("alza") || m[1].hasPrefix("aument")) ? 20 : -20)
        } else if let m = Self.trova("^(alza|abbassa|sposta in alto|sposta in basso) (?:un po' )?(?:lo schermo|l'immagine|la scritta|le scritte)(?: un po')?$", s) {
            self = .altezza(su: m[1] == "alza" || m[1].hasSuffix("alto"))
        } else if let m = Self.trova("^(?:apri|leggi|leggimi|fammi leggere|mostra|mostrami|continua) (?:il testo|il libro|il discorso|la ricetta|la lezione|il copione) (?:di |della |del |dal titolo )?(.+)$", s) {
            self = .leggi(titolo: m[1])
        } else if let m = Self.trova("^(?:smetti di ascoltare|non ascoltare|smetti di ascoltarmi|metti in pausa l'ascolto)(?: per (\\d{1,3}) minut[oi]| per (mezz'ora|un'ora))?$", s) {
            self = .pausa(m[2] == "mezz'ora" ? 30 : m[2] == "un'ora" ? 60 : min(480, max(1, Int(m[1]) ?? 30)))
        } else if Self.trova("^(?:riprendi|torna|ricomincia) (?:ad ascoltare|ad ascoltarmi|l'ascolto)$", s) != nil {
            self = .riprendi
        } else if Self.trova("^(?:rispondi(?:mi)?|parla(?:mi)?|leggi(?:mi)? le risposte) (?:a voce|ad alta voce|nelle cuffie)$", s) != nil {
            self = .voce(true)
        } else if Self.trova("^(?:non rispondere a voce|rispondi in silenzio|non parlare piu|non leggere piu le risposte)$", s) != nil {
            self = .voce(false)
        } else { return nil }
    }

    /// Il testo che somiglia di più a quello chiesto; nil se nessuno ha almeno una parola giusta.
    static func scegli(_ titolo: String, fra nomi: [String]) -> Int? {
        func parole(_ s: String) -> Set<String> {
            Set(s.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: Locale(identifier: "it_IT")).lowercased().split { !$0.isLetter && !$0.isNumber }.map(String.init).filter { $0.count > 2 || Int($0) != nil })
        }
        let cercate = parole(titolo)
        guard !cercate.isEmpty else { return nil }
        let voti = nomi.map { cercate.intersection(parole($0)).count }
        guard let meglio = voti.max(), meglio > 0, meglio * 2 >= cercate.count else { return nil }
        return voti.firstIndex(of: meglio)
    }

    private static func trova(_ schema: String, _ s: String) -> [String]? {
        guard let regola = try? NSRegularExpression(pattern: schema), let m = regola.firstMatch(in: s, range: NSRange(s.startIndex..., in: s)) else { return nil }
        return (0..<m.numberOfRanges).map { Range(m.range(at: $0), in: s).map { String(s[$0]) } ?? "" }
    }
}
