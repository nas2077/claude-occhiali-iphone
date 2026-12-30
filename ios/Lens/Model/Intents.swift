import AppIntents

/// Shortcuts and Siri actions, so a meeting can start from the Action button without finding the app.
struct StartMeetingIntent: AppIntent {
    static let title: LocalizedStringResource = "Avvia note riunione"
    static let description = IntentDescription("Inizia a registrare una riunione.")
    // Recording has to begin with the app in front; it then carries on with the phone locked.
    static let openAppWhenRun = true

    @MainActor
    func perform() async throws -> some IntentResult {
        await MeetingRecorder.shared.start()
        return .result()
    }
}

struct StartListeningIntent: AppIntent {
    static let title: LocalizedStringResource = "Inizia ad ascoltare"
    static let description = IntentDescription("Avvia l'ascolto per tutto il giorno.")
    static let openAppWhenRun = true

    @MainActor
    func perform() async throws -> some IntentResult {
        await MeetingRecorder.shared.start(ambient: true)
        return .result()
    }
}

struct StopMeetingIntent: AppIntent {
    static let title: LocalizedStringResource = "Ferma note riunione"
    static let description = IntentDescription("Ferma la registrazione e scrive il riassunto della riunione.")
    static let openAppWhenRun = false

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        guard MeetingRecorder.shared.phase == .recording else {
            return .result(dialog: "Non si sta registrando nessuna riunione.")
        }
        await MeetingRecorder.shared.stop()
        return .result(dialog: "Riunione salvata.")
    }
}

struct PauseListeningIntent: AppIntent {
    static let title: LocalizedStringResource = "Metti in pausa l'ascolto"
    static let description = IntentDescription("Per un po' non conserva niente di quello che sente da solo. La riunione che stai registrando continua.")
    static let openAppWhenRun = false

    @Parameter(title: "Minuti", default: 30, inclusiveRange: (1, 720))
    var minutes: Int

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        ListeningPause.shared.pause(minutes: minutes)
        guard let until = ListeningPause.shared.until else { return .result(dialog: "Sto ascoltando.") }
        return .result(dialog: "In pausa fino alle \(until.formatted(Date.FormatStyle(date: .omitted, time: .shortened, locale: Locale(identifier: "it_IT")))).")
    }
}

struct ResumeListeningIntent: AppIntent {
    static let title: LocalizedStringResource = "Riprendi l'ascolto"
    static let description = IntentDescription("Chiude la pausa, così torna a conservare quello che sente.")
    static let openAppWhenRun = false

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        guard ListeningPause.shared.isPaused else { return .result(dialog: "L'ascolto non era in pausa.") }
        ListeningPause.shared.resume()
        return .result(dialog: "Ascolto di nuovo.")
    }
}

struct AskIntent: AppIntent {
    static let title: LocalizedStringResource = "Chiedi a Occhiali"
    static let description = IntentDescription("Fa una domanda al tuo fornitore di IA e dà una risposta breve.")
    static let openAppWhenRun = false

    @Parameter(title: "Domanda")
    var question: String

    func perform() async throws -> some IntentResult & ProvidesDialog & ReturnsValue<String> {
        guard let brain = Brain.current else { throw RelayError.badURL }
        let answer = try await brain.ask(question)
        return .result(value: answer, dialog: "\(answer)")
    }
}

struct DriveIntent: AppIntent {
    static let title: LocalizedStringResource = "Naviga verso"
    static let description = IntentDescription("Avvia le indicazioni stradali sugli occhiali.")
    // Finding where the phone is and following the route starts with the app in front.
    static let openAppWhenRun = true

    @Parameter(title: "Posto", requestValueDialog: "Dove andiamo?")
    var place: String

    @MainActor
    func perform() async throws -> some IntentResult {
        await Navigator.shared.start(place)
        return .result()
    }
}

struct LensShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: StartMeetingIntent(), phrases: ["Avvia le note riunione con \(.applicationName)"],
                    shortTitle: "Avvia riunione", systemImageName: "record.circle")
        AppShortcut(intent: StartListeningIntent(), phrases: ["Inizia ad ascoltare con \(.applicationName)"],
                    shortTitle: "Ascolta tutto il giorno", systemImageName: "ear")
        AppShortcut(intent: StopMeetingIntent(), phrases: ["Ferma le note riunione con \(.applicationName)"],
                    shortTitle: "Ferma riunione", systemImageName: "stop.circle")
        AppShortcut(intent: PauseListeningIntent(), phrases: ["Metti in pausa l'ascolto con \(.applicationName)"],
                    shortTitle: "Pausa ascolto", systemImageName: "pause.circle")
        AppShortcut(intent: ResumeListeningIntent(), phrases: ["Riprendi l'ascolto con \(.applicationName)"],
                    shortTitle: "Riprendi ascolto", systemImageName: "play.circle")
        AppShortcut(intent: DriveIntent(), phrases: ["Guida con \(.applicationName)", "Indicazioni con \(.applicationName)"],
                    shortTitle: "Naviga verso", systemImageName: "car")
        AppShortcut(intent: AskIntent(), phrases: ["Chiedi a \(.applicationName)"],
                    shortTitle: "Chiedi", systemImageName: "questionmark.bubble")
    }
}
