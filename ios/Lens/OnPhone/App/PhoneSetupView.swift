import SwiftUI
import Translation

/// Everything there is to set for Lens on this phone alone: leave to turn speech into text, who answers, the languages, and what it costs.
struct PhoneSetupView: View {
    /// Who answers: Apple's model, or one of the providers.
    private enum Who: Hashable { case apple, provider(AISettings.Provider) }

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
            Section {
                Picker("Chi risponde", selection: who) {
                    Text("Il modello di Apple, su questo iPhone").tag(Who.apple)
                    Text("Claude").tag(Who.provider(.anthropic))
                    Text("OpenAI").tag(Who.provider(.openai))
                    Text("Gemini").tag(Who.provider(.gemini))
                    Text("Il mio server IA").tag(Who.provider(.compatible))
                }
                .pickerStyle(.inline)
                .labelsHidden()
                if let missing = setup.phone?.missing { Text(missing.message).font(.footnote).foregroundStyle(kept.account ? Theme.dim : Theme.alarm) }
            } header: {
                Text("Chi risponde")
            } footer: {
                Text("Dove va il testo adesso: \(setup.goes)\n\n" + (kept.account
                     ? "Le tue domande vanno lì, con il nome della tua città e il meteo. Anche quello che viene tradotto, dove la traduzione di Apple non conosce la lingua o vuoi sapere come si dice, e quello che si dice vicino a te se attivi le schede. L'audio mai, e nemmeno il calendario e i promemoria. Per le domande semplici subentra il modello di Apple quando il servizio non si può usare."
                     : "Il modello di Apple è gratis e funziona senza rete. È piccolo: può sbagliare, non può guardare il web, e non può mettere l'ora a un promemoria né fare schede. Con una tua chiave IA le risposte sono migliori."))
            }
            if kept.account {
                AccountSection(kept: $kept, save: save)
                cardsSection
            }
            languagesSection
            if kept.account { UsageSection() }
        }
        .onBackdrop()
        .navigationTitle("Questo telefono")
        .navigationBarTitleDisplayMode(.inline)
        .task { languages = await OnPhoneSpeech.languages() }
        .onChange(of: scene) { _, now in if now == .active { speech = PhoneBrain.speechAllowed } }
    }

    private func save() {
        setup.kept = kept
        WakePhrase.shared.modeChanged()
        Task { await PhoneBrain.shared.mind.forget() }
    }

    private var who: Binding<Who> {
        Binding {
            kept.account ? .provider(kept.ai.provider) : .apple
        } set: { wanted in
            switch wanted {
            case .apple: kept.account = false
            case .provider(let provider):
                // Another provider has other models: the names typed for one are no use to the next.
                if provider != kept.ai.provider { kept.ai = AISettings(provider: provider) }
                kept.account = true
            }
            save()
        }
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
            Text("Se è spento, si manda solo quello che dici dopo \u{201C}\(WakePhrase.shared.phrase)\u{201D}. Se è acceso, ogni frase sentita vicino a te va a \(kept.ai.provider.label), tutto il giorno, e da qui viene la maggior parte della spesa. Le schede si fermano quando è usato l'80 per cento del limite giornaliero.")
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
            Text("Ogni lingua ha bisogno di due cose su questo telefono: trasformare il parlato in testo, e tradurlo. Vengono entrambe da Apple. Quello che Apple non sa tradurre viene chiesto al tuo fornitore di IA. Scegli la lingua in App, Traduci.")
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
        case .needsDownload: account ? " Traduzione: il tuo fornitore di IA, finché non scarichi quella di Apple." : " Traduzione: non ancora sul telefono."
        case .some(.none): account ? " Traduzione: il tuo fornitore di IA." : " Traduzione: serve una chiave IA."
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

/// The key, the models and a try of them.
private struct AccountSection: View {
    @Binding var kept: PhoneSetup.Kept
    let save: () -> Void
    @State private var typed = ""
    @State private var there = false
    @State private var ending = ""
    @State private var says = ""
    @State private var working = false
    @State private var models: [String] = []

    private var setup: PhoneSetup { PhoneBrain.shared.setup }
    private var own: Bool { kept.ai.provider == .compatible }

    var body: some View {
        Section {
            if own {
                TextField("Indirizzo", text: $kept.ai.baseURL, prompt: Text("http://192.168.1.20:11434/v1"))
                    .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                    .onSubmit(changed)
            }
            if there {
                LabeledContent("Chiave", value: ending.isEmpty ? "Tenuta su questo telefono" : "Tenuta, finisce con \(ending)")
                Button("Rimuovi la chiave", role: .destructive) { keep(nil) }
            } else {
                SecureField(own ? "Chiave, se serve" : "Chiave API di \(kept.ai.provider.label)", text: $typed)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    .onSubmit(keepTyped)
                Button("Tieni la chiave", action: keepTyped).disabled(typed.isEmpty)
            }
        } header: {
            Text(own ? "Il tuo server IA" : "Il tuo account \(kept.ai.provider.label)")
        } footer: {
            Text((own ? "Qualsiasi server che parla le Chat Completions di OpenAI, come Ollama o LM Studio. " : "La chiave si crea sul sito del servizio. È un account che paghi a consumo, a parte da un eventuale abbonamento alla sua app. ")
                 + "La chiave è tenuta nel portachiavi di questo iPhone. Non entra in nessun backup e va solo a \(own ? "questo server" : "\(kept.ai.provider.label)").")
        }
        .onAppear(perform: look)
        .onChange(of: kept.ai.provider) {
            (typed, says, models) = ("", "", [])
            look()
        }
        Section {
            name(.smart, "Per le risposte")
            name(.fast, "Per i lavori veloci")
            Button("Mostra i modelli che posso usare") { run { models = try await setup.client(kept.ai).models(); return "" } }.disabled(working)
            if kept.ai.provider == .openai || kept.ai.provider == .gemini {
                Toggle("Può cercare sul web", isOn: $kept.ai.search).onChange(of: kept.ai.search) { save() }
            }
            Button("Controlla") {
                changed()
                run {
                    try await setup.client(kept.ai).check()
                    return "Funziona: la chiave e \(kept.ai.model(.smart) == kept.ai.model(.fast) ? "il modello hanno" : "i modelli hanno") risposto."
                }
            }
            .disabled(working)
            if working { ProgressView() }
            if !says.isEmpty { Text(says).font(.callout) }
        } header: {
            Text("Modelli")
        } footer: {
            Text("I lavori veloci sono capire cosa serve a una domanda, guardare il web e le schede. Il controllo manda una o due richieste minuscole, che costano quasi niente. \(prices)")
        }
    }

    /// One model: typed, or taken from the provider's own list.
    @ViewBuilder
    private func name(_ tier: AIRequest.Tier, _ title: String) -> some View {
        let typed = Binding(get: { kept.ai.models[tier.rawValue] ?? "" }, set: { kept.ai.models[tier.rawValue] = $0 })
        let usual = { var plain = kept.ai; plain.models[tier.rawValue] = nil; return plain.model(tier) }()
        HStack {
            Text(title)
            TextField(title, text: typed, prompt: Text(usual.isEmpty ? "Nome del modello" : usual))
                .multilineTextAlignment(.trailing).font(Theme.readout(.footnote))
                .textInputAutocapitalization(.never).autocorrectionDisabled()
                .onSubmit(changed)
            if !models.isEmpty {
                Menu {
                    if !usual.isEmpty { Button("Quello solito: \(usual)") { typed.wrappedValue = ""; changed() } }
                    ForEach(models, id: \.self) { one in Button(one) { typed.wrappedValue = one; changed() } }
                } label: {
                    Image(systemName: "list.bullet").accessibilityLabel("Scegli il modello \(title.lowercased())")
                }
            }
        }
    }

    private var prices: String {
        let all = setup.meter.prices
        let unknown = Set([kept.ai.model(.smart), kept.ai.model(.fast)]).filter { !$0.isEmpty && all.price($0) == nil }.sorted()
        return unknown.isEmpty ? "" : "L'app non conosce il prezzo di \(unknown.joined(separator: " o ")), quindi conta le richieste invece dei dollari: al massimo \(setup.meter.cap.requests) al giorno."
    }

    private func changed() {
        save()
        look()
    }

    private func look() {
        let key = try? setup.keys.key(kept.ai.keyName)
        there = key != nil
        ending = key?.lastFour ?? ""
    }

    private func keepTyped() {
        guard let key = SecretKey(typed) else {
            says = "Non sembra una chiave."
            return
        }
        keep(key)
    }

    private func keep(_ key: SecretKey?) {
        do {
            try setup.keys.keep(key, as: kept.ai.keyName)
            says = key == nil ? "La chiave non è più su questo telefono." : ""
        } catch {
            says = error.localizedDescription
        }
        typed = ""
        changed()
    }

    private func run(_ work: @escaping @MainActor () async throws -> String) {
        working = true
        says = ""
        Task {
            do { says = try await work() } catch { says = error.localizedDescription }
            working = false
        }
    }
}

/// What was used today, what it came to, and the limit.
private struct UsageSection: View {
    @State private var cap = PhoneBrain.shared.setup.meter.cap
    private var meter: UsageMeter { PhoneBrain.shared.setup.meter }

    var body: some View {
        let today = meter.today
        Section {
            LabeledContent("Oggi", value: "\(Self.dollars(today.dollars)), \(today.requests) \(today.requests == 1 ? "richiesta" : "richieste")")
            ForEach(AIRequest.Purpose.allCases, id: \.self) { one in
                if let spent = today.by[one.rawValue], spent > 0 { LabeledContent(Self.name(one), value: Self.dollars(spent)).font(.footnote) }
            }
            LabeledContent("Ultimi 30 giorni", value: Self.dollars(meter.days.filter { $0.day >= Self.monthAgo }.reduce(0) { $0 + $1.dollars }))
            Toggle("Fermati a un limite", isOn: Binding(get: { cap.off != true }, set: { cap.off = $0 ? nil : true }))
            if cap.off != true {
                Stepper(value: $cap.dollars, in: 0.25...50, step: cap.dollars < 2 ? 0.25 : 1) { LabeledContent("Al massimo al giorno", value: Self.dollars(cap.dollars)) }
            }
        } header: {
            Text("Uso e costi")
        } footer: {
            VStack(alignment: .leading, spacing: 8) {
                Text("Una stima, in base a quanto i servizi dicono che è costata ogni risposta e ai prezzi sulle loro pagine al \(meter.prices.date). Possono cambiare; conta quello che ti fattura il servizio. \(cap.off == true ? "Senza un limite qui, ti ferma solo quello che metti dal servizio. " : "Arrivati al limite non si manda più niente fino a mezzanotte. ")Conviene mettere un limite anche dal servizio.")
                ForEach((meter.prices.sources ?? [:]).sorted { $0.key < $1.key }, id: \.key) { one, page in
                    if let url = URL(string: page), let provider = AISettings.Provider(rawValue: one) { Link("Prezzi di \(provider.label)", destination: url) }
                }
            }
        }
        .onChange(of: cap) { _, now in meter.cap = now }
    }

    private static var monthAgo: String {
        let day = Calendar(identifier: .gregorian).dateComponents([.year, .month, .day], from: Date() - 29 * 86_400)
        return String(format: "%04d-%02d-%02d", day.year ?? 0, day.month ?? 0, day.day ?? 0)
    }

    private static func dollars(_ amount: Double) -> String { amount > 0 && amount < 0.01 ? "meno di $0.01" : String(format: "$%.2f", amount) }

    private static func name(_ purpose: AIRequest.Purpose) -> String {
        switch purpose {
        case .cards: "Schede"
        case .ask: "Domande"
        case .translate: "Traduzione"
        case .reminders: "Promemoria dalle schede"
        }
    }
}
