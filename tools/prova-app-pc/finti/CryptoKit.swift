import Foundation
public protocol Digest: Sequence, Sendable, Equatable, Hashable where Element == UInt8 {}
public struct SHA256Digest: Digest { public func makeIterator() -> Array<UInt8>.Iterator { [UInt8]().makeIterator() }; public func withUnsafeBytes<R>(_ b: (UnsafeRawBufferPointer) throws -> R) rethrows -> R { try [UInt8]().withUnsafeBytes(b) } }
public struct SHA256: Sendable { public typealias Digest = SHA256Digest; public init() {}; public mutating func update<D: DataProtocol>(data: D) {}; public mutating func update(bufferPointer: UnsafeRawBufferPointer) {}; public func finalize() -> SHA256Digest { .init() }; public static func hash<D: DataProtocol>(data: D) -> SHA256Digest { .init() } }
public enum Insecure { public struct MD5: Sendable { public static func hash<D: DataProtocol>(data: D) -> SHA256Digest { .init() } } }
public enum Curve25519 { public enum Signing { public struct PublicKey: Sendable { public init<D: ContiguousBytes>(rawRepresentation: D) throws {}; public func isValidSignature<S: DataProtocol, D: DataProtocol>(_ s: S, for d: D) -> Bool { false } } } }
