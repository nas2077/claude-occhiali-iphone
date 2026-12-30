import Foundation
import Observation
import UIKit
import UserNotifications

/// Records a meeting in short pieces and sends each piece to the relay as it finishes, so the transcript
/// builds while the meeting is still going.
///
/// The sound is what the glasses' microphone hears (`GlassesEars` gives it here as it comes). The
/// phone's microphone is never used. The glasses leave out the time in which nobody speaks, so a
/// piece holds speech with short gaps, and a stretch with no speech makes no piece.
///
/// All-day listening is a session of the same kind with no pieces of its own: what is heard
/// reaches it a sentence at a time by way of the cards (`ProactiveCards`).
@MainActor
@Observable
final class MeetingRecorder {
    static let shared = MeetingRecorder()

    enum Phase: Equatable {
        case idle
        case starting
        case recording
        case finishing
    }

    private(set) var phase: Phase = .idle
    private(set) var meetingID: String?
    private(set) var startedAt: Date?
    private(set) var heard: [String] = []
    private(set) var notes: [Note] = []
    private(set) var waitingUploads = 0
    private(set) var problem: String?
    /// The meeting that just ended, for the screen to show its summary.
    private(set) var finished: Meeting?
    /// All-day listening: no write-up at the end, and the desktop replies with an occasional
    /// short line instead of meeting notes.
    private(set) var ambient = false

    /// Seconds of audio per piece. Shorter means the transcript appears sooner; longer transcribes better.
    static let pieceSeconds: UInt64 = 15

    /// The piece being gathered: what the glasses heard since the last one ended, at
    /// `GlassesAudio.rate`, and whether any of it is sound and not only the quiet between.
    private var gathered: [Int16] = []
    private var spoken = false
    private var seq = 0
    private let queue = PieceQueue()
    /// What `problem` says while pieces wait for the relay; it goes when one has got through.
    private var waitingProblem: String?
    private var rotation: Task<Void, Never>?
    private var pump: Task<Void, Never>?
    private var meter: Task<Void, Never>?
    /// True while the glasses are not connected and a meeting is waiting for them.
    private var paused = false
    private static let pausedNotice = "lens.paused"
    /// What is said when there are no glasses to record through.
    private static let noGlasses = "Collega gli occhiali per registrare una riunione. Si registra solo dal microfono degli occhiali."

    private var folder: URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("pieces", isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    /// A meeting is being recorded now: the glasses are asked to capture for it, pause or not.
    var recordingMeeting: Bool { !ambient && (phase == .starting || phase == .recording) }

    /// The all-day listening session under way, if there is one.
    var listeningID: String? { ambient && phase == .recording ? meetingID : nil }

    /// A sentence that reached the all-day transcript by way of the cards, for "Heard so far".
    func heardByCards(_ text: String) {
        guard listeningID != nil else { return }
        heard = Array((heard + [text]).suffix(40))
    }

    var notifyNotes: Bool {
        get { UserDefaults.standard.object(forKey: "notifyNotes") as? Bool ?? true }
        set { UserDefaults.standard.set(newValue, forKey: "notifyNotes") }
    }

    var liveNotes: Bool {
        get { UserDefaults.standard.object(forKey: "liveNotes") as? Bool ?? true }
        set { UserDefaults.standard.set(newValue, forKey: "liveNotes") }
    }

    // MARK: start and stop

    /// Listening and cards are one thing: while the switch is on and no meeting is being recorded,
    /// what is heard is kept for the day. Called when Lens opens, when the switch goes on, when a
    /// meeting ends, and again a minute after a start that failed, so it never stays off by accident.
    func keepListening() {
        // Without a relay there is nowhere to keep it; saving an address calls this again.
        guard ProactiveCards.shared.on, phase == .idle, Relay.current != nil else { return }
        Task { await start(ambient: true) }
    }

    func start(title: String = "", ambient: Bool = false) async {
        // Nothing is listened to before that was agreed to once.
        if !ListeningConsent.agreed() {
            ListeningAsk.shared.ask()
            return
        }
        // A meeting is recorded through the glasses or not at all. Said before anything is
        // changed, so that all-day listening carries on.
        if !ambient, !GlassesLink.shared.connected {
            problem = Self.noGlasses
            return
        }
        // A meeting takes over from all-day listening, which comes back when the meeting ends.
        if !ambient, self.ambient, phase == .recording { await stop() }
        guard phase == .idle else { return }
        self.ambient = ambient
        phase = .starting
        if ambient { ProactiveCards.shared.on = true }
        problem = nil
        finished = nil
        heard = []
        notes = []
        seq = 0
        discardQueue()
        gathered = []
        spoken = false

        guard let relay = Relay.current else {
            fail(RelayError.badURL.localizedDescription)
            return
        }
        do {
            let meeting = try await relay.startMeeting(title: title, ambient: ambient)
            meetingID = meeting.id
            startedAt = Date()
        } catch {
            // All-day listening tries again by itself; a meeting was asked for, so it says why not.
            fail(ambient ? RelayCall.problem(error) : RelayCall.words(error))
            return
        }
        if notifyNotes || ambient {
            _ = try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert])
        }
        phase = .recording
        if !ambient {
            // A meeting waits for glasses that have gone, and says so.
            meter = Task { [weak self] in
                while !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(2))
                    guard !Task.isCancelled, let self, self.phase == .recording else { return }
                    if GlassesLink.shared.connected { self.clearPause() } else { self.pause() }
                }
            }
        }
        if ambient {
            // Asks for Reminders access the first time, then tells the desktop what is coming up.
            Task { if await RemindersBridge.shared.allowed() { await RemindersBridge.shared.sync() } }
        }
        rotation = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: Self.pieceSeconds * 1_000_000_000)
                guard !Task.isCancelled, let self, self.phase == .recording else { return }
                self.rotate()
            }
        }
    }

    func stop() async {
        guard phase == .recording, let id = meetingID, let relay = Relay.current else { return }
        phase = .finishing
        rotation?.cancel()
        rotation = nil
        meter?.cancel()
        meter = nil
        endPiece()
        clearPause()
        // Let the remaining pieces go up before asking for the summary.
        startPump()
        await pump?.value
        do {
            let ended = try await relay.finish(id)
            finished = ambient ? nil : ended
        } catch {
            if let words = RelayCall.problem(error) { problem = words }
        }
        if waitingUploads > 0 {
            problem = "\(waitingUploads) \(waitingUploads == 1 ? "pezzo di audio non è stato mandato e manca" : "pezzi di audio non sono stati mandati e mancano") nella trascrizione."
            discardQueue()
        }
        meetingID = nil
        startedAt = nil
        phase = .idle
        if !ambient { keepListening() }
    }

    private func fail(_ message: String?) {
        problem = message
        gathered = []
        meetingID = nil
        startedAt = nil
        phase = .idle
        guard ambient else { return }
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(60))
            self?.keepListening()
        }
    }

    // MARK: pieces

    private func pause() {
        guard !paused else { return }
        paused = true
        problem = "In pausa: gli occhiali non sono collegati. La riunione riprende quando tornano."
        // If they are still away in a minute, say so; iOS delivers this even while Lens is frozen.
        let content = UNMutableNotificationContent()
        content.body = "La riunione non viene registrata: gli occhiali non sono collegati."
        let trigger = UNTimeIntervalNotificationTrigger(timeInterval: 60, repeats: false)
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: Self.pausedNotice, content: content, trigger: trigger))
    }

    private func clearPause() {
        guard paused else { return }
        paused = false
        problem = nil
        let center = UNUserNotificationCenter.current()
        center.removePendingNotificationRequests(withIdentifiers: [Self.pausedNotice])
        center.removeDeliveredNotifications(withIdentifiers: [Self.pausedNotice])
    }

    /// Sound the glasses heard, as `GlassesEars` gives it to the sentence finder. Kept only
    /// while a meeting is being recorded.
    func sound(_ chunk: [Int16]) {
        guard phase == .recording, !ambient else { return }
        gathered.append(contentsOf: chunk)
        spoken = true
    }

    /// Time in which the glasses recorded nothing because nobody spoke: it stands between
    /// what was said before it and after it, never at the front of a piece.
    func quiet(_ count: Int) {
        guard phase == .recording, !ambient, spoken, count > 0 else { return }
        gathered.append(contentsOf: [Int16](repeating: 0, count: count))
    }

    /// Ends the piece being gathered: it is written down as a WAV file and waits its turn to
    /// go to the desktop. Nothing said, no piece.
    private func endPiece() {
        defer {
            gathered = []
            spoken = false
        }
        guard !ambient, spoken else { return }
        let url = folder.appendingPathComponent("\(UUID().uuidString).wav")
        do {
            try GlassesAudio.wav(gathered).write(to: url)
        } catch {
            LinkJournal.note("a piece of the meeting could not be written down: \(Self.reason(error))")
            return
        }
        queue.add(url, seq: seq)
        seq += 1
        waitingUploads = queue.pieces.count
    }

    /// Ends this piece and starts the next.
    private func rotate() {
        guard !ambient else { return }
        endPiece()
        startPump()
    }

    private static func reason(_ error: any Error) -> String {
        let ns = error as NSError
        return "\(ns.domain) \(ns.code): \(ns.localizedDescription)"
    }

    // MARK: uploads

    private func startPump() {
        guard pump == nil else { return }
        pump = Task { [weak self] in
            await self?.drain()
            self?.pump = nil
        }
    }

    private func drain() async {
        guard let relay = Relay.current, let id = meetingID else { return }
        await queue.send(
            finishing: { phase == .finishing },
            upload: { try await relay.upload($0, to: id, seq: $1, notes: liveNotes) },
            pause: { try? await Task.sleep(for: .seconds(5)) },
            taken: { result in
                if let words = waitingProblem {
                    if problem == words { problem = nil }
                    waitingProblem = nil
                }
                if !result.text.isEmpty { heard = Array((heard + [result.text]).suffix(40)) }
                for line in result.pushes ?? [] { post(line) }
                for timer in result.timers ?? [] { _ = Timers.shared.take(timer) }
                if let found = result.reminders, !found.isEmpty {
                    for item in found { await RemindersBridge.shared.add(item) }
                    await RemindersBridge.shared.sync()
                }
                if let note = result.note, !notes.contains(note) {
                    notes.append(note)
                    show(note)
                }
            },
            failed: { words, kept in
                problem = words
                waitingProblem = kept ? words : nil
            },
            counted: { waitingUploads = $0 })
    }

    private func discardQueue() {
        queue.discard()
        waitingUploads = 0
    }

    // MARK: notes on the glasses

    /// The glasses mirror phone notifications, so a notification is how a note reaches the lens when the
    /// glasses app is not open.
    private func show(_ note: Note) {
        guard notifyNotes || ambient else { return }
        post(note.text)
    }

    /// A line for the lens by way of a phone notification, which the glasses mirror.
    func post(_ text: String) {
        // With the glasses connected the line goes straight to them as a card. They put every card up
        // as a banner, over whatever is showing and waking the display, so it is not also sent as a
        // note: that would show the same words a second time on the dashboard. A notification only
        // reaches them through iOS, late or not at all, and never wakes them.
        if GlassesLink.shared.connected {
            GlassesLink.shared.post(.live(kind: .card, text: text))
            return
        }
        let content = UNMutableNotificationContent()
        content.body = text
        let request = UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)
        UNUserNotificationCenter.current().add(request)
    }
}
