import CryptoKit
import Foundation

/// The public halves of the keys that releases of io-local are signed with, in base64. The private
/// halves are the owner's and are on no server (io-local/RELEASING.md). More than one while a new key takes
/// over from an old one. With none, Lens fetches no release at all.
enum ReleaseKeys {
    static let all: [String] = ["DH79U0DoIKzz+BtiVAGnPlVjjtm22lwBWN0fpNRenG0="]
}

/// The name of an io-local build: "io-local 261229.2155", the date and the time it was made.
struct ReleaseVersion: Comparable, Sendable, Hashable {
    let name: String
    private let stamp: Int

    init?(_ name: String) {
        guard name.wholeMatch(of: /io-local [0-9]{6}\.[0-9]{4}/) != nil, let stamp = Int(name.suffix(11).filter(\.isNumber)) else { return nil }
        (self.name, self.stamp) = (name, stamp)
    }

    /// Of its release on GitHub.
    var tag: String { name.replacingOccurrences(of: " ", with: "-") }
    static func < (a: Self, b: Self) -> Bool { a.stamp < b.stamp }

    /// What this version is to glasses that call themselves `running`.
    enum Standing: Equatable { case newer, current, older, notOurs, unknown }

    func standing(on running: String?) -> Standing {
        guard let running else { return .unknown }
        // "iOrange" is what builds before the firmware was renamed call themselves; those, and io-local with
        // no date, are from before the first release.
        guard ["io-local", "iOrange"].contains(where: running.contains) else { return .notOurs }
        guard let running = Self(running) else { return .newer }
        return self == running ? .current : running < self ? .newer : .older
    }
}

/// A release whose signature was good and that this Lens can use. There is no other way to get one.
struct PublishedRelease: Sendable, Equatable {
    let version: ReleaseVersion
    let install: InstallRelease
    /// The checksum in the io-local file's own heading, which the glasses compare.
    let crc32: UInt32
    let notes: String
    /// Older releases that may be offered, newest first.
    let earlier: [ReleaseVersion]

    enum Problem: LocalizedError, Equatable {
        case noKey, noRelease, badSignature, unreadable, newerLens, otherVersion, badPiece(String)

        var errorDescription: String? {
            switch self {
            case .noKey: "Questa versione dell'app non ha ancora una chiave per controllare le versioni del nostro sistema, quindi non ne scarica. Una versione più nuova l'avrà."
            case .noRelease: "Non è ancora stata pubblicata nessuna versione del nostro sistema."
            case .badSignature: "La versione su GitHub non è firmata da chi ha fatto il nostro sistema, oppure è stata modificata. L'app non la usa."
            case .unreadable: "La versione su GitHub è firmata, ma la sua descrizione non torna. L'app non la usa."
            case .newerLens: "Questa versione del nostro sistema richiede un'app più nuova. Prima aggiorna l'app."
            case .otherVersion: "GitHub ha mandato una versione diversa da quella chiesta."
            case .badPiece(let name): "\(name) da GitHub non è quello della versione firmata, oppure è arrivato danneggiato."
            }
        }
    }

    private struct Extra: Decodable {
        struct Payload: Decodable { let crc32: UInt32 }
        let format: Int
        let min_lens: Int
        let notes: String
        let earlier: [String]
        let payload: Payload
    }

    /// Nothing in `text` is looked at before its signature is found good.
    init(text: Data, signature: Data, keys: [String], lens: Int, layout: InstallLayout = InstallLayout()) throws {
        guard !keys.isEmpty else { throw Problem.noKey }
        let good = keys.contains { key in
            guard let raw = Data(base64Encoded: key), let key = try? Curve25519.Signing.PublicKey(rawRepresentation: raw) else { return false }
            return key.isValidSignature(signature, for: text)
        }
        guard good else { throw Problem.badSignature }
        struct Format: Decodable { let format: Int }
        guard let format = try? JSONDecoder().decode(Format.self, from: text) else { throw Problem.unreadable }
        guard format.format == 1 else { throw Problem.newerLens }
        guard let extra = try? JSONDecoder().decode(Extra.self, from: text), let install = try? JSONDecoder().decode(InstallRelease.self, from: text),
              let version = ReleaseVersion(install.version) else { throw Problem.unreadable }
        // A Lens run from Xcode is build 1.
        guard lens >= extra.min_lens || lens == 1 else { throw Problem.newerLens }
        let earlier = extra.earlier.compactMap(ReleaseVersion.init)
        // The stock file is pinned in Lens as well: a stolen signing key cannot put another in its place.
        guard install.layout == layout.name, install.stock.sha256 == layout.stockSHA256, install.stock.version == StockVersion.supportedName,
              (4096...layout.payloadMost).contains(install.payload.size), (64...layout.muxMost).contains(install.mux.size),
              earlier.count == extra.earlier.count, earlier.allSatisfy({ $0 < version }) else { throw Problem.unreadable }
        (self.version, self.install, crc32, notes, self.earlier) = (version, install, extra.payload.crc32, extra.notes, earlier)
    }
}

/// The releases of io-local on GitHub, as anybody can fetch them: no account, no token.
struct PublishedReleases: Sendable {
    enum File: String, Sendable, CaseIterable {
        case description = "release.json"
        case signature = "release.json.sig"
        case mux = "io-local-mux.bin"
        case payload = "io-local-payload.bin"
    }

    static let home = URL(string: "https://github.com/nelssec/io-local/releases")!
    /// GitHub itself, and where it keeps the files of releases: the second until 2025, the third since.
    static let hosts: Set = ["github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com"]

    var web = InstallWeb(server: "GitHub", hosts: PublishedReleases.hosts)
    var keys = ReleaseKeys.all
    /// This Lens's build number.
    var lens = Int(Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "") ?? 0
    /// The last description and its tag, so that an unchanged one is not sent again.
    var cache = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("io-local-release.json")
    var layout = InstallLayout()

    /// Il nostro firmware sta dentro l'app: ce lo mette `installatore/prepara.py` sul PC. Se c'è, vale solo
    /// quello e in rete non si va. La firma si controlla lo stesso.
    var inside: URL? = Bundle.main.url(forResource: "release", withExtension: "json")?.deletingLastPathComponent()

    private struct Kept: Codable { var etag: String, text: Data, signature: Data }

    /// The newest release.
    func latest() async throws -> PublishedRelease {
        guard !keys.isEmpty else { throw PublishedRelease.Problem.noKey }
        if let inside {
            return try read(Data(contentsOf: inside.appendingPathComponent(File.description.rawValue)), Data(contentsOf: inside.appendingPathComponent(File.signature.rawValue)))
        }
        let url = Self.home.appending(path: "latest/download/\(File.description.rawValue)")
        // What is kept is checked again like anything else: a file is not trusted for lying here.
        if let kept = (try? Data(contentsOf: cache)).flatMap({ try? JSONDecoder().decode(Kept.self, from: $0) }), let release = try? read(kept.text, kept.signature) {
            let sink = InstallMemorySink(most: Self.most(.description), server: web.server)
            let reply = try await get(url, ["If-None-Match": kept.etag], sink)
            return reply.statusCode == 304 ? release : try await finish(sink.data, reply)
        }
        try? FileManager.default.removeItem(at: cache)
        let sink = InstallMemorySink(most: Self.most(.description), server: web.server)
        let reply = try await get(url, [:], sink)
        return try await finish(sink.data, reply)
    }

    /// One release by its version, for an update or an older one the user asked for.
    func release(_ version: ReleaseVersion) async throws -> PublishedRelease {
        guard !keys.isEmpty else { throw PublishedRelease.Problem.noKey }
        let release = try read(await file(.description, of: version), await file(.signature, of: version))
        guard release.version == version else { throw PublishedRelease.Problem.otherVersion }
        return release
    }

    /// One of the project's two files, exactly as the signed description has it.
    func piece(_ file: File, of release: PublishedRelease) async throws -> Data {
        let wanted = file == .mux ? release.install.mux : release.install.payload
        let data = try await self.file(file, of: release.version)
        guard data.count == wanted.size, InstallBytes.sha256(data) == wanted.sha256,
              file == .mux || (data.prefix(4) == InstallBytes.little(layout.payloadMagic) && data.dropFirst(0x20).prefix(4) == InstallBytes.little(release.crc32)) else {
            throw PublishedRelease.Problem.badPiece(file.rawValue)
        }
        return data
    }

    private func finish(_ text: Data, _ reply: HTTPURLResponse) async throws -> PublishedRelease {
        // Only to know where the signature is. The version is one of digits only, and nothing else is read yet.
        struct Named: Decodable { let version: String }
        guard let version = (try? JSONDecoder().decode(Named.self, from: text)).flatMap({ ReleaseVersion($0.version) }) else {
            throw PublishedRelease.Problem.badSignature
        }
        let signature = try await file(.signature, of: version), release = try read(text, signature)
        if let etag = reply.value(forHTTPHeaderField: "ETag"), let kept = try? JSONEncoder().encode(Kept(etag: etag, text: text, signature: signature)) {
            try? kept.write(to: cache, options: .atomic)
        }
        return release
    }

    private func read(_ text: Data, _ signature: Data) throws -> PublishedRelease {
        try PublishedRelease(text: text, signature: signature, keys: keys, lens: lens, layout: layout)
    }

    private func file(_ file: File, of version: ReleaseVersion) async throws -> Data {
        if let inside { return try Data(contentsOf: inside.appendingPathComponent(file.rawValue)) }
        let sink = InstallMemorySink(most: Self.most(file), server: web.server)
        do {
            _ = try await web.get(Self.home.appending(path: "download/\(version.tag)/\(file.rawValue)"), into: sink)
        } catch let problem as InstallWebProblem where file == .signature && problem.kind == .status(404) {
            throw PublishedRelease.Problem.badSignature
        }
        return sink.data
    }

    private func get(_ url: URL, _ headers: [String: String], _ sink: InstallMemorySink) async throws -> HTTPURLResponse {
        do {
            return try await web.get(url, headers: headers, into: sink)
        } catch let problem as InstallWebProblem where problem.kind == .status(404) {
            throw PublishedRelease.Problem.noRelease
        }
    }

    private static func most(_ file: File) -> Int {
        switch file {
        case .description: 128 << 10
        case .signature: 1 << 10
        case .mux, .payload: 1 << 20
        }
    }
}
