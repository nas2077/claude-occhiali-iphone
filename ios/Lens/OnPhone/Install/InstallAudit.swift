import CryptoKit
import Foundation

/// The desktop's audit of a finished package (`audit` in `io-local/tools/make_candidate.py`), check
/// by check. It reads the finished zip again and RayNeo's own, and trusts nothing the builder
/// remembers. It does not look inside the boot switcher, and neither does the desktop's: the hashes
/// before and after it do.
struct InstallAudit: Sendable {
    enum Check: String, CaseIterable, Sendable {
        case stockFile = "RayNeo's file is the original 1.0.8.22"
        case wholeMembers = "Every file in the package is whole"
        case sameMembers = "The package has the same files in the same order"
        case changedMembers = "Only the main firmware and the file list changed"
        case listLength = "The file list has as many rows"
        case mainRow = "The main firmware's row has only its new size and MD5"
        case otherRows = "No other row changed"
        case imageSize = "The main firmware has the right size"
        case stockFits = "RayNeo's firmware ends before the boot switcher"
        case stockBytes = "RayNeo's firmware changed only at the three places"
        case stockEntry = "RayNeo's start address was the expected one"
        case newEntry = "The start address leads to the boot switcher"
        case stockCalls = "The two calls were the expected ones"
        case newCalls = "The two calls lead to the boot switcher"
        case stockPadding = "The space after RayNeo's firmware is blank"
        case payloadMark = "io-local is in its place"
        case payloadLength = "io-local has a proper length"
        case payloadSum = "io-local matches its checksum"
        case payloadLayout = "io-local was built for this place"
        case payloadPadding = "The space after io-local is blank"
        case radioHeading = "The radio part has the right heading"
        case radioSum = "The radio part matches its checksum"
        case radioSame = "The radio part is RayNeo's own from the same file"
        case latch = "The trial start is armed"
        case footer = "The closing mark is right"
        case footerPadding = "The space before the closing mark is blank"
    }

    struct Finding: Sendable, Equatable {
        let check: Check
        let passed: Bool
        /// Why it failed; empty when it passed.
        let reason: String
        var name: String { check.rawValue }
    }

    let layout: InstallLayout

    /// Every check there is, in order: one that could not be made is there too, as failed.
    /// `folder` is where the two main images are unpacked, and is left as it was.
    func run(stock: URL, candidate: URL, workIn folder: URL) -> [Finding] {
        var findings: [Check: Finding] = [:]
        func check(_ check: Check, _ reason: String, _ holds: () throws -> Bool) {
            do {
                let passed = try holds()
                findings[check] = Finding(check: check, passed: passed, reason: passed ? "" : reason)
            } catch {
                findings[check] = Finding(check: check, passed: false, reason: (error as? InstallFault)?.words ?? "It could not be checked.")
            }
        }
        look(stock, candidate, folder, check)
        return Check.allCases.map { findings[$0] ?? Finding(check: $0, passed: false, reason: "It could not be checked.") }
    }

    private func look(_ stockURL: URL, _ candidateURL: URL, _ folder: URL, _ check: (Check, String, () throws -> Bool) -> Void) {
        check(.stockFile, "RayNeo's file is another one, or damaged.") {
            InstallBytes.sha256(try InstallBytes.mapped(stockURL)) == layout.stockSHA256
        }
        let stockCopy = folder.appendingPathComponent("audit-stock.bin"), imageCopy = folder.appendingPathComponent("audit-image.bin")
        defer { for file in [stockCopy, imageCopy] { try? FileManager.default.removeItem(at: file) } }

        // Both are walked once, side by side. The main images are too large to hold; they go to files.
        guard let stock = try? InstallZip(stockURL), let candidate = try? InstallZip(candidateURL) else {
            return check(.wholeMembers, "The package or RayNeo's file cannot be opened.") { false }
        }
        var damaged: [String] = [], changed: [String] = []
        for member in candidate.members {
            do {
                if member.name == layout.mainMember {
                    let file = try InstallFile(create: imageCopy)
                    try candidate.unpack(member) { try file.write($0) }
                } else {
                    let after = try candidate.read(member.name)
                    if let before = try? stock.read(member.name), before != after { changed.append(member.name) }
                }
            } catch {
                damaged.append(member.name)
            }
        }
        check(.wholeMembers, "Damaged: \(damaged.joined(separator: ", ")).") { damaged.isEmpty }
        check(.sameMembers, "Files are missing, added or in another order.") { stock.members.map(\.name) == candidate.members.map(\.name) }

        guard let before = try? InstallImage(unpacking: layout.mainMember, of: stock, to: stockCopy),
              let after = try? InstallImage(imageCopy) else { return }
        if before.data != after.data { changed.append(layout.mainMember) }
        check(.changedMembers, "Changed: \(changed.sorted().joined(separator: ", ")).") {
            changed.sorted() == [layout.listMember, layout.mainMember].sorted()
        }

        if let old = rows(stock), let new = rows(candidate) {
            check(.listLength, "It has \(new.count) rows instead of \(old.count).") { old.count == new.count }
            let pairs = zip(old, new).map { (name: $0["Name"] as? String, old: $0, new: $1) }
            check(.mainRow, "The row says something else.") {
                let main = pairs.filter { $0.name == layout.mainMember }
                return !main.isEmpty && main.allSatisfy { pair in
                    var wanted = pair.old
                    wanted["Size"] = after.data.count
                    wanted["Md5"] = InstallBytes.hex(Insecure.MD5.hash(data: after.data))
                    return NSDictionary(dictionary: wanted).isEqual(to: pair.new)
                }
            }
            let others = pairs.filter { $0.name != layout.mainMember && !NSDictionary(dictionary: $0.old).isEqual(to: $0.new) }
            check(.otherRows, "Changed: \(others.map { $0.name ?? "a row without a name" }.joined(separator: ", ")).") { others.isEmpty }
        }

        check(.imageSize, "It is \(after.data.count) bytes instead of \(layout.total).") { after.data.count == layout.total }
        check(.stockFits, "RayNeo's firmware is too long.") { before.data.count <= layout.mux }
        check(.stockBytes, "Other bytes of RayNeo's firmware changed.") {
            let allowed = Set(layout.patchPlaces.flatMap { $0..<($0 + 4) })
            return try before.differences(from: after).allSatisfy(allowed.contains)
        }
        check(.stockEntry, "It is another address.") { try before.word(layout.entryAt) == layout.stockEntry }
        check(.newEntry, "It leads somewhere else.") { try after.word(layout.entryAt) == layout.muxEntry }
        check(.stockCalls, "A call goes somewhere else in RayNeo's firmware.") {
            try layout.hooks.allSatisfy { try before.call(at: $0.at, base: layout.base) == $0.before }
        }
        check(.newCalls, "A call does not reach the boot switcher.") {
            try layout.hooks.allSatisfy { try after.call(at: $0.at, base: layout.base) == $0.after }
        }
        check(.stockPadding, "There is something in it.") { try after.blank(before.data.count, layout.mux) }

        check(.payloadMark, "Its mark is missing.") { try after.word(layout.payload) == layout.payloadMagic }
        let length = (try? after.word(layout.payload + 8)).map(Int.init) ?? 0
        let proper = (4096...layout.payloadMost).contains(length) && length % 4 == 0
        check(.payloadLength, "It says \(length) bytes.") { proper }
        if proper {
            check(.payloadSum, "It is damaged.") {
                let start = layout.payload
                return try after.sum([start..<(start + 0x20), (start + 0x24)..<(start + length)]) == after.word(start + 0x20)
            }
            check(.payloadPadding, "There is something in it.") { try after.blank(layout.payload + length, layout.radio) }
        }
        check(.payloadLayout, "It was built for another place.") {
            try after.word(layout.payload + 0x64) == layout.base + UInt32(layout.payload) + 0x15
        }

        let radio = (layout.radio + 16)..<(layout.radio + 16 + layout.radioSize)
        check(.radioHeading, "Its mark or length is wrong.") {
            try after.word(layout.radio) == layout.radioMagic && after.word(layout.radio + 4) == UInt32(layout.radioSize)
        }
        check(.radioSum, "It is damaged.") { try after.sum([radio]) == after.word(layout.radio + 8) }
        check(.radioSame, "It is not the one in RayNeo's file.") {
            let ours = try after.bytes(radio)
            return try ours == stock.read(layout.radioMember) && InstallBytes.sha256(ours) == layout.radioSHA256
        }

        check(.latch, "Its place is not blank.") { try after.blank(layout.latch, layout.footer) }
        check(.footer, "It is missing or wrong.") {
            try [after.word(layout.total - 8), after.word(layout.total - 4)] == layout.footerWords
        }
        check(.footerPadding, "There is something in it.") { try after.blank(layout.footer, layout.total - 8) }
    }

    private func rows(_ zip: InstallZip) -> [[String: Any]]? {
        (try? zip.read(layout.listMember)).flatMap { try? JSONSerialization.jsonObject(with: $0) as? [[String: Any]] }
    }
}

/// The main firmware as a file, looked at place by place. A place outside it is an error, not a crash.
struct InstallImage {
    let data: Data

    init(_ url: URL) throws { data = try InstallBytes.mapped(url) }

    init(unpacking name: String, of zip: InstallZip, to url: URL) throws {
        let file = try InstallFile(create: url)
        try zip.unpack(zip.member(name)) { try file.write($0) }
        try self.init(url)
    }

    func bytes(_ range: Range<Int>) throws -> Data {
        guard range.lowerBound >= 0, range.upperBound <= data.count else { throw InstallFault.damaged("The firmware is too short.") }
        return data.subdata(in: range)
    }

    func word(_ at: Int) throws -> UInt32 {
        guard at >= 0, at + 4 <= data.count else { throw InstallFault.damaged("The firmware is too short.") }
        return data.withUnsafeBytes { UInt32(littleEndian: $0.loadUnaligned(fromByteOffset: at, as: UInt32.self)) }
    }

    /// Whether everything from `start` up to `end` is 0xFF, as flash is after it was erased.
    func blank(_ start: Int, _ end: Int) throws -> Bool {
        guard start >= 0, start <= end, end <= data.count else { throw InstallFault.damaged("The firmware is too short.") }
        guard start < end else { return true }
        return data.withUnsafeBytes { all in
            let first = all.baseAddress! + start
            return all[start] == 0xFF && memcmp(first, first + 1, end - start - 1) == 0
        }
    }

    /// The CRC-32 over these ranges, one after the other.
    func sum(_ ranges: [Range<Int>]) throws -> UInt32 {
        guard ranges.allSatisfy({ $0.lowerBound >= 0 && $0.upperBound <= data.count }) else { throw InstallFault.damaged("The firmware is too short.") }
        return data.withUnsafeBytes { all in ranges.reduce(0) { InstallBytes.crc32(UnsafeRawBufferPointer(rebasing: all[$1]), from: $0) } }
    }

    /// Where `other` has another byte than this one, over the length of this one.
    func differences(from other: InstallImage) throws -> [Int] {
        guard other.data.count >= data.count else { throw InstallFault.damaged("The firmware is too short.") }
        return data.withUnsafeBytes { mine in
            other.data.withUnsafeBytes { theirs in
                var found: [Int] = []
                for start in stride(from: 0, to: mine.count, by: 4096) {
                    let length = min(4096, mine.count - start)
                    guard memcmp(mine.baseAddress! + start, theirs.baseAddress! + start, length) != 0 else { continue }
                    found += (start..<(start + length)).filter { mine[$0] != theirs[$0] }
                    // Far more than can be right: no need to list a whole other firmware.
                    if found.count > 4096 { break }
                }
                return found
            }
        }
    }

    /// Where the Thumb-2 `BL` at `at` goes, or nil if there is none.
    func call(at: Int, base: UInt32) throws -> UInt32? {
        let word = try word(at)
        let high = Int(word & 0xFFFF), low = Int(word >> 16)
        guard high & 0xF800 == 0xF000, low & 0xD000 == 0xD000 else { return nil }
        let sign = high >> 10 & 1
        let i1 = 1 - ((low >> 13 & 1) ^ sign), i2 = 1 - ((low >> 11 & 1) ^ sign)
        let far = sign << 24 | i1 << 23 | i2 << 22 | (high & 0x3FF) << 12 | (low & 0x7FF) << 1
        return UInt32(truncatingIfNeeded: Int(base) + at + 4 + far - (sign == 1 ? 1 << 25 : 0))
    }
}
