import Foundation

/// Whether the person has agreed to Lens listening. Asked once, before the first listening of any
/// kind; from then on listening is what it was: on until Pause, or until its switch goes off.
enum ListeningConsent {
    /// When it was agreed to, in seconds since 1970.
    static let key = "listeningAgreed"
    /// The question was shown as Lens opened, and is not shown by itself again.
    static let askedKey = "listeningAsked"
    /// Set as the first relay address is saved, so that a phone where the question is still open is
    /// not taken for one that was listening before there was a question.
    static let openKey = "listeningQuestionOpen"

    static func agreed(in defaults: UserDefaults = .standard) -> Bool {
        defaults.object(forKey: key) != nil
    }

    static func agree(in defaults: UserDefaults = .standard, at now: Date = Date()) {
        defaults.set(now.timeIntervalSince1970, forKey: key)
    }

    /// Before a relay address is saved.
    static func addressComing(in defaults: UserDefaults = .standard) {
        if !agreed(in: defaults) { defaults.set(true, forKey: openKey) }
    }

    /// An install from before the question that was listening already has agreed: it is written
    /// down, nothing stops and nothing is asked. It was listening if the switch is on and it has
    /// had a relay: the address typed, or, from builds that came with one, the wake phrase the
    /// relay gave it. Safe to call at any time.
    static func settle(in defaults: UserDefaults = .standard) {
        guard !agreed(in: defaults), !defaults.bool(forKey: openKey), !defaults.bool(forKey: askedKey),
              LensDefaults.listenAllDay.value(in: defaults),
              RelayAddress.saved(in: defaults) != nil || defaults.string(forKey: AssistantName.phraseKey) != nil else { return }
        agree(in: defaults)
    }

    /// "Listen all day" as it may be acted on: the switch, and agreed to.
    static func listens(in defaults: UserDefaults = .standard) -> Bool {
        agreed(in: defaults) && LensDefaults.listenAllDay.value(in: defaults)
    }

    /// Whether to ask as Lens opens: not agreed, not asked before, and not switched off by hand.
    static func shouldAsk(in defaults: UserDefaults = .standard) -> Bool {
        !agreed(in: defaults) && !defaults.bool(forKey: askedKey) && LensDefaults.listenAllDay.value(in: defaults)
    }

    /// Said on the glasses, or by a Shortcut, when something there needs the microphone first.
    static let needed = "Agree to listening in Lens on your phone first."
}
