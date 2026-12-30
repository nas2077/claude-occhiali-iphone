import SwiftUI
import UniformTypeIdentifiers

/// The first install of io-local from this phone alone. What happens in which order is in `FirstInstall`;
/// here are only its pages.
struct FirstInstallView: View {
    @State private var flow = FirstInstall(glasses: FirstInstallGlasses())
    @State private var work: Task<Void, Never>?
    @State private var typed = ""
    @State private var mobileData = false
    @State private var choosing = false
    @Environment(GlassesLink.self) private var link
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Form {
            InstallWarningSection()
            if let look = flow.look {
                Section {
                    LabeledContent("On the glasses", value: look.firmware)
                    LabeledContent("Battery", value: "\(look.battery)%")
                    if let release = flow.release { LabeledContent("To install", value: release.version.name) }
                }
            }
            page
        }
        .onBackdrop()
        .navigationTitle("Install io-local")
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(flow.busy)
        .interactiveDismissDisabled(flow.busy)
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.zip, .data]) { result in
            if case .success(let url) = result { run { await flow.agree(.chosen(url)) } }
        }
        .onChange(of: flow.busy) { _, busy in UIApplication.shared.isIdleTimerDisabled = busy }
        .onAppear { flow.opened() }
        .onDisappear {
            // Not for the file chooser, which only covers the page.
            if !choosing { flow.close() }
        }
    }

    @ViewBuilder private var page: some View {
        switch flow.stage {
        case .start:
            Section {
                Button("Check the glasses") { run { await flow.begin() } }
            } footer: {
                Text("Open the glasses, put them on the charger and close RayNeo's app. Lens asks what they run and how full they are. Nothing is fetched and nothing is written.")
            }
        case .working(let what, let part):
            Section {
                if let part { ProgressView(value: part) { Text("\(what) \(Int(part * 100))%") } } else { HStack { ProgressView(); Text(what) } }
                Button("Stop", role: .cancel) { work?.cancel() }
            } footer: {
                Text("Keep Lens open. Nothing is written to the glasses yet.")
            }
        case .stopped(let why):
            Section {
                Label(why, systemImage: "xmark.octagon").foregroundStyle(.orange)
                Button("Check again") { run { await flow.begin() } }
            }
        case .custom:
            Section {
                Text("The glasses already run io-local. Go back and use \"Update the glasses\".")
                Button("Go back") { dismiss() }
            }
        case .notReady(let problems):
            Section {
                ForEach(problems, id: \.self) { Label($0, systemImage: "xmark.circle").foregroundStyle(.orange) }
                Button("Check again") { run { await flow.begin() } }
            } footer: {
                Text("Nothing was changed.")
            }
        case .trial(let version):
            Section {
                Label(FirstInstall.trialWarning(version), systemImage: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                field("Type \(FirstInstall.trialWord) to go on")
                Button("Go on with the trial", role: .destructive) {
                    let word = typed
                    typed = ""
                    flow.accept(word)
                }
                .disabled(!FirstInstall.isTrialWord(typed))
                Button("Not now") { decline() }
            } header: {
                Text("This would be a trial")
            }
        case .consent:
            consent
        case .paused(let why):
            Section {
                ProblemBanner(text: why)
                Toggle("Allow mobile data", isOn: $mobileData)
                Button("Continue") { run { await flow.carryOn(mobileData: mobileData) } }
                Button("Not now") { decline() }
            }
        case .ready:
            Section {
                Label("The package is made and passed every check.", systemImage: "checkmark.circle").foregroundStyle(.green)
                field("Type \(flow.confirmation) to confirm")
                Button("Install on the glasses", role: .destructive) {
                    let text = typed
                    typed = ""
                    run { await flow.install(typed: text) }
                }
                .disabled(typed.trimmingCharacters(in: .whitespaces).lowercased() != flow.confirmation)
                Button("Not now") { decline() }
            } footer: {
                Text("This writes the glasses' firmware. Leave them open, on the charger and next to this phone, and keep Lens open on this page until they restart. It takes a while.")
            }
        case .sending(let part):
            Section {
                ProgressView(value: part) { Text("Sending: \(Int(part * 100))%") }
                if !flow.note.isEmpty { Text(flow.note).font(.footnote).foregroundStyle(.secondary) }
            } footer: {
                Text("Keep Lens open and the glasses next to this phone. Until they have everything, their firmware is not changed.")
            }
        case .installing:
            Section {
                if let version = link.firmware, link.connected, StockVersion(version) == .custom {
                    Label("Installed: the glasses run \(version).", systemImage: "checkmark.circle.fill").foregroundStyle(Theme.signal)
                } else {
                    Label("The glasses have the whole package and install it by themselves.", systemImage: "arrow.triangle.2.circlepath")
                }
            } footer: {
                Text("Leave them on the charger. They restart into RayNeo's firmware first and then start io-local. Do not restart them yourself in the first minute after that. If they stay on RayNeo's firmware, you can install again from here.")
            }
        case .failed(let why):
            Section {
                ProblemBanner(text: why) { run { await flow.again() } }
            }
        }
    }

    private var consent: some View {
        Section {
            if let host = flow.stock.host {
                Text("io-local is installed beside RayNeo's own firmware 1.0.8.22. This project does not give you that file. This iPhone downloads it from RayNeo's server (\(host)), once, about 11.5 MB. RayNeo sees your internet address and that the file was fetched. Lens sends nothing else.")
                Toggle("Allow mobile data", isOn: $mobileData)
                Button("Download from RayNeo") { run { await flow.agree(.download(mobileData: mobileData)) } }
            } else {
                Text("io-local is installed beside RayNeo's own firmware 1.0.8.22. This project does not give you that file, and this Lens does not know where RayNeo keeps it. If you have the original update file for 1.0.8.22, a zip of about 11.5 MB, choose it.")
            }
            Button("Choose the file") { choosing = true }
            Button("Not now") { decline() }
        } header: {
            Text("RayNeo's firmware file")
        } footer: {
            Text("Lens takes only RayNeo's original file. It also fetches io-local itself from the project's page on GitHub, about 1 MB, and checks its signature. Both are deleted from this phone when the package is made.")
        }
    }

    private func field(_ prompt: String) -> some View {
        TextField(prompt, text: $typed)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .font(.body.monospaced())
    }

    private func decline() {
        typed = ""
        flow.decline()
    }

    private func run(_ body: @escaping @MainActor () async -> Void) {
        work = Task { await body() }
    }
}

/// On the first page of both ways to install.
struct InstallWarningSection: View {
    var body: some View {
        Section {
            Label(FirstInstall.firstWarning, systemImage: "exclamationmark.triangle.fill").font(.callout.weight(.semibold)).foregroundStyle(.orange)
        }
    }
}
