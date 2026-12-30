import SwiftUI

/// The field for the relay's address with Check and Save: on the first opening and in Settings.
struct RelayAddressFields: View {
    var saved: () -> Void = {}
    @AppStorage(RelayAddress.key) private var address = ""
    @State private var typed = ""
    @State private var says = ""
    @State private var checking = false

    var body: some View {
        TextField("Relay address", text: $typed, prompt: Text("computer.example.ts.net:8460"))
            .keyboardType(.URL)
            .textContentType(.URL)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .submitLabel(.done)
            .onAppear { if typed.isEmpty { typed = address } }
            .onChange(of: typed) { if typed != address { says = "" } }
        Button(checking ? "Checking" : "Check") { Task { await check() } }
            .disabled(checking || blank)
        Button("Save") { save() }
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
        says = "Saved."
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
            Form {
                Section {
                    Text("Lens needs the address of your own relay.").font(Theme.heading)
                    Text("The relay is the program on your own computer that Lens talks to; it holds your AI key and your data.")
                        .foregroundStyle(Theme.dim)
                }
                Section {
                    RelayAddressFields { dismiss() }
                } footer: {
                    Text("Type the computer's name (its full Tailscale name, if you use Tailscale), with the port if it has one. No relay yet? Follow \u{201C}Start the relay\u{201D} in the project's README.")
                }
                Section {
                    Button("Not now") { dismiss() }
                } footer: {
                    Text("The glasses still connect over Bluetooth without a relay. You can set the address later in Settings.")
                }
            }
            .onBackdrop()
            .navigationTitle("Welcome to Lens")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { if let back { ToolbarItem(placement: .topBarLeading) { Button("Back", action: back) } } }
        }
    }
}
