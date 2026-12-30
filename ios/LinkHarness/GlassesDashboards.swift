import Foundation

/// Dashboards made in Lens, on the glasses: against the firmware's own desk, store and drawing.
/// Two layouts of the golden ones ("Clock + next thing" and "Walking"), and one that needs three parts.
private let clockNext = Data(base64Encoded: "REwBAAMMAQQTAAAAQ2xvY2sgKyBuZXh0IHRoaW5nAAAAAAYAAQYDAAIJAwACCDgADkjYAP8A/wAAAAAAAQocARQcdAAAAP8AAAABAA8IHAE4GMgA/wD/AAACAAAGADgAYAKsAf8A/wAAAAAADgg4AGw0rAH/AP8AAAIAAAEJOACsGKwBAQAABQkAAQABCDgADhTIAAIA/wAHAAEACwg4AC4srAH/AP8AAAAAAAkJOABkYKwB/2X/AAAABAABCDgADhTIAAMA/wAAAAEABgA4AC4CrAH/AP8AAAAAAAkJOAA4kKwB/2b/AQAABgAXBAEAAAAAAAIBAgIBFgVUb2RheQZUby1kb3M=")!
private let walking = Data(base64Encoded: "REwBAAEGAwMJAAAAV2Fsa2luZwAAAAAAAAAAAAAAAAAAAAYAAihQAQ4YRgD/AP8AAAAAAA0IOAAOWBgB/wAAAAAAAAABCDgAbhSsAQAAAAAAAAEADgg4AA408AD/AAEAAAIAAAEJOACMGFQBAQACBgcAAQABKJQBjxRQAAIAAgAAAAEARwYAAAAAAABHBQAAAAAAAAwBCgAAAAAAAgFIAgEKAgEO")!
private let long = Data(base64Encoded: "REwBAAEUABQCAwAATG9uZyBvbmUAAAAAAAAAAAAAAAAAABQAAQg4ADAUyAAAAP8AAAABAAEIOABGFMgAAQD/AAAAAQABCDgAXBTIAAIA/wAAAAEAAQg4AHIUyAADAP8AAAABAAEIOACIFMgABAD/AAAAAQABCDgAnhTIAAUA/wAAAAEAAQg4ALQUyAAGAP8AAAABAAEIOAAwFMgABwD/AAAAAQABCDgARhTIAAgA/wAAAAEAAQg4AFwUyAAJAP8AAAABAAEIOAByFMgACgD/AAAAAQABCDgAiBTIAAsA/wAAAAEAAQg4AJ4UyAAMAP8AAAABAAEIOAC0FMgADQD/AAAAAQABCDgAMBTIAA4A/wAAAAEAAQg4AEYUyAAPAP8AAAABAAEIOABcFMgAEAD/AAAAAQABCDgAchTIABEA/wAAAAEAAQg4AIgUyAASAP8AAAABAAEIOACeFMgAEwD/AAAAAQAlTGluZSAwIGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpaiVMaW5lIDEgYWJjZGVmZ2hpamFiY2RlZmdoaWphYmNkZWZnaGlqJUxpbmUgMiBhYmNkZWZnaGlqYWJjZGVmZ2hpamFiY2RlZmdoaWolTGluZSAzIGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpaiVMaW5lIDQgYWJjZGVmZ2hpamFiY2RlZmdoaWphYmNkZWZnaGlqJUxpbmUgNSBhYmNkZWZnaGlqYWJjZGVmZ2hpamFiY2RlZmdoaWolTGluZSA2IGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpaiVMaW5lIDcgYWJjZGVmZ2hpamFiY2RlZmdoaWphYmNkZWZnaGlqJUxpbmUgOCBhYmNkZWZnaGlqYWJjZGVmZ2hpamFiY2RlZmdoaWolTGluZSA5IGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpaiZMaW5lIDEwIGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpaiZMaW5lIDExIGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpaiZMaW5lIDEyIGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpaiZMaW5lIDEzIGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpaiZMaW5lIDE0IGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpaiZMaW5lIDE1IGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpaiZMaW5lIDE2IGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpaiZMaW5lIDE3IGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpaiZMaW5lIDE4IGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpaiZMaW5lIDE5IGFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpag==")!

@MainActor func glassesDashboardTests() async {
    let desk = DashboardDesk(session: session, keepalive: .milliseconds(150))
    /// How things stand on the glasses, after something the stand-in is told ("" for nothing).
    @MainActor func glasses(_ what: String = "") async -> String {
        let line = await responder.command("D " + what).first { $0.hasPrefix("D ") } ?? ""
        let hex = Array(line.dropFirst(2))
        return String(decoding: stride(from: 0, to: hex.count - 1, by: 2).compactMap { UInt8(String(hex[$0...$0 + 1]), radix: 16) }, as: UTF8.self)
    }
    func refused(_ words: String, _ body: () async throws -> Void) async throws {
        do { try await body() } catch let problem as DashboardFiles.Problem {
            return try expect(problem.words.contains(words), problem.words)
        }
        throw Failed(message: "let through, not: \(words)")
    }
    /// Drawn for long enough to be trusted.
    @MainActor func trusted() async {
        _ = await glasses("drawn")
        await responder.command("T 31000")
        _ = await glasses("drawn")
    }
    await wearer("home")

    await test("glasses' dashboards: none at first, and firmware without them is told apart") {
        try expect(await desk.state() == DashboardWire.State(), "\(String(describing: await desk.state()))")
        try expect(await desk.canPreview(), "cannot")
        // Older firmware has nothing for these messages and stays silent, as this one does for what it does not know.
        do { _ = try await session.dashboards(part: 5, patience: .milliseconds(300)); throw Failed(message: "answered") } catch is RNLink.Failure {}
    }

    await test("glasses' dashboards: a preview shows at once, stays while it is wanted, and home comes back") {
        try await desk.preview(clockNext)
        try expect(await glasses().hasPrefix("home=built in name= preview=1"), await glasses())
        try await desk.preview(long)
        try await desk.preview(clockNext, page: 2)
        // Told again and again that it is wanted, it outlasts the minute.
        for _ in 0..<3 {
            await responder.command("T 40000")
            try await Task.sleep(for: .milliseconds(400))
        }
        try expect(await glasses().contains("preview=1"), "ended early")
        await desk.endPreview()
        try expect(await glasses().contains("home=built in name= preview=0 saved=0,0"), await glasses())
        try expect(await desk.state()?.slots.isEmpty == true, "it was stored")
    }

    await test("glasses' dashboards: a preview ends by itself when Lens goes quiet, and when the link drops") {
        let quiet = DashboardDesk(session: session, keepalive: .seconds(1000))
        try await quiet.preview(walking)
        await responder.command("T 59000")
        try expect(await glasses().contains("preview=1"), "ended before a minute")
        await responder.command("T 2000")
        try expect(await glasses().contains("preview=0"), "still there after a minute")
        try await quiet.preview(clockNext)
        await responder.command("C 0")
        try expect(await glasses().contains("preview=0"), "still there without a link")
        await responder.command("C 1")
        await quiet.endPreview()
    }

    await test("glasses' dashboards: what is not sound is refused with the reason, and nothing changes") {
        var hostile = clockNext
        hostile[32 + 4 * Int(hostile[4]) + 16 * 2] = 99
        try await refused("a kind of widget is not known (widget 3)") { try await desk.preview(hostile) }
        try await refused("a kind of widget is not known (widget 3)") { try await desk.store(hostile, in: 1) }
        try await refused("it is not a dashboard") { try await desk.preview(Data(repeating: 0xFF, count: 200)) }
        try await refused("no such dashboard") { try await desk.store(clockNext, in: 9) }
        try await refused("no such dashboard") { try await desk.use(3) }
        try await refused("no such dashboard") { try await desk.delete(3) }
        try expect(await desk.state() == DashboardWire.State(), "something changed")
        try expect(await glasses().hasPrefix("home=built in name= preview=0"), await glasses())
    }

    await test("glasses' dashboards: stored, listed, made home, renamed and deleted") {
        let progress = Progress()
        try await desk.store(long, in: 6) { progress.note($0) }
        try await desk.store(walking, in: 2)
        try expect(progress.last == 1, "\(progress.last)")
        var state = await desk.state()
        try expect(state?.slots.map(\.id) == [2, 6] && state?.slot(2)?.name == "Walking" && state?.slot(6)?.length == long.count && state?.home == 0, "\(String(describing: state))")
        try expect(await glasses().hasPrefix("home=built in"), "home before it was chosen")
        try await desk.use(2)
        try expect(await glasses().hasPrefix("home=made name=Walking preview=0 saved=2,1"), await glasses())
        try expect(await desk.state()?.onTrial == true, "not on trial")
        await trusted()
        try expect(await glasses().contains("saved=2,0"), await glasses())
        try await desk.rename(2, to: "On foot")
        try await refused("plain letters") { try await desk.rename(2, to: "Zu Fu\u{df}") }
        state = await desk.state()
        try expect(state?.home == 2 && state?.slot(2)?.name == "On foot", "\(String(describing: state))")
        // Chosen on the glasses instead, the phone is told without asking.
        let told = Task { for await half in session.dashboardNews where half.home == 6 { return true }; return false }
        _ = await glasses("next")
        try expect(await told.value, "not told")
        try await desk.delete(6)
        try expect(await glasses().hasPrefix("home=built in name= preview=0 saved=0,0"), await glasses())
        try expect(await desk.state()?.slots.map(\.id) == [2], "\(String(describing: await desk.state()))")
    }

    await test("glasses' dashboards: kept over a restart; one that hung the glasses, or is too slow, is switched off") {
        try await desk.use(2)
        await trusted()
        try expect(await glasses("start").hasPrefix("home=made name=On foot"), await glasses())
        // The last run ended while it was drawn.
        let hung = await glasses("hung")
        try expect(hung.hasPrefix("home=built in") && hung.contains("saved=2,2") && !hung.hasSuffix("banner="), hung)
        try expect(await glasses("start").hasPrefix("home=built in"), "tried again by itself")
        try expect(await desk.state()?.switchedOff == true, "Lens is not told")
        // A restart while it is still on trial counts against it as well.
        try await desk.use(2)
        try expect(await glasses("start").hasPrefix("home=built in"), "trusted at once")
        try await desk.use(2)
        let slow = await glasses("slow")
        try expect(slow.hasPrefix("home=built in") && slow.contains("saved=2,2"), slow)
        try await desk.use(2)
        await trusted()
        let held = await glasses("held")
        try expect(held.hasPrefix("home=built in") && !held.contains("saved=0"), held)
        try expect(await desk.state()?.heldBack == true, "Lens is not told")
        try expect(await glasses("start").hasPrefix("home=made name=On foot"), "not back at the next start")
        await responder.command("T 9000")
    }

    await test("glasses' dashboards: in the first 75 seconds a store waits, and the phone with it") {
        _ = await glasses("early")
        let store = Task { try await desk.store(clockNext, in: 1) }
        try await Task.sleep(for: .milliseconds(600))
        try expect(await desk.state()?.busy == 1, "\(String(describing: await desk.state()))")
        _ = await glasses("late")
        try await store.value
        try expect(await desk.state()?.slots.map(\.id) == [1, 2], "not there")
        try await desk.use(clockNext, name: "x")
        try expect(await desk.state()?.home == 3, "not in the first free place")
        for slot in 1...3 { try await desk.delete(slot) }
        try expect(await desk.state()?.slots.isEmpty == true, "left behind")
        await wearer("home")
    }
}
