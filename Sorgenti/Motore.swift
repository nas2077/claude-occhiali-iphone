import Foundation

/// WebSocket verso il relay: dall'altra parte c'è Claude Code ufficiale sul server (abbonamento di Anas, connettori di claude.ai).
final class Motore: NSObject, URLSessionWebSocketDelegate {
    var arriva: ((([String: Any])) -> Void)?
    var stato: ((Bool) -> Void)?
    private var task: URLSessionWebSocketTask?
    private var sessione: URLSession!
    private var tentativo = 0
    private var aperto = false
    private var battito: Timer?

    private var url: URL? {
        let info = Bundle.main.infoDictionary ?? [:]
        let relay = (info["Relay"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? "wss://g2r-relay.bail.workers.dev"
        let stanza = UserDefaults.standard.string(forKey: "stanza").flatMap { $0.isEmpty ? nil : $0 } ?? (info["Stanza"] as? String ?? "")
        return stanza.isEmpty ? nil : URL(string: "\(relay)/s/\(stanza)?r=occhiali")
    }

    override init() {
        super.init()
        let c = URLSessionConfiguration.default
        c.waitsForConnectivity = true
        c.timeoutIntervalForRequest = 30
        sessione = URLSession(configuration: c, delegate: self, delegateQueue: .main)
    }

    func collega() {
        if task != nil && aperto { return }
        guard let url else { return }
        task?.cancel(with: .goingAway, reason: nil)
        let t = sessione.webSocketTask(with: url)
        task = t
        t.resume()
        ricevi(t)
    }

    func ciao() { manda(["t": "ciao", "mic": true]) }

    func manda(_ m: [String: Any]) {
        guard let task, let d = try? JSONSerialization.data(withJSONObject: m), let s = String(data: d, encoding: .utf8) else { return }
        task.send(.string(s)) { _ in }
    }

    private func ricevi(_ t: URLSessionWebSocketTask) {
        t.receive { [weak self] r in
            guard let self, t === self.task else { return }
            switch r {
            case .success(let msg):
                var dati: Data?
                switch msg { case .string(let s): dati = s.data(using: .utf8); case .data(let d): dati = d; @unknown default: break }
                if let dati, let m = try? JSONSerialization.jsonObject(with: dati) as? [String: Any] {
                    DispatchQueue.main.async { self.arriva?(m) }
                }
                self.ricevi(t)
            case .failure: self.caduto()
            }
        }
    }

    func urlSession(_ s: URLSession, webSocketTask: URLSessionWebSocketTask, didOpenWithProtocol p: String?) {
        guard webSocketTask === task else { return }
        aperto = true; tentativo = 0; stato?(true); ciao()
        battito?.invalidate()
        battito = Timer.scheduledTimer(withTimeInterval: 20, repeats: true) { [weak self] _ in self?.task?.sendPing { e in if e != nil { DispatchQueue.main.async { self?.caduto() } } } }
    }
    func urlSession(_ s: URLSession, webSocketTask: URLSessionWebSocketTask, didCloseWith c: URLSessionWebSocketTask.CloseCode, reason: Data?) {
        if webSocketTask === task { caduto() }
    }

    private func caduto() {
        guard task != nil else { return }
        aperto = false; stato?(false); battito?.invalidate()
        task?.cancel(); task = nil
        tentativo += 1
        let attesa = min(10.0, 0.5 * Double(tentativo))
        DispatchQueue.main.asyncAfter(deadline: .now() + attesa) { [weak self] in self?.collega() }
    }
}
