import Foundation

/// What arrived of the mirror, put together as Lens does it.
@MainActor private final class Watching {
    var viewer = MirrorViewer()
    var states: [MirrorWire.State] = []
    var messages: [Data] = []
    var lost = 0
    /// Frames of the picture's own numbers that do not get here, as if the link had lost them.
    var loseNext = false
    /// Answers the glasses' "still there?".
    var answers = true
    private var task: Task<Void, Never>?

    init(_ session: GlassesSession) {
        task = Task { @MainActor [weak self] in
            for await message in session.mirror {
                guard let self else { return }
                if let state = MirrorWire.State(message) {
                    states.append(state)
                    if state.on, answers { try? await session.postHosted([MirrorWire.here]) }
                    continue
                }
                if loseNext {
                    loseNext = false
                    continue
                }
                messages.append(message)
                if viewer.take(message) == .lost { lost += 1 }
            }
        }
    }

    /// Until `done`, for three seconds.
    func wait(_ what: String, _ done: () -> Bool) async throws {
        for _ in 0..<150 {
            if done() { return }
            try await Task.sleep(for: .milliseconds(20))
        }
        throw Failed(message: "\(what): \(states.suffix(3)), \(viewer.frames) frames, \(lost) lost")
    }
}

/// The mirror against the firmware's own encoder, shell and drawing.
@MainActor func mirrorTests() async {
    let watch = Watching(session)

    /// The picture on the glasses, as the stand-in drew it.
    @MainActor func lens(_ what: String = "") async -> [UInt8] {
        let line = await responder.command("M " + what).first { $0.hasPrefix("M ") } ?? ""
        return line.utf8.dropFirst(2).map { UInt8($0 > 57 ? $0 - 87 : $0 - 48) }
    }
    /// Time passes until all of what the glasses show is here.
    @MainActor func same(_ what: String) async throws {
        for _ in 0..<20 {
            await responder.command("T 200")
            try await Task.sleep(for: .milliseconds(30))
            if await lens() == watch.viewer.pixels { return }
        }
        throw Failed(message: "\(what): not the picture on the glasses, \(watch.viewer.frames) frames, \(watch.lost) lost")
    }
    @MainActor func start(_ minutes: Int = 2) async throws {
        let had = watch.states.count
        try await session.postHosted([MirrorWire.start(minutes: minutes)])
        try await watch.wait("no answer to the start") { watch.states.count > had }
    }
    /// `true` when the glasses send nothing of the mirror for a while.
    @MainActor func quiet() async throws -> Bool {
        try await Task.sleep(for: .milliseconds(100))
        let had = (watch.messages.count, watch.states.count)
        await wearer("wake", "up", "down")
        await responder.command("T 3000")
        try await Task.sleep(for: .milliseconds(200))
        return had == (watch.messages.count, watch.states.count)
    }
    await wearer("home")
    _ = await lens("fine")

    await test("mirror: off, nothing is sent; on, Lens has the glasses' picture to the pixel, and the glasses show the mark") {
        try expect(try await quiet(), "something came while it was off")
        await wearer("wake")
        await responder.command("T 1000")
        let bare = await lens()
        try expect(bare.count == MirrorWire.width * MirrorWire.height && bare.contains { $0 > 8 }, "\(bare.count) pixels")
        try await start()
        try expect(watch.states.last?.on == true && (115...120).contains(watch.states.last?.left ?? 0), "\(watch.states)")
        try await same("the first picture")
        try expect(watch.viewer.pixels != bare, "no mark on the glasses")
        // The first piece begins a sending of all rows.
        try expect(watch.messages.first.map { $0[5] == 0 } == true && watch.lost == 0, "\(watch.lost) lost")
    }

    await test("mirror: turns and presses are followed, in frames that stay small") {
        for input in ["press", "down", "down", "up", "home"] {
            await wearer(input)
            try await same(input)
        }
        try expect(watch.lost == 0 && watch.viewer.lost == 0, "\(watch.lost) lost")
        try expect(watch.messages.allSatisfy { $0.count <= 234 }, "a piece is too long")
    }

    await test("mirror: after a lost piece nothing wrong is shown, and all rows come when asked for") {
        watch.loseNext = true
        await wearer("press")
        for _ in 0..<10 where watch.lost == 0 {
            await responder.command("T 300")
            await wearer("down")
            try await Task.sleep(for: .milliseconds(30))
        }
        try expect(watch.lost > 0, "the gap was not noticed")
        try await session.postHosted([MirrorWire.key])
        try await same("after the key")
        await wearer("home")
        try await same("home again")
    }

    await test("mirror: it stops when asked, and nothing comes after that") {
        try await session.postHosted([MirrorWire.stop])
        try await watch.wait("no answer to the stop") { watch.states.last?.on == false }
        try expect(watch.states.last?.why == 2, "\(watch.states.suffix(2))")
        try expect(try await quiet(), "it goes on")
    }

    await test("mirror: it ends by itself: folded, battery low, too warm, the time up, Lens silent, the link gone") {
        for (trouble, why) in [("folded", 5), ("low", 6), ("hot", 7)] {
            try await start()
            await responder.command("T 200")
            _ = await lens(trouble)
            await responder.command("T 200")
            try await watch.wait(trouble) { watch.states.last?.on == false }
            try expect(watch.states.last?.why == UInt8(why), "\(trouble): \(watch.states.suffix(2))")
            // It does not begin either while that lasts.
            try await start()
            try expect(watch.states.last?.on == false && watch.states.last?.why == UInt8(why), "\(trouble), a start: \(watch.states.suffix(2))")
            _ = await lens("fine")
        }
        try await start(2)
        for _ in 0..<130 where watch.states.last?.on == true {
            await responder.command("T 1000")
            try await Task.sleep(for: .milliseconds(15))
        }
        try expect(watch.states.last?.on == false && watch.states.last?.why == 1, "the time: \(watch.states.suffix(2))")
        watch.answers = false
        try await start()
        await responder.command("T 17000")
        try await watch.wait("silent") { watch.states.last?.on == false }
        try expect(watch.states.last?.why == 4, "silent: \(watch.states.suffix(2))")
        watch.answers = true
        try await start()
        await responder.command("C 0")
        await responder.command("T 100")
        await responder.command("C 1")
        try expect(try await quiet(), "it goes on after the link went")
    }

    await test("mirror: not in the first minute after a start, and Lens has words for every end") {
        _ = await lens("early")
        try await start()
        try expect(watch.states.last?.on == false && watch.states.last?.why == 8, "\(watch.states.suffix(2))")
        try expect(watch.states.last?.words.contains("about a minute") == true, "no words")
        _ = await lens("fine")
        // The bytes are those of the firmware's own test.
        let known = MirrorWire.State(Data([1, 6, 0x81, 1, 0, 120, 0, 5, 1, 0x1C, 2, 220, 0]))
        try expect(known?.on == true && known?.left == 120 && known?.dark == true, "\(String(describing: known))")
        let words = (1...9).compactMap { MirrorWire.State(Data([1, 6, 0x81, 0, UInt8($0), 0, 0, 5, 0]))?.words }
        try expect(Set(words).count == 9 && !words.contains("The glasses ended it."), "\(words)")
    }

    await test("mirror: made-up bytes never break the reader") {
        var viewer = MirrorViewer()
        var generator = SystemRandomNumberGenerator()
        for n in 0..<20_000 {
            let body = (0..<Int.random(in: 0..<60, using: &generator)).map { _ in UInt8.random(in: 0...255, using: &generator) }
            _ = viewer.take(Data([1, 6, 0x82, UInt8(n & 255), UInt8(n >> 8 & 255), Bool.random() ? 0 : UInt8.random(in: 0...3), UInt8.random(in: 0...7), 0] + body))
        }
        try expect(viewer.pixels.allSatisfy { $0 < 16 }, "a level over 15")
        try expect(viewer.take(Data([1, 6])) == nil && viewer.take(watch.messages[0].dropLast(200)) != .frame, "a stump was taken")
    }

    await test("mirror: nothing waits for the relay while nobody watches there, and never too much") {
        var post = MirrorPost()
        let state = Data([1, 6, 0x81, 1, 0, 120, 0, 5, 0]), piece = Data([1, 6, 0x82] + [UInt8](repeating: 0, count: 200))
        try expect(!post.add(state) && !post.add(piece) && post.isEmpty, "kept for nobody")
        try expect(!post.answered(.init(watching: 0, key: false)) && post.isEmpty, "nobody there")
        try expect(post.answered(.init(watching: 1, key: false)), "all rows are not asked for")
        try expect(post.take() == Data([9, 0]) + state, "the page is not told how things stand")
        try expect(!post.add(piece) && post.take() == Data([203, 0]) + piece && post.isEmpty, "not as the relay reads it")
        var dropped = 0
        for _ in 0..<1000 where post.add(piece) { dropped += 1 }
        try expect(dropped >= 2 && post.take().count <= MirrorPost.most, "\(dropped) dropped")
        try expect(!post.answered(.init(watching: 1, key: false)) && post.answered(.init(watching: 2, key: true)), "asked for at the wrong time")
        _ = post.add(piece)
        post.failed()
        try expect(post.isEmpty && post.watching == 0, "kept for a relay that is gone")
    }

    guard let address = ProcessInfo.processInfo.environment["LENS_BACKUP_DESK"], let base = URL(string: address) else {
        return log("skip the mirror's relay test: no scratch relay was given")
    }
    await test("mirror: through the relay to a page and back into the same picture") {
        let web = URLSession(configuration: .ephemeral)
        var post = MirrorPost()
        try expect(try await MirrorPost.send(Data(), to: base, in: web) == .init(watching: 0, key: false), "somebody watches")
        let (lines, _) = try await web.bytes(from: base.appending(path: "api/mirror/watch"))
        let page = Task { () -> MirrorViewer? in
            var viewer = MirrorViewer()
            for try await line in lines.lines where line.hasPrefix("data: ") && line.count > 20 {
                guard let body = Data(base64Encoded: String(line.dropFirst(6))) else { return nil }
                var at = 0
                while at + 2 <= body.count {
                    let length = Int(body[at]) | Int(body[at + 1]) << 8
                    _ = viewer.take(Data(body[(at + 2)..<(at + 2 + length)]))
                    at += 2 + length
                }
                if viewer.frames > 0, viewer.pixels == watch.viewer.pixels { return viewer }
            }
            return nil
        }
        defer { page.cancel() }
        try expect(post.answered(try await MirrorPost.send(Data(), to: base, in: web)), "the page's wish for all rows did not get here")
        watch.messages = []
        await wearer("wake")
        try await start()
        try await same("home")
        for message in watch.messages { _ = post.add(message) }
        let answer = try await MirrorPost.send(post.take(), to: base, in: web)
        try expect(answer == .init(watching: 1, key: false), "\(answer)")
        let done = Task { try? await Task.sleep(for: .seconds(5)); page.cancel() }
        try expect(try await page.value != nil, "the page has another picture")
        done.cancel()
        try await session.postHosted([MirrorWire.stop])
        await MirrorPost.over(at: base, in: web)
        await wearer("home")
    }
}
