import AVFoundation

/// Legge la risposta mentre arriva: ogni frase finita parte subito, senza aspettare la fine.
final class Voce: NSObject {
    private let sintesi = AVSpeechSynthesizer()
    private var detto = 0
    private lazy var timbro: AVSpeechSynthesisVoice? = {
        let it = AVSpeechSynthesisVoice.speechVoices().filter { $0.language.hasPrefix("it") }
        return it.max { $0.quality.rawValue < $1.quality.rawValue } ?? AVSpeechSynthesisVoice(language: "it-IT")
    }()

    func nuova() { zitto(); detto = 0 }
    func zitto() { if sintesi.isSpeaking { sintesi.stopSpeaking(at: .immediate) } }

    func segui(_ testo: String, fine: Bool) {
        let t = Array(testo)
        guard t.count > detto else { return }
        var fino = detto
        if fine { fino = t.count } else {
            for i in stride(from: t.count - 1, through: detto, by: -1) where ".!?;:\n".contains(t[i]) { fino = i + 1; break }
        }
        guard fino > detto else { return }
        let pezzo = String(t[detto..<fino]).trimmingCharacters(in: .whitespacesAndNewlines)
        detto = fino
        guard !pezzo.isEmpty else { return }
        Audio.prepara()
        let u = AVSpeechUtterance(string: pezzo)
        u.voice = timbro
        u.rate = AVSpeechUtteranceDefaultSpeechRate * 1.08
        sintesi.speak(u)
    }
}

/// Una sola sessione audio: microfono e voce passano dagli occhiali (cuffia Bluetooth) quando sono collegati.
enum Audio {
    static func prepara() {
        let s = AVAudioSession.sharedInstance()
        try? s.setCategory(.playAndRecord, mode: .default, options: [.allowBluetooth, .allowBluetoothA2DP, .duckOthers])
        try? s.setActive(true)
        if let bt = s.availableInputs?.first(where: { [.bluetoothHFP, .bluetoothLE].contains($0.portType) }) { try? s.setPreferredInput(bt) }
    }
}
