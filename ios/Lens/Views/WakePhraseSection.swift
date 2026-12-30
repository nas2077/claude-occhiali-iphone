import SwiftUI

/// The part of Settings where the wake phrase is chosen.
struct WakePhraseSection: View {
    @State private var wake = WakePhrase.shared
    @State private var typed = ""

    var body: some View {
        Section {
            TextField("Wake phrase", text: $typed, prompt: Text(wake.usual))
                .textInputAutocapitalization(.words)
                .autocorrectionDisabled()
                .submitLabel(.done)
                .onSubmit { save(typed) }
            Button("Save wake phrase") { save(typed) }
                .disabled(wake.saving)
            if wake.phrase != wake.usual {
                Button("Use \(wake.usual)") { save("") }
                    .disabled(wake.saving)
            }
            if !wake.status.isEmpty { Text(wake.status).font(.callout) }
        } header: {
            Text("Wake phrase")
        } footer: {
            Text("What you say to ask something while Lens listens all day. 2 to 4 words, letters only, at least 3 syllables, at most 32 characters, and not only everyday words. Starting with \u{201C}Hey\u{201D} or \u{201C}Okay\u{201D} works best. It is only what wakes it: answers on the glasses still come from \(wake.assistant.name).")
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
