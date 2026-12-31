import Foundation

/// What thinks for Lens: the relay on a computer, or this phone (`PhoneBrain`). Both give the same results, so the code which
/// draws cards, sets timers and shows translations is one. The requests are the relay's own, word for word.
protocol LensBrain: Sendable {
    func transcribe(_ audio: Data, type: String) async throws -> String
    /// Le parole mentre si dicono, se chi pensa le sa dare.
    func diretta() -> Diretta?
    func ask(_ question: String) async throws -> String
    func proactive(_ audio: Data, meeting: String?, known: Bool, own: String?) async throws -> Relay.Proactive
    func proactiveLater(_ id: String) async throws -> Relay.Proactive
    func translate(_ audio: Data, from: String, partial: Bool, say: Bool, session: String?, own: String?) async throws -> Relay.Translation
    func vocabulary() async throws -> [String]
    func saveVocabulary(_ terms: [String]) async throws -> [String]
    func glance() async throws -> GlanceFeed
    func agents() async throws -> [AgentInfo]
    func recent() async throws -> [RecentMeeting]
    func todoDone(_ title: String) async throws
}

extension Relay: LensBrain {
    func diretta() -> Diretta? { nil }
}

enum Brain {
    /// The one that is set, or nil while there is no relay address and Lens is not set to work on this phone.
    static var current: (any LensBrain)? { BrainMode.isPhone ? PhoneBrain.shared : Relay.current }
}
