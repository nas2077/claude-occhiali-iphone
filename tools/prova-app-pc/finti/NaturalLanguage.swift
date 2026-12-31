import Foundation
public struct NLLanguage: RawRepresentable, Hashable, Sendable { public var rawValue: String; public init(rawValue: String) { self.rawValue = rawValue } }
public final class NLLanguageRecognizer { public init() {}; public func processString(_ s: String) {}; public var dominantLanguage: NLLanguage? { nil } }
