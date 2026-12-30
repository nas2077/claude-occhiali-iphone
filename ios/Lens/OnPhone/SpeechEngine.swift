import Foundation

/// Speech to text on the phone itself, for Lens with no relay.
///
/// The sound is what the glasses heard and nothing else: 16 kHz, one channel, 16 bits, as
/// `GlassesEars` hands it on (any length at a time; it comes 40 ms at a time). There is no way in
/// here for the phone's microphone.
protocol SpeechEngine: AnyObject, Sendable {
    /// Get ready for `language` ("en-US"). `vocabulary` is names and the wake phrase, to be listened for.
    /// What is heard comes out of the stream, which ends after `finish()`. An engine is started once.
    func start(language: String, vocabulary: [String]) async throws -> AsyncStream<SpeechEvent>
    /// Sound, in order. Returns at once.
    func feed(_ pcm: [Int16])
    /// Time the glasses recorded nothing in, in samples. It costs nothing however long it is.
    func quiet(_ samples: Int)
    /// No more is coming. Returns when everything heard so far has been given out.
    func finish() async
}

enum SpeechEvent: Sendable, Equatable {
    /// What is being said, as far as it is made out. The next one replaces it.
    case partial(HeardLine)
    /// Said and settled. No word is given out twice.
    case final(HeardLine)
    /// Some sound could not be turned into words. Listening goes on with what is said next.
    case failed(SpeechFailure)
}

struct HeardWord: Sendable, Equatable {
    /// As written, with its punctuation, and with the space in front of it where there is one.
    var text: String
    /// Seconds of sound (and quiet) since the engine was started.
    var start: Double
    var end: Double
    /// How sure the recogniser is of it, 0 to 1, where it says.
    var sureness: Double? = nil
}

struct HeardLine: Sendable, Equatable {
    var words: [HeardWord]
    var text: String { words.map(\.text).joined().trimmingCharacters(in: .whitespacesAndNewlines) }
    var start: Double { words.first?.start ?? 0 }
    var end: Double { words.last?.end ?? 0 }
    /// Of all of it: a line heard in the wrong language is written down as something, but not surely.
    var sureness: Double {
        let told = words.compactMap(\.sureness)
        return told.isEmpty ? 0 : told.reduce(0, +) / Double(told.count)
    }
}

enum SpeechFailure: LocalizedError, Sendable, Equatable {
    /// The phone cannot do this language by itself. Apple's servers are never asked instead.
    case notOnDevice(String)
    /// It could, once its language model is fetched from Apple (`OnPhoneSpeech.download`).
    case needsDownload(String)
    /// Sound came faster than it could be turned into words, and some was let go.
    case behind
    /// Anything else, by its code. What was said is never in it.
    case recogniser(String)

    var errorDescription: String? {
        switch self {
        case .notOnDevice(let language): "Questo telefono non sa trasformare da solo in testo: \(Self.name(language))."
        case .needsDownload(let language): "Prima va scaricato da Apple: \(Self.name(language))."
        case .behind: "Questo telefono non è riuscito a stare al passo. Una parte è andata persa."
        case .recogniser(let code): "Il riconoscimento vocale si è fermato (\(code))."
        }
    }

    private static func name(_ language: String) -> String {
        Locale.current.localizedString(forIdentifier: language) ?? language
    }
}

/// One sentence the glasses heard, as `LiveMicrophone` cuts them (the design's 4.1).
struct HeardSentence: Sendable {
    /// Counted from the start of listening.
    var number: Int
    /// 16 kHz, one channel.
    var samples: [Int16]
    /// Whether each 20 ms was loud enough at the glasses to be the wearer's own speech, where they said.
    var own: [Bool]?
    var began: Date
}

// MARK: What an engine is made of

/// Turns one stretch of sound into words. `SpeechChain` runs these one after another.
protocol Recogniser: Sendable {
    /// The most sound one session is given, in seconds, before the next takes over.
    var longest: Double { get }
    func session(language: String, vocabulary: [String]) async throws -> any RecogniserSession
}

/// Word times are seconds since the start of the session.
enum Recognised: Sendable, Equatable {
    /// The words after the last settled ones, as they look now.
    case volatile([HeardWord])
    /// These will not change, and are not given again.
    case settled([HeardWord])
}

protocol RecogniserSession: Sendable {
    /// Ends when everything has been given after `end()`.
    var results: AsyncThrowingStream<Recognised, any Error> { get }
    func feed(_ pcm: [Int16])
    func end()
    func cancel()
}
