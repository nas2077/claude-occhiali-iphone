import AVFoundation
import Observation

/// Le risposte lette ad alta voce, per chi ha le cuffie: gli occhiali non hanno un altoparlante. Spenta finché non la si accende.
@MainActor @Observable
final class LetturaVoce: NSObject, AVSpeechSynthesizerDelegate {
    static let shared = LetturaVoce()

    var accesa = UserDefaults.standard.bool(forKey: "leggiRisposte") {
        didSet {
            UserDefaults.standard.set(accesa, forKey: "leggiRisposte")
            if !accesa { zitta() }
        }
    }
    @ObservationIgnored private lazy var voce: AVSpeechSynthesizer = {
        let una = AVSpeechSynthesizer()
        una.delegate = self
        return una
    }()

    func leggi(_ testo: String) {
        guard accesa, !testo.isEmpty else { return }
        voce.stopSpeaking(at: .immediate)
        // La musica si abbassa mentre parla, poi torna com'era.
        let audio = AVAudioSession.sharedInstance()
        try? audio.setCategory(.playback, mode: .voicePrompt, options: [.duckOthers, .interruptSpokenAudioAndMixWithOthers])
        try? audio.setActive(true)
        let frase = AVSpeechUtterance(string: testo)
        frase.voice = Self.italiana
        voce.speak(frase)
    }

    func zitta() { voce.stopSpeaking(at: .immediate) }

    /// La voce italiana migliore fra quelle scaricate sul telefono.
    private static var italiana: AVSpeechSynthesisVoice? {
        let italiane: [AVSpeechSynthesisVoice] = AVSpeechSynthesisVoice.speechVoices().filter { $0.language == "it-IT" }
        let migliore = italiane.max { (una, altra) -> Bool in una.quality.rawValue < altra.quality.rawValue }
        return migliore ?? AVSpeechSynthesisVoice(language: "it-IT")
    }

    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        Task { @MainActor in self.finita() }
    }

    private func finita() {
        guard !voce.isSpeaking else { return }
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }
}
