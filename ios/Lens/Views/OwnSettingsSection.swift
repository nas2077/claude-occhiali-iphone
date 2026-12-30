import SwiftUI

/// The settings that are saved on the glasses and can be changed there too. Not shown for glasses
/// whose firmware does not have them.
struct OwnSettingsSection: View {
    @Environment(GlassesLink.self) private var link
    @Environment(\.scenePhase) private var scene
    /// Says why a change did not reach the glasses.
    let problem: (String?) -> Void

    var body: some View {
        Group {
            if link.own.offered(connected: link.connected) {
                GroupName("Sugli occhiali")
                Panel {
                    if let own = link.own.values {
                        controls(own).disabled(!link.own.usable(connected: link.connected))
                    } else {
                        Text("Collega gli occhiali per vedere e cambiare queste voci.").foregroundStyle(Theme.dim)
                    }
                }
                Text("Guardati intorno mostra una pagina ai lati della schermata quando giri la testa.")
                    .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
            }
        }
        // The glasses take a few seconds to check the memory: look again until they have.
        .task(id: waits) {
            while waits, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(10))
                if !Task.isCancelled { await link.readOwnSettings() }
            }
        }
        // Back from another app, or from the glasses' own Settings.
        .onChange(of: scene) { _, now in
            if now == .active { Task { await link.readOwnSettings() } }
        }
    }

    private var waits: Bool {
        link.own.usable(connected: link.connected) && link.own.values?.memory == .notNow
    }

    @ViewBuilder
    private func controls(_ own: OwnSettings) -> some View {
        Toggle("Guardati intorno", isOn: Binding(get: { own.lookAround }, set: { change(.lookAround($0)) }))
        Rule()
        VStack(alignment: .leading, spacing: 10) {
            Text("Movimento")
            Picker("Movimento", selection: Binding(get: { own.fullMotion }, set: { change(.fullMotion($0)) })) {
                Text("Completo").tag(true)
                Text("Ridotto").tag(false)
            }
            .pickerStyle(.segmented)
        }
        Rule()
        VStack(alignment: .leading, spacing: 10) {
            Text("Rotella")
            Picker("Rotella", selection: Binding(get: { own.crown }, set: { change(.crown($0)) })) {
                Text("Leggera").tag(0)
                Text("Media").tag(1)
                Text("Dura").tag(2)
            }
            .pickerStyle(.segmented)
        }
        Rule()
        Toggle("Tieni premuto per aprire", isOn: Binding(get: { own.holdToOpen }, set: { change(.holdToOpen($0)) }))
        Rule()
        Toggle("Memoria extra", isOn: Binding(get: { own.extraMemory }, set: { change(.extraMemory($0)) }))
        if let words = own.memoryWords {
            Text(words).font(.footnote).foregroundStyle(Theme.dim).padding(.top, 8)
        }
        Text("Tiene pronti 64 MB di memoria extra. Costa circa 2 mA, più o meno un decimo della batteria in un giorno.")
            .font(.footnote).foregroundStyle(Theme.dim).padding(.top, 4)
    }

    private func change(_ change: OwnSettings.Change) {
        problem(nil)
        Task {
            do {
                try await link.changeOwnSetting(change)
            } catch {
                problem(error.localizedDescription)
            }
        }
    }
}
