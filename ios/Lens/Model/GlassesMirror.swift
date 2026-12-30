import CoreGraphics
import Foundation
import Observation

/// The mirror: a copy of what the glasses show, here on the phone, and on the relay's page if one is
/// open. Only while it was asked for, and for the time chosen. Nothing of it is kept.
@MainActor @Observable
final class GlassesMirror {
    static let shared = GlassesMirror()

    private(set) var on = false
    private(set) var starting = false
    /// When it ends by itself.
    private(set) var until: Date?
    /// The display of the glasses is off; the last picture stays.
    private(set) var dark = false
    /// Why it ended or did not start.
    private(set) var said: String?
    private(set) var image: CGImage?
    private(set) var framesASecond = 0.0
    private(set) var passed = 0
    private(set) var lost = 0
    /// Pages open on the relay, and what is wrong with the way there.
    private(set) var watching = 0
    private(set) var relayProblem: String?

    var grey = UserDefaults.standard.bool(forKey: "mirrorGrey") {
        didSet {
            UserDefaults.standard.set(grey, forKey: "mirrorGrey")
            if viewer.frames > 0 { draw() }
        }
    }
    /// The page with the picture is in sight. The picture is made only then.
    var shown = false {
        didSet { if shown, viewer.frames > 0 { draw() } }
    }

    @ObservationIgnored private var session: GlassesSession?
    @ObservationIgnored private var listening: Task<Void, Never>?
    @ObservationIgnored private var posting: Task<Void, Never>?
    @ObservationIgnored private var viewer = MirrorViewer()
    @ObservationIgnored private var post = MirrorPost()
    @ObservationIgnored private var times: [Date] = []
    @ObservationIgnored private var keyAsked = Date.distantPast
    @ObservationIgnored private var turn = 0
    @ObservationIgnored private let web: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.httpCookieAcceptPolicy = .never
        config.urlCache = nil
        return URLSession(configuration: config)
    }()

    /// The page on the relay, if there is one.
    var page: String? { RelayAddress.saved().map { MirrorPost.address($0).absoluteString } }

    // MARK: The glasses

    func connected(_ session: GlassesSession) {
        listening?.cancel()
        self.session = session
        listening = Task {
            for await message in session.mirror {
                if Task.isCancelled { return }
                took(message)
            }
        }
    }

    func disconnected() {
        listening?.cancel()
        session = nil
        if on || starting { over("Gli occhiali non sono più collegati.") }
    }

    func start(minutes: Int) {
        guard let session, !on, !starting else { return }
        (starting, said, relayProblem) = (true, nil, nil)
        turn += 1
        let turn = turn
        Task {
            try? await session.postHosted([MirrorWire.start(minutes: minutes)])
            try? await Task.sleep(for: .seconds(4))
            if starting, turn == self.turn { over("Gli occhiali non hanno risposto. Forse il loro firmware è più vecchio di questa funzione.") }
        }
    }

    func stop() {
        guard on || starting else { return }
        send(MirrorWire.stop)
        over(nil)
    }

    private func send(_ message: Data) {
        let session = session
        Task { try? await session?.postHosted([message]) }
    }

    private func took(_ message: Data) {
        if let state = MirrorWire.State(message) { return stands(state, message) }
        // What was on its way when it was stopped.
        guard on else { return }
        switch viewer.take(message) {
        case .frame:
            let now = Date()
            times = times.filter { now.timeIntervalSince($0) < 3 } + [now]
            if shown { draw() }
        case .lost: askForAll()
        default: break
        }
        if post.add(message) { askForAll() }
    }

    private func stands(_ state: MirrorWire.State, _ message: Data) {
        guard state.on else {
            guard on || starting else { return }
            return over(state.why == 2 ? nil : state.words)
        }
        // Stopped here a moment ago, or already on when Lens came back.
        if !on {
            (on, starting) = (true, false)
            (viewer, times, image) = (MirrorViewer(), [], nil)
            post = MirrorPost()
            LinkJournal.note("the mirror is on, \(state.left) seconds")
            startPosting()
        }
        dark = state.dark
        until = Date().addingTimeInterval(Double(state.left))
        count()
        _ = post.add(message)
        send(MirrorWire.here)
    }

    private func over(_ words: String?) {
        if on { LinkJournal.note("the mirror is off: \(words ?? "stopped")") }
        let wasOn = on
        (on, starting, dark, until, said, image) = (false, false, false, nil, words, nil)
        (watching, framesASecond, relayProblem) = (0, 0, nil)
        viewer = MirrorViewer()
        posting?.cancel()
        posting = nil
        if wasOn, let base = RelayAddress.saved() {
            let web = web
            Task { await MirrorPost.over(at: base, in: web) }
        }
    }

    /// At most once a second: they come by themselves every five.
    private func askForAll() {
        guard Date().timeIntervalSince(keyAsked) > 1 else { return }
        keyAsked = Date()
        send(MirrorWire.key)
    }

    /// The numbers on the page, once a second while it is on.
    func count() {
        times = times.filter { Date().timeIntervalSince($0) < 3 }
        (framesASecond, passed, lost) = (Double(times.count) / 3, viewer.passed, viewer.lost)
    }

    // MARK: The relay

    /// Everything that waits, one request after the other; a call every two seconds when nothing
    /// does, to hear whether somebody watches.
    private func startPosting() {
        guard RelayAddress.saved() != nil else { return }
        posting?.cancel()
        posting = Task {
            while !Task.isCancelled, on {
                guard let base = RelayAddress.saved() else { return }
                let body = post.take()
                do {
                    let answer = try await MirrorPost.send(body, to: base, in: web)
                    if Task.isCancelled { return }
                    if post.answered(answer) { askForAll() }
                    if watching != answer.watching { watching = answer.watching }
                    if relayProblem != nil { relayProblem = nil }
                } catch {
                    if Task.isCancelled { return }
                    post.failed()
                    watching = 0
                    relayProblem = if case RelayError.server(404, _) = error { "Il programma sul tuo computer è più vecchio dello specchio. Aggiornalo." } else { RelayCall.problem(error) }
                }
                for _ in 0..<(relayProblem == nil ? 40 : 100) {
                    try? await Task.sleep(for: .milliseconds(50))
                    if Task.isCancelled || !post.isEmpty { break }
                }
            }
        }
    }

    // MARK: The picture

    private func draw() {
        let (r, g, b) = grey ? (255, 255, 255) : (100, 255, 161)
        let colours = (0..<16).map { level in [UInt8(r * level / 15), UInt8(g * level / 15), UInt8(b * level / 15), 255] }
        var bytes = [UInt8](repeating: 255, count: viewer.pixels.count * 4)
        for (at, level) in viewer.pixels.enumerated() {
            let colour = colours[Int(level)]
            (bytes[at * 4], bytes[at * 4 + 1], bytes[at * 4 + 2]) = (colour[0], colour[1], colour[2])
        }
        guard let data = CGDataProvider(data: Data(bytes) as CFData) else { return }
        image = CGImage(
            width: MirrorWire.width, height: MirrorWire.height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: MirrorWire.width * 4,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
            provider: data, decode: nil, shouldInterpolate: false, intent: .defaultIntent
        )
    }
}
