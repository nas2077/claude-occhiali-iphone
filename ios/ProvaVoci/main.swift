import AVFoundation
import Foundation
import Speech

// Le voci di `tools/prova-voci` attraverso la strada vera del telefono: il taglio delle frasi di `LiveMicrophone`, il riconoscitore di
// Apple in italiano, la regola di «Hey Claude». Per ogni file una riga: file, modello, quello che si è capito col doppio clic, la
// domanda trovata parlando soltanto, quante frasi ne ha tagliate, i secondi che ci ha messo.
//
// `ProvaVoci <cartella dei wav> <uscita.tsv>`

enum Crumbs { static func mark(_ text: String) {} }
enum GlassesAudio {
    static let frameSamples = 320
    static let ownNo: UInt8 = 0, ownYes: UInt8 = 1, ownUnknown: UInt8 = 2
    static func ownQuery(_ own: [UInt8]) -> String? { nil }
}

func suono(_ file: Data) -> [Int16] {
    guard let at = file.range(of: Data("data".utf8)) else { return [] }
    return file[(at.upperBound + 4)...].withUnsafeBytes { raw in (0..<(raw.count / 2)).map { raw.loadUnaligned(fromByteOffset: $0 * 2, as: Int16.self) } }
}

/// Le frasi come le taglia il telefono. `domanda`: due clic, una sola; se no si ascolta sempre.
func tagliate(_ pcm: [Int16], domanda: Bool) -> [[Int16]] {
    let microfono = LiveMicrophone()
    microfono.capture(true)
    var frasi: [[Int16]] = [], passati = 0
    for at in stride(from: 0, to: pcm.count - 640, by: 640) {
        let pezzo = Array(pcm[at..<(at + 640)])
        // Dove il cancello degli occhiali ha lasciato andare il suono non arriva niente: è silenzio detto, non suono.
        if pezzo.allSatisfy({ $0 == 0 }) { microfono.quiet(640) } else { microfono.add(pezzo) }
        passati += 40
        guard passati % 120 == 0 else { continue }
        let ora = microfono.moment
        if ora.spoke, domanda ? ora.quiet >= 1.6 : ora.endsSentence {
            frasi.append(suono(microfono.wav(clear: true)))
            if domanda { return frasi }
        }
    }
    if microfono.moment.spoke { frasi.append(suono(microfono.wav(clear: true))) }
    return frasi
}

@available(macOS 26, *)
func prova() async throws {
    let dove = CommandLine.arguments[1], uscita = CommandLine.arguments[2]
    let nomi = try FileManager.default.contentsOfDirectory(atPath: dove).filter { $0.hasSuffix(".wav") }.sorted()
    var righe = ""
    for modello in AppleRecogniser.Model.allCases {
        guard let locale = await modello.locale(for: "it-IT") else { print("\(modello): niente italiano qui"); continue }
        if !(await modello.has(locale)) {
            print("\(modello): scarico l'italiano")
            try await AppleRecogniser.makeRoom(for: locale)
            do { try await AssetInventory.assetInstallationRequest(supporting: [modello.module(locale).module])?.downloadAndInstall() } catch { print("non si scarica: \(error)"); continue }
        }
        let chi = AppleRecogniser(model: modello)
        func capisci(_ frase: [Int16]) async -> String {
            do { return try await OnPhoneSpeech.hear(HeardSentence(number: 1, samples: frase, began: Date()), by: chi, language: "it-IT", vocabulary: ["Hey Claude"]).text } catch { return "ERRORE \(error)" }
        }
        for nome in nomi {
            let pcm = suono(try Data(contentsOf: URL(fileURLWithPath: "\(dove)/\(nome)"))), da = Date()
            var clic = ""
            for frase in tagliate(pcm, domanda: true) { clic = await capisci(frase) }
            let speso = Date().timeIntervalSince(da)
            var voce = "", sentite: [String] = [], attesa: WakeWords.Waiting?
            for frase in tagliate(pcm, domanda: false) {
                let testo = await capisci(frase)
                sentite.append(testo)
                let chiamato = WakeWords.wake(testo, waiting: attesa)
                attesa = chiamato.waiting
                if !chiamato.question.isEmpty, voce.isEmpty { voce = chiamato.question }
            }
            righe += [nome, "\(modello)", clic, voce, sentite.joined(separator: " | "), String(format: "%.2f", speso)].joined(separator: "\t") + "\n"
            try righe.write(toFile: uscita, atomically: true, encoding: .utf8)
        }
        print("\(modello): \(nomi.count) file")
    }
}

if #available(macOS 26, *) { try await prova() }
