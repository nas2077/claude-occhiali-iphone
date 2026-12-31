import SwiftUI

/// The form an app declares in its manifest, drawn by Lens. The app gets what is saved here, and
/// nothing while it is being typed.
struct HostedSetupView: View {
    let app: HostedApps.App
    @Environment(\.dismiss) private var dismiss
    @State private var typed: [String: String] = [:]
    @State private var wrong: [String: String] = [:]
    @State private var shown: Set<String> = []
    @State private var problem: String?

    var body: some View {
        NavigationStack {
            Modulo {
                if let problem { Section { Text(problem).foregroundStyle(Theme.alarm) } }
                ForEach(app.package.fields) { field in
                    Section {
                        row(field)
                        if let wrong = wrong[field.key] { Text(wrong).font(.footnote).foregroundStyle(Theme.alarm) }
                    } header: { Text(field.required ? "\(field.label) (obbligatorio)" : field.label) } footer: { footer(field) }
                }
                Section {} footer: {
                    Text("Queste domande le ha scritte chi ha fatto \(app.package.name). Le risposte restano su questo iPhone, e l'app le riceve quando gira.")
                }
            }
            .onBackdrop()
            .navigationTitle(app.package.name)
            .navigationBarTitleDisplayMode(.inline)
            .scrollDismissesKeyboard(.interactively)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Annulla") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Salva") { save() } }
            }
        }
        .onAppear { typed = app.settings.typed }
    }

    private func text(_ field: HostedField) -> Binding<String> {
        Binding(get: { typed[field.key] ?? "" }, set: { typed[field.key] = $0; wrong[field.key] = nil })
    }

    @ViewBuilder
    private func row(_ field: HostedField) -> some View {
        switch field.kind {
        case .text:
            TextField(field.label, text: text(field), axis: .vertical).lineLimit(1...4)
        case .address:
            TextField("http://192.168.1.20:8123", text: text(field)).keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                .accessibilityLabel(field.label)
        case .secret:
            HStack {
                Group {
                    if shown.contains(field.key) { TextField(field.label, text: text(field)) } else { SecureField(field.label, text: text(field)) }
                }
                .textInputAutocapitalization(.never).autocorrectionDisabled().privacySensitive()
                Button(shown.contains(field.key) ? "Nascondi" : "Mostra", systemImage: shown.contains(field.key) ? "eye.slash" : "eye") { shown.formSymmetricDifference([field.key]) }
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
            }
        case .toggle:
            Toggle(field.label, isOn: Binding(get: { typed[field.key] == "true" }, set: { typed[field.key] = $0 ? "true" : "false" }))
        case .choice(let options):
            Picker(field.label, selection: text(field)) {
                if !options.contains(where: { $0.value == typed[field.key] }) { Text("Scegli").tag(typed[field.key] ?? "") }
                ForEach(options, id: \.value) { Text($0.label).tag($0.value) }
            }
        case .number(let min, let max, let step):
            Stepper {
                TextField(field.label, text: text(field)).keyboardType(.numbersAndPunctuation)
            } onIncrement: { nudge(field, step ?? 1, min, max) } onDecrement: { nudge(field, -(step ?? 1), min, max) }
        }
    }

    @ViewBuilder
    private func footer(_ field: HostedField) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            if !field.help.isEmpty { Text(field.help) }
            switch field.kind {
            case .secret: Text("Tenuto nel portachiavi di questo iPhone. Non entra in nessun backup.")
            case .address: Text("Dopo aver salvato, attiva l'indirizzo per questa app. Fino ad allora è spento.")
            case .number(let min?, let max?, _): Text("Da \(HostedValue.words(min)) a \(HostedValue.words(max)).")
            default: EmptyView()
            }
        }
    }

    private func nudge(_ field: HostedField, _ by: Double, _ min: Double?, _ max: Double?) {
        let now = Double((typed[field.key] ?? "").replacingOccurrences(of: ",", with: ".")) ?? (min ?? 0) - Swift.max(by, 0)
        let next = Swift.min(Swift.max(now + by, min ?? -1e12), max ?? 1e12)
        typed[field.key] = (try? field.accept(HostedValue.words(next)))??.typed ?? HostedValue.words(next)
        wrong[field.key] = nil
    }

    private func save() {
        let (values, wrong) = HostedField.accept(typed, app.package.fields)
        self.wrong = wrong
        guard wrong.isEmpty else { return }
        do {
            try HostedApps.shared.fill(app.id, values)
            dismiss()
        } catch { problem = "Non salvato: \(error.localizedDescription)" }
    }
}
