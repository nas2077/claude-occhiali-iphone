import AuthenticationServices
import Foundation
import Network
import UIKit

/// Apre la pagina di OpenAI, aspetta che torni all'app e la chiude. Chi scrive la password la scrive a OpenAI, mai qui.
@MainActor
final class AccessoChatGPT: NSObject, ASWebAuthenticationPresentationContextProviding {
    private var sessione: ASWebAuthenticationSession?

    func entra(_ conto: ContoChatGPT, nuovo: Bool = false) async throws {
        let orecchio = Orecchio()
        let porta = try await orecchio.apri()
        defer { orecchio.chiudi() }
        let tentativo = await conto.comincia(porta: porta, nuovo: nuovo)
        let (esiti, dice) = AsyncStream.makeStream(of: Result<URL, any Error>.self)
        orecchio.sente = { dice.yield(.success($0)) }
        let sessione = ASWebAuthenticationSession(url: tentativo.pagina, callbackURLScheme: "lens") { @Sendable _, errore in
            // Il ritorno buono arriva dall'orecchio; qui interessa solo se Anas ha chiuso la pagina.
            if errore != nil { dice.yield(.failure(CancellationError())) }
        }
        sessione.presentationContextProvider = self
        self.sessione = sessione
        defer { self.sessione = nil }
        guard sessione.start() else { throw AIError(kind: .settings, message: "Non riesco ad aprire la pagina di ChatGPT. Riprova.") }
        for await esito in esiti {
            let url = try esito.get()
            // La pagina si chiude da sola tornando all'app; se non lo fa, la si chiude.
            Task { try? await Task.sleep(for: .seconds(1.2)); sessione.cancel() }
            return try await conto.finisci(tentativo, url)
        }
        throw CancellationError()
    }

    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        let scena = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first { $0.activationState == .foregroundActive }
        return scena?.keyWindow ?? ASPresentationAnchor()
    }
}

/// Ascolta solo dentro questo telefono (127.0.0.1) la risposta della pagina di OpenAI, e solo finché dura l'accesso.
private final class Orecchio: @unchecked Sendable {
    private let coda = DispatchQueue(label: "chatgpt.ritorno")
    private var ascolto: NWListener?
    var sente: (@Sendable (URL) -> Void)?

    /// La porta aperta: la solita, o un'altra se è presa.
    func apri() async throws -> UInt16 {
        for porta in [NWEndpoint.Port(rawValue: 1455)!, .any] {
            if let presa = try? await prova(porta) { return presa }
        }
        throw AIError(kind: .settings, message: "Il telefono non mi lascia aspettare la risposta di ChatGPT. Riprova.")
    }

    private func prova(_ porta: NWEndpoint.Port) async throws -> UInt16 {
        let modi = NWParameters.tcp
        modi.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: porta)
        modi.allowLocalEndpointReuse = true
        let ascolto = try NWListener(using: modi)
        ascolto.newConnectionHandler = { [weak self] in self?.rispondi($0) }
        self.ascolto = ascolto
        return try await withCheckedThrowingContinuation { (pronto: CheckedContinuation<UInt16, any Error>) in
            nonisolated(unsafe) var detto = false
            ascolto.stateUpdateHandler = { stato in
                guard !detto else { return }
                switch stato {
                case .ready:
                    detto = true
                    pronto.resume(returning: ascolto.port?.rawValue ?? porta.rawValue)
                case .failed(let errore), .waiting(let errore):
                    detto = true
                    ascolto.cancel()
                    pronto.resume(throwing: errore)
                default: break
                }
            }
            ascolto.start(queue: coda)
        }
    }

    func chiudi() {
        // Un attimo dopo, così la pagina fa in tempo a leggere la risposta.
        coda.asyncAfter(deadline: .now() + 2) { [ascolto] in ascolto?.cancel() }
    }

    private func rispondi(_ filo: NWConnection) {
        filo.start(queue: coda)
        leggi(filo, Data())
    }

    private func leggi(_ filo: NWConnection, _ finora: Data) {
        filo.receive(minimumIncompleteLength: 1, maximumLength: 16_384) { [weak self] pezzo, _, finito, errore in
            let tutto = finora + (pezzo ?? Data())
            guard let self, errore == nil, tutto.count < 65_536 else { return filo.cancel() }
            guard let riga = Self.prima(tutto) else { return finito ? filo.cancel() : self.leggi(filo, tutto) }
            let parti = riga.split(separator: " ")
            let url = parti.count > 1 && parti[0] == "GET" ? URL(string: "http://127.0.0.1" + parti[1]) : nil
            let buona = url?.path == "/auth/callback"
            let risposta = buona ? "HTTP/1.1 302 Found\r\nLocation: lens://chatgpt\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                : "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            filo.send(content: Data(risposta.utf8), completion: .contentProcessed { _ in filo.cancel() })
            if buona, let url { self.sente?(url) }
        }
    }

    /// La prima riga, quando è arrivata tutta l'intestazione.
    private static func prima(_ dati: Data) -> String? {
        guard dati.range(of: Data("\r\n\r\n".utf8)) != nil, let fine = dati.range(of: Data("\r\n".utf8)) else { return nil }
        return String(decoding: dati[dati.startIndex..<fine.lowerBound], as: UTF8.self)
    }
}
