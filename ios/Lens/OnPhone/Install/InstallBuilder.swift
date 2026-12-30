import CryptoKit
import Foundation

/// A finished first-install package, on disk. It holds RayNeo's firmware: it stays on this phone.
struct InstallPackage: Sendable {
    /// How the finished zip was found to be the published package. Either way every check of the
    /// audit passed. The glasses are sent the files in the zip and never the zip.
    enum Match: String, Sendable {
        /// The zip itself is the published one, byte for byte.
        case sameZip = "lo stesso zip"
        /// The zip was packed differently, as another version of iOS may do, but every file in it is
        /// the published one, byte for byte.
        case sameContents = "lo stesso contenuto, compresso in modo diverso"
    }

    let url: URL
    let match: Match
    /// The firmware name the glasses are told to expect.
    let version: String
    /// Of the zip at `url`. With `.sameZip` it is the one in the desktop's audit report.
    let sha256: String
    /// What the glasses make room for.
    let size: Int
    /// Of the main firmware alone.
    let imageSHA256: String
    let audit: [InstallAudit.Finding]

    /// The file list and the files as the glasses ask for them: what `FirmwarePackage` takes.
    /// About 20 MB in memory. The zip's hash is checked again, as it may have lain here a while.
    func contents() throws -> (list: Data, members: [String: Data]) {
        do {
            let data = try InstallBytes.mapped(url)
            guard InstallBytes.sha256(data) == sha256 else { throw InstallFault.damaged("Il pacchetto salvato è cambiato.") }
            let zip = try InstallZip(data), names = InstallLayout()
            var members: [String: Data] = [:]
            for member in zip.members where member.name != names.listMember { members[member.name] = try zip.read(member.name) }
            return (try zip.read(names.listMember), members)
        } catch let fault as InstallFault {
            throw InstallProblem(step: .result, words: fault.words)
        }
    }
}

/// Makes the package for the first install of io-local on the phone: the user's own copy of RayNeo's
/// update file for 1.0.8.22, with the project's two files added. The same steps as
/// `io-local/build-candidate.sh` on the desktop, and the same files, byte for byte; the zip around
/// them is the same too where iOS packs as Python does.
///
/// It fetches nothing and does not talk to the glasses. There is a package at `output` only if every
/// input was the expected one, every check of the audit passed, and the zip or else every single file in
/// it has the published hash (`match`).
struct InstallBuilder: Sendable {
    typealias Step = InstallProblem.Step

    /// RayNeo's zip, from anywhere the app may read. It is only read.
    let stock: URL
    let mux: URL
    let payload: URL
    /// The caller has checked who signed it.
    let release: InstallRelease
    /// Where the finished zip goes. One that is there already is replaced, and only by a good one.
    let output: URL
    /// Its own folder is made in here, and removed at the end. On the same volume as `output`.
    var workIn = FileManager.default.temporaryDirectory
    /// Only tests with a made-up stock file change this.
    var layout = InstallLayout()
    /// How hard the zip is packed; tests choose another to get other bytes for the same contents.
    var level: Int32?
    /// How many bytes are free where a file is; tests answer for it.
    var freeSpace: @Sendable (URL) -> Int64? = {
        (try? $0.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]))?.volumeAvailableCapacityForImportantUsage
    }

    private static let folderName = "lens-install-work"
    private static let busy = NSLock()

    /// The most room it takes while it works, the finished package included: RayNeo's file, the
    /// package, and both main images side by side for the audit.
    static func spaceNeeded(for release: InstallRelease) -> Int64 {
        Int64(release.stock.size + release.result.size + 2 * release.image.size + (2 << 20))
    }

    /// Away from the caller's thread: it takes seconds. Can be cancelled between files.
    func build(progress: @escaping @Sendable (Step) -> Void = { _ in }) async throws -> InstallPackage {
        let work = Task.detached(priority: .userInitiated) { try make(progress) }
        return try await withTaskCancellationHandler { try await work.value } onCancel: { work.cancel() }
    }

    private func make(_ progress: (Step) -> Void) throws -> InstallPackage {
        guard Self.busy.try() else { throw InstallProblem(step: .release, words: "Si sta già preparando un altro pacchetto.") }
        defer { Self.busy.unlock() }
        /// Whatever goes wrong inside belongs to this step.
        func step<T>(_ step: Step, _ body: () throws -> T) throws -> T {
            try Task.checkCancellation()
            progress(step)
            do { return try autoreleasepool(invoking: body) } catch let fault as InstallFault { throw InstallProblem(step: step, words: fault.words) }
        }

        // One fixed name: what a build left that iOS ended half way is gone with the next one.
        let folder = workIn.appendingPathComponent(Self.folderName, isDirectory: true)
        let files = FileManager.default
        try? files.removeItem(at: folder)
        defer { try? files.removeItem(at: folder) }

        try step(.release) { try checkRelease() }
        try step(.space) {
            let needed = Self.spaceNeeded(for: release)
            if let free = freeSpace(workIn), free < needed {
                throw InstallFault.damaged("Servono \(needed / 1_000_000 + 1) MB liberi, e questo iPhone ne ha \(max(0, free) / 1_000_000).")
            }
            do {
                try files.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
            } catch CocoaError.fileWriteOutOfSpace {
                throw InstallFault.full
            } catch {
                throw InstallFault.damaged("Non c'è un posto dove lavorare.")
            }
        }
        let (mux, payload) = try step(.pieces) {
            (try piece(self.mux, release.mux, most: layout.muxMost, "Il selettore di avvio"),
             try piece(self.payload, release.payload, most: layout.payloadMost, "Il firmware io-local"))
        }
        let stockCopy = folder.appendingPathComponent("stock.zip")
        let zip = try step(.stock) {
            try copyStock(to: stockCopy)
            return try InstallZip(stockCopy)
        }
        let image = folder.appendingPathComponent("image.bin")
        try step(.image) { try writeImage(from: zip, mux: mux, payload: payload, to: image) }
        let list = try step(.list) { try newList(from: zip.read(layout.listMember)) }

        let made = folder.appendingPathComponent("package.zip")
        try step(.packing) {
            let writer = try level.map { try InstallZipWriter(made, level: $0) } ?? InstallZipWriter(made)
            for member in zip.members {
                try Task.checkCancellation()
                try autoreleasepool {
                    switch member.name {
                    case layout.mainMember: try writer.add(member, InstallBytes.mapped(image))
                    case layout.listMember: try writer.add(member, list)
                    default: try writer.add(member, zip.read(member.name))
                    }
                }
            }
            try writer.finish()
            try? files.removeItem(at: image)
        }
        let audit = try step(.audit) {
            let findings = InstallAudit(layout: layout).run(stock: stockCopy, candidate: made, workIn: folder)
            if let bad = findings.first(where: { !$0.passed }) {
                throw InstallFault.damaged("Un controllo non è passato: \(bad.name). \(bad.reason)")
            }
            return findings
        }
        let (match, size, sha256) = try step(.result) {
            let data = try InstallBytes.mapped(made)
            return (try Self.match(data, release), data.count, InstallBytes.sha256(data))
        }
        try step(.saving) {
            var made = made
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try? made.setResourceValues(values)
            guard rename(made.path, output.path) == 0 else { throw InstallFault.last() }
        }
        return InstallPackage(
            url: output, match: match, version: release.stock.version, sha256: sha256, size: size,
            imageSHA256: release.image.sha256, audit: audit
        )
    }

    /// Whether a finished zip is the published package, and by which of the two ways. The audit is
    /// apart from this and comes first.
    static func match(_ data: Data, _ release: InstallRelease) throws -> InstallPackage.Match {
        if data.count == release.result.size, InstallBytes.sha256(data) == release.result.sha256 { return .sameZip }
        let made = try InstallZip(data)
        guard !release.members.isEmpty, made.members.map(\.name) == release.members.map(\.name) else {
            throw InstallFault.damaged("Il pacchetto finito non ha i file pubblicati.")
        }
        for (member, wanted) in zip(made.members, release.members) {
            var hash = SHA256()
            if member.size == wanted.size { try made.unpack(member) { hash.update(bufferPointer: $0) } }
            guard member.size == wanted.size, InstallBytes.hex(hash.finalize()) == wanted.sha256 else {
                throw InstallFault.damaged("\(member.name) nel pacchetto finito non è quello pubblicato.")
            }
        }
        return .sameContents
    }

    /// The description may only say what this layout allows: the numbers in it are not trusted further.
    private func checkRelease() throws {
        guard release.layout == layout.name, release.stock.sha256 == layout.stockSHA256 else {
            throw InstallFault.damaged("Questa versione non è fatta per la 1.0.8.22 di RayNeo.")
        }
        guard release.image.size == layout.total, release.image.patches.map(\.at).sorted() == layout.patchPlaces,
              release.image.patches.allSatisfy({ InstallBytes.unhex($0.was)?.count == 4 && InstallBytes.unhex($0.bytes)?.count == 4 }),
              // The main firmware and the file list are described twice, and must be the same both times.
              release.members.filter({ $0.name == layout.mainMember }) == [.init(name: layout.mainMember, size: release.image.size, sha256: release.image.sha256)],
              release.members.filter({ $0.name == layout.listMember }).map(\.sha256) == [release.image.manifestSHA256],
              (1...InstallZip.mostBytes).contains(release.stock.size), (1...2 * InstallZip.mostBytes).contains(release.result.size) else {
            throw InstallFault.damaged("I suoi numeri non tornano.")
        }
    }

    /// One of the project's own files, small enough to hold.
    private func piece(_ url: URL, _ wanted: InstallRelease.Piece, most: Int, _ name: String) throws -> Data {
        guard (64...most).contains(wanted.size) else { throw InstallFault.damaged("\(name) ha una dimensione impossibile.") }
        let wrong = InstallFault.damaged("\(name) non è quello della versione pubblicata, oppure è danneggiato.")
        var data = Data(capacity: wanted.size)
        try InstallBytes.stream(url) {
            guard data.count + $0.count <= wanted.size else { throw wrong }
            data.append(contentsOf: $0)
        }
        guard data.count == wanted.size, InstallBytes.sha256(data) == wanted.sha256 else { throw wrong }
        return data
    }

    /// Work on a copy of our own, so that what was checked is what is used. Until its hash is right,
    /// nothing in it is looked at.
    private func copyStock(to copy: URL) throws {
        let opened = stock.startAccessingSecurityScopedResource()
        defer { if opened { stock.stopAccessingSecurityScopedResource() } }
        let wrong = InstallFault.damaged("Non è il file originale di RayNeo per la 1.0.8.22, oppure non è intero.")
        let file = try InstallFile(create: copy)
        var hash = SHA256()
        try InstallBytes.stream(stock) {
            guard file.size + $0.count <= release.stock.size else { throw wrong }
            hash.update(bufferPointer: $0)
            try file.write($0)
        }
        guard file.size == release.stock.size, InstallBytes.hex(hash.finalize()) == layout.stockSHA256 else { throw wrong }
    }

    /// RayNeo's main firmware with the three patches, then our parts and the radio part of the same
    /// file, each in its place, and 0xFF between them.
    private func writeImage(from zip: InstallZip, mux: Data, payload: Data, to url: URL) throws {
        let main = try zip.member(layout.mainMember)
        guard main.size <= layout.mux else { throw InstallFault.damaged("Il firmware di RayNeo è più lungo del previsto.") }
        let radio = try zip.read(layout.radioMember)
        guard radio.count == layout.radioSize, InstallBytes.sha256(radio) == layout.radioSHA256 else {
            throw InstallFault.damaged("La parte radio nel file di RayNeo non è quella attesa.")
        }
        let file = try InstallFile(create: url)
        try zip.unpack(main) { try file.write($0) }
        let stock = try InstallImage(url)
        for patch in release.image.patches {
            guard let was = InstallBytes.unhex(patch.was), let new = InstallBytes.unhex(patch.bytes),
                  patch.at + 4 <= stock.data.count, try stock.bytes(patch.at..<(patch.at + 4)) == was else {
                throw InstallFault.damaged("Il firmware di RayNeo ha byte diversi dal previsto a \(String(patch.at, radix: 16)).")
            }
            try file.overwrite(new, at: patch.at)
        }
        try file.fill(to: layout.mux)
        try file.write(mux)
        try file.fill(to: layout.payload)
        try file.write(payload)
        try file.fill(to: layout.radio)
        for word in [layout.radioMagic, UInt32(radio.count), radio.withUnsafeBytes { InstallBytes.crc32($0) }, 0] {
            try file.write(InstallBytes.little(word))
        }
        try file.write(radio)
        try file.fill(to: layout.total - 8)
        for word in layout.footerWords { try file.write(InstallBytes.little(word)) }

        let image = try InstallBytes.mapped(url)
        guard image.count == release.image.size, InstallBytes.sha256(image) == release.image.sha256,
              InstallBytes.hex(Insecure.MD5.hash(data: image)) == release.image.md5 else {
            throw InstallFault.damaged("Il firmware finito non è quello pubblicato.")
        }
    }

    /// The file list with the main firmware's new size and MD5. The desktop reads it and writes it
    /// again, which for RayNeo's list changes these two values and drops the newline at its end; so
    /// that is done to the text, and a list that is written in any other way is refused.
    private func newList(from old: Data) throws -> Data {
        let odd = InstallFault.damaged("L'elenco dei file di RayNeo non è scritto come previsto.")
        guard var text = String(data: old, encoding: .utf8) else { throw odd }
        let row = #"\{\n    "Name": "\#(NSRegularExpression.escapedPattern(for: layout.mainMember))",\n    "Size": [0-9]+,\n    "Md5": "[0-9a-f]{32}","#
        guard let place = text.range(of: row, options: .regularExpression),
              text.components(separatedBy: "\"Name\": \"\(layout.mainMember)\"").count == 2 else { throw odd }
        text.replaceSubrange(place, with: """
        {
            "Name": "\(layout.mainMember)",
            "Size": \(release.image.size),
            "Md5": "\(release.image.md5)",
        """)
        while text.last == "\n" { text.removeLast() }
        let new = Data(text.utf8)
        guard InstallBytes.sha256(new) == release.image.manifestSHA256 else { throw InstallFault.damaged("Il nuovo elenco dei file non è quello pubblicato.") }
        return new
    }
}
