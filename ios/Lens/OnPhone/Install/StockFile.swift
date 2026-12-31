import CryptoKit
import Foundation

/// What the firmware on the glasses means for a first install.
enum StockVersion: Equatable, Sendable {
    /// The one version io-local is made for, as the glasses and the package name it.
    static let supportedName = "Strix OS 1.0.8.22"
    private static let numbers = [1, 0, 8, 22]
    /// Quella che Spare.io rimette col suo ritorno all'originale. Da qui RayNeo stessa aggiornava alla
    /// 1.0.8.22: prima si fa quel passo, col file originale intero, e solo dopo si installa il nostro.
    static let fromSpare = "1.0.8.13"

    /// 1.0.8.22 itself.
    case supported
    /// Newer, of the same family: a trial.
    case newer(String)
    case older(String)
    /// They run io-local already.
    case custom
    /// Not a name RayNeo's 1.0 firmware is known to give itself.
    case unknown(String)

    init(_ firmware: String) {
        if ["io-local", "iOrange"].contains(where: firmware.contains) { self = .custom; return }
        if firmware == Self.supportedName { self = .supported; return }
        guard let match = firmware.wholeMatch(of: /Strix OS ([0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3})/) else { self = .unknown(firmware); return }
        let name = String(match.1), parts = name.split(separator: ".").compactMap { Int($0) }
        // A 2.0 is known from other people's firmware, built on something else than RayNeo's newest.
        guard parts.count == 4 else { self = .unknown(firmware); return }
        if parts.lexicographicallyPrecedes(Self.numbers) { self = .older(name) } else if parts.starts(with: [1, 0]), parts != Self.numbers { self = .newer(name) } else { self = .unknown(firmware) }
    }

    /// Why there is no install from here, or nil where there may be one.
    var stop: String? {
        switch self {
        case .supported, .newer, .custom, .older(Self.fromSpare): nil
        case .older(let name): "I tuoi occhiali hanno la versione \(name) di RayNeo. Il nostro sistema è fatto per la 1.0.8.22, e nessuno l'ha provato partendo da una versione più vecchia. Non è cambiato niente."
        case .unknown(let name): "I tuoi occhiali dicono di avere \"\(name.prefix(60))\", che l'app non conosce. Non è cambiato niente."
        }
    }
}

/// RayNeo's own update file for 1.0.8.22. The project does not give it out: the phone fetches it from
/// RayNeo's server, or the user has it already.
struct StockFile: Sendable {
    /// The plain https address of the file on RayNeo's file server, given by the owner. The name in it is
    /// the MD5 of the file, and it is the MD5 of the copy the desktop builds from. Lens goes there only
    /// after the person agreed on the consent page, and takes the file only if its SHA-256 is the pinned one.
    /// If it is ever empty Lens offers only "Choose the file". Never an address with a sign-in or a signature in it.
    static let rayNeoAddress = "https://file-tdp-ffalcon-asia-o.api.leiniao.com/res/1342b20f/thirdapk_2f4bde68576f72cc6f624ba86b69a6b6.zip"

    var address = URL(string: StockFile.rayNeoAddress)
    var size = 11_501_289
    var sha256 = InstallLayout().stockSHA256
    /// Tests put their stand-in for the network in here.
    var configuration: @Sendable () -> URLSessionConfiguration = { .ephemeral }
    /// How long to wait before each new try after the connection broke off.
    var waits: [Duration] = [.seconds(1), .seconds(3), .seconds(8)]

    /// Its host, for the wearer to read. nil: there is no download.
    var host: String? {
        guard let address, let host = address.host(), InstallWeb.allowed(address, [host.lowercased()]) else { return nil }
        return host
    }

    static let wrong = InstallFault.damaged("Non è il file che l'app conosce, l'originale di RayNeo per la 1.0.8.22, oppure non è intero. L'ho cancellato da qui, e non è cambiato niente.")
    static let wrongPicked = InstallFault.damaged("Non è il file che l'app conosce, l'originale di RayNeo per la 1.0.8.22. Non è cambiato niente.")

    /// Fetch it to `part`, going on from what is there. Throws an `InstallWebProblem` that `passes`
    /// when the connection is gone for longer; what came so far then stays in `part` for another try.
    func download(to part: URL, mark: Mark, mobileData: Bool, progress: @escaping @Sendable (Double) -> Void) async throws {
        guard let address, let host else { throw InstallFault.damaged("L'app non conosce l'indirizzo del file di RayNeo. Scegli tu il file.") }
        let web = InstallWeb(server: "Il server di RayNeo", hosts: [host.lowercased()], mobileData: mobileData, configuration: configuration)
        var left = waits[...]
        while true {
            try Task.checkCancellation()
            let have = Self.length(part)
            if have == size { break }
            var headers: [String: String] = [:]
            if have > 0 {
                headers["Range"] = "bytes=\(have)-"
                headers["If-Range"] = mark.value
            }
            do {
                _ = try await web.get(address, headers: headers, into: StockSink(part, have: have, size: size, mark: mark, progress: progress))
                guard Self.length(part) == size else { throw InstallWebProblem(kind: .broken, server: web.server) }
            } catch let problem as InstallWebProblem where problem.kind == .status(416) && have > 0 {
                try? FileManager.default.removeItem(at: part)
            } catch let problem as InstallWebProblem where problem.passes {
                // As long as something came, it is worth going on.
                if Self.length(part) > have { left = waits[...] }
                guard problem.kind != .mobileData, let wait = left.popFirst() else { throw problem }
                try await Task.sleep(for: wait)
            }
        }
        guard try Self.hash(part) == sha256 else { throw Self.wrong }
    }

    /// Copy a file the user chose, if it is the right one. It may first have to come from iCloud.
    func take(_ picked: URL, to copy: URL) async throws {
        try await Task.detached(priority: .userInitiated) {
            let opened = picked.startAccessingSecurityScopedResource()
            defer { if opened { picked.stopAccessingSecurityScopedResource() } }
            var trouble: NSError?, outcome: Result<Void, any Error> = .failure(InstallFault.damaged("Il file non si è aperto."))
            NSFileCoordinator().coordinate(readingItemAt: picked, options: .withoutChanges, error: &trouble) { url in
                outcome = Result {
                    let file = try InstallFile(create: copy)
                    var hash = SHA256()
                    try InstallBytes.stream(url) {
                        guard file.size + $0.count <= size else { throw Self.wrongPicked }
                        hash.update(bufferPointer: $0)
                        try file.write($0)
                    }
                    guard file.size == size, InstallBytes.hex(hash.finalize()) == sha256 else { throw Self.wrongPicked }
                }
            }
            try outcome.get()
        }.value
    }

    static func length(_ url: URL) -> Int { ((try? FileManager.default.attributesOfItem(atPath: url.path))?[.size] as? Int) ?? 0 }

    private static func hash(_ url: URL) throws -> String {
        var hash = SHA256()
        try InstallBytes.stream(url) { hash.update(bufferPointer: $0) }
        return InstallBytes.hex(hash.finalize())
    }

    /// What the server calls this state of the file (its ETag or date): with it a download goes on only in the same file.
    final class Mark: @unchecked Sendable {
        private let lock = NSLock()
        private var held: String?
        var value: String? {
            get { lock.withLock { held } }
            set { lock.withLock { held = newValue } }
        }
    }
}

/// Writes an answer to the end of the file, or over it when the server starts again at the beginning.
private final class StockSink: InstallSink, @unchecked Sendable {
    private let part: URL, size: Int, mark: StockFile.Mark, progress: @Sendable (Double) -> Void
    private var have: Int
    private var handle: Int32 = -1

    init(_ part: URL, have: Int, size: Int, mark: StockFile.Mark, progress: @escaping @Sendable (Double) -> Void) {
        (self.part, self.have, self.size, self.mark, self.progress) = (part, have, size, mark, progress)
    }

    deinit { if handle >= 0 { close(handle) } }

    func began(_ reply: HTTPURLResponse) throws {
        if reply.statusCode == 206 {
            guard have > 0, reply.value(forHTTPHeaderField: "Content-Range") == "bytes \(have)-\(size - 1)/\(size)" else { throw StockFile.wrong }
        } else {
            guard reply.expectedContentLength < 0 || reply.expectedContentLength == Int64(size) else { throw StockFile.wrong }
            have = 0
            let tag = reply.value(forHTTPHeaderField: "ETag").flatMap { $0.hasPrefix("W/") ? nil : $0 }
            mark.value = tag ?? reply.value(forHTTPHeaderField: "Last-Modified")
        }
        handle = open(part.path, O_WRONLY | O_CREAT | O_CLOEXEC | (have == 0 ? O_TRUNC : 0), 0o600)
        guard handle >= 0 else { throw InstallFault.last() }
    }

    func take(_ data: Data) throws {
        guard have + data.count <= size else { throw StockFile.wrong }
        try data.withUnsafeBytes { bytes in
            var done = 0
            while done < bytes.count {
                let wrote = pwrite(handle, bytes.baseAddress! + done, bytes.count - done, off_t(have + done))
                if wrote < 0, errno == EINTR { continue }
                guard wrote > 0 else { throw InstallFault.last() }
                done += wrote
            }
        }
        have += data.count
        progress(Double(have) / Double(size))
    }
}
