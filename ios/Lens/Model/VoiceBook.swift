import Foundation
import Observation

/// The voices the desktop can tell apart, as last asked for. The Voices screen and the switch
/// for named voices only both read it, so they agree about who is known.
@MainActor
@Observable
final class VoiceBook {
    static let shared = VoiceBook()

    private(set) var list: VoiceList?
    private(set) var problem: String?

    private init() {}

    var voices: [Voice] { list?.voices ?? [] }
    var mine: Voice? { voices.first { $0.me } }
    /// Named people other than the wearer.
    var people: [Voice] { voices.filter { $0.known && !$0.me } }
    /// Voices heard repeatedly that have no name yet, the latest first.
    var unnamed: [Voice] {
        voices.filter { !$0.known }.sorted { ($0.lastHeardDate ?? .distantPast) > ($1.lastHeardDate ?? .distantPast) }
    }

    /// Why only named voices cannot be asked for, or nil when it can or nobody knows yet.
    var cannotFilter: String? {
        guard let list else { return nil }
        if !list.ready { return "Il riconoscimento delle voci non è configurato sul tuo computer." }
        if !list.voices.contains(where: \.known) { return "Nessuna voce ha ancora un nome. Prima insegna la tua in Voci." }
        return nil
    }

    func load() async {
        #if DEBUG
        if UserDefaults.standard.string(forKey: "voicesShow") != nil {
            list = Self.sample
            problem = nil
            return
        }
        #endif
        problem = nil
        do {
            guard let relay = Relay.current else { throw RelayError.badURL }
            list = try await relay.voices()
        } catch RelayError.server(404, _) {
            problem = "Il programma sul tuo computer non gestisce ancora le voci. Aggiornalo e riprova."
        } catch {
            problem = RelayCall.problem(error)
        }
    }

    #if DEBUG
    /// Made-up voices for looking at the layout in the simulator: launch with `-voicesShow list`
    /// (or person, unknown, sheet). Never used otherwise.
    static let sample: VoiceList = {
        func ago(_ seconds: TimeInterval) -> String { ISO8601DateFormatter.relay.string(from: Date(timeIntervalSinceNow: -seconds)) }
        return VoiceList(ready: true, voices: [
            Voice(id: "v1", name: "Alex Example", known: true, me: true, clips: 212, seconds: 1460, lastHeard: ago(120)),
            Voice(id: "v2", name: "Sam", known: true, me: false, clips: 64, seconds: 410, lastHeard: ago(5400)),
            Voice(id: "v3", name: "Jo Bloggs", known: true, me: false, clips: 9, seconds: 48, lastHeard: ago(200_000)),
            Voice(id: "u1", name: "Voice 1", known: false, me: false, clips: 31, seconds: 150, lastHeard: ago(900)),
            Voice(id: "u2", name: "Voice 2", known: false, me: false, clips: 6, seconds: 22, lastHeard: ago(90_000)),
        ])
    }()
    #endif
}
