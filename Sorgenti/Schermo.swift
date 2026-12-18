import UserNotifications

/// Le lenti degli occhiali: il firmware RayNeo legge le notifiche dell'iPhone (ANCS) e le mostra da solo,
/// sopra qualunque schermata. Ogni risposta di Claude diventa una notifica (divisa in pagine se lunga).
final class Schermo: NSObject, UNUserNotificationCenterDelegate {
    private let centro = UNUserNotificationCenter.current()
    private var coda: [String] = []
    private var invio: DispatchWorkItem?

    func avvia() {
        centro.delegate = self
        centro.requestAuthorization(options: [.alert, .sound]) { _, _ in }
    }

    /// Anche con l'app in primo piano la notifica va nel Centro notifiche, così arriva agli occhiali.
    func userNotificationCenter(_ c: UNUserNotificationCenter, willPresent n: UNNotification,
                                withCompletionHandler fatto: @escaping (UNNotificationPresentationOptions) -> Void) {
        fatto([.banner, .list])
    }

    func mostra(_ testo: String, titolo: String = "Claude") {
        let pulito = Self.pulisci(testo)
        guard !pulito.isEmpty else { return }
        invio?.cancel(); coda = Self.pagine(pulito)
        centro.removeAllDeliveredNotifications()
        prossima(titolo, totale: coda.count, n: 1)
    }

    private func prossima(_ titolo: String, totale: Int, n: Int) {
        guard !coda.isEmpty else { return }
        let c = UNMutableNotificationContent()
        c.title = totale > 1 ? "\(titolo) \(n)/\(totale)" : titolo
        c.body = coda.removeFirst()
        c.threadIdentifier = "claude"
        centro.add(UNNotificationRequest(identifier: "claude-\(n)-\(UUID().uuidString)", content: c, trigger: nil))
        guard !coda.isEmpty else { return }
        // il tempo per leggere: circa 15 caratteri al secondo, almeno 4 secondi
        let attesa = max(4.0, Double(c.body.count) / 15.0)
        let w = DispatchWorkItem { [weak self] in self?.prossima(titolo, totale: totale, n: n + 1) }
        invio = w
        DispatchQueue.main.asyncAfter(deadline: .now() + attesa, execute: w)
    }

    func ferma() { invio?.cancel(); coda = [] }

    static func pulisci(_ s: String) -> String {
        var t = s
        for (a, b) in [("**", ""), ("__", ""), ("`", ""), ("### ", ""), ("## ", ""), ("# ", ""), ("\n- ", "\n• "), ("\n* ", "\n• ")] {
            t = t.replacingOccurrences(of: a, with: b)
        }
        t = t.replacingOccurrences(of: #"\[([^\]]+)\]\([^)]+\)"#, with: "$1", options: .regularExpression)
        t = t.replacingOccurrences(of: #"\n{3,}"#, with: "\n\n", options: .regularExpression)
        return t.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Pagine di circa 220 caratteri, tagliate a fine frase o almeno a fine parola.
    static func pagine(_ s: String, lunga: Int = 220) -> [String] {
        var resto = Substring(s), fuori: [String] = []
        while resto.count > lunga {
            let pezzo = resto.prefix(lunga)
            var taglio = pezzo.endIndex
            if let i = pezzo.lastIndex(where: { ".!?\n".contains($0) }), pezzo.distance(from: pezzo.startIndex, to: i) > lunga / 2 {
                taglio = pezzo.index(after: i)
            } else if let i = pezzo.lastIndex(of: " ") { taglio = i }
            fuori.append(String(resto[..<taglio]).trimmingCharacters(in: .whitespacesAndNewlines))
            resto = resto[taglio...]
        }
        let ultimo = resto.trimmingCharacters(in: .whitespacesAndNewlines)
        if !ultimo.isEmpty { fuori.append(ultimo) }
        return fuori.filter { !$0.isEmpty }
    }
}
