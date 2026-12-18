import AVFoundation
import Speech

/// Trascrive la voce in italiano (sul telefono quando può) e chiude da sola dopo una pausa.
final class Orecchio {
    var parziale: ((String) -> Void)?
    var finito: ((String) -> Void)?
    private(set) var attivo = false
    private let motore = AVAudioEngine()
    private let riconoscitore = SFSpeechRecognizer(locale: Locale(identifier: "it-IT"))
    private var richiesta: SFSpeechAudioBufferRecognitionRequest?
    private var compito: SFSpeechRecognitionTask?
    private var silenzio: Timer?
    private var ultimo = ""

    func inizia() {
        SFSpeechRecognizer.requestAuthorization { stato in
            AVAudioApplication.requestRecordPermission { ok in
                DispatchQueue.main.async { if stato == .authorized && ok { self.parti() } else { self.finito?("") } }
            }
        }
    }

    private func parti() {
        ferma()
        Audio.prepara()
        let r = SFSpeechAudioBufferRecognitionRequest()
        r.shouldReportPartialResults = true
        r.taskHint = .dictation
        if riconoscitore?.supportsOnDeviceRecognition == true { r.requiresOnDeviceRecognition = true }
        r.addsPunctuation = true
        richiesta = r; ultimo = ""
        let ingresso = motore.inputNode
        let formato = ingresso.outputFormat(forBus: 0)
        ingresso.removeTap(onBus: 0)
        ingresso.installTap(onBus: 0, bufferSize: 1024, format: formato) { b, _ in r.append(b) }
        motore.prepare()
        do { try motore.start() } catch { finito?(""); return }
        attivo = true
        attendi(6)   // se non dice niente entro 6 s si chiude
        compito = riconoscitore?.recognitionTask(with: r) { [weak self] ris, err in
            guard let self else { return }
            if let ris {
                let t = ris.bestTranscription.formattedString
                DispatchQueue.main.async {
                    if t != self.ultimo { self.ultimo = t; self.parziale?(t); self.attendi(1.1) }
                    if ris.isFinal { self.consegna() }
                }
            } else if err != nil { DispatchQueue.main.async { self.consegna() } }
        }
    }

    private func attendi(_ s: Double) {
        silenzio?.invalidate()
        silenzio = Timer.scheduledTimer(withTimeInterval: s, repeats: false) { [weak self] _ in self?.chiudi() }
    }

    func chiudi() { guard attivo else { return }; richiesta?.endAudio(); DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { self.consegna() } }

    private func consegna() {
        guard attivo else { return }
        let t = ultimo
        ferma()
        finito?(t)
    }

    private func ferma() {
        attivo = false
        silenzio?.invalidate()
        if motore.isRunning { motore.stop() }
        motore.inputNode.removeTap(onBus: 0)
        compito?.cancel(); compito = nil; richiesta = nil
    }
}
