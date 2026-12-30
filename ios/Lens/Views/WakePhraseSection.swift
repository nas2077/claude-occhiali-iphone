import SwiftUI

/// The part of Settings where the wake phrase is chosen.
struct WakePhraseSection: View {
    @State private var wake = WakePhrase.shared
    @State private var typed = ""

    var body: some View {
        Section {
            TextField("Frase per chiamare", text: $typed, prompt: Text(wake.usual))
                .textInputAutocapitalization(.words)
                .autocorrectionDisabled()
                .submitLabel(.done)
                .onSubmit { save(typed) }
            Button("Salva la frase") { save(typed) }
                .disabled(wake.saving)
            if wake.phrase != wake.usual {
                Button("Usa \(wake.usual)") { save("") }
                    .disabled(wake.saving)
            }
            if !wake.status.isEmpty { Text(wake.status).font(.callout) }
        } header: {
            Text("Frase per chiamare")
        } footer: {
            Text("Quello che dici per chiedere qualcosa mentre l'app ascolta tutto il giorno. Da 2 a 4 parole, solo lettere, almeno 3 sillabe, al massimo 32 caratteri, e non solo parole di tutti i giorni. Funziona meglio se comincia con \u{201C}Hey\u{201D} o \u{201C}Okay\u{201D}. Serve solo a svegliarlo: sugli occhiali risponde sempre \(wake.assistant.name).")
        }
        .onAppear { show() }
        .onChange(of: wake.phrase) { show() }
    }

    private func show() {
        typed = wake.phrase == wake.usual ? "" : wake.phrase
    }

    private func save(_ text: String) {
        Task {
            let before = wake.phrase
            await wake.choose(text)
            // Accepted: the field shows it as the desktop keeps it. Refused: what was typed stays, to be put right.
            if wake.phrase != before || text.isEmpty { show() }
        }
    }
}
