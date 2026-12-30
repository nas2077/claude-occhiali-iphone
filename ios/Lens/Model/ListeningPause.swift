import Foundation
import Observation

/// A pause the wearer asks for, from the glasses or the phone: until it ends, nothing that is
/// heard by itself is kept or sent. That is the cards as people talk, all-day listening, and with
/// them "Hey Claude", which is heard the same way. A meeting recorded by hand is not paused, and
/// neither is a question or a translation started from the glasses: those are asked for.
///
/// The glasses are told to stop capturing for as long as nothing asked for needs them. The
/// pause ends by itself, and is remembered if Lens is closed and opened again meanwhile.
@MainActor
@Observable
final class ListeningPause {
    static let shared = ListeningPause()

    private static let key = "listeningPausedUntil"
    /// The longest pause, in minutes: the glasses take an end further off for one already past.
    static let longest = 720
    /// The longest a sentence gathered for the cards runs, with a little to spare.
    private static let sentence: TimeInterval = 12

    /// When listening starts again, while it is paused.
    private(set) var until: Date?
    @ObservationIgnored private var endedAt: Date?
    /// The pauses of the last few days, as when each began and ended (seconds since 1970): sound
    /// the glasses kept while the phone was away is judged by when it was recorded.
    @ObservationIgnored private var spans: [[Double]] = UserDefaults.standard.array(forKey: ListeningPause.spansKey) as? [[Double]] ?? []
    private static let spansKey = "listeningPauses"
    @ObservationIgnored private var timer: Task<Void, Never>?

    var isPaused: Bool { until.map { $0 > Date() } ?? false }

    private init() {
        guard let saved = UserDefaults.standard.object(forKey: Self.key) as? Date else { return }
        if saved > Date() {
            until = saved
            schedule()
        } else {
            // It ran out while Lens was closed.
            UserDefaults.standard.removeObject(forKey: Self.key)
            endedAt = saved
        }
    }

    /// Keep nothing heard for this long from now. Asked again while paused, it runs from now.
    func pause(minutes: Int = 30) {
        guard minutes > 0 else { return resume() }
        let end = Date().addingTimeInterval(Double(min(minutes, Self.longest)) * 60)
        // Asked again while paused, the pause under way runs on; else a new one begins now.
        if isPaused, !spans.isEmpty {
            spans[spans.count - 1][1] = end.timeIntervalSince1970
        } else {
            spans.append([Date().timeIntervalSince1970, end.timeIntervalSince1970])
        }
        keepSpans()
        until = end
        UserDefaults.standard.set(end, forKey: Self.key)
        ProactiveCards.shared.pauseBegan()
        schedule()
        LinkJournal.note("listening paused for \(min(minutes, Self.longest)) min")
        GlassesLink.shared.post(.pause(until: end))
    }

    func resume() {
        guard until != nil else { return }
        end()
    }

    /// Whether any of the time from `since` to now was paused, so that audio gathered over it
    /// holds something that was not to be kept.
    func touched(since: Date) -> Bool {
        if let until, until > since { return true }
        if let endedAt, endedAt > since { return true }
        return false
    }

    /// Whether any of the time from `from` to `to` was paused, however long ago that was (up to
    /// a few days).
    func covered(from: Date, to: Date) -> Bool {
        spans.contains { $0.count == 2 && $0[0] < to.timeIntervalSince1970 && $0[1] > from.timeIntervalSince1970 }
    }

    private func keepSpans() {
        let oldest = Date().timeIntervalSince1970 - 4 * 86_400
        spans = Array(spans.filter { $0.count == 2 && $0[1] > oldest }.suffix(60))
        UserDefaults.standard.set(spans, forKey: Self.spansKey)
    }

    /// Whether a sentence that has just ended was said, in any part, during a pause.
    var touchedSentence: Bool { touched(since: Date().addingTimeInterval(-Self.sentence)) }

    private func end() {
        timer?.cancel()
        timer = nil
        // A pause that ran out while Lens was not running ended then, not now.
        endedAt = until.map { min($0, Date()) } ?? Date()
        if let endedAt, !spans.isEmpty, spans[spans.count - 1][1] > endedAt.timeIntervalSince1970 {
            spans[spans.count - 1][1] = endedAt.timeIntervalSince1970
            keepSpans()
        }
        until = nil
        UserDefaults.standard.removeObject(forKey: Self.key)
        LinkJournal.note("listening again")
        GlassesLink.shared.post(.pause(until: nil))
        GlassesLink.shared.post(.note("Ascolto di nuovo"))
    }

    private func schedule() {
        timer?.cancel()
        guard let until else { return }
        timer = Task { [weak self] in
            try? await Task.sleep(for: .seconds(max(0, until.timeIntervalSinceNow)))
            guard !Task.isCancelled, let self, self.until == until else { return }
            self.end()
        }
    }
}
