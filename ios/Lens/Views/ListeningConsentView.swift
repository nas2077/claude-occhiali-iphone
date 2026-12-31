import SwiftUI

/// Whether the question before the first listening is on the screen. `RootView` shows it.
@MainActor
@Observable
final class ListeningAsk {
    static let shared = ListeningAsk()
    var showing = false

    /// Something was asked for that needs listening, and it was never agreed to.
    func ask() { showing = true }

    /// Once by itself, as Lens first opens, after the question for the relay's address.
    func atOpening() {
        if ListeningConsent.shouldAsk() { showing = true }
    }

    func agree() {
        ListeningConsent.agree()
        showing = false
        // Just agreed to on a page that says what for: now is when iOS may ask.
        if BrainMode.isPhone { Task { await PhoneBrain.askForSpeech(); _ = await RemindersBridge.shared.allowed() } }
        ProactiveCards.shared.switchOn()
        GlassesLink.shared.listeningAgreed()
    }
}

/// What listening does, in plain words: asked once before the first listening, and to read again
/// under Settings.
struct ListeningWords: View {
    @State private var assistant = AssistantName.saved()
    @AppStorage(RelayAddress.key) private var relayAddress = ""
    @AppStorage(BrainMode.key) private var brain = ""
    private var alone: Bool { brain == BrainMode.phone.rawValue }

    var body: some View {
        Section {
            point("eyeglasses", "L'app ascolta dal microfono degli occhiali. Non usa mai il microfono di questo iPhone, quindi iOS non mostra il segnale del microfono.")
            point("person.2", "Sente te e le persone intorno a te. Avvisale, o chiedi il permesso, dove la legge lo richiede.")
            if alone {
                point("iphone", "L'audio va a questo iPhone. Qui diventa testo, con il riconoscimento vocale di Apple sul telefono stesso. iOS chiede se l'app può farlo. L'audio non si conserva mai. Il testo resta su questo iPhone solo se accendi Giornata o premi Trascrivi, e la tua IA ne scrive il riassunto.")
                point("arrow.up.forward", "Dove va il testo: \(PhoneBrain.shared.setup.goes) \(alonePart)")
            } else {
            point("desktopcomputer", "L'audio va al tuo computer, al tuo programma. Lì diventa testo e non viene conservato. Il testo resta lì.")
            point("arrow.up.forward", provider)
            }
            point("hand.raised", "Chi ha fatto l'app non riceve niente e non conserva niente.")
            point("pause.circle", "Va avanti, anche col telefono bloccato, finché non premi Pausa. Pausa è nella scheda IA e sugli occhiali. L'interruttore nella scheda IA lo spegne.")
        }
        .task(id: relayAddress) {
            await WakePhrase.shared.learnName()
            assistant = .saved()
        }
    }

    private var alonePart: String {
        let setup = PhoneBrain.shared.setup
        guard setup.usesAccount else { return "Puoi impostarne un'altra nelle Impostazioni." }
        return setup.kept.cards ? "Le schede sono attive, quindi tutto quello che viene sentito va lì."
            : "Viene mandato solo quello che si dice dopo \u{201C}\(WakePhrase.shared.phrase)\u{201D}, e quello che chiedi o fai tradurre. Tutto il resto che viene sentito si lascia andare."
    }

    private var provider: String {
        relayAddress.isEmpty
            ? "Il tuo computer manda il testo al fornitore di IA che scegli quando lo configuri. È Claude, di Anthropic, se non scegli altro."
            : "Il tuo computer manda il testo al fornitore di IA che è impostato a usare: \(assistant.provider)."
    }

    private func point(_ symbol: String, _ words: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 14) {
            Image(systemName: symbol).foregroundStyle(Theme.signal).frame(width: 26).accessibilityHidden(true)
            Text(words)
        }
        .accessibilityElement(children: .combine)
    }
}

struct ListeningConsentView: View {
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Modulo {
                Text("L’app può ascoltare attraverso gli occhiali?").font(.title.weight(.semibold)).padding(.horizontal, 6).padding(.bottom, 4)
                ListeningWords()
                Section {
                    NavigationLink { PrivacyView() } label: { RowLabel(symbol: "doc.text", title: "Informativa sulla privacy") }
                }
            }
            .onBackdrop()
            .navigationTitle("Ascolto")
            .navigationBarTitleDisplayMode(.inline)
            // Always in sight, however long the words are.
            .safeAreaInset(edge: .bottom, spacing: 0) {
                VStack(spacing: 10) {
                    Button("Inizia ad ascoltare") { ListeningAsk.shared.agree() }.buttonStyle(SignalButton())
                    Button("Non ora") { dismiss() }.buttonStyle(QuietButton())
                    Text("Non si ascolta niente finché non accetti. Puoi avviarlo più tardi nella scheda IA.")
                        .font(.footnote).foregroundStyle(Theme.dim).multilineTextAlignment(.center)
                }
                .padding(.horizontal, 18).padding(.vertical, 12)
                .background(Theme.ink.ignoresSafeArea(edges: .bottom))
            }
        }
        .tint(Theme.signal)
    }
}

/// The same words under Settings, with nothing to press.
struct ListeningReadView: View {
    var body: some View {
        Modulo { ListeningWords() }
            .onBackdrop()
            .navigationTitle("Cosa fa l'ascolto")
            .navigationBarTitleDisplayMode(.inline)
    }
}

/// The privacy statement that comes with Lens: PRIVACY.md, the same text as on the web.
struct PrivacyView: View {
    static let address = "https://github.com/nelssec/io-local/blob/main/PRIVACY.md"
    private let statement = Bundle.main.url(forResource: "PRIVACY", withExtension: "md")
        .flatMap { try? String(contentsOf: $0, encoding: .utf8) }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                if let statement { SummaryText(markdown: statement) }
                VStack(alignment: .leading, spacing: 6) {
                    Text("La stessa informativa sul web:").font(.footnote).foregroundStyle(Theme.dim)
                    Text(verbatim: Self.address).font(.footnote).textSelection(.enabled)
                }
            }
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(Backdrop())
        .navigationTitle("Privacy")
        .navigationBarTitleDisplayMode(.inline)
    }
}
