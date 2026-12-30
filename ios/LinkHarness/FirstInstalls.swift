import CryptoKit
import Foundation

/// The stand-in stock glasses, reached as the app reaches the real ones.
@MainActor private final class LinkedGlasses: InstallGlasses {
    let glasses: StockGlasses
    init(_ glasses: StockGlasses) { self.glasses = glasses }

    private var session: GlassesSession?
    private func open() async throws -> GlassesSession {
        if let session { return session }
        let made = GlassesSession(transport: glasses, phone: phone, timeout: .seconds(2))
        try await made.signIn()
        session = made
        return made
    }
    func look(packageBytes: Int) async throws -> InstallLook { try await FirstInstallLink.look(open(), packageBytes) }
    func send(_ package: InstallHandover, progress: @escaping @Sendable (InstallSending) -> Void) async throws {
        try await FirstInstallLink.send(open(), package, progress)
    }
}

/// The first install with no desktop, whole: a signed release from a stand-in for GitHub, a made-up stock file
/// from a stand-in for RayNeo's server, the package made as on the phone, and glasses that pull it.
@MainActor func firstInstallTests() async {
    let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("lens-first-install-\(UUID().uuidString)")
    defer { try? FileManager.default.removeItem(at: scratch) }
    let servers = StandInServers()
    var made: Case?

    @MainActor func flow(_ glasses: StockGlasses, _ c: Case) -> FirstInstall {
        FirstInstall(glasses: LinkedGlasses(glasses), releases: StandInServers.releases(cache: scratch.appendingPathComponent("cache.json"), layout: c.layout),
                     stock: StandInServers.stockFile(c), folder: scratch.appendingPathComponent("work"), layout: c.layout, freeSpace: { _ in .max })
    }

    await test("a first install with no desktop ends in the same bytes on the glasses as the desktop's package") {
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        let c = try MadeUp.make(in: scratch)
        made = c
        servers.stock = try Data(contentsOf: c.stock)
        try servers.publish(c, "io-local 261229.2155")
        servers.start()
        let desktop = try InstallZip(c.wanted!)
        // From 1.0.8.22, and as a trial from a newer one.
        for version in ["Strix OS 1.0.8.22", "Strix OS 1.0.9.8"] {
            let glasses = StockGlasses(phone: phone)
            await glasses.set(firmware: version, piece: 60_000)
            let install = flow(glasses, c)
            await install.begin()
            if version.hasSuffix("9.8") {
                try expect(install.stage == .trial("1.0.9.8"), "\(install.stage)")
                install.accept(FirstInstall.trialWord)
            }
            await install.agree(.download(mobileData: true))
            try expect(install.stage == .ready, "\(install.stage)")
            try expect(await glasses.startsSeen == 0, "the update was started before it was confirmed")
            await install.install(typed: install.confirmation)
            try expect(install.stage == .installing, "\(install.stage)")
            let received = await glasses.received
            try expect(received.count == desktop.members.count - 1, "\(received.count) files")
            for (name, data) in received { try expect(try data == desktop.read(name), "\(name) differs from the desktop's") }
            try expect(await glasses.told == "Strix OS 1.0.8.22", "told \(await glasses.told ?? "nothing")")
        }
        try expect(!FileManager.default.fileExists(atPath: scratch.appendingPathComponent("work").path), "something is left")
    }
    await test("glasses that answer the first questions in an unknown way, or not at all, are left alone") {
        guard let c = made else { throw Failed(message: "no made-up stock file") }
        servers.start()
        for odd in [StockGlasses.Oddity.otherWords, .silent] {
            let glasses = StockGlasses(phone: phone)
            await glasses.set(firmware: "Strix OS 1.0.9.8", oddity: odd)
            let install = flow(glasses, c)
            await install.begin()
            guard case .stopped(let words) = install.stage, words.contains("Nothing was changed") else { throw Failed(message: "\(odd): \(install.stage)") }
            await install.agree(.download(mobileData: true))
            try expect(await glasses.startsSeen == 0 && StandIn.requests.isEmpty, "something was started or fetched")
        }
    }
    await test("glasses that change between the question and the install are asked again, and refused") {
        guard let c = made else { throw Failed(message: "no made-up stock file") }
        for change in [("Strix OS 1.0.9.8", 80), ("Strix OS 1.0.8.22", 30)] {
            let glasses = StockGlasses(phone: phone), install = flow(glasses, c)
            await install.begin()
            await install.agree(.chosen(c.stock))
            try expect(install.stage == .ready, "\(install.stage)")
            await glasses.set(firmware: change.0)
            await glasses.setBattery(change.1)
            await install.install(typed: install.confirmation)
            guard case .failed = install.stage else { throw Failed(message: "\(install.stage)") }
            try expect(await glasses.startsSeen == 0, "the update was started")
        }
    }
}
