import CryptoKit
import Foundation

/// The desktop's audit of a finished package (`audit` in `io-local/tools/make_candidate.py`), check
/// by check. It reads the finished zip again and RayNeo's own, and trusts nothing the builder
/// remembers. It does not look inside the boot switcher, and neither does the desktop's: the hashes
/// before and after it do.
struct InstallAudit: Sendable {
    enum Check: String, CaseIterable, Sendable {
        case stockFile = "Il file di RayNeo è la 1.0.8.22 originale"
        case wholeMembers = "Tutti i file del pacchetto sono interi"
        case sameMembers = "Il pacchetto ha gli stessi file nello stesso ordine"
        case changedMembers = "Sono cambiati solo il firmware principale e l'elenco dei file"
        case listLength = "L'elenco dei file ha altrettante righe"
        case mainRow = "La riga del firmware principale ha solo nuova dimensione e MD5"
        case otherRows = "Nessun'altra riga è cambiata"
        case imageSize = "Il firmware principale ha la dimensione giusta"
        case stockFits = "Il firmware di RayNeo finisce prima del selettore di avvio"
        case stockBytes = "Il firmware di RayNeo è cambiato solo nei tre punti previsti"
        case stockEntry = "L'indirizzo di partenza di RayNeo era quello atteso"
        case newEntry = "L'indirizzo di partenza porta al selettore di avvio"
        case stockCalls = "Le due chiamate erano quelle attese"
        case newCalls = "Le due chiamate portano al selettore di avvio"
        case stockPadding = "Lo spazio dopo il firmware di RayNeo è vuoto"
        case payloadMark = "Il nostro sistema è al suo posto"
        case payloadLength = "Il nostro sistema ha una lunghezza giusta"
        case payloadSum = "Il nostro sistema corrisponde al suo checksum"
        case payloadLayout = "Il nostro sistema è stato compilato per questo posto"
        case payloadPadding = "Lo spazio dopo il nostro sistema è vuoto"
        case radioHeading = "La parte radio ha l'intestazione giusta"
        case radioSum = "La parte radio corrisponde al suo checksum"
        case radioSame = "La parte radio è quella di RayNeo dallo stesso file"
        case latch = "L'avvio di prova è armato"
        case footer = "Il segno di chiusura è giusto"
        case footerPadding = "Lo spazio prima del segno di chiusura è vuoto"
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
                findings[check] = Finding(check: check, passed: false, reason: (error as? InstallFault)?.words ?? "Non si è potuto controllare.")
            }
        }
        look(stock, candidate, folder, check)
        return Check.allCases.map { findings[$0] ?? Finding(check: $0, passed: false, reason: "Non si è potuto controllare.") }
    }

    private func look(_ stockURL: URL, _ candidateURL: URL, _ folder: URL, _ check: (Check, String, () throws -> Bool) -> Void) {
        check(.stockFile, "Il file di RayNeo è un altro, o è danneggiato.") {
            InstallBytes.sha256(try InstallBytes.mapped(stockURL)) == layout.stockSHA256
        }
        let stockCopy = folder.appendingPathComponent("audit-stock.bin"), imageCopy = folder.appendingPathComponent("audit-image.bin")
        defer { for file in [stockCopy, imageCopy] { try? FileManager.default.removeItem(at: file) } }

        // Both are walked once, side by side. The main images are too large to hold; they go to files.
        guard let stock = try? InstallZip(stockURL), let candidate = try? InstallZip(candidateURL) else {
            return check(.wholeMembers, "Il pacchetto o il file di RayNeo non si apre.") { false }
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
        check(.wholeMembers, "Danneggiati: \(damaged.joined(separator: ", ")).") { damaged.isEmpty }
        check(.sameMembers, "Mancano file, ce ne sono in più o sono in un altro ordine.") { stock.members.map(\.name) == candidate.members.map(\.name) }

        guard let before = try? InstallImage(unpacking: layout.mainMember, of: stock, to: stockCopy),
              let after = try? InstallImage(imageCopy) else { return }
        if before.data != after.data { changed.append(layout.mainMember) }
        check(.changedMembers, "Cambiati: \(changed.sorted().joined(separator: ", ")).") {
            changed.sorted() == [layout.listMember, layout.mainMember].sorted()
        }

        if let old = rows(stock), let new = rows(candidate) {
            check(.listLength, "Ha \(new.count) righe invece di \(old.count).") { old.count == new.count }
            let pairs = zip(old, new).map { (name: $0["Name"] as? String, old: $0, new: $1) }
            check(.mainRow, "La riga dice un'altra cosa.") {
                let main = pairs.filter { $0.name == layout.mainMember }
                return !main.isEmpty && main.allSatisfy { pair in
                    var wanted = pair.old
                    wanted["Size"] = after.data.count
                    wanted["Md5"] = InstallBytes.hex(Insecure.MD5.hash(data: after.data))
                    return NSDictionary(dictionary: wanted).isEqual(to: pair.new)
                }
            }
            let others = pairs.filter { $0.name != layout.mainMember && !NSDictionary(dictionary: $0.old).isEqual(to: $0.new) }
            check(.otherRows, "Cambiati: \(others.map { $0.name ?? "una riga senza nome" }.joined(separator: ", ")).") { others.isEmpty }
        }

        check(.imageSize, "È di \(after.data.count) byte invece di \(layout.total).") { after.data.count == layout.total }
        check(.stockFits, "Il firmware di RayNeo è troppo lungo.") { before.data.count <= layout.mux }
        check(.stockBytes, "Sono cambiati altri byte del firmware di RayNeo.") {
            let allowed = Set(layout.patchPlaces.flatMap { $0..<($0 + 4) })
            return try before.differences(from: after).allSatisfy(allowed.contains)
        }
        check(.stockEntry, "È un altro indirizzo.") { try before.word(layout.entryAt) == layout.stockEntry }
        check(.newEntry, "Porta altrove.") { try after.word(layout.entryAt) == layout.muxEntry }
        check(.stockCalls, "Una chiamata va altrove nel firmware di RayNeo.") {
            try layout.hooks.allSatisfy { try before.call(at: $0.at, base: layout.base) == $0.before }
        }
        check(.newCalls, "Una chiamata non arriva al selettore di avvio.") {
            try layout.hooks.allSatisfy { try after.call(at: $0.at, base: layout.base) == $0.after }
        }
        check(.stockPadding, "C'è dentro qualcosa.") { try after.blank(before.data.count, layout.mux) }

        check(.payloadMark, "Manca il suo segno.") { try after.word(layout.payload) == layout.payloadMagic }
        let length = (try? after.word(layout.payload + 8)).map(Int.init) ?? 0
        let proper = (4096...layout.payloadMost).contains(length) && length % 4 == 0
        check(.payloadLength, "Dice \(length) byte.") { proper }
        if proper {
            check(.payloadSum, "È danneggiato.") {
                let start = layout.payload
                return try after.sum([start..<(start + 0x20), (start + 0x24)..<(start + length)]) == after.word(start + 0x20)
            }
            check(.payloadPadding, "C'è dentro qualcosa.") { try after.blank(layout.payload + length, layout.radio) }
        }
        check(.payloadLayout, "È stato compilato per un altro posto.") {
            try after.word(layout.payload + 0x64) == layout.base + UInt32(layout.payload) + 0x15
        }

        let radio = (layout.radio + 16)..<(layout.radio + 16 + layout.radioSize)
        check(.radioHeading, "Segno o lunghezza sbagliati.") {
            try after.word(layout.radio) == layout.radioMagic && after.word(layout.radio + 4) == UInt32(layout.radioSize)
        }
        check(.radioSum, "È danneggiato.") { try after.sum([radio]) == after.word(layout.radio + 8) }
        check(.radioSame, "Non è quello del file di RayNeo.") {
            let ours = try after.bytes(radio)
            return try ours == stock.read(layout.radioMember) && InstallBytes.sha256(ours) == layout.radioSHA256
        }

        check(.latch, "Il suo posto non è vuoto.") { try after.blank(layout.latch, layout.footer) }
        check(.footer, "Manca o è sbagliato.") {
            try [after.word(layout.total - 8), after.word(layout.total - 4)] == layout.footerWords
        }
        check(.footerPadding, "C'è dentro qualcosa.") { try after.blank(layout.footer, layout.total - 8) }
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
        guard range.lowerBound >= 0, range.upperBound <= data.count else { throw InstallFault.damaged("Il firmware è troppo corto.") }
        return data.subdata(in: range)
    }

    func word(_ at: Int) throws -> UInt32 {
        guard at >= 0, at + 4 <= data.count else { throw InstallFault.damaged("Il firmware è troppo corto.") }
        return data.withUnsafeBytes { UInt32(littleEndian: $0.loadUnaligned(fromByteOffset: at, as: UInt32.self)) }
    }

    /// Whether everything from `start` up to `end` is 0xFF, as flash is after it was erased.
    func blank(_ start: Int, _ end: Int) throws -> Bool {
        guard start >= 0, start <= end, end <= data.count else { throw InstallFault.damaged("Il firmware è troppo corto.") }
        guard start < end else { return true }
        return data.withUnsafeBytes { all in
            let first = all.baseAddress! + start
            return all[start] == 0xFF && memcmp(first, first + 1, end - start - 1) == 0
        }
    }

    /// The CRC-32 over these ranges, one after the other.
    func sum(_ ranges: [Range<Int>]) throws -> UInt32 {
        guard ranges.allSatisfy({ $0.lowerBound >= 0 && $0.upperBound <= data.count }) else { throw InstallFault.damaged("Il firmware è troppo corto.") }
        return data.withUnsafeBytes { all in ranges.reduce(0) { InstallBytes.crc32(UnsafeRawBufferPointer(rebasing: all[$1]), from: $0) } }
    }

    /// Where `other` has another byte than this one, over the length of this one.
    func differences(from other: InstallImage) throws -> [Int] {
        guard other.data.count >= data.count else { throw InstallFault.damaged("Il firmware è troppo corto.") }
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
