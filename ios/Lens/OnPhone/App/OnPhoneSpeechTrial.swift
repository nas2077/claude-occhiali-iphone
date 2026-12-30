import SwiftUI
import UIKit

/// The screen of `SpeechTrial`, from Maintenance. The sound comes from `GlassesEars`, which only has any while the
/// glasses listen: this screen says so when they do not.
struct OnPhoneSpeechTrial: View {
    @Environment(GlassesLink.self) private var link
    @State private var minutes = 30
    @State private var language = "en-US"
    @State private var languages: [OnPhoneSpeech.Language]?
    @State private var problem: String?
    @State private var working = false
    /// Counted up to look at the trial again: it does not tell of its changes.
    @State private var looked = 0

    var body: some View {
        let trial = SpeechTrial.shared
        let _ = looked
        let state = languages?.first { $0.id == language }?.state
        Form {
            Section {
                Text("Questo iPhone riesce a trasformare da solo in testo quello che sentono gli occhiali, anche da bloccato? Qui lo scopri.")
                step(1, "Indossa gli occhiali, collegati, con l'ascolto attivo.")
                step(2, "Premi Inizia. Se iOS chiede del riconoscimento vocale, consentilo.")
                step(3, "Blocca il telefono, mettilo in tasca e fai la tua giornata dove la gente parla. Lascia l'app aperta: non chiuderla scorrendola via.")
                step(4, "Torna qui quando il tempo è finito e leggi il risultato.")
            } footer: {
                Text("Si tengono solo conteggi e tempi, mai quello che è stato detto. Per questa prova nessun audio esce dal telefono. Intanto il tuo computer continua ad ascoltare come al solito.")
            }
            Section {
                if let languages, !languages.isEmpty {
                    if trial.running {
                        LabeledContent("In corso", value: "minuto \((trial.latest?.minutes.count).map { max($0, 1) } ?? 1) di \(trial.latest?.asked ?? minutes)")
                        if let missing { Text(missing).font(.footnote).foregroundStyle(.orange) }
                        Button("Finisci ora", role: .destructive) { trial.stop(); looked += 1 }
                    } else {
                        Picker("Durata", selection: $minutes) {
                            ForEach([5, 30, 180], id: \.self) { Text($0 < 60 ? "\($0) minuti" : "\($0 / 60) ore").tag($0) }
                        }
                        Picker("Lingua", selection: $language) {
                            ForEach(languages, id: \.id) { Text(name($0.id) + ($0.state == .ready ? "" : " (non ancora sul telefono)")).tag($0.id) }
                        }
                        if state == .needsDownload {
                            Button("Scarica questa lingua da Apple") { run { try await OnPhoneSpeech.download(language) } }.disabled(working)
                        } else {
                            Button("Inizia") { run { try await start() } }.disabled(working || state == nil || missing != nil)
                            if let missing { Text(missing).font(.footnote).foregroundStyle(.orange) }
                        }
                    }
                } else if languages != nil {
                    Text("Serve iOS 26 o successivo.")
                } else {
                    ProgressView()
                }
                if working { ProgressView() }
                if let problem { Text(problem).foregroundStyle(.red) }
            }
            if let result = trial.latest {
                Section {
                    Text(result.plain)
                    Text(result.text).font(.footnote.monospaced()).textSelection(.enabled)
                } header: {
                    Text("Risultato del \(result.began.formatted(Date.FormatStyle(date: .abbreviated, time: .shortened, locale: Locale(identifier: "it_IT"))))")
                } footer: {
                    Text("Lo stesso è nel registro del telefono. Nell'ultima riga, L è un minuto passato per lo più col telefono bloccato, b uno con un'altra app o la schermata Home in primo piano, e z uno in cui iOS non ha lasciato girare l'app. Il telefono conta come bloccato anche quando si blocca da solo dopo che lo schermo si spegne. Il Centro di Controllo sopra l'app non conta niente. La voce viene distinta dagli altri suoni dal classificatore di Apple su questo telefono. Un vuoto nell'audio può anche essere una stanza silenziosa: gli occhiali non mandano niente mentre nessuno parla. Un telefono senza codice non conta mai come bloccato.")
                }
            }
        }
        .onBackdrop()
        .navigationTitle("Prova del parlato")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            languages = await OnPhoneSpeech.languages()
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(2))
                looked += 1
            }
        }
    }

    private func step(_ number: Int, _ words: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text("\(number)").font(Theme.readout(.body)).foregroundStyle(Theme.signal)
            Text(words)
        }
        .accessibilityElement(children: .combine)
    }

    private func name(_ id: String) -> String { Locale.current.localizedString(forIdentifier: id) ?? id }

    /// Why no sound would come from the glasses now.
    private var missing: String? {
        if !link.connected { return "Gli occhiali non sono collegati." }
        if ListeningPause.shared.isPaused { return "L'ascolto è in pausa. Riprendilo nella scheda Registra." }
        if !ProactiveCards.shared.on { return "L'ascolto è spento. Attiva \u{201C}Ascolta tutto il giorno\u{201D} nella scheda Registra." }
        return nil
    }

    private func start() async throws {
        TrialPlace.shared.watch()
        try await SpeechTrial.shared.start(minutes: minutes, language: language, vocabulary: [WakePhrase.shared.phrase]) { LinkJournal.note($0) }
        TrialPlace.shared.follow()
    }

    private func run(_ work: @escaping @MainActor () async throws -> Void) {
        working = true
        problem = nil
        Task {
            do { try await work() } catch { problem = error.localizedDescription }
            languages = await OnPhoneSpeech.languages()
            working = false
        }
    }
}

/// Tells the trial when Lens leaves the screen and when the phone locks. A phone without a passcode never says it is locked.
@MainActor
private final class TrialPlace {
    static let shared = TrialPlace()
    private var watching: [any NSObjectProtocol] = []
    private var following: Task<Void, Never>?

    func watch() {
        tell()
        guard watching.isEmpty else { return }
        for name in [UIApplication.didEnterBackgroundNotification, UIApplication.willEnterForegroundNotification,
                     UIApplication.protectedDataWillBecomeUnavailableNotification, UIApplication.protectedDataDidBecomeAvailableNotification] {
            watching.append(NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in
                // A moment later: during the notice itself the phone still says what it was before.
                Task { @MainActor in TrialPlace.shared.tell() }
            })
        }
    }

    /// Looks for itself as well, whenever iOS lets Lens run: a notice may come while Lens is asleep.
    func follow() {
        following?.cancel()
        following = Task {
            while SpeechTrial.shared.running, !Task.isCancelled {
                tell()
                SpeechTrial.shared.endIfOver()
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }

    private func tell() {
        SpeechTrial.shared.place(background: UIApplication.shared.applicationState == .background,
                                 locked: !UIApplication.shared.isProtectedDataAvailable)
    }
}
