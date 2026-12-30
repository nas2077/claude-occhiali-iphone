import Foundation

/// What thinks for Lens: the owner's own relay, or this phone. Anything but a stored "phone" is the relay, so an install
/// from before there was a choice goes on as it was. The relay's address is kept in either mode.
enum BrainMode: String, Sendable, CaseIterable {
    case relay, phone

    static let key = "brainMode"

    static func saved(in defaults: UserDefaults = .standard) -> BrainMode {
        defaults.string(forKey: key) == phone.rawValue ? .phone : .relay
    }

    func save(in defaults: UserDefaults = .standard) { defaults.set(rawValue, forKey: Self.key) }

    /// Lens works on this phone alone, and no relay is asked for anything.
    static var isPhone: Bool { saved() == .phone }

    /// Said where something needs a relay and Lens is set to work without one.
    static let needsRelay = "This needs your own relay. Lens is set to work on this phone alone."
}
