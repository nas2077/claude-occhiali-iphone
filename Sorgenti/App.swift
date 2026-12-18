import SwiftUI
import AppIntents

@main
struct ClaudeApp: App {
    @StateObject private var cervello = Cervello.condiviso
    @Environment(\.scenePhase) private var fase
    var body: some Scene {
        WindowGroup {
            Vista().environmentObject(cervello)
                .onAppear { cervello.avvia() }
        }
        .onChange(of: fase) { _, f in if f == .active { cervello.avvia() } }
    }
}

/// «Ehi Siri, chiedi a Claude» e il tasto Azione: apre l'app già in ascolto.
struct ChiediAClaude: AppIntent {
    static var title: LocalizedStringResource = "Chiedi a Claude"
    static var openAppWhenRun: Bool = true
    @MainActor func perform() async throws -> some IntentResult {
        Cervello.condiviso.avvia(); Cervello.condiviso.ascolta()
        return .result()
    }
}

struct Scorciatoie: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: ChiediAClaude(), phrases: ["Chiedi a \(.applicationName)", "Parla con \(.applicationName)"],
                    shortTitle: "Chiedi a Claude", systemImageName: "waveform")
    }
}
