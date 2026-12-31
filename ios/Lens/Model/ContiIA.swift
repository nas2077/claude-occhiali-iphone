import Foundation
import Observation

/// Le IA collegate e quale risponde: quello che si vede nella scheda IA.
@MainActor @Observable
final class ContiIA {
    static let shared = ContiIA()

    enum Stato: Equatable { case fuori, dentro(String), controllo }

    private(set) var quale: IA?
    private(set) var claude = Stato.controllo
    private(set) var chatgpt = Stato.fuori
    /// Quella che si sta collegando.
    private(set) var entra: IA?
    var problema: String?
    /// La pagina di Claude aperta sopra l'app.
    var pagina: Pagina?
    struct Pagina: Identifiable { let id: URL }

    @ObservationIgnored private var accesso: AccessoChatGPT?
    @ObservationIgnored private var guardato = Date.distantPast
    private var setup: PhoneSetup { PhoneBrain.shared.setup }
    private var finto: Bool {
        #if targetEnvironment(simulator)
        UserDefaults.standard.bool(forKey: "foto")
        #else
        false
        #endif
    }

    private init() {
        rileggi()
        if finto {
            claude = .dentro("Il tuo abbonamento")
            if let ia = UserDefaults.standard.string(forKey: "ia") { (quale, chatgpt) = (IA(rawValue: ia), ia == "chatgpt" ? .dentro("anas@esempio.it") : .fuori) }
        }
    }

    func stato(_ ia: IA) -> Stato { ia == .claude ? claude : chatgpt }
    func collegata(_ ia: IA) -> Bool { stato(ia) != .fuori && (ia == .claude ? setup.claudePronto : true) }
    var nome: String { quale?.nome ?? "l’IA" }

    private func rileggi() {
        quale = setup.quale
        chatgpt = setup.conto.tenuto.map { .dentro($0.email) } ?? .fuori
        if Porta.nelPacco() == nil { claude = .fuori }
    }

    /// Chiede al server di Claude se è dentro. Al massimo una volta al minuto.
    func guarda(subito: Bool = false) async {
        guard !finto, subito || Date().timeIntervalSince(guardato) > 60 else { return }
        guardato = Date()
        rileggi()
        guard let porta = Porta.nelPacco(), let url = porta.stato else { return }
        guard let (dati, risposta) = try? await URLSession.shared.data(for: URLRequest(url: url, timeoutInterval: 45)), (risposta as? HTTPURLResponse)?.statusCode == 200 else {
            // Senza risposta non si dice né sì né no: la chiave c'è.
            if claude == .controllo { claude = .dentro("") }
            return
        }
        claude = Self.leggi(String(decoding: dati, as: UTF8.self))
    }

    /// «login completo / Login method: Claude Max account / Email: …».
    nonisolated static func leggi(_ testo: String) -> Stato {
        guard testo.localizedCaseInsensitiveContains("login completo") else { return .fuori }
        let email = testo.split(separator: "\n").first { $0.hasPrefix("Email:") }.map { $0.dropFirst(6).trimmingCharacters(in: .whitespaces) }
        return .dentro(email ?? "")
    }

    /// Un tocco: se è collegata risponde lei da adesso, altrimenti si entra.
    func tocca(_ ia: IA) {
        problema = nil
        if collegata(ia) { scegli(ia) } else { collega(ia) }
    }

    func collega(_ ia: IA, nuovo: Bool = false) {
        guard entra == nil else { return }
        problema = nil
        switch ia {
        case .claude:
            guard let pagina = Porta.nelPacco()?.accesso.flatMap(URL.init) else { return problema = "Claude passa dal tuo server, e in questa copia dell’app non c’è il suo indirizzo." }
            self.pagina = Pagina(id: pagina)
        case .chatgpt:
            entra = .chatgpt
            let accesso = AccessoChatGPT()
            self.accesso = accesso
            Task {
                do {
                    try await accesso.entra(setup.conto, nuovo: nuovo)
                    scegli(.chatgpt)
                } catch is CancellationError {} catch { problema = error.localizedDescription }
                (entra, self.accesso) = (nil, nil)
                rileggi()
            }
        }
    }

    /// La pagina di Claude è stata chiusa: si guarda com'è finita.
    func chiusa() {
        claude = .controllo
        Task {
            await guarda(subito: true)
            if claude != .fuori { scegli(.claude) }
        }
    }

    func scegli(_ ia: IA) {
        guard !finto else { return quale = ia }
        setup.scegli(ia)
        cambiato()
    }

    func esciDaChatGPT() {
        Task {
            let detto = await setup.conto.esci()
            await setup.filo.dimentica()
            if quale == .chatgpt { setup.scegli(.claude) }
            cambiato()
            if !detto { problema = "Sei uscito da questo telefono, ma OpenAI non ha confermato. Puoi togliere «Occhiali» anche dalle impostazioni di ChatGPT." }
        }
    }

    func modello(_ nome: String) {
        setup.conto.usa(nome)
        if quale == .chatgpt { setup.scegli(.chatgpt, modello: nome) }
        cambiato()
    }

    private func cambiato() {
        rileggi()
        WakePhrase.shared.modeChanged()
        Task { await PhoneBrain.shared.mind.forget() }
        if quale == .claude { Sveglia.suona() }
    }
}

extension Porta {
    /// Dove chiedere se Claude è dentro: lo stesso posto della pagina per entrare.
    var stato: URL? {
        guard let accesso, let pagina = URLComponents(string: accesso), let stanza = pagina.path.split(separator: "/").last else { return nil }
        var parti = pagina
        parti.path = "/accesso"
        parti.queryItems = [URLQueryItem(name: "k", value: String(stanza))]
        return parti.url
    }
}

extension PhoneSetup {
    /// C'è l'indirizzo del suo Claude in questa copia dell'app.
    var claudePronto: Bool { Porta.nelPacco() != nil }
}
