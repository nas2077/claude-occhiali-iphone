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
        Form {
            InstallWarningSection()
            Section {
                if let info = updater.info {
                    LabeledContent("Package", value: info.name)
                    LabeledContent("Package version", value: info.version)
                    LabeledContent("Hash", value: String(info.sha256.prefix(16)) + "…")
                }
                if let glasses = updater.glasses {
                    LabeledContent("Installed version", value: glasses.firmware)
                    LabeledContent("Battery", value: "\(glasses.battery)%")
                }
                Button("Download and check") { Task { await updater.check() } }
                    .disabled(updater.busy || updater.phase == .installing)
            } footer: {
                Text("Fetches the package from your relay, verifies every file, and asks the glasses whether they would take it. Nothing is written.")
            }

            Section {
                switch updater.phase {
                case .idle:
                    Text("Not checked yet.").foregroundStyle(.secondary)
                case .working(let what):
                    HStack { ProgressView(); Text(what) }
                case .ready:
                    Label("The glasses are ready for this package.", systemImage: "checkmark.circle").foregroundStyle(.green)
                case .blocked(let problems):
                    ForEach(problems, id: \.self) { Label($0, systemImage: "xmark.circle").foregroundStyle(.orange) }
                case .custom:
                    Text("The glasses already run the custom firmware. This page is only for glasses on the stock firmware. Go back and use \"Update the glasses\".")
                    Button("Go back") { dismiss() }
                case .sending(let fraction):
                    ProgressView(value: fraction) { Text("Sending: \(Int(fraction * 100))%") }
                    if !updater.note.isEmpty { Text(updater.note).font(.footnote).foregroundStyle(.secondary) }
                case .installing:
                    Label("The glasses have the whole package and are installing it. Leave them alone until they restart.", systemImage: "arrow.triangle.2.circlepath")
                case .failed(let why):
                    ProblemBanner(text: why)
                }
            } header: {
                Text("Status")
            }

            if updater.phase == .ready {
                Section {
                    TextField("Type \(updater.confirmation) to confirm", text: $typed)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(.body.monospaced())
                    Button("Install on the glasses", role: .destructive) {
                        let text = typed
                        typed = ""
                        Task { await updater.install(typed: text) }
                    }
                    .disabled(typed.lowercased() != updater.confirmation)
                } footer: {
                    Text("This writes the glasses' firmware. Keep the glasses awake, charging and next to this phone, and keep Lens open on this screen until they restart. It takes a while. They restart into RayNeo's firmware first and then start io-local.")
                }
            }

            Section {
                NavigationLink("Install without the relay") { FirstInstallView() }
            } footer: {
                Text("Makes the package on this phone, from the published release and RayNeo's own file.")
            }
        }
        .onBackdrop()
        .navigationTitle("Install firmware")
        .navigationBarTitleDisplayMode(.inline)
        .interactiveDismissDisabled(updater.busy)
    }
}
