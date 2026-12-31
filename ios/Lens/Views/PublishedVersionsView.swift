import SwiftUI

/// Every published io-local that Lens may put on glasses already running it. The only place where an older
/// one is offered.
struct PublishedVersionsView: View {
    let newest: PublishedRelease
    @Environment(GlassesLink.self) private var link
    @State private var chosen: ReleaseVersion?
    @State private var asking = false
    @State private var part: Double?
    @State private var sent: String?
    @State private var problem: String?

    var body: some View {
        Modulo {
            Section {
                ForEach([newest.version] + newest.earlier, id: \.self) { version in
                    Button {
                        chosen = version
                        asking = true
                    } label: {
                        LabeledContent(version.name, value: words(version))
                    }
                    .disabled(part != nil || !link.connected || ![.newer, .older].contains(version.standing(on: link.firmware)))
                }
            } footer: {
                Text("A una versione più vecchia possono mancare impostazioni o correzioni che hai adesso. Gli occhiali tengono le impostazioni salvate solo fin dove la versione vecchia le conosce.")
            }
            if let part {
                Section { ProgressView(value: part) { Text("Invio, \(Int(part * 100))%") } } footer: { Text("Tieni l'app aperta e gli occhiali vicini.") }
            } else if let sent {
                Section {
                    if link.firmware == sent { Label("Gli occhiali hanno \(sent)", systemImage: "checkmark.circle.fill").foregroundStyle(Theme.signal) } else {
                        Text("Gli occhiali la stanno scrivendo e si riavvieranno.")
                    }
                }
            }
            if let problem { Section { ProblemBanner(text: problem) } }
        }
        .onBackdrop()
        .navigationTitle("Altre versioni")
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(part != nil)
        .confirmationDialog("Mettere \(chosen?.name ?? "") sugli occhiali?", isPresented: $asking, titleVisibility: .visible) {
            Button("Installa questa versione", role: .destructive) { if let chosen { send(chosen) } }
        }
    }

    private func words(_ version: ReleaseVersion) -> String {
        switch version.standing(on: link.firmware) {
        case .current: "Sugli occhiali"
        case .older: "Più vecchia"
        case .newer: "Più nuova"
        case .notOurs, .unknown: ""
        }
    }

    private func send(_ version: ReleaseVersion) {
        (part, sent, problem) = (0, nil, nil)
        UIApplication.shared.isIdleTimerDisabled = true
        Task {
            defer {
                part = nil
                UIApplication.shared.isIdleTimerDisabled = false
            }
            do {
                let release = version == newest.version ? newest : try await PublishedReleases().release(version)
                try await link.install(.init(release), published: release) { done in Task { @MainActor in if part != nil { part = done } } }
                sent = version.name
            } catch {
                problem = RelayCall.words(error)
            }
        }
    }
}

extension Relay.IoLocalUpdate {
    init(_ release: PublishedRelease) {
        self.init(version: release.version.name, size: release.install.payload.size, sha256: release.install.payload.sha256, crc32: release.crc32)
    }
}
