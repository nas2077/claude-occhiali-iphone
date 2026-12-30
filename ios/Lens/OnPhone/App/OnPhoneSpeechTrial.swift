import SwiftUI
import UIKit

/// The screen of `SpeechTrial`, from Maintenance. The sound comes from `GlassesEars`, which only has any while the
/// glasses listen: this screen says so when they do not.
struct OnPhoneSpeechTrial: View {
    @Environment(GlassesLink.self) private var link
    @State private var minutes = 30
    @State private var language = "en-US"
    @State private var languages: [OnPhoneSpeech.Language]?
    @State private var problem: String?
    @State private var working = false
    /// Counted up to look at the trial again: it does not tell of its changes.
    @State private var looked = 0

    var body: some View {
        let trial = SpeechTrial.shared
        let _ = looked
        let state = languages?.first { $0.id == language }?.state
        Form {
            Section {
                Text("Can this iPhone turn what the glasses hear into text by itself, also while it is locked? This finds out.")
                step(1, "Wear the glasses, connected, with listening on.")
                step(2, "Press Start. If iOS asks about speech recognition, allow it.")
                step(3, "Lock the phone, put it in your pocket and go about your day where people talk. Leave Lens open: do not swipe it away.")
                step(4, "Come back here when the time is up and read the result.")
            } footer: {
                Text("Only counts and times are kept, never what was said. No sound leaves the phone for this. Your relay goes on listening as usual meanwhile.")
            }
            Section {
                if let languages, !languages.isEmpty {
                    if trial.running {
                        LabeledContent("Running", value: "minute \((trial.latest?.minutes.count).map { max($0, 1) } ?? 1) of \(trial.latest?.asked ?? minutes)")
                        if let missing { Text(missing).font(.footnote).foregroundStyle(.orange) }
                        Button("End it now", role: .destructive) { trial.stop(); looked += 1 }
                    } else {
                        Picker("For", selection: $minutes) {
                            ForEach([5, 30, 180], id: \.self) { Text($0 < 60 ? "\($0) minutes" : "\($0 / 60) hours").tag($0) }
                        }
                        Picker("Language", selection: $language) {
                            ForEach(languages, id: \.id) { Text(name($0.id) + ($0.state == .ready ? "" : " (not on this phone yet)")).tag($0.id) }
                        }
                        if state == .needsDownload {
                            Button("Get this language from Apple") { run { try await OnPhoneSpeech.download(language) } }.disabled(working)
                        } else {
                            Button("Start") { run { try await start() } }.disabled(working || state == nil || missing != nil)
                            if let missing { Text(missing).font(.footnote).foregroundStyle(.orange) }
                        }
                    }
                } else if languages != nil {
                    Text("This needs iOS 26 or later.")
                } else {
                    ProgressView()
                }
                if working { ProgressView() }
                if let problem { Text(problem).foregroundStyle(.red) }
            }
            if let result = trial.latest {
                Section {
                    Text(result.plain)
                    Text(result.text).font(.footnote.monospaced()).textSelection(.enabled)
                } header: {
                    Text("Result of \(result.began.formatted(date: .abbreviated, time: .shortened))")
                } footer: {
                    Text("The same is in the phone's log. In the last line, L is a minute with the phone locked for most of it, b one with another app or the Home Screen in front, and z one in which iOS did not let Lens run. The phone also counts as locked when it locks by itself after the screen goes dark. Control Centre over Lens does not count as anything. A voice is told from other sound by Apple's sound classifier on this phone. A gap in the sound can also be a quiet room: the glasses send nothing while nobody speaks. A phone without a passcode never counts as locked.")
                }
            }
        }
        .onBackdrop()
        .navigationTitle("Speech trial")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            languages = await OnPhoneSpeech.languages()
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(2))
                looked += 1
            }
        }
    }

    private func step(_ number: Int, _ words: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text("\(number)").font(Theme.readout(.body)).foregroundStyle(Theme.signal)
            Text(words)
        }
        .accessibilityElement(children: .combine)
    }

    private func name(_ id: String) -> String { Locale.current.localizedString(forIdentifier: id) ?? id }

    /// Why no sound would come from the glasses now.
    private var missing: String? {
        if !link.connected { return "The glasses are not connected." }
        if ListeningPause.shared.isPaused { return "Listening is paused. Resume it in the Record tab." }
        if !ProactiveCards.shared.on { return "Listening is off. Switch on \u{201C}Listen all day\u{201D} in the Record tab." }
        return nil
    }

    private func start() async throws {
        TrialPlace.shared.watch()
        try await SpeechTrial.shared.start(minutes: minutes, language: language, vocabulary: [WakePhrase.shared.phrase]) { LinkJournal.note($0) }
        TrialPlace.shared.follow()
    }

    private func run(_ work: @escaping @MainActor () async throws -> Void) {
        working = true
        problem = nil
        Task {
            do { try await work() } catch { problem = error.localizedDescription }
            languages = await OnPhoneSpeech.languages()
            working = false
        }
    }
}

/// Tells the trial when Lens leaves the screen and when the phone locks. A phone without a passcode never says it is locked.
@MainActor
private final class TrialPlace {
    static let shared = TrialPlace()
    private var watching: [any NSObjectProtocol] = []
    private var following: Task<Void, Never>?

    func watch() {
        tell()
        guard watching.isEmpty else { return }
        for name in [UIApplication.didEnterBackgroundNotification, UIApplication.willEnterForegroundNotification,
                     UIApplication.protectedDataWillBecomeUnavailableNotification, UIApplication.protectedDataDidBecomeAvailableNotification] {
            watching.append(NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in
                // A moment later: during the notice itself the phone still says what it was before.
                Task { @MainActor in TrialPlace.shared.tell() }
            })
        }
    }

    /// Looks for itself as well, whenever iOS lets Lens run: a notice may come while Lens is asleep.
    func follow() {
        following?.cancel()
        following = Task {
            while SpeechTrial.shared.running, !Task.isCancelled {
                tell()
                SpeechTrial.shared.endIfOver()
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }

    private func tell() {
        SpeechTrial.shared.place(background: UIApplication.shared.applicationState == .background,
                                 locked: !UIApplication.shared.isProtectedDataAvailable)
    }
}
