import CryptoKit
import Foundation

/// Glasses that say what they are told to.
@MainActor final class PaperGlasses: InstallGlasses {
    var firmware = "Strix OS 1.0.8.22"
    var problems: [String] = []
    var lookFails: (any Error)?
    var sendFails: (any Error)?
    var looks = 0
    var got: InstallHandover?

    func look(packageBytes: Int) async throws -> InstallLook {
        looks += 1
        if let lookFails { throw lookFails }
        return InstallLook(firmware: firmware, battery: 80, problems: problems)
    }
    func send(_ package: InstallHandover, progress: @escaping @Sendable (InstallSending) -> Void) async throws {
        progress(.part(0.5))
        if let sendFails { throw sendFails }
        got = package
        progress(.installing)
    }
}

@MainActor func releaseTests() async {
    let version = "io-local 261229.2155"
    guard let c = try? MadeUp.make(in: fresh()), let stock = try? Data(contentsOf: c.stock) else { return await test("the made-up stock file") { throw Wrong(what: "not made") } }
    let servers = StandInServers()
    @MainActor func reset() throws {
        servers.files = [:]
        servers.stock = stock
        servers.stockTag = "\"one\""
        servers.instead = { _ in nil }
        try servers.publish(c, version)
        servers.start()
    }
    @MainActor func releases(_ keys: [String] = [StandInServers.publicKey], lens: Int = 100, cache: URL? = nil) throws -> PublishedReleases {
        StandInServers.releases(cache: try cache ?? fresh().appendingPathComponent("cache.json"), layout: c.layout, keys: keys, lens: lens)
    }
    @MainActor func paths() -> [String] { StandIn.requests.map { "\($0.url!.host()!)\($0.url!.path())" } }
    @MainActor func fails<E: Error & Equatable>(_ wanted: E, _ what: String = "", _ body: @MainActor () async throws -> Void) async throws {
        do { try await body() } catch let error as E where error == wanted { return } catch { throw Wrong(what: "\(what) stopped with: \(error)") }
        throw Wrong(what: "\(what) was accepted")
    }
    typealias Problem = PublishedRelease.Problem

    await test("a release is taken only with a good signature by a key in Lens") {
        try reset()
        let good = try await releases().latest()
        try expect(good.version.name == version && good.install == { var r = c.release; r.version = version; return r }(), "read as \(good)")
        // The old key still counts while a new one takes over.
        let other = Curve25519.Signing.PrivateKey().publicKey.rawRepresentation.base64EncodedString()
        _ = try await releases([other, StandInServers.publicKey]).latest()
        try await fails(Problem.badSignature, "another key") { _ = try await releases([other]).latest() }
        try await fails(Problem.badSignature, "a broken key") { _ = try await releases(["?"]).latest() }
        let tag = servers.latest, text = servers.files[tag]!["release.json"]!
        for signature in [Data(), Data(count: 64), flipped(servers.files[tag]!["release.json.sig"]!, 9)] {
            servers.files[tag]!["release.json.sig"] = signature
            try await fails(Problem.badSignature, "a signature of \(signature.count) bytes") { _ = try await releases().latest() }
        }
        servers.files[tag]!["release.json.sig"] = nil
        try await fails(Problem.badSignature, "no signature") { _ = try await releases().latest() }
        try servers.publish(c, version, text + Data(" ".utf8), signature: StandInServers.key.signature(for: text))
        try await fails(Problem.badSignature, "a changed description") { _ = try await releases().latest() }
        servers.start()
        try await fails(Problem.noKey, "a Lens without a key") { _ = try await releases([]).latest() }
        try expect(StandIn.requests.isEmpty, "asked GitHub without a key")
    }
    await test("a signed description that does not fit is refused, another stock file above all") {
        try reset()
        @MainActor func published(_ change: @escaping (inout [String: Any]) -> Void) throws { try servers.publish(c, version, StandInServers.description(c, version: version, change: change)) }
        try published { $0["format"] = 2 }
        try await fails(Problem.newerLens, "format 2") { _ = try await releases().latest() }
        try published { $0["min_lens"] = 101 }
        try await fails(Problem.newerLens, "a newer Lens needed") { _ = try await releases().latest() }
        _ = try await releases(lens: 101).latest()
        let changes: [(inout [String: Any]) -> Void] = [
            { text in var stock = text["stock"] as! [String: Any]; stock["sha256"] = String(repeating: "0", count: 64); text["stock"] = stock },
            { text in var stock = text["stock"] as! [String: Any]; stock["version"] = "Strix OS 1.0.9.8"; text["stock"] = stock },
            { $0["layout"] = "1.0.9.8" }, { $0["earlier"] = ["io-local 991231.0000"] }, { $0["earlier"] = ["../../x"] }, { $0["mux"] = nil },
        ]
        for (index, change) in changes.enumerated() {
            try published(change)
            try await fails(Problem.unreadable, "change \(index)") { _ = try await releases().latest() }
        }
    }
    await test("the project's two files must be the signed ones") {
        try reset()
        let release = try await releases().latest(), tag = servers.latest
        try expect(try await releases().piece(.payload, of: release) == Data(contentsOf: c.payload), "the payload")
        try expect(try await releases().piece(.mux, of: release) == Data(contentsOf: c.mux), "the boot switcher")
        for file in [PublishedReleases.File.mux, .payload] {
            let good = servers.files[tag]![file.rawValue]!
            for bad in [flipped(good, 500), good.dropLast(), good + Data([0]), Data()] {
                servers.files[tag]![file.rawValue] = Data(bad)
                try await fails(Problem.badPiece(file.rawValue), file.rawValue) { _ = try await releases().piece(file, of: release) }
            }
            servers.files[tag]![file.rawValue] = Data(count: 2 << 20)
            try await fails(InstallWebProblem(kind: .tooLong, server: "GitHub"), "an endless file") { _ = try await releases().piece(file, of: release) }
        }
    }
    await test("a release is newer, the same or older than what runs, and an old one can be fetched by its name only") {
        let v = ReleaseVersion(version)!
        for (running, wanted): (String?, ReleaseVersion.Standing) in [
            (version, .current), ("io-local 261229.2154", .newer), ("io-local 261228.2359", .newer), ("io-local 261229.2156", .older), ("io-local 270101.0000", .older),
            ("io-local 0.1.0", .newer), ("iOrange 0.1.0", .newer), ("Strix OS 1.0.8.22", .notOurs), (nil, .unknown),
        ] { try expect(v.standing(on: running) == wanted, "\(running ?? "nil"): \(v.standing(on: running))") }
        for bad in ["io-local 1.2", "io-local 261229.21555", "io-local 261229.2155/../x", "261229.2155", ""] { try expect(ReleaseVersion(bad) == nil, bad) }
        try reset()
        let old = "io-local 261220.1000"
        try servers.publish(c, old)
        try servers.publish(c, version, StandInServers.description(c, version: version, earlier: [old]))
        let newest = try await releases().latest()
        try expect(newest.version == v && newest.earlier == [ReleaseVersion(old)!], "\(newest.earlier)")
        try expect(try await releases().release(newest.earlier[0]).version.name == old, "the old one")
        // GitHub giving another signed release than the one asked for.
        servers.files[newest.earlier[0].tag] = servers.files[v.tag]
        try await fails(Problem.otherVersion, "another version") { _ = try await releases().release(newest.earlier[0]) }
    }
    await test("GitHub is asked plainly, and an unchanged release is not sent twice") {
        try reset()
        let store = try releases()
        _ = try await store.latest()
        try expect(paths().prefix(3) == ["github.com/nelssec/io-local/releases/latest/download/release.json", "github.com/nelssec/io-local/releases/download/io-local-261229.2155/release.json",
                                         "release-assets.githubusercontent.com/io-local-261229.2155/release.json"], "\(paths())")
        for request in StandIn.requests {
            let headers = request.allHTTPHeaderFields ?? [:]
            try expect(request.httpMethod == "GET" && headers["User-Agent"] == "Lens" && headers["Accept-Language"] == "en" && headers["Authorization"] == nil && headers["Cookie"] == nil, "\(headers)")
        }
        servers.start()
        _ = try await store.latest()
        try expect(StandIn.requests.count == 3 && StandIn.requests.last!.value(forHTTPHeaderField: "If-None-Match") != nil, "\(paths())")
        let next = "io-local 261230.0800"
        try servers.publish(c, next)
        try expect(try await store.latest().version.name == next, "a new release was missed")
        // What is kept is not trusted for lying there.
        try flipped(Data(contentsOf: store.cache), 200).write(to: store.cache)
        try expect(try await store.latest().version.name == next, "after the kept one was damaged")
    }
    await test("GitHub's failures are said plainly and leave nothing kept") {
        try reset()
        @MainActor func web(_ kind: InstallWebProblem.Kind) -> InstallWebProblem { .init(kind: kind, server: "GitHub") }
        let cases: [(StandIn.Answer, InstallWebProblem.Kind)] = [
            (.init(status: 429, headers: ["Retry-After": "600"]), .busy(minutes: 10)), (.init(status: 403), .busy(minutes: nil)), (.init(status: 500), .status(500)),
            (.init(error: URLError(.notConnectedToInternet)), .offline), (.init(error: URLError(.timedOut)), .broken), (.init(body: Data(count: 900), breaksAfter: 100), .broken),
            (.init(error: URLError(.serverCertificateUntrusted)), .insecure), (.init(status: 302, headers: ["Location": "https://example.com/release.json"]), .otherHost),
            (.init(status: 302, headers: ["Location": "http://github.com/release.json"]), .otherHost), (.init(body: Data(count: 1 << 20)), .tooLong),
        ]
        for (answer, kind) in cases {
            servers.instead = { _ in answer }
            let store = try releases()
            try await fails(web(kind), "\(kind)") { _ = try await store.latest() }
            try expect(!files.fileExists(atPath: store.cache.path), "kept something")
        }
        servers.instead = { _ in nil }
        servers.latest = ""
        try await fails(Problem.noRelease, "no release") { _ = try await releases().latest() }
        log("     \(web(.busy(minutes: 10)).localizedDescription)")
    }
    await test("each stock version has its branch") {
        for (name, wanted): (String, StockVersion) in [
            ("Strix OS 1.0.8.22", .supported), ("Strix OS 1.0.9.8", .newer("1.0.9.8")), ("Strix OS 1.0.8.23", .newer("1.0.8.23")), ("Strix OS 1.0.10.1", .newer("1.0.10.1")),
            ("Strix OS 1.0.8.13", .older("1.0.8.13")), ("Strix OS 1.0.4.12", .older("1.0.4.12")), ("io-local 261229.2155", .custom), ("iOrange 0.1.0", .custom),
            ("Strix OS 2.0.0.0", .unknown("Strix OS 2.0.0.0")), ("Strix OS 1.1.0.0", .unknown("Strix OS 1.1.0.0")), ("Strix OS 1.0.9", .unknown("Strix OS 1.0.9")),
            ("Strix OS 1.0.8.22 beta", .unknown("Strix OS 1.0.8.22 beta")), ("", .unknown("")),
        ] { try expect(StockVersion(name) == wanted, "\(name): \(StockVersion(name))") }
    }

    let file = StandInServers.stockFile(c)
    @MainActor func download(_ file: StockFile, to part: URL) async throws { try await file.download(to: part, mark: .init(), mobileData: true) { _ in } }
    await test("RayNeo's file is fetched whole, goes on where it broke off, and starts again if it changed") {
        try reset()
        var part = try fresh().appendingPathComponent("part")
        try await download(file, to: part)
        try expect(try Data(contentsOf: part) == stock && StandIn.requests.count == 1, "whole")
        // Broken off again and again: each time only the rest is asked for.
        try reset()
        part = try fresh().appendingPathComponent("part")
        servers.instead = { request in
            guard request.url!.host() == StandInServers.stockAddress.host(), StandIn.requestsCount < 5 else { return nil }
            let from = Int((request.value(forHTTPHeaderField: "Range") ?? "bytes=0-").dropFirst(6).dropLast())!
            return .init(status: from == 0 ? 200 : 206, headers: ["ETag": "\"one\"", "Content-Range": "bytes \(from)-\(stock.count - 1)/\(stock.count)"],
                         body: stock.dropFirst(from), breaksAfter: 700_000)
        }
        try await download(file, to: part)
        try expect(try Data(contentsOf: part) == stock, "the pieces do not make the file")
        try expect(StandIn.requests.dropFirst().map { $0.value(forHTTPHeaderField: "Range") ?? "" } == (1...4).map { "bytes=\(700_000 * $0)-" }, "\(StandIn.requests.map { $0.allHTTPHeaderFields ?? [:] })")
        try expect(StandIn.requests.last!.value(forHTTPHeaderField: "If-Range") == "\"one\"", "which file it goes on with")
        // The file on the server is another one by then: from the beginning.
        try reset()
        part = try fresh().appendingPathComponent("part")
        servers.instead = { _ in StandIn.requestsCount == 1 ? .init(headers: ["ETag": "\"zero\""], body: Data(count: stock.count), breaksAfter: 5000) : nil }
        try await download(file, to: part)
        try expect(try Data(contentsOf: part) == stock, "after a change")
    }
    await test("anything else than RayNeo's file is refused, and its server is not asked for more") {
        @MainActor func refused(_ answer: StandIn.Answer, _ kind: InstallWebProblem.Kind? = nil, tries: Int = 1) async throws {
            try reset()
            servers.instead = { _ in answer }
            let part = try fresh().appendingPathComponent("part")
            if let kind { try await fails(InstallWebProblem(kind: kind, server: "RayNeo's server"), "\(kind)") { try await download(file, to: part) } } else {
                try await fails(StockFile.wrong) { try await download(file, to: part) }
            }
            try expect(StandIn.requests.count == tries, "asked \(StandIn.requests.count) times")
        }
        try await refused(.init(body: flipped(stock, 1000)))
        try await refused(.init(body: stock.dropLast()))
        try await refused(.init(body: stock + Data([0])))
        try await refused(.init(headers: ["Content-Length": "-1"], body: stock + Data(count: 9)))
        try await refused(.init(status: 404), .status(404))
        try await refused(.init(status: 302, headers: ["Location": "https://example.com/stock.zip"]), .otherHost)
        try await refused(.init(error: URLError(.notConnectedToInternet)), .offline, tries: 3)
        try await refused(.init(error: URLError(.notConnectedToInternet, userInfo: [NSURLErrorNetworkUnavailableReasonKey: 1])), .mobileData)
        try expect(StockFile(address: nil).host == nil && StockFile(address: URL(string: "http://files.rayneo.example/a")).host == nil && StockFile(address: URL(string: "")).host == nil, "no download without a plain https address")
    }

    // MARK: The whole flow

    @MainActor func flow(_ glasses: PaperGlasses, _ folder: URL, free: Int64 = .max) throws -> FirstInstall {
        FirstInstall(glasses: glasses, releases: try releases(), stock: file, folder: folder, layout: c.layout, freeSpace: { _ in free })
    }
    @MainActor func empty(_ folder: URL) throws { try expect(!files.fileExists(atPath: folder.path), "left behind: \(listing(folder))") }
    @MainActor func settled() async { for _ in 0..<20 { await Task.yield() } }

    await test("nothing is fetched before the glasses were asked and the user agreed, whatever they run") {
        try reset()
        let glasses = PaperGlasses(), folder = try fresh().appendingPathComponent("work"), f = try flow(glasses, folder)
        await f.agree(.download(mobileData: true))
        await f.install(typed: "")
        try expect(f.stage == .start && glasses.looks == 0, "\(f.stage)")
        await f.begin()
        try expect(f.stage == .consent, "\(f.stage)")
        f.decline()
        try expect(f.stage == .start, "\(f.stage)")
        for (name, wanted): (String, FirstInstall.Stage) in [("io-local 261229.2155", .custom), ("Strix OS 1.0.8.13", .stopped(StockVersion.older("1.0.8.13").stop!)), ("Odd 7", .stopped(StockVersion.unknown("Odd 7").stop!))] {
            glasses.firmware = name
            await f.begin()
            try expect(f.stage == wanted, "\(name): \(f.stage)")
            await f.agree(.download(mobileData: true))
            try expect(f.stage == wanted, "went on from \(name)")
        }
        glasses.lookFails = InstallUnfamiliar(detail: "x.")
        await f.begin()
        guard case .stopped(let words) = f.stage, words.contains("Nothing was changed") else { throw Wrong(what: "\(f.stage)") }
        glasses.lookFails = Wrong(what: "no link")
        await f.begin()
        guard case .failed = f.stage else { throw Wrong(what: "\(f.stage)") }
        (glasses.lookFails, glasses.firmware, glasses.problems) = (nil, "Strix OS 1.0.8.22", ["The glasses are at 30%."])
        await f.begin()
        try expect(f.stage == .notReady(glasses.problems), "\(f.stage)")
        await f.agree(.download(mobileData: true))
        try expect(StandIn.requests.isEmpty && glasses.got == nil, "\(paths())")
        try empty(folder)
    }
    await test("a newer version goes on only after the word, and the install is told which version that was") {
        try reset()
        let glasses = PaperGlasses(), f = try flow(glasses, try fresh().appendingPathComponent("work"))
        glasses.firmware = "Strix OS 1.0.9.8"
        await f.begin()
        try expect(f.stage == .trial("1.0.9.8"), "\(f.stage)")
        for word in ["", "yes", "tria"] { f.accept(word) }
        await f.agree(.download(mobileData: true))
        try expect(f.stage == .trial("1.0.9.8") && StandIn.requests.isEmpty, "\(f.stage)")
        f.accept(" Trial ")
        try expect(f.stage == .consent, "\(f.stage)")
        await f.agree(.download(mobileData: true))
        await f.install(typed: f.confirmation)
        try expect(glasses.got?.from == "Strix OS 1.0.9.8" && glasses.got?.version == "Strix OS 1.0.8.22", "\(f.stage)")
    }
    await test("downloaded or chosen, the glasses get the desktop's files, and nothing stays on the phone") {
        let wanted = try InstallZip(c.wanted!)
        for source in [FirstInstall.Source.download(mobileData: false), .chosen(c.stock)] {
            try reset()
            let glasses = PaperGlasses(), folder = try fresh().appendingPathComponent("work"), f = try flow(glasses, folder)
            await f.begin()
            await f.agree(source)
            try expect(f.stage == .ready, "\(f.stage)")
            try empty(folder)
            try expect(paths().contains { $0.hasPrefix(StandInServers.stockAddress.host()!) } == (source == .download(mobileData: false)), "\(paths())")
            await f.install(typed: "00000000")
            try expect(f.stage == .ready && glasses.got == nil, "installed without the right letters")
            await f.install(typed: f.confirmation.uppercased())
            try expect(f.stage == .installing, "\(f.stage)")
            let got = glasses.got!
            try expect(got.list == wanted.read(c.layout.listMember) && got.members.count == wanted.members.count - 1 && got.size == c.release.result.size, "another list or size")
            for (name, data) in got.members { try expect(data == wanted.read(name), "\(name) differs") }
            f.close()
            try empty(folder)
        }
        try expect(try Data(contentsOf: c.stock) == stock, "the user's own file was touched")
    }
    await test("every failure names its step, leaves nothing, and the next try works") {
        try reset()
        let glasses = PaperGlasses(), folder = try fresh().appendingPathComponent("work"), f = try flow(glasses, folder), tag = servers.latest
        @MainActor func stops(_ words: String, _ source: FirstInstall.Source = .download(mobileData: true)) async throws {
            f.decline()
            await f.begin()
            await f.agree(source)
            guard case .failed(let said) = f.stage, said.hasPrefix(words), said.contains("othing was sent to the glasses") else { throw Wrong(what: "\(f.stage)") }
            try empty(folder)
        }
        let other = try fresh().appendingPathComponent("other.zip")
        try flipped(stock, 77).write(to: other)
        try await stops("Getting RayNeo's file: This is not the file Lens knows", .chosen(other))
        try await stops("Getting RayNeo's file: ", .chosen(folder.appendingPathComponent("none.zip")))
        servers.stock = flipped(stock, 77)
        try await stops("Getting RayNeo's file: This is not the file Lens knows")
        servers.stock = stock
        servers.files[tag]!["io-local-payload.bin"] = flipped(servers.files[tag]!["io-local-payload.bin"]!, 700)
        servers.start()
        try await stops("Getting io-local from GitHub: io-local-payload.bin")
        try expect(!paths().contains { $0.contains("rayneo") }, "RayNeo's server was asked although our own file was bad")
        try servers.publish(c, version, StandInServers.description(c, version: version) { text in
            var image = text["image"] as! [String: Any]; image["md5"] = String(repeating: "0", count: 32); text["image"] = image
        })
        try await stops("Building the firmware: ")
        try servers.publish(c, version)
        await f.again()
        try expect(f.stage == .consent, "\(f.stage)")
        await f.agree(.download(mobileData: true))
        try expect(f.stage == .ready, "\(f.stage)")
        let tight = try flow(glasses, folder, free: 20_000_000)
        await tight.begin()
        await tight.agree(.download(mobileData: true))
        guard case .failed(let said) = tight.stage, said.contains("20 MB") else { throw Wrong(what: "\(tight.stage)") }
        try empty(folder)
    }
    await test("a download that breaks off waits for the user and goes on; giving up deletes it") {
        try reset()
        let glasses = PaperGlasses(), folder = try fresh().appendingPathComponent("work"), f = try flow(glasses, folder)
        await f.begin()
        servers.instead = { request in
            guard request.url!.host() == StandInServers.stockAddress.host() else { return nil }
            return request.value(forHTTPHeaderField: "Range") == nil ? .init(headers: ["ETag": "\"one\""], body: stock, breaksAfter: 900_000) : .init(error: URLError(.networkConnectionLost))
        }
        await f.agree(.download(mobileData: true))
        guard case .paused = f.stage else { throw Wrong(what: "\(f.stage)") }
        try expect(listing(folder) == ["rayneo.zip"], "\(listing(folder))")
        servers.instead = { _ in nil }
        servers.start()
        await f.carryOn(mobileData: true)
        try expect(f.stage == .ready && StandIn.requests.map { $0.value(forHTTPHeaderField: "Range") } == ["bytes=900000-"], "\(f.stage) \(paths())")
        try empty(folder)
        f.decline()
        await f.begin()
        servers.instead = { $0.url!.host() == StandInServers.stockAddress.host() ? .init(headers: ["ETag": "\"one\""], body: stock, breaksAfter: $0.value(forHTTPHeaderField: "Range") == nil ? 900_000 : 0) : nil }
        await f.agree(.download(mobileData: true))
        guard case .paused = f.stage else { throw Wrong(what: "\(f.stage)") }
        f.close()
        try expect(f.stage == .start, "\(f.stage)")
        try empty(folder)
    }
    await test("stopped by the user at any step, it is back at the start with nothing left") {
        for wanted in ["Getting io-local", "Getting RayNeo", "Packing", "Auditing"] {
            try reset()
            let glasses = PaperGlasses(), folder = try fresh().appendingPathComponent("work"), f = try flow(glasses, folder)
            await f.begin()
            let work = Task { await f.agree(.download(mobileData: true)) }
            var seen = false
            for _ in 0..<20_000 where !seen {
                if case .working(let what, _) = f.stage, what.hasPrefix(wanted) { seen = true } else { try await Task.sleep(for: .microseconds(200)) }
            }
            try expect(seen, "\(wanted) was never shown")
            work.cancel()
            await work.value
            try expect(f.stage == .start, "\(wanted): \(f.stage)")
            try empty(folder)
        }
    }
    await test("a transfer that fails keeps the package for another try, which asks for the letters again") {
        try reset()
        let glasses = PaperGlasses(), folder = try fresh().appendingPathComponent("work"), f = try flow(glasses, folder)
        await f.begin()
        await f.agree(.download(mobileData: true))
        glasses.sendFails = Wrong(what: "gone")
        await f.install(typed: f.confirmation)
        await settled()
        guard case .failed(let words) = f.stage, words.hasPrefix("Sending to the glasses") else { throw Wrong(what: "\(f.stage)") }
        await f.again()
        try expect(f.stage == .ready, "\(f.stage)")
        glasses.sendFails = nil
        servers.start()
        await f.install(typed: f.confirmation)
        await settled()
        try expect(f.stage == .installing && glasses.got != nil && StandIn.requests.isEmpty, "\(f.stage)")
    }
}

/// The files `make_release.py` wrote from the real build, with its test key, read as Lens reads them.
@MainActor func realReleaseTests(_ c: Case) async {
    await test("real: the release the desktop's tool signed is accepted, and any changed byte is not") {
        let folder = c.payload.deletingLastPathComponent()
        let text = try Data(contentsOf: folder.appendingPathComponent("release.json")), signature = try Data(contentsOf: folder.appendingPathComponent("release.json.sig"))
        let key = try String(contentsOf: folder.appendingPathComponent("release.pub"), encoding: .utf8).trimmingCharacters(in: .whitespacesAndNewlines)
        let release = try PublishedRelease(text: text, signature: signature, keys: [key], lens: 1)
        try expect(release.install == c.release, "read differently")
        let payload = try Data(contentsOf: c.payload)
        try expect(payload.dropFirst(0x20).prefix(4) == InstallBytes.little(release.crc32), "the checksum")
        for at in stride(from: 0, to: text.count, by: 97) {
            do { _ = try PublishedRelease(text: flipped(text, at), signature: signature, keys: [key], lens: 1); throw Wrong(what: "accepted with byte \(at) changed") } catch is PublishedRelease.Problem {}
        }
        for data in [payload, text, try Data(contentsOf: c.mux)] {
            for word in ["/home/", "/Users/"] { try expect(data.range(of: Data(word.utf8)) == nil, "a home folder is in a published file") }
        }
    }
}
