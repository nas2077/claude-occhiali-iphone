import Foundation

/// Le vie intorno, da OpenStreetMap: gratis, senza chiave e senza computer. Il punto chiesto è
/// arrotondato a circa duecento metri, così il servizio non sa dove si è di preciso.
enum Strade {
    struct Via: Sendable, Equatable {
        let tipo: Int
        /// Metri interi a est e a nord del centro chiesto.
        let punti: [[Int]]
    }

    private struct Risposta: Decodable, Sendable {
        struct Punto: Decodable, Sendable { let lat: Double; let lon: Double }
        struct Pezzo: Decodable, Sendable { let geometry: [Punto?]?; let tags: [String: String]? }
        let elements: [Pezzo]
    }

    /// Due servizi con gli stessi dati: se il primo è occupato risponde l'altro.
    private static let porte = ["https://overpass-api.de/api/interpreter", "https://overpass.private.coffee/api/interpreter"]

    static func centro(_ luogo: NavMap.Place) -> NavMap.Place {
        NavMap.Place(lat: (luogo.lat * 500).rounded() / 500, lon: (luogo.lon * 500).rounded() / 500)
    }

    static func intorno(_ centro: NavMap.Place, raggio: Int) async throws -> [Via] {
        let domanda = "[out:json][timeout:12];way(around:\(raggio),\(String(format: "%.3f,%.3f", centro.lat, centro.lon)))"
            + "[highway~\"^(motorway|trunk|primary|secondary|tertiary|unclassified|residential|living_street|pedestrian|cycleway)(_link)?$\"];out tags geom qt 600;"
        var parti = URLComponents()
        parti.queryItems = [URLQueryItem(name: "data", value: domanda)]
        // Il «+» nel corpo di un modulo vale spazio.
        let corpo = (parti.percentEncodedQuery ?? "").replacingOccurrences(of: "+", with: "%2B")
        var guasto: any Error = URLError(.badServerResponse)
        for porta in porte {
            var richiesta = URLRequest(url: URL(string: porta)!, timeoutInterval: 12)
            richiesta.httpMethod = "POST"
            richiesta.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
            richiesta.setValue("occhiali/1.0", forHTTPHeaderField: "User-Agent")
            richiesta.httpBody = Data(corpo.utf8)
            do {
                let (dati, risposta) = try await URLSession.shared.data(for: richiesta)
                guard (risposta as? HTTPURLResponse)?.statusCode == 200 else { continue }
                return try leggi(dati, centro: centro, raggio: Double(raggio))
            } catch { guasto = error }
        }
        throw guasto
    }

    /// Dalla risposta alle linee: tagliate al quadrato della mappa, con meno punti, le più utili prima.
    static func leggi(_ dati: Data, centro: NavMap.Place, raggio: Double, massimo: Int = 60) throws -> [Via] {
        var linee: [(via: Via, conta: Double)] = []
        for pezzo in try JSONDecoder().decode(Risposta.self, from: dati).elements {
            let metri = (pezzo.geometry ?? []).compactMap { $0 }.map { NavMap.metres(NavMap.Place(lat: $0.lat, lon: $0.lon), from: centro) }
            let tipo = tipo(pezzo.tags?["highway"] ?? "")
            for tratto in dentro(metri, raggio) {
                let punti = snellita(tratto, 4).map { [Int($0.east.rounded()), Int($0.north.rounded())] }
                let lunga = zip(punti, punti.dropFirst()).reduce(0.0) { $0 + hypot(Double($1.1[0] - $1.0[0]), Double($1.1[1] - $1.0[1])) }
                guard punti.count >= 2, lunga >= 25 else { continue }
                let vicina = tratto.map { hypot($0.east, $0.north) }.min() ?? raggio
                linee.append((Via(tipo: tipo, punti: punti), vicina + Double(tipo) * 60 - min(lunga, 300) * 0.2))
            }
        }
        return linee.sorted { $0.conta < $1.conta }.prefix(massimo).map(\.via).sorted { $0.tipo < $1.tipo }
    }

    private static func tipo(_ parola: String) -> Int {
        switch parola.replacingOccurrences(of: "_link", with: "") {
        case "motorway", "trunk": 0
        case "primary", "secondary": 1
        case "tertiary": 2
        default: 3
        }
    }

    private typealias Punto = (east: Double, north: Double)

    /// I tratti di una via dentro il quadrato, con i capi portati sul bordo.
    private static func dentro(_ punti: [Punto], _ raggio: Double) -> [[Punto]] {
        var tratti: [[Punto]] = [], ora: [Punto] = []
        for (a, b) in zip(punti, punti.dropFirst()) {
            var da = 0.0, fino = 1.0
            let (x, y) = (b.east - a.east, b.north - a.north)
            for (p, q) in [(-x, a.east + raggio), (x, raggio - a.east), (-y, a.north + raggio), (y, raggio - a.north)] {
                if p == 0 { if q < 0 { fino = -1 } } else if p < 0 { da = max(da, q / p) } else { fino = min(fino, q / p) }
            }
            guard da < fino else { if ora.count > 1 { tratti.append(ora) }; ora = []; continue }
            if ora.isEmpty || da > 0 { if ora.count > 1 { tratti.append(ora) }; ora = [(a.east + x * da, a.north + y * da)] }
            ora.append((a.east + x * fino, a.north + y * fino))
            if fino < 1 { tratti.append(ora); ora = [] }
        }
        if ora.count > 1 { tratti.append(ora) }
        return tratti
    }

    /// Toglie i punti che spostano la linea meno di `scarto` metri.
    private static func snellita(_ punti: [Punto], _ scarto: Double) -> [Punto] {
        guard punti.count > 2, let a = punti.first, let b = punti.last else { return punti }
        let (x, y) = (b.east - a.east, b.north - a.north), lunga = hypot(x, y)
        var lontano = 0.0, dove = 0
        for i in 1..<(punti.count - 1) {
            let (u, v) = (punti[i].east - a.east, punti[i].north - a.north)
            let d = lunga < 0.01 ? hypot(u, v) : abs(u * y - v * x) / lunga
            if d > lontano { (lontano, dove) = (d, i) }
        }
        guard lontano > scarto else { return [a, b] }
        return snellita(Array(punti[...dove]), scarto) + snellita(Array(punti[dove...]), scarto).dropFirst()
    }
}
