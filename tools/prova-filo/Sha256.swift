import Foundation

/// Quello di CryptoKit che serve a RNLink, per Windows: stesso risultato (FIPS 180-4), provato all'avvio.
enum SHA256 {
    private static let k: [UInt32] = {
        var primi: [UInt32] = [], n: UInt32 = 2
        while primi.count < 64 { if !primi.contains(where: { n % $0 == 0 }) { primi.append(n) }; n += 1 }
        return primi.map { let r = cbrt(Double($0)); return UInt32(truncatingIfNeeded: UInt64((r - r.rounded(.down)) * 4294967296)) }
    }()
    static func hash(data: Data) -> [UInt8] {
        var h: [UInt32] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19]
        var m = [UInt8](data) + [0x80]
        while m.count % 64 != 56 { m.append(0) }
        for i in (0..<8).reversed() { m.append(UInt8(truncatingIfNeeded: UInt64(data.count * 8) >> UInt64(i * 8))) }
        func r(_ x: UInt32, _ n: UInt32) -> UInt32 { x >> n | x << (32 - n) }
        for b in stride(from: 0, to: m.count, by: 64) {
            var w = (0..<16).map { i in (0..<4).reduce(UInt32(0)) { $0 << 8 | UInt32(m[b + i * 4 + $1]) } }
            for i in 16..<64 {
                let a = w[i - 15], c = w[i - 2]
                w.append(w[i - 16] &+ (r(a, 7) ^ r(a, 18) ^ a >> 3) &+ w[i - 7] &+ (r(c, 17) ^ r(c, 19) ^ c >> 10))
            }
            var v = h
            for i in 0..<64 {
                let t1 = v[7] &+ (r(v[4], 6) ^ r(v[4], 11) ^ r(v[4], 25)) &+ (v[4] & v[5] ^ ~v[4] & v[6]) &+ k[i] &+ w[i]
                let t2 = (r(v[0], 2) ^ r(v[0], 13) ^ r(v[0], 22)) &+ (v[0] & v[1] ^ v[0] & v[2] ^ v[1] & v[2])
                v = [t1 &+ t2, v[0], v[1], v[2], v[3] &+ t1, v[4], v[5], v[6]]
            }
            for i in 0..<8 { h[i] = h[i] &+ v[i] }
        }
        return h.flatMap { x in (0..<4).map { UInt8(truncatingIfNeeded: x >> UInt32(24 - $0 * 8)) } }
    }
}

/// Per sapere se un numero letto da JSON era vero o falso, come lo chiede RNLink.
func CFGetTypeID(_ x: Any) -> Int { (x as? NSNumber).map { String(cString: $0.objCType) == "c" ? 1 : 0 } ?? 0 }
func CFBooleanGetTypeID() -> Int { 1 }
