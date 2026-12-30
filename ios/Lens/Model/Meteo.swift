import Foundation

/// Il tempo da Open-Meteo: gratis, senza chiave né account. Quello di Apple vuole l'abbonamento da sviluppatore.
/// La posizione parte arrotondata a circa un chilometro.
struct Meteo: Decodable, Sendable {
    struct Adesso: Decodable, Sendable { let time: Double; let temperature_2m: Double; let weather_code: Int; let is_day: Int }
    struct Giorno: Decodable, Sendable { let temperature_2m_max: [Double?]; let temperature_2m_min: [Double?]; let sunset: [Double?] }
    struct Quarti: Decodable, Sendable { let time: [Double]; let precipitation: [Double?] }
    let current: Adesso
    let daily: Giorno
    let minutely_15: Quarti

    static func chiedi(latitudine: Double, longitudine: Double) async throws -> Meteo {
        var parti = URLComponents(string: "https://api.open-meteo.com/v1/forecast")!
        parti.queryItems = [
            "latitude": String(format: "%.2f", latitudine), "longitude": String(format: "%.2f", longitudine),
            "current": "temperature_2m,weather_code,is_day", "daily": "temperature_2m_max,temperature_2m_min,sunset",
            "minutely_15": "precipitation", "forecast_minutely_15": "6", "forecast_days": "1", "timeformat": "unixtime", "timezone": "auto",
        ].map { URLQueryItem(name: $0.key, value: $0.value) }
        let (dati, risposta) = try await URLSession.shared.data(for: URLRequest(url: parti.url!, timeoutInterval: 20))
        guard (risposta as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
        return try JSONDecoder().decode(Meteo.self, from: dati)
    }

    /// Le parole che gli occhiali conoscono: da qui scelgono il disegno e le dicono in italiano.
    var cielo: String {
        switch current.weather_code {
        case 0: "Clear"
        case 1: "Mostly Clear"
        case 2: "Partly Cloudy"
        case 3: "Overcast"
        case 45, 48: "Foggy"
        case 51...57: "Drizzle"
        case 65, 82: "Heavy Rain"
        case 66, 67: "Freezing Rain"
        case 61...64: "Rain"
        case 71...77, 85, 86: "Snow"
        case 80, 81: "Showers"
        case 95...99: "Thunderstorms"
        default: "Cloudy"
        }
    }

    var simbolo: String {
        let giorno = current.is_day == 1
        return switch current.weather_code {
        case 0, 1: giorno ? "sun.max" : "moon.stars"
        case 2: giorno ? "cloud.sun" : "cloud.moon"
        case 45, 48: "cloud.fog"
        case 51...57: "cloud.drizzle"
        case 61...67, 80...82: "cloud.rain"
        case 71...77, 85, 86: "cloud.snow"
        case 95...99: "cloud.bolt.rain"
        default: "cloud"
        }
    }

    /// Millimetri l'ora che cadono in un certo momento.
    private func pioggia(_ quando: Double) -> Double {
        guard let i = minutely_15.time.lastIndex(where: { $0 <= quando }), minutely_15.precipitation.indices.contains(i), quando < minutely_15.time[i] + 900 else { return 0 }
        return (minutely_15.precipitation[i] ?? 0) * 4
    }

    /// L'ora che viene a passi di cinque minuti, da 0 (asciutto) a 9 (10 mm l'ora o più).
    func barre(da ora: Date) -> String {
        (0..<12).map { passo in
            let forte = pioggia(ora.timeIntervalSince1970 + Double(passo) * 300 + 150)
            return forte < 0.1 ? "0" : String(min(9, max(1, Int((forte / 10).squareRoot() * 9))))
        }.joined()
    }

    /// Quando comincia a piovere e quando smette, dentro l'ora che viene.
    func piove(da ora: Date) -> (inizio: Date?, fine: Date?) {
        let passi = Array(barre(da: ora))
        guard let primo = passi.firstIndex(where: { $0 != "0" }) else { return (nil, nil) }
        let dopo = passi[primo...].firstIndex(of: "0")
        return (ora.addingTimeInterval(Double(primo) * 300), dopo.map { ora.addingTimeInterval(Double($0) * 300) })
    }
}
