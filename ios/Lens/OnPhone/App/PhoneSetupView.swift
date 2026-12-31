import SwiftUI
import Translation

/// Everything there is to set for Lens on this phone alone: leave to turn speech into text, cards and the languages. Who answers is chosen in the IA tab.
struct PhoneSetupView: View {
    @Environment(\.scenePhase) private var scene
    @State private var kept = PhoneBrain.shared.setup.kept
    @State private var speech = PhoneBrain.speechAllowed
    @State private var languages: [OnPhoneSpeech.Language]?
    @State private var problem: String?
    @State private var working = false

    private var setup: PhoneSetup { PhoneBrain.shared.setup }

    var body: some View {
        Modulo {
            speechSection
            if kept.account { cardsSection }
            languagesSection
        }
        .onBackdrop()
        .navigationTitle("Lingue e voce")
        .navigationBarTitleDisplayMode(.inline)
        .task { languages = await OnPhoneSpeech.languages() }
        .onChange(of: scene) { _, now in if now == .active { speech = PhoneBrain.speechAllowed } }
    }

    private func save() {
        setup.kept = kept
        WakePhrase.shared.modeChanged()
        Task { await PhoneBrain.shared.mind.forget() }
    }

    // MARK: Speech

    @ViewBuilder
    private var speechSection: some View {
        Section {
            switch speech {
            case .authorized: Label("L'app può trasformare il parlato in testo", systemImage: "checkmark.circle").foregroundStyle(Theme.signal)
            case .notDetermined:
                Button("Consenti il riconoscimento vocale") {
                    Task {
                        await PhoneBrain.askForSpeech()
                        speech = PhoneBrain.speechAllowed
                        _ = await RemindersBridge.shared.allowed()
                    }
                }
            default: Text("Il riconoscimento vocale è spento per l'app. Consentilo nelle Impostazioni del telefono > Privacy e sicurezza > Riconoscimento vocale.").foregroundStyle(Theme.alarm)
            }
            if let languages {
                RigaScelta(titolo: "Tu parli", scelta: $kept.language, voci: languages.filter { $0.id.hasPrefix("it-") || $0.id.hasPrefix("en-") || $0.id == kept.language }
                    .map { ($0.id, Locale.current.localizedString(forIdentifier: $0.id) ?? $0.id, nil) })
                .onChange(of: kept.language) { save() }
                if languages.first(where: { $0.id == kept.language })?.state == .needsDownload { get(kept.language) }
            }
            if let problem { Text(problem).foregroundStyle(Theme.alarm) }
        } header: {
            Text("Parlato in testo")
        } footer: {
            Text("L'audio degli occhiali diventa testo su questo iPhone e non viene conservato. Il testo resta qui solo se accendi Giornata o premi Trascrivi. iOS chiede una volta se l'app può farlo, e poi se può aggiungere a Promemoria quello che vuoi ricordare. Il microfono dell'iPhone non si usa.")
        }
    }

    private func get(_ language: String) -> some View {
        Button(working ? "Scarico da Apple" : "Scarica da Apple: \(Locale(identifier: "it_IT").localizedString(forIdentifier: language) ?? language)") {
            working = true
            problem = nil
            Task {
                do { try await OnPhoneSpeech.download(language) } catch { problem = error.localizedDescription }
                languages = await OnPhoneSpeech.languages()
                working = false
            }
        }
        .disabled(working)
    }

    // MARK: Cards

    private var cardsSection: some View {
        Section {
            Toggle("Schede che compaiono da sole", isOn: $kept.cards).onChange(of: kept.cards) { save() }
        } footer: {
            Text("Se è spento, si manda solo quello che dici dopo \u{201C}\(WakePhrase.shared.phrase)\u{201D}. Se è acceso, ogni frase sentita vicino a te va a \(setup.name), tutto il giorno, e consuma il tuo abbonamento.")
        }
    }

    // MARK: Languages

    @ViewBuilder
    private var languagesSection: some View {
        Section {
            ForEach(PhoneMind.tongues.keys.filter { $0 != "it" }.sorted { PhoneMind.name($0) < PhoneMind.name($1) }, id: \.self) { code in
                TongueRow(code: code, speech: languages?.first { $0.id == PhoneMind.tongues[code] }?.state, listed: languages != nil, account: setup.usesAccount) {
                    languages = await OnPhoneSpeech.languages()
                }
            }
        } header: {
            Text("Traduzione")
        } footer: {
            Text("Ogni lingua ha bisogno di due cose su questo telefono: trasformare il parlato in testo, e tradurlo. Vengono entrambe da Apple. Quello che Apple non sa tradurre lo traduce la tua IA. Scegli la lingua in App, Traduci.")
        }
    }
}

/// One language: what is there of it, and getting what is not.
private struct TongueRow: View {
    let code: String
    let speech: OnPhoneSpeech.State?
    let listed: Bool
    let account: Bool
    let changed: () async -> Void
    @State private var words: PhoneTranslation.State?
    @State private var working = false
    @State private var problem: String?
    /// Counted up to have Apple's sheet come up.
    @State private var fetching = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(PhoneMind.name(code))
            Text(line).font(.footnote).foregroundStyle(Theme.dim)
            if speech == .needsDownload {
                Button(working ? "Scarico da Apple" : "Scarica il parlato da Apple") { getSpeech() }.disabled(working).buttonStyle(.borderless)
            }
            if words == .needsDownload {
                Button("Scarica la traduzione da Apple") { fetching += 1 }.buttonStyle(.borderless)
            }
            if let problem { Text(problem).font(.footnote).foregroundStyle(Theme.alarm) }
        }
        .task { await look() }
        .background { if #available(iOS 26, *) { Fetch(code: code, times: fetching) { await look() } } }
    }

    private var line: String {
        let hears = switch speech {
        case .ready: "Parlato: pronto."
        case .needsDownload: "Parlato: non ancora sul telefono."
        case nil: listed ? "Parlato: questo telefono non ci riesce." : "Controllo"
        }
        let says = switch words {
        case .ready: " Traduzione: di Apple, su questo telefono."
        case .needsDownload: account ? " Traduzione: la tua IA, finché non scarichi quella di Apple." : " Traduzione: non ancora sul telefono."
        case .some(.none): account ? " Traduzione: la tua IA." : " Traduzione: collega un’IA."
        case nil: ""
        }
        return hears + says
    }

    private func look() async { words = await PhoneTranslation().state(from: code, to: "it") }

    private func getSpeech() {
        guard let id = PhoneMind.tongues[code] else { return }
        working = true
        problem = nil
        Task {
            do { try await OnPhoneSpeech.download(id) } catch { problem = error.localizedDescription }
            await changed()
            working = false
        }
    }

    /// Apple's own sheet asks before it fetches a language for translation.
    @available(iOS 26, *)
    private struct Fetch: View {
        let code: String
        let times: Int
        let done: @MainActor @Sendable () async -> Void
        @State private var wanted: TranslationSession.Configuration?

        var body: some View {
            Color.clear
                .onChange(of: times) {
                    if wanted == nil { wanted = .init(source: .init(identifier: code), target: .init(identifier: "it")) } else { wanted?.invalidate() }
                }
                .translationTask(wanted) { @Sendable session in
                    try? await session.prepareTranslation()
                    await done()
                }
        }
    }
}
