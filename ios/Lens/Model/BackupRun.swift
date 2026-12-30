import SwiftUI
import UIKit

/// The backup of the glasses' storage that Maintenance starts, kept outside the screen so it
/// goes on when the screen is left, and so there is only ever one.
@MainActor
@Observable
final class BackupRun {
    static let shared = BackupRun()

    enum State: Equatable {
        case idle
        case running(GlassesBackup.Progress)
        /// Finished. `complete` is false if something could not be read; the desktop's check says what.
        case done(complete: Bool, folder: String)
        case failed(String)
    }

    private(set) var state = State.idle
    private var task: Task<Void, Never>?

    var running: Bool { task != nil }

    func start(link: GlassesLink) {
        guard task == nil else { return }
        guard let relay = Relay.current else {
            state = .failed(RelayAddress.missing)
            return
        }
        state = .running(GlassesBackup.Progress(line: "Chiedo agli occhiali cosa sono", fraction: 0))
        // The screen stays on while Lens is in front. Behind another app or with the phone locked,
        // iOS lets Lens run while the glasses keep answering, and may stop it when they pause;
        // either way what was copied is on the desktop and opening Lens carries on.
        UIApplication.shared.isIdleTimerDisabled = true
        var grace = UIBackgroundTaskIdentifier.invalid
        grace = UIApplication.shared.beginBackgroundTask(withName: "Glasses backup") {
            UIApplication.shared.endBackgroundTask(grace)
            grace = .invalid
        }
        task = Task { [weak self] in
            do {
                let last = try await GlassesBackup.run(
                    link: { try await link.storageSession() },
                    desk: HTTPBackupDesk(base: relay.base)
                ) { progress in
                    Task { @MainActor in self?.show(progress) }
                }
                self?.state = .done(complete: last.complete == true, folder: last.folder ?? "")
            } catch is CancellationError {
                self?.state = .idle
            } catch {
                self?.state = .failed(error.localizedDescription)
            }
            UIApplication.shared.isIdleTimerDisabled = false
            if grace != .invalid { UIApplication.shared.endBackgroundTask(grace) }
            self?.task = nil
        }
    }

    /// Stops carrying. What was copied stays on the desktop, and starting again carries on.
    func stop() {
        task?.cancel()
    }

    private func show(_ progress: GlassesBackup.Progress) {
        guard task != nil, case .running = state else { return }
        state = .running(progress)
        UIApplication.shared.isIdleTimerDisabled = true
    }

    /// "about 12 minutes left", once there is enough to go on.
    static func remaining(_ seconds: Int?) -> String? {
        guard let seconds, seconds > 0 else { return nil }
        if seconds < 90 { return "manca circa un minuto" }
        if seconds < 3600 { return "mancano circa \((seconds + 30) / 60) minuti" }
        let hours = Double(seconds) / 3600
        return String(format: "mancano circa %.1f ore", hours)
    }
}
