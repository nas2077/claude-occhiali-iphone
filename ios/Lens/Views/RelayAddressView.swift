import SwiftUI

/// The field for the relay's address with Check and Save: on the first opening and in Settings.
struct RelayAddressFields: View {
    var saved: () -> Void = {}
    @AppStorage(RelayAddress.key) private var address = ""
    @State private var typed = ""
    @State private var says = ""
    @State private var checking = false

    var body: some View {
        TextField("Indirizzo del tuo computer", text: $typed, prompt: Text("computer.example.ts.net:8460"))
            .keyboardType(.URL)
            .textContentType(.URL)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .submitLabel(.done)
            .onAppear { if typed.isEmpty { typed = address } }
            .onChange(of: typed) { if typed != address { says = "" } }
        Button(checking ? "Controllo" : "Controlla") { Task { await check() } }
            .disabled(checking || blank)
        Button("Salva") { save() }
            .disabled(blank || typed == address)
        if !says.isEmpty { Text(says).font(.callout) }
    }

    private var blank: Bool { typed.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    private func check() async {
        guard let url = RelayAddress.normal(typed) else {
            says = RelayAddress.unusable
            return
        }
        let asked = typed
        checking = true
        let answer = await RelayAddress.check(url)
        checking = false
        // Typed over meanwhile: the answer is about another address.
        if typed == asked { says = answer.words }
    }

    private func save() {
        guard let url = RelayAddress.normal(typed) else {
            says = RelayAddress.unusable
            return
        }
        ListeningConsent.addressComing()
        address = url.absoluteString
        typed = address
        says = "Salvato."
        Task { await LensApp.relaySet() }
        saved()
    }
}

/// Asked once, as Lens first opens without an address.
struct RelayPromptView: View {
    var back: (() -> Void)?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Modulo {
                Section {
                    Text("Serve l'indirizzo del tuo computer.").font(Theme.heading)
                    Text("È il programma sul tuo computer con cui parla l'app; tiene la tua chiave IA e i tuoi dati.")
                        .foregroundStyle(Theme.dim)
                }
                Section {
                    RelayAddressFields { dismiss() }
                } footer: {
                    Text("Scrivi il nome del computer (il nome Tailscale completo, se usi Tailscale), con la porta se ce l'ha. Non l'hai ancora avviato? Segui \u{201C}Start the relay\u{201D} nel README del progetto.")
                }
                Section {
                    Button("Non ora") { dismiss() }
                } footer: {
                    Text("Gli occhiali si collegano via Bluetooth anche senza il tuo computer. Puoi mettere l'indirizzo più tardi nelle Impostazioni.")
                }
            }
            .onBackdrop()
            .navigationTitle("Benvenuto in Occhiali")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { if let back { ToolbarItem(placement: .topBarLeading) { Button("Indietro", action: back) } } }
        }
    }
}
