import Foundation
#if canImport(Translation)
import Translation
#endif

/// Translation by the phone itself, at no cost, through Apple's Translation framework.
///
/// Apple's documentation (developer.apple.com/documentation/translation, read 29 Dec 2026): from iOS 26 a session
/// can be made in code, "for contexts where there's no UI", when both languages are on the phone and the language
/// spoken is named. Without them it is an error, never a sheet. From iOS 26.4 there are two ways to do it: `lowLatency`,
/// quick and light on the battery, whose languages have to be fetched first, and `highFidelity`, which is Apple
/// Intelligence and there as soon as that is switched on. The first is used where it is on the phone, or else the second.
/// Fetching a language takes a sheet, from a view on the screen (`translationTask` and `prepareTranslation`), so
/// that belongs in Settings. Whether any of it may be used in the background Apple does not say.
struct PhoneTranslation: Sendable {
    enum State: String, Sendable {
        case ready
        /// Apple has it, but it has to be fetched first, from Settings.
        case needsDownload
        /// Marathi is one of these.
        case none
    }

    func state(from: String, to: String) async -> State {
        #if canImport(Translation)
        guard #available(iOS 26, macOS 26, *) else { return .none }
        if #available(iOS 26.4, macOS 26.4, *) {
            let light = await Self.state(LanguageAvailability(preferredStrategy: .lowLatency), from, to)
            if light == .ready { return light }
            let full = await Self.state(LanguageAvailability(preferredStrategy: .highFidelity), from, to)
            return full == .none ? light : full
        }
        return await Self.state(LanguageAvailability(), from, to)
        #else
        return .none
        #endif
    }

    #if canImport(Translation)
    @available(iOS 26, macOS 26, *)
    private static func state(_ all: LanguageAvailability, _ from: String, _ to: String) async -> State {
        switch await all.status(from: .init(identifier: from), to: .init(identifier: to)) {
        case .installed: .ready
        case .supported: .needsDownload
        default: .none
        }
    }

    @available(iOS 26, macOS 26, *)
    private static func session(_ from: String, _ to: String) async -> TranslationSession {
        let (source, target) = (Locale.Language(identifier: from), Locale.Language(identifier: to))
        guard #available(iOS 26.4, macOS 26.4, *) else { return TranslationSession(installedSource: source, target: target) }
        let light = await state(LanguageAvailability(preferredStrategy: .lowLatency), from, to) == .ready
        return TranslationSession(installedSource: source, target: target, preferredStrategy: light ? .lowLatency : .highFidelity)
    }
    #endif

    /// An error is the caller's cue to ask the wearer's own AI account instead.
    func translate(_ text: String, from: String, to: String) async throws -> String {
        #if canImport(Translation)
        guard #available(iOS 26, macOS 26, *) else { throw Self.none }
        switch await state(from: from, to: to) {
        case .ready: break
        case .needsDownload: throw AIError(kind: .settings, message: "Questa lingua non è ancora sul telefono. Scaricala nelle Impostazioni.")
        case .none: throw Self.none
        }
        do {
            return try await Self.session(from, to).translate(text).targetText
        } catch {
            try Task.checkCancellation()
            throw AIError(kind: .server, message: "Il telefono non è riuscito a tradurlo.")
        }
        #else
        throw Self.none
        #endif
    }

    private static let none = AIError(kind: .model, message: "Il telefono non sa tradurre questa lingua da solo.")
}
