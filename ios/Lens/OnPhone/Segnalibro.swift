import Foundation

/// Fin dove si è arrivati in un testo, in byte di quello pulito.
struct Segnalibro: Codable, Equatable, Sendable {
    var byte = 0
    var lungo = 0

    var parte: Double { lungo > 0 ? min(1, max(0, Double(byte) / Double(lungo))) : 0 }
    var finito: Bool { lungo > 0 && byte >= lungo }
    /// Cominciato e non finito: si può riprendere.
    var aMeta: Bool { byte > 0 && !finito }
}

/// I conti dei testi da leggere: come si puliscono, da dove si riprende, dove cominciano i capitoli. Li usa `Testi`.
enum Leggere {
    /// Le lettere che gli occhiali sanno disegnare, senza righe vuote in fila.
    static func pulito(_ testo: String) -> String {
        var fuori = testo.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\t", with: " ").replacingOccurrences(of: "\u{a0}", with: " ")
        while fuori.contains("\n\n\n") { fuori = fuori.replacingOccurrences(of: "\n\n\n", with: "\n\n") }
        return fuori.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Un numero che cambia se cambia il testo: per sapere se gli occhiali hanno ancora quello giusto.
    static func impronta(_ tutto: [UInt8]) -> UInt32 {
        tutto.withUnsafeBufferPointer { $0.reduce(2_166_136_261) { ($0 ^ UInt32($1)) &* 16_777_619 } }
    }

    // MARK: Da dove si riprende

    private static func bianco(_ b: UInt8) -> Bool { b == 0x20 || b == 0x0A || b == 0x0D }

    /// Il confine di lettera a `da` o subito prima.
    static func confine(_ tutto: [UInt8], _ da: Int) -> Int {
        var i = min(max(0, da), tutto.count)
        while i > 0, i < tutto.count, tutto[i] & 0xC0 == 0x80 { i -= 1 }
        return i
    }

    /// Qui comincia una frase: prima c'è un a capo, o un punto e uno spazio.
    private static func cominciaFrase(_ tutto: [UInt8], _ i: Int) -> Bool {
        guard i > 0 else { return true }
        guard i < tutto.count, !bianco(tutto[i]), bianco(tutto[i - 1]) else { return false }
        if tutto[i - 1] == 0x0A { return true }
        var p = i - 2
        // Dopo il punto ci può essere una virgoletta: ", ), ’ ”, ».
        while p >= 0, i - p < 6, !(0x30...0x39).contains(tutto[p]) {
            if [0x2E, 0x21, 0x3F].contains(tutto[p]) { return true }
            if p >= 2, tutto[p - 2] == 0xE2, tutto[p - 1] == 0x80, tutto[p] == 0xA6 { return true }
            guard [0x22, 0x29, 0x27].contains(tutto[p]) || tutto[p] >= 0x80 else { return false }
            // Le lettere accentate non sono virgolette.
            if tutto[p] & 0xC0 == 0x80, p >= 1, tutto[p - 1] == 0xC3 { return false }
            p -= 1
        }
        return false
    }

    /// Da dove riprendere: dall'inizio della frase che si stava leggendo, o almeno della parola.
    static func ripresa(_ tutto: [UInt8], _ da: Int) -> Int {
        let qui = confine(tutto, da)
        guard qui > 0, qui < tutto.count else { return qui >= tutto.count ? 0 : qui }
        for i in stride(from: qui, through: max(0, qui - 320), by: -1) where cominciaFrase(tutto, i) { return i }
        for i in stride(from: qui, through: max(1, qui - 80), by: -1) where bianco(tutto[i - 1]) { return i }
        return qui
    }

    /// Un salto di `secondi` avanti o indietro, sempre all'inizio di una frase.
    static func salto(_ tutto: [UInt8], _ da: Int, secondi: Double, passo: Int) -> Int {
        let quanto = Int(abs(secondi) / 60 * Double(max(40, passo)) * 6.5)
        guard secondi > 0 else { return da <= quanto ? 0 : ripresa(tutto, da - quanto) }
        let meta = da + max(1, quanto)
        guard meta < tutto.count else { return ripresa(tutto, max(da, tutto.count - 1)) }
        for i in meta..<min(tutto.count, meta + 320) where cominciaFrase(tutto, i) { return i }
        for i in meta..<min(tutto.count, meta + 80) where bianco(tutto[i - 1]) && !bianco(tutto[i]) { return i }
        return confine(tutto, meta)
    }

    /// Quanto testo gli occhiali hanno ancora davanti quando chiedono il seguito: circa otto righe. Meglio rileggere una riga che saltarla.
    static let davanti = 420

    /// Gli occhiali dicono dove sono solo ogni due per cento, che in un libro è mezz'ora. Chiedono però il testo poco prima che
    /// serva: da lì si sa dov'è chi legge.
    static func daRichiesta(_ da: Int, prima: Int) -> Int { max(prima, da - davanti) }

    // MARK: Da far vedere

    static func brano(_ tutto: [UInt8], _ da: Int, lungo: Int) -> String {
        let a = confine(tutto, da), b = confine(tutto, a + lungo)
        return a < b ? String(decoding: tutto[a..<b], as: UTF8.self) : ""
    }

    static func durata(parole: Int, passo: Int) -> String {
        let minuti = max(1, Int((Double(parole) / Double(max(1, passo))).rounded()))
        guard minuti >= 60 else { return "\(minuti) min" }
        let ore = minuti / 60, resto = minuti % 60
        return (ore == 1 ? "1 ora" : "\(ore) ore") + (resto == 0 ? "" : " e \(resto) min")
    }

    // MARK: Parole e capitoli

    struct Capitolo: Equatable, Sendable, Identifiable {
        var titolo: String
        /// Dove comincia, in byte.
        var byte: Int
        var id: Int { byte }
    }

    struct Indice: Equatable, Sendable {
        var parole = 0
        var capitoli: [Capitolo] = []

        func capitolo(a byte: Int) -> Capitolo? { capitoli.last { $0.byte <= byte } }
    }

    static func parole(_ tutto: [UInt8]) -> Int {
        var quante = 0, dentro = false
        for b in tutto {
            let vuoto = b <= 0x20
            if !vuoto, !dentro { quante += 1 }
            dentro = !vuoto
        }
        return quante
    }

    static func indice(_ tutto: [UInt8]) -> Indice {
        struct Trovato { var titolo: String; var byte: Int; var sicuro: Bool; var solo: Bool }
        var trovati: [Trovato] = [], da = 0, isolata = true, righeDopo = 9
        while da < tutto.count {
            let a = tutto[da...].firstIndex(of: 0x0A) ?? tutto.count
            defer { da = a + 1 }
            var inizio = da
            while inizio < a, bianco(tutto[inizio]) { inizio += 1 }
            guard inizio < a else { isolata = true; continue }
            defer { isolata = false }
            righeDopo += 1
            let lunga = a - inizio > 160
            let riga = String(decoding: tutto[inizio..<(lunga ? confine(tutto, inizio + 60) : a)], as: UTF8.self).trimmingCharacters(in: .whitespaces)
            if let (titolo, solo) = numerato(riga, lunga: lunga) {
                trovati.append(Trovato(titolo: titolo, byte: inizio, sicuro: true, solo: solo && !lunga))
                righeDopo = 0
            } else if !lunga, righeDopo == 1, let ultimo = trovati.last, ultimo.solo, sembraTitolo(riga), !romano(riga) {
                // «Capitolo 3» e, nella riga dopo, il suo nome.
                trovati[trovati.count - 1].titolo = ultimo.titolo + ", " + riga
                trovati[trovati.count - 1].solo = false
            } else if !lunga, isolata, maiuscolo(riga) {
                trovati.append(Trovato(titolo: riga, byte: inizio, sicuro: false, solo: false))
                righeDopo = 9
            }
        }
        // Lo stesso titolo più volte: nell'indice in fondo o in cima al libro le voci sono attaccate, il capitolo vero ha del testo sotto.
        // Un titolo tutto maiuscolo che torna tante volte è la testata delle pagine.
        let gruppi = Dictionary(grouping: trovati.indices) { chiave(trovati[$0].titolo) }
        let buoni = gruppi.values.compactMap { gruppo -> Int? in
            guard gruppo.count > 1 else { return gruppo[0] }
            if gruppo.count > 2, !trovati[gruppo[0]].sicuro { return nil }
            return gruppo.first { ($0 + 1 < trovati.count ? trovati[$0 + 1].byte : tutto.count) - trovati[$0].byte > 300 } ?? gruppo[0]
        }.sorted()
        return Indice(parole: parole(tutto), capitoli: buoni.prefix(400).map { Capitolo(titolo: String(trovati[$0].titolo.prefix(80)), byte: trovati[$0].byte) })
    }

    /// «Capitolo 3, Il bosco» nell'indice e «CAPITOLO 3» nel libro sono lo stesso.
    private static func chiave(_ titolo: String) -> String {
        let parole = titolo.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: Locale(identifier: "it_IT")).lowercased().split { !$0.isLetter && !$0.isNumber }.map(String.init)
        if parole.count > 2, capi.contains(parole[0]), numero(parole[1]) { return parole[0] + " " + parole[1] }
        return parole.joined(separator: " ")
    }

    private static let capi: Set<String> = ["capitolo", "cap", "chapter", "parte", "libro", "canto", "atto", "scena", "lezione", "sezione", "episodio"]
    private static let soli: Set<String> = ["prologo", "epilogo", "introduzione", "prefazione", "premessa", "postfazione", "conclusione", "conclusioni", "ringraziamenti", "appendice", "indice"]
    private static let ordinali: Set<String> = Set(["prim", "second", "terz", "quart", "quint", "sest", "settim", "ottav", "non", "decim", "undicesim", "dodicesim", "tredicesim", "quattordicesim", "quindicesim",
                                                    "sedicesim", "diciassettesim", "diciottesim", "diciannovesim", "ventesim"].flatMap { [$0 + "o", $0 + "a"] })

    static func romano(_ parola: String) -> Bool {
        !parola.isEmpty && parola.count <= 8 && parola.uppercased().range(of: "^M{0,3}(CM|CD|D?C{0,3})(XC|XL|L?X{0,3})(IX|IV|V?I{0,3})$", options: .regularExpression) != nil
    }

    private static func numero(_ parola: String) -> Bool {
        (!parola.isEmpty && parola.count <= 3 && parola.allSatisfy { ("0"..."9").contains($0) }) || (romano(parola) && parola == parola.uppercased()) || ordinali.contains(parola.lowercased())
    }

    private static let segni = CharacterSet(charactersIn: ".,:;-–—#*_°)( ")

    /// «Capitolo 3», «CAPITOLO III. La fuga», «Parte seconda», «Prologo». `solo`: c'è il numero e nient'altro.
    private static func numerato(_ riga: String, lunga: Bool) -> (titolo: String, solo: Bool)? {
        let riga = riga.trimmingCharacters(in: CharacterSet(charactersIn: "#*_ "))
        guard riga.first?.isUppercase == true else { return nil }
        let parole = riga.split(separator: " ").map(String.init)
        let prima = parole[0].trimmingCharacters(in: segni).lowercased()
        if parole.count == 1 { return !lunga && soli.contains(prima) ? (riga.trimmingCharacters(in: segni), false) : nil }
        guard capi.contains(prima), numero(parole[1].trimmingCharacters(in: segni)) else { return nil }
        let corto = parole[0] + " " + parole[1].trimmingCharacters(in: segni)
        if parole.count == 2 { return (corto, true) }
        // «Capitolo 3 racconta la fuga» è una frase, non un titolo.
        let staccato = parole[1].last.map { ".:,-–—)".contains($0) } == true || parole[2].first?.isLetter == false
        if parole[2].first?.isLowercase == true, !staccato { return nil }
        guard !lunga, riga.count <= 80 else { return ["capitolo", "chapter"].contains(prima) ? (corto, false) : nil }
        // Dall'indice del libro resta fuori il numero di pagina coi suoi puntini.
        let nome = riga.replacingOccurrences(of: "[ .·…]{3,}[0-9]*$", with: "", options: .regularExpression)
        return (nome.trimmingCharacters(in: CharacterSet(charactersIn: ".,:; ")), false)
    }

    private static func sembraTitolo(_ riga: String) -> Bool {
        guard let prima = riga.first, let ultima = riga.last else { return false }
        return riga.count <= 60 && (prima.isUppercase || prima.isNumber) && !".,;:!?»”\"".contains(ultima)
    }

    private static func maiuscolo(_ riga: String) -> Bool {
        let lettere = riga.filter(\.isLetter)
        guard riga.count <= 60, !lettere.isEmpty, lettere.allSatisfy(\.isUppercase), let ultima = riga.last, !",;:-".contains(ultima) else { return false }
        if lettere.count < 4 { return lettere.count == riga.count && romano(riga) }
        return riga.split(separator: " ").count <= 9 && lettere.count * 10 >= riga.filter { !$0.isWhitespace }.count * 6
    }
}
