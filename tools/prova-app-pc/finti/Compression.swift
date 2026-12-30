public struct compression_algorithm: Sendable {}
public let COMPRESSION_ZLIB = compression_algorithm()
public func compression_decode_buffer(_ d: UnsafeMutablePointer<UInt8>, _ n: Int, _ s: UnsafePointer<UInt8>, _ m: Int, _ x: UnsafeMutableRawPointer?, _ a: compression_algorithm) -> Int { 0 }
