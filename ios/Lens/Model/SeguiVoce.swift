import Foundation
import NaturalLanguage

/// Il testo sugli occhiali va dietro alla voce di chi lo legge. Il suono è quello del microfono degli occhiali (`GlassesEars`), le
/// parole le capisce il telefono da solo e non le tiene: qui serve solo a che punto si è (`Seguito`).
@MainActor
final class SeguiVoce {
    static let shared = SeguiVoce()

    private var numero: UInt32 = 0
    private var seguito: Seguito?
    private var ascolto: Task<Void, Never>?
    private var motore: SpeechChain?
    /// Il suono arrivato mentre il riconoscitore si prepara, a pezzi di 40 millesimi: al massimo cinque secondi.
    private var prima: [[Int16]] = []
    private var arrivo: (Int) -> Void = { _ in }
    /// Le parole arrivano a gruppi: agli occhiali si dice l'ultima, al massimo sette volte al secondo.
    private var dice: Task<Void, Never>?
    private var ultima = Date()

    /// Per tanto senza una parola del testo si smette: chi legge ha finito o è andato via.
    private static let smette = 180.0

    /// Quello che si sente è un testo letto ad alta voce: niente schede e niente Life Log.
    var segue: Bool { seguito != nil }

    func segui(_ numero: UInt32, _ byte: [UInt8], da: Int, arrivo: @escaping (Int) -> Void, problema: @escaping (String) -> Void) {
        if self.numero == numero, segue {
            self.arrivo = arrivo
            return spostato(numero, a: da)
        }
        basta()
        guard ListeningConsent.agreed() else {
            ListeningAsk.shared.ask()
            return problema(ListeningConsent.needed)
        }
        let parole = ScriptAligner.words(of: Array(byte.prefix(4000)))
        guard ScriptAligner.canFollow(parole) else { return problema("Questo testo non si può seguire a voce.") }
        (self.numero, self.arrivo, ultima) = (numero, arrivo, Date())
        seguito = Seguito(byte, lingua: "it-IT", da: da)
        let assaggio = String(decoding: byte.prefix(2000), as: UTF8.self)
        ascolto = Task { [weak self] in
            do {
                let lingua = await Self.lingua(assaggio)
                guard let self, self.numero == numero, self.segue, !Task.isCancelled else { return }
                if lingua != "it-IT" { self.seguito = Seguito(byte, lingua: lingua, da: self.seguito?.byte ?? da) }
                let motore = try await PhoneBrain.shared.ascolto(lingua)
                let eventi = try await motore.start(language: lingua, vocabulary: self.seguito?.nomi ?? [])
                guard !Task.isCancelled, self.numero == numero, self.segue else { return await motore.finish() }
                for pezzo in self.prima { motore.feed(pezzo) }
                (self.motore, self.prima) = (motore, [])
                for await evento in eventi {
                    if Task.isCancelled { break }
                    switch evento {
                    case .partial(let riga): self.capito(riga.text, sicuro: false)
                    case .final(let riga): self.capito(riga.text, sicuro: true)
                    case .failed(let perche): LinkJournal.note("teleprompter: \(perche.localizedDescription)")
                    }
                }
            } catch {
                guard let self, !Task.isCancelled, self.numero == numero else { return }
                LinkJournal.note("teleprompter: la voce non si può seguire: \(error.localizedDescription)")
                self.basta()
                problema(error.localizedDescription)
            }
        }
        Task { await PhoneMicrophone.shared.hold() }
        Sveglia.suona()
        LinkJournal.note("teleprompter: dietro alla voce, \(seguito?.parole ?? 0) parole")
    }

    /// La lingua in cui è scritto, se questo telefono la capisce; se no quella di sempre.
    private static func lingua(_ testo: String) async -> String {
        let sua = PhoneBrain.shared.setup.kept.language
        let indovina = NLLanguageRecognizer()
        indovina.processString(testo)
        guard let codice = indovina.dominantLanguage?.rawValue, !sua.hasPrefix(codice) else { return sua }
        let pronte = await OnPhoneSpeech.languages().filter { $0.state == .ready && $0.id.hasPrefix(codice + "-") }.map(\.id)
        let solita = ["en": "en-US", "es": "es-ES", "pt": "pt-BR", "fr": "fr-FR", "de": "de-DE"][codice]
        return pronte.first { $0 == solita } ?? pronte.first ?? sua
    }

    func spostato(_ numero: UInt32, a byte: Int) {
        guard self.numero == numero, segue else { return }
        ultima = Date()
        if seguito?.byte != byte { seguito?.vai(a: byte) }
    }

    func basta() {
        guard segue else { return }
        (seguito, prima) = (nil, [])
        ascolto?.cancel()
        dice?.cancel()
        (ascolto, dice) = (nil, nil)
        if let motore { Task { await motore.finish() } }
        motore = nil
        Task { await PhoneMicrophone.shared.hold() }
    }

    private func capito(_ testo: String, sicuro: Bool) {
        let ora = Date()
        guard seguito?.senti(testo, sicuro: sicuro, ora: ora.timeIntervalSinceReferenceDate) == true else {
            if ora.timeIntervalSince(ultima) > Self.smette { basta() }
            return
        }
        ultima = ora
        guard dice == nil else { return }
        dice = Task { [weak self] in
            self?.di()
            try? await Task.sleep(for: .milliseconds(140))
            guard !Task.isCancelled, let self else { return }
            self.dice = nil
            self.di()
        }
    }

    private func di() {
        guard let byte = seguito?.daDire() else { return }
        arrivo(byte)
    }

    // MARK: Il suono, da `GlassesEars`

    func senti(_ pezzo: [Int16]) {
        guard segue else { return }
        if let motore { return motore.feed(pezzo) }
        prima.append(pezzo)
        if prima.count > 125 { prima.removeFirst() }
    }

    func zitto(_ campioni: Int) { motore?.quiet(campioni) }
}
