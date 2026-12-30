import Foundation

/// The switches Lens keeps on the phone, each with the value it has before anyone has touched
/// it. A fresh install, and an install from before a switch had a stored value, both start
/// from these; a value the wearer has set is always kept.
struct LensDefault: Sendable, Equatable {
    let key: String
    /// What it is until it is switched by hand.
    let comes: Bool

    func value(in defaults: UserDefaults = .standard) -> Bool {
        defaults.object(forKey: key) as? Bool ?? comes
    }

    func set(_ on: Bool, in defaults: UserDefaults = .standard) {
        defaults.set(on, forKey: key)
    }
}

enum LensDefaults {
    // What the glasses are used for every day: on as it comes.

    /// "Listen all day": cards, the day's transcript and "Hey Claude" are this one switch.
    static let listenAllDay = LensDefault(key: "proactiveCards", comes: true)
    /// "Only with the glasses": nothing heard is kept or sent while the glasses are away.
    static let onlyWithGlasses = LensDefault(key: "listenWithGlassesOnly", comes: true)

    // Ways to spare the glasses' battery, each of which can go wrong: off as they come, and
    // switched off again by Lens when the glasses restart (`GlassesEars.trials`).

    static let slowClock = LensDefault(key: "glassesSlowClock", comes: false)
    static let deeperRest = LensDefault(key: "glassesDeeperRest", comes: false)
    static let deepSleep = LensDefault(key: "glassesDeepSleep", comes: false)
    /// How long the glasses are folded before their deep sleep.
    static let deepSleepMinutes = 10

    static let everyday = [listenAllDay, onlyWithGlasses]
    static let trials = [slowClock, deeperRest, deepSleep]

    /// Switches Lens no longer has: the radio asleep between its events, and deep sleep with the
    /// processor's clock stopped. The glasses are always told both are off
    /// (`GlassesSession.audioStatus`).
    static let retired = ["glassesRadioSleep", "glassesDeepSleepClock"]

    /// Forget what an earlier Lens stored for them.
    static func clearRetired(in defaults: UserDefaults = .standard) {
        for key in retired { defaults.removeObject(forKey: key) }
    }
}
