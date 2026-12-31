import SwiftUI

/// Asked once, as Lens first opens: what does the thinking, the owner's own relay or this phone.
struct FirstChoiceView: View {
    private enum Step { case choice, relay, phone }
    @Environment(\.dismiss) private var dismiss
    @State private var step = Step.choice
    @State private var problem: String?

    var body: some View {
        switch step {
        case .choice:
            NavigationStack {
                Modulo {
                    Section {
                        Text("Chi deve pensare per l'app?").font(Theme.heading)
                        Text("L'app trasforma quello che sentono gli occhiali in risposte, traduzioni e promemoria. Si può fare in due posti. Puoi cambiare più tardi nelle Impostazioni, e non si perde niente.")
                            .foregroundStyle(Theme.dim)
                    }
                    Section {
                        choice("iphone", "Su questo telefono", "Non serve altro. Usa la tua chiave IA, o gratis il modello di Apple su questo iPhone.") {
                            Task {
                                problem = await BrainSwitch.to(.phone)
                                if problem == nil { step = .phone }
                            }
                        }
                        .disabled(!PhoneBrain.possible)
                        if !PhoneBrain.possible { Text("Serve iOS 26 o successivo.").font(.footnote).foregroundStyle(Theme.dim) }
                        choice("desktopcomputer", "Il mio computer", "Un programma che fai girare sul tuo computer. Sa fare tutto, anche riunioni, memoria e voci.") {
                            Task {
                                problem = await BrainSwitch.to(.relay)
                                if problem == nil { step = .relay }
                            }
                        }
                        if let problem { Text(problem).font(.callout) }
                    }
                    Section {
                        Button("Non ora") { dismiss() }
                    } footer: {
                        Text("Gli occhiali si collegano comunque via Bluetooth. Puoi scegliere più tardi nelle Impostazioni.")
                    }
                }
                .onBackdrop()
                .navigationTitle("Benvenuto in Occhiali")
                .navigationBarTitleDisplayMode(.inline)
            }
        case .relay:
            RelayPromptView(back: { step = .choice })
        case .phone:
            NavigationStack {
                PhoneSetupView()
                    .toolbar {
                        ToolbarItem(placement: .topBarLeading) { Button("Indietro") { step = .choice } }
                        ToolbarItem(placement: .confirmationAction) { Button("Fine") { dismiss() } }
                    }
            }
        }
    }

    private func choice(_ symbol: String, _ title: String, _ detail: String, _ act: @escaping () -> Void) -> some View {
        Button(action: act) { RowLabel(symbol: symbol, title: title, detail: detail) }.buttonStyle(.plain)
    }
}

/// Settings: which of the two is used, what each can do, and changing it.
struct BrainModeView: View {
    @AppStorage(BrainMode.key) private var stored = ""
    @AppStorage(RelayAddress.key) private var relayAddress = ""
    @State private var asking: BrainMode?
    @State private var problem: String?
    @State private var working = false

    private var mode: BrainMode { stored == BrainMode.phone.rawValue ? .phone : .relay }

    var body: some View {
        Modulo {
            Section {
                row(.relay, "desktopcomputer", "Il mio computer", relayAddress.isEmpty ? "Un programma sul tuo computer. Non ha ancora un indirizzo." : "Il programma sul tuo computer.")
                row(.phone, "iphone", "Su questo telefono", PhoneBrain.possible ? "Con la tua chiave IA, o gratis con il modello di Apple." : "Serve iOS 26 o successivo.")
                    .disabled(!PhoneBrain.possible)
                if working { ProgressView() }
                if let problem { Text(problem).font(.callout) }
            } footer: {
                Text("Cambiando non si perde niente. Il tuo computer tiene quello che ha, l'app si ricorda l'indirizzo, e la chiave IA con le sue impostazioni resta su questo telefono.")
            }
            if mode == .phone {
                Section { NavigationLink("Configura questo telefono") { PhoneSetupView() } }
            }
            Section("Su questo telefono") {
                can("Hey Claude o la tua frase, con la risposta sugli occhiali")
                can("Domande scritte o fatte dagli occhiali, con un'occhiata al web se il tuo fornitore di IA lo permette")
                can("Timer, e cose da fare in Promemoria di Apple")
                can("Traduzione dalle lingue che scegli, e come rispondere")
                can("La schermata con meteo, calendario e Promemoria")
                can("Schede che compaiono da sole, se le attivi")
                can("Giornata: rivedere quello che si è detto, con il riassunto di ogni momento")
                can("Trascrivere e leggere testi sugli occhiali")
            }
            Section("Solo con il tuo computer") {
                cannot("Registrare le riunioni e scriverle")
                cannot("Riconoscere le voci per nome")
                cannot("Traduzione che capisce da sola la lingua")
                cannot("Il punto del mattino, i richiami e la scheda prima di una riunione")
                cannot("Gli agenti sul tuo computer, e le strade intorno a te durante un percorso")
                cannot("Backup degli occhiali")
            }
        }
        .onBackdrop()
        .navigationTitle("Chi pensa per l'app")
        .navigationBarTitleDisplayMode(.inline)
        .confirmationDialog(asking == .phone ? "Lavorare solo con questo telefono?" : "Lavorare con il tuo computer?",
                            isPresented: Binding(get: { asking != nil }, set: { if !$0 { asking = nil } }), titleVisibility: .visible, presenting: asking) { wanted in
            Button(wanted == .phone ? "Usa questo telefono" : "Usa il mio computer") { change(to: wanted) }
            Button("Annulla", role: .cancel) {}
        } message: { wanted in
            Text(wanted == .phone
                 ? "Da ora l'audio degli occhiali diventa testo su questo iPhone, e al tuo computer non si chiede niente. Dove va il testo: \(PhoneBrain.shared.setup.goes) Quello che si dice resta qui solo se accendi Giornata o premi Trascrivi."
                 : "Da ora l'audio degli occhiali va al tuo computer, che ne tiene il testo e interroga il fornitore di IA che è impostato a usare.")
        }
    }

    private func row(_ one: BrainMode, _ symbol: String, _ title: String, _ detail: String) -> some View {
        Button { if one != mode { asking = one } } label: {
            HStack {
                RowLabel(symbol: symbol, title: title, detail: detail, leads: false)
                if one == mode { Image(systemName: "checkmark").foregroundStyle(Theme.signal).accessibilityHidden(true) }
            }
        }
        .buttonStyle(.plain)
        .disabled(working)
        .accessibilityAddTraits(one == mode ? .isSelected : [])
    }

    private func change(to wanted: BrainMode) {
        working = true
        Task {
            problem = await BrainSwitch.to(wanted)
            working = false
        }
    }

    private func can(_ words: String) -> some View { point("checkmark.circle", Theme.signal, words) }
    private func cannot(_ words: String) -> some View { point("desktopcomputer", Theme.dim, words) }
    private func point(_ symbol: String, _ colour: Color, _ words: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 14) {
            Image(systemName: symbol).foregroundStyle(colour).frame(width: 26).accessibilityHidden(true)
            Text(words)
        }
        .accessibilityElement(children: .combine)
    }
}

/// In place of a page that has no meaning without a relay.
struct NeedsRelayView: View {
    let title: String
    let symbol: String
    let words: String

    var body: some View {
        NavigationStack {
            ContentUnavailableView {
                Label("Serve il tuo computer", systemImage: symbol)
            } description: {
                Text(words)
            } actions: {
                NavigationLink("Cosa funziona su questo telefono") { BrainModeView() }
            }
            .background(Backdrop())
            .navigationTitle(title)
        }
    }
}
