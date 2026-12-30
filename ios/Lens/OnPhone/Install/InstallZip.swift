import CryptoKit
import Foundation
import zlib

/// What goes wrong below the builder, before it is known in which step it was.
enum InstallFault: Error, Equatable {
    case damaged(String)
    case full
    case system(Int32)

    static func last() -> InstallFault { errno == ENOSPC || errno == EDQUOT ? .full : .system(errno) }

    var words: String {
        switch self {
        case .damaged(let words): words
        case .full: "Questo iPhone ha finito lo spazio."
        case .system(let code): "Un file non si è potuto leggere o scrivere (\(String(cString: strerror(code))))."
        }
    }
}

/// A file being written. Closed when it goes away, whatever happened.
final class InstallFile {
    private let handle: Int32
    private(set) var size = 0

    init(create url: URL) throws {
        handle = open(url.path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0o600)
        guard handle >= 0 else { throw InstallFault.last() }
    }

    deinit { close(handle) }

    func write(_ bytes: UnsafeRawBufferPointer) throws {
        try put(bytes, at: size)
        size += bytes.count
    }

    func write(_ data: Data) throws { try data.withUnsafeBytes { try write($0) } }

    /// Write over what is there already.
    func overwrite(_ data: Data, at place: Int) throws { try data.withUnsafeBytes { try put($0, at: place) } }

    func fill(to place: Int) throws {
        let blank = Data(repeating: 0xFF, count: 64 * 1024)
        while size < place { try write(blank.prefix(place - size)) }
    }

    private func put(_ bytes: UnsafeRawBufferPointer, at place: Int) throws {
        var done = 0
        while done < bytes.count {
            let wrote = pwrite(handle, bytes.baseAddress! + done, bytes.count - done, off_t(place + done))
            if wrote < 0, errno == EINTR { continue }
            guard wrote > 0 else { throw InstallFault.last() }
            done += wrote
        }
    }
}

enum InstallBytes {
    static let chunk = 256 * 1024

    /// A file as memory that iOS can drop and read again, so its size does not count as memory used.
    /// Only for the builder's own files: one that another program cuts short would end Lens.
    static func mapped(_ url: URL) throws -> Data {
        do { return try Data(contentsOf: url, options: .alwaysMapped) } catch { throw InstallFault.damaged("Un file non si è aperto.") }
    }

    /// Read a file from anywhere, piece by piece.
    static func stream(_ url: URL, _ take: (UnsafeRawBufferPointer) throws -> Void) throws {
        let handle = open(url.path, O_RDONLY | O_CLOEXEC)
        guard handle >= 0 else { throw InstallFault.last() }
        defer { close(handle) }
        let room = UnsafeMutableRawBufferPointer.allocate(byteCount: chunk, alignment: 16)
        defer { room.deallocate() }
        while true {
            let got = read(handle, room.baseAddress!, chunk)
            if got < 0, errno == EINTR { continue }
            guard got >= 0 else { throw InstallFault.last() }
            if got == 0 { return }
            try take(UnsafeRawBufferPointer(rebasing: room[..<got]))
        }
    }

    static func hex(_ bytes: some Sequence<UInt8>) -> String { bytes.map { String(format: "%02x", $0) }.joined() }
    static func sha256(_ data: Data) -> String { hex(SHA256.hash(data: data)) }

    static func unhex(_ text: String) -> Data? {
        let digits = text.utf8.compactMap { Character(UnicodeScalar($0)).hexDigitValue }
        guard digits.count == text.utf8.count, digits.count % 2 == 0 else { return nil }
        return Data(stride(from: 0, to: digits.count, by: 2).map { UInt8(digits[$0] << 4 | digits[$0 + 1]) })
    }

    static func crc32(_ bytes: UnsafeRawBufferPointer, from start: UInt32 = 0) -> UInt32 {
        guard let first = bytes.bindMemory(to: UInt8.self).baseAddress else { return start }
        return UInt32(truncatingIfNeeded: zlib.crc32(uLong(start), first, uInt(bytes.count)))
    }

    static func little(_ value: UInt32) -> Data { Data((0..<4).map { UInt8(truncatingIfNeeded: value >> (8 * $0)) }) }
    static func little(_ value: UInt16) -> Data { Data([UInt8(truncatingIfNeeded: value), UInt8(value >> 8)]) }
}

/// Just enough of ZIP to read a firmware file: stored and deflated members with plain names.
/// Zip64, encryption and folders are refused, not guessed at. (`HostedZip` does the same for apps,
/// which are small enough to be held in memory whole.)
struct InstallZip {
    struct Member: Equatable {
        let name: String
        let method: Int
        let crc: UInt32
        let packed: Int
        let size: Int
        let time: UInt16
        let date: UInt16
        let attributes: UInt32
        fileprivate let start: Int
    }

    static let mostMembers = 256
    static let mostBytes = 16 * 1024 * 1024

    let members: [Member]
    private let data: Data

    init(_ url: URL) throws { try self.init(InstallBytes.mapped(url)) }

    init(_ data: Data) throws {
        self.data = data
        members = try data.withUnsafeBytes { try Self.list($0) }
    }

    func member(_ name: String) throws -> Member {
        guard let member = members.first(where: { $0.name == name }) else { throw InstallFault.damaged("\(name) non è nel file.") }
        return member
    }

    /// A member's contents in memory.
    func read(_ name: String) throws -> Data {
        let member = try member(name)
        var out = Data(capacity: member.size)
        try unpack(member) { out.append(contentsOf: $0) }
        return out
    }

    /// A member's contents, piece by piece. Throws at the end if they were not whole, so what was
    /// made of the pieces counts only when this returns.
    func unpack(_ member: Member, _ take: (UnsafeRawBufferPointer) throws -> Void) throws {
        let broken = InstallFault.damaged("\(member.name) nel file è danneggiato.")
        var size = 0, crc: UInt32 = 0
        func pass(_ piece: UnsafeRawBufferPointer) throws {
            size += piece.count
            guard size <= member.size else { throw broken }
            crc = InstallBytes.crc32(piece, from: crc)
            try take(piece)
        }
        try data.withUnsafeBytes { all in
            let packed = UnsafeRawBufferPointer(rebasing: all[member.start..<(member.start + member.packed)])
            if member.method == 0 {
                for at in stride(from: 0, to: packed.count, by: InstallBytes.chunk) {
                    try pass(UnsafeRawBufferPointer(rebasing: packed[at..<min(at + InstallBytes.chunk, packed.count)]))
                }
                return
            }
            // zlib keeps the address of this, so it must not move.
            let stream = UnsafeMutablePointer<z_stream>.allocate(capacity: 1)
            stream.initialize(to: z_stream())
            defer { stream.deallocate() }
            guard inflateInit2_(stream, -15, ZLIB_VERSION, Int32(MemoryLayout<z_stream>.size)) == Z_OK else { throw InstallFault.system(ENOMEM) }
            defer { inflateEnd(stream) }
            let room = UnsafeMutableRawBufferPointer.allocate(byteCount: InstallBytes.chunk, alignment: 16)
            defer { room.deallocate() }
            stream.pointee.next_in = UnsafeMutablePointer(mutating: packed.bindMemory(to: UInt8.self).baseAddress)
            stream.pointee.avail_in = uInt(packed.count)
            var state = Z_OK
            while state == Z_OK {
                stream.pointee.next_out = room.bindMemory(to: UInt8.self).baseAddress
                stream.pointee.avail_out = uInt(room.count)
                state = inflate(stream, Z_NO_FLUSH)
                guard state == Z_OK || state == Z_STREAM_END else { throw broken }
                try pass(UnsafeRawBufferPointer(rebasing: room[..<(room.count - Int(stream.pointee.avail_out))]))
            }
            guard stream.pointee.avail_in == 0 else { throw broken }
        }
        guard size == member.size, crc == member.crc else { throw broken }
    }

    private static func list(_ b: UnsafeRawBufferPointer) throws -> [Member] {
        let broken = InstallFault.damaged("Non è un file zip, oppure non è intero.")
        func u16(_ at: Int) -> Int { Int(b[at]) | Int(b[at + 1]) << 8 }
        func u32(_ at: Int) -> Int { u16(at) | u16(at + 2) << 16 }
        guard b.count >= 22, let end = stride(from: b.count - 22, through: max(0, b.count - 22 - 65535), by: -1)
            .first(where: { u32($0) == 0x0605_4B50 && $0 + 22 + u16($0 + 20) == b.count }) else { throw broken }
        let count = u16(end + 10), length = u32(end + 12), start = u32(end + 16)
        guard u16(end + 4) == 0, u16(end + 6) == 0, u16(end + 8) == count, count <= mostMembers, start + length == end else { throw broken }
        var at = start
        var members: [Member] = []
        var seen = Set<String>()
        for _ in 0..<count {
            guard at + 46 <= end, u32(at) == 0x0201_4B50 else { throw broken }
            let method = u16(at + 10), packed = u32(at + 20), size = u32(at + 24), nameLength = u16(at + 28), local = u32(at + 42)
            let next = at + 46 + nameLength + u16(at + 30) + u16(at + 32)
            guard next <= end, u16(at + 8) & 0x41 == 0, method == 0 || method == 8, method == 8 || packed == size, size <= mostBytes else { throw broken }
            let letters = b[(at + 46)..<(at + 46 + nameLength)]
            guard !letters.isEmpty, letters.allSatisfy({ (0x21...0x7E).contains($0) && !#"/\:"#.utf8.contains($0) }) else {
                throw InstallFault.damaged("Lo zip contiene un file con un nome che non deve esserci.")
            }
            let name = String(decoding: letters, as: UTF8.self)
            guard seen.insert(name.lowercased()).inserted else { throw InstallFault.damaged("\(name) è due volte nello zip.") }
            // Where the contents start is only in the member's own heading, which must agree.
            guard local + 30 + nameLength <= start, u32(local) == 0x0403_4B50, u16(local + 8) == method, u16(local + 26) == nameLength,
                  b[(local + 30)..<(local + 30 + nameLength)].elementsEqual(letters) else { throw broken }
            let from = local + 30 + nameLength + u16(local + 28)
            guard from + packed <= start else { throw broken }
            members.append(Member(
                name: name, method: method, crc: UInt32(u32(at + 16)), packed: packed, size: size,
                time: UInt16(u16(at + 12)), date: UInt16(u16(at + 14)), attributes: UInt32(u32(at + 38)), start: from
            ))
            at = next
        }
        guard at == end else { throw broken }
        return members
    }
}

/// Writes a zip byte for byte as Python's `zipfile` does on the desktop for `make_candidate.py`:
/// every member deflated (level 6, memory level 8), sizes in the heading and not behind the
/// contents, no extra fields, "made by" 2.0 on Unix. The packing itself is Apple's own zlib, handed a
/// member's contents in one go as Python hands them over.
final class InstallZipWriter {
    private let file: InstallFile
    private var directory = Data()
    private var count: UInt16 = 0

    /// zlib's own, which is 6 and what Python uses. Only tests ask for another.
    private let level: Int32

    init(_ url: URL, level: Int32 = Z_DEFAULT_COMPRESSION) throws {
        self.level = level
        file = try InstallFile(create: url)
    }

    /// Add `contents` with the name, time and attributes of `member`.
    func add(_ member: InstallZip.Member, _ contents: Data) throws {
        let name = Data(member.name.utf8), offset = UInt32(file.size)
        func fields(crc: UInt32, packed: Int) -> Data {
            var out = InstallBytes.little(UInt16(20)) // needs version 2.0
            for value in [0, 8, member.time, member.date] { out += InstallBytes.little(value) } // flags, deflated
            for value in [crc, UInt32(packed), UInt32(contents.count)] { out += InstallBytes.little(value) }
            for value in [UInt16(name.count), 0] { out += InstallBytes.little(value) } // no extra field
            return out
        }
        func heading(crc: UInt32, packed: Int) -> Data { InstallBytes.little(UInt32(0x0403_4B50)) + fields(crc: crc, packed: packed) + name }

        try file.write(heading(crc: 0, packed: 0))
        let before = file.size
        let crc = try contents.withUnsafeBytes { bytes in
            try deflate(bytes)
            return InstallBytes.crc32(bytes)
        }
        let packed = file.size - before
        try file.overwrite(heading(crc: crc, packed: packed), at: Int(offset))

        directory += InstallBytes.little(UInt32(0x0201_4B50))
        directory += [20, 3] // made by version 2.0, on Unix
        directory += fields(crc: crc, packed: packed)
        for value: UInt16 in [0, 0, 0] { directory += InstallBytes.little(value) } // comment, disk, kind
        directory += InstallBytes.little(member.attributes == 0 ? 0o600 << 16 : member.attributes)
        directory += InstallBytes.little(offset)
        directory += name
        count += 1
    }

    func finish() throws {
        let start = UInt32(file.size)
        try file.write(directory)
        var end = InstallBytes.little(UInt32(0x0605_4B50))
        for value in [0, 0, count, count] { end += InstallBytes.little(value) }
        end += InstallBytes.little(UInt32(directory.count)) + InstallBytes.little(start) + InstallBytes.little(UInt16(0))
        try file.write(end)
    }

    private func deflate(_ bytes: UnsafeRawBufferPointer) throws {
        let stream = UnsafeMutablePointer<z_stream>.allocate(capacity: 1)
        stream.initialize(to: z_stream())
        defer { stream.deallocate() }
        guard deflateInit2_(stream, level, Z_DEFLATED, -15, 8, Z_DEFAULT_STRATEGY, ZLIB_VERSION, Int32(MemoryLayout<z_stream>.size)) == Z_OK else {
            throw InstallFault.system(ENOMEM)
        }
        defer { deflateEnd(stream) }
        let room = UnsafeMutableRawBufferPointer.allocate(byteCount: InstallBytes.chunk, alignment: 16)
        defer { room.deallocate() }
        stream.pointee.next_in = UnsafeMutablePointer(mutating: bytes.bindMemory(to: UInt8.self).baseAddress)
        stream.pointee.avail_in = uInt(bytes.count)
        for flush in bytes.isEmpty ? [Z_FINISH] : [Z_NO_FLUSH, Z_FINISH] {
            var state = Z_OK
            repeat {
                stream.pointee.next_out = room.bindMemory(to: UInt8.self).baseAddress
                stream.pointee.avail_out = uInt(room.count)
                state = zlib.deflate(stream, flush)
                // Nothing left to do is not a fault: the last round just filled the room exactly.
                guard state == Z_OK || state == Z_STREAM_END || state == Z_BUF_ERROR else { throw InstallFault.system(EIO) }
                try file.write(UnsafeRawBufferPointer(rebasing: room[..<(room.count - Int(stream.pointee.avail_out))]))
            } while stream.pointee.avail_out == 0
            if flush == Z_FINISH, state != Z_STREAM_END { throw InstallFault.system(EIO) }
        }
    }
}
