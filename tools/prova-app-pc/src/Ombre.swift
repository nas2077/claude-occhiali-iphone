import Foundation
import FoundationNetworking
extension URL { func startAccessingSecurityScopedResource() -> Bool { false }; func stopAccessingSecurityScopedResource() {} }
typealias OSStatus = Int32
func CFGetTypeID(_ x: Any) -> UInt { 0 }
func CFBooleanGetTypeID() -> UInt { 0 }
struct Righe: AsyncSequence, Sendable { typealias Element = UInt8; struct AsyncIterator: AsyncIteratorProtocol { mutating func next() async throws -> UInt8? { nil } }; func makeAsyncIterator() -> AsyncIterator { .init() }; struct Lines: AsyncSequence, Sendable { typealias Element = String; struct AsyncIterator: AsyncIteratorProtocol { mutating func next() async throws -> String? { nil } }; func makeAsyncIterator() -> AsyncIterator { .init() } }; var lines: Lines { .init() } }
extension URLSession { func bytes(for r: URLRequest) async throws -> (Righe, URLResponse) { (Righe(), URLResponse()) }; func bytes(for r: URLRequest, delegate: (any URLSessionTaskDelegate)?) async throws -> (Righe, URLResponse) { (Righe(), URLResponse()) } }
