import Foundation
import JavaScriptCore

/// The rules and prompts Lens and the relay both follow, run on the phone: when the wake phrase was said, what a timer or a
/// to-do is, how an answer is cut to fit the glasses, how a sentence is said in another language, and every word a
/// model is told. They are shared/prompts/rules.mjs and prompts.json, copied into Resources/prompts by
/// ios/OnPhoneHarness/prompts.sh. The script comes with the app and is never fetched. It is given values and gives values back: it has no network, no files and no clock.
final class BrainRules: @unchecked Sendable {
    private let lock = NSLock()
    private let context: JSContext?
    private let run: JSValue?
    /// Whether the rules are there and loaded. Without them nothing here works, and Lens says so.
    let ready: Bool
    let version: String

    /// The ones in the app.
    static let shared = BrainRules(script: file("rules", "mjs"), prompts: file("prompts", "json"), version: file("prompts-version", "txt"))

    private static func file(_ name: String, _ kind: String) -> String {
        Bundle.main.url(forResource: name, withExtension: kind).flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? ""
    }

    init(script: String, prompts: String, version: String = "") {
        context = JSContext()
        context?.evaluateScript(script)
        let rules = context?.objectForKeyedSubscript("GlassesRules")
        run = rules?.objectForKeyedSubscript("call")
        rules?.objectForKeyedSubscript("load")?.call(withArguments: [prompts])
        ready = context != nil && context?.exception == nil && run?.isObject == true && !script.isEmpty && !prompts.isEmpty
        self.version = version.trimmingCharacters(in: .whitespacesAndNewlines)
        OnPhoneLog.note("rules: \(ready ? "version \(self.version)" : "missing")")
    }

    /// `.null` when the rule had nothing to say, or failed.
    func callAsFunction(_ name: String, _ parts: JSONValue...) -> JSONValue { ask(name, parts) }

    /// The same for a rule that gives words.
    func text(_ name: String, _ parts: JSONValue...) -> String { ask(name, parts).string ?? "" }

    private func ask(_ name: String, _ parts: [JSONValue]) -> JSONValue {
        guard ready, let context, let run else { return .null }
        return lock.withLock {
            context.exception = nil
            let made = run.call(withArguments: [name, JSONValue.array(parts).text])
            guard context.exception == nil, let made, made.isString, let value = JSONValue(made.toString()) else {
                context.exception = nil
                OnPhoneLog.note("rules: \(name) failed")
                return .null
            }
            return value["value"] ?? .null
        }
    }
}

extension JSONValue {
    /// As the rules count time.
    static func time(_ date: Date) -> JSONValue { .int(Int((date.timeIntervalSince1970 * 1000).rounded())) }
    static func strings(_ all: [String]) -> JSONValue { .array(all.map(JSONValue.string)) }
    var bool: Bool { self == .bool(true) }
}
