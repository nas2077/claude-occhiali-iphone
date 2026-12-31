import SwiftUI

/// The first install: from the relay for people who have one, otherwise with this phone alone.
struct FirmwareUpdateView: View {
    var body: some View {
        if Relay.current == nil { FirstInstallView() } else { DesktopInstallView() }
    }
}

/// Installs the io-local firmware package from the desktop onto the glasses, from this phone.
private struct DesktopInstallView: View {
    @State private var updater = FirmwareUpdater()
    @State private var typed = ""
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Modulo {
            InstallWarningSection()
            Section {
                if let info = updater.info {
                    LabeledContent("Pacchetto", value: info.name)
                    LabeledContent("Versione del pacchetto", value: info.version)
                    LabeledContent("Hash", value: String(info.sha256.prefix(16)) + "…")
                }
                if let glasses = updater.glasses {
                    LabeledContent("Versione installata", value: glasses.firmware)
                    LabeledContent("Batteria", value: "\(glasses.battery)%")
                }
                Button("Scarica e controlla") { Task { await updater.check() } }
                    .disabled(updater.busy || updater.phase == .installing)
            } footer: {
                Text("Prende il pacchetto dal tuo computer, verifica ogni file e chiede agli occhiali se lo accettano. Non scrive niente.")
            }

            Section {
                switch updater.phase {
                case .idle:
                    Text("Non ancora controllato.").foregroundStyle(.secondary)
                case .working(let what):
                    HStack { ProgressView(); Text(what) }
                case .ready:
                    Label("Gli occhiali sono pronti per questo pacchetto.", systemImage: "checkmark.circle").foregroundStyle(Theme.ok)
                case .blocked(let problems):
                    ForEach(problems, id: \.self) { Label($0, systemImage: "xmark.circle").foregroundStyle(Theme.alarm) }
                case .custom:
                    Text("Gli occhiali hanno già il firmware personalizzato. Questa pagina è solo per gli occhiali con il firmware originale. Torna indietro e usa \"Aggiorna gli occhiali\".")
                    Button("Torna indietro") { dismiss() }
                case .sending(let fraction):
                    ProgressView(value: fraction) { Text("Invio: \(Int(fraction * 100))%") }
                    if !updater.note.isEmpty { Text(updater.note).font(.footnote).foregroundStyle(.secondary) }
                case .installing:
                    Label("Gli occhiali hanno tutto il pacchetto e lo stanno installando. Lasciali stare finché non si riavviano.", systemImage: "arrow.triangle.2.circlepath")
                case .failed(let why):
                    ProblemBanner(text: why)
                }
            } header: {
                Text("Stato")
            }

            if updater.phase == .ready {
                Section {
                    TextField("Scrivi \(updater.confirmation) per confermare", text: $typed)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(.body.monospaced())
                    Button("Installa sugli occhiali", role: .destructive) {
                        let text = typed
                        typed = ""
                        Task { await updater.install(typed: text) }
                    }
                    .disabled(typed.lowercased() != updater.confirmation)
                } footer: {
                    Text("Questo scrive il firmware degli occhiali. Tienili accesi, in carica e vicino a questo telefono, e lascia l'app aperta su questa schermata finché non si riavviano. Ci vuole un po'. Si riavviano prima nel firmware di RayNeo e poi fanno partire il nostro sistema.")
                }
            }

            Section {
                NavigationLink { FirstInstallView() } label: { RowLabel(title: "Installa senza il tuo computer") }
            } footer: {
                Text("Crea il pacchetto su questo telefono, dalla versione pubblicata e dal file di RayNeo.")
            }
        }
        .onBackdrop()
        .navigationTitle("Installa il firmware")
        .navigationBarTitleDisplayMode(.inline)
        .interactiveDismissDisabled(updater.busy)
    }
}
