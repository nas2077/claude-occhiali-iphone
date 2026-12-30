import Foundation

/// The messages of the mirror: while it is on, the glasses send a copy of what they show. The other
/// side is `io-local-protocol/src/mirror.rs`, where they are written down; `relay/mirror/wire.mjs`
/// reads the same ones on the desktop. All three have to agree.
enum MirrorWire {
    static let width = 540, height = 220
    /// The times that can be chosen, in minutes.
    static let minutes = [2, 5, 15]
    static let framesASecond = 5
    private static let head: [UInt8] = [1, 6]

    static func start(minutes: Int, fps: Int = framesASecond) -> Data { Data(head + [1, UInt8(clamping: minutes), UInt8(clamping: fps)]) }
    static let stop = Data(head + [2])
    /// All rows again, for whoever has just begun to watch or missed something.
    static let key = Data(head + [3])
    /// Still watching: the answer to each `State`. Without it the glasses end the mirror after 16 seconds.
    static let here = Data(head + [4])

    static func body(of frame: RNLink.Frame) -> Data? {
        guard frame.business == RNLink.Business.nativeApp.rawValue, frame.payload.count >= 3, frame.payload.prefix(2) == Data(head) else { return nil }
        return Data(frame.payload)
    }

    struct State: Sendable, Equatable {
        var on: Bool
        var why: UInt8
        /// Seconds.
        var left: Int
        /// The display is off; the last picture stays.
        var dark: Bool

        /// `nil` for any other message.
        init?(_ message: Data) {
            let b = [UInt8](message)
            guard b.count >= 9, b[0] == 1, b[1] == 6, b[2] == 0x81 else { return nil }
            (on, why, left, dark) = (b[3] == 1, b[4], Int(b[5]) | Int(b[6]) << 8, b[8] & 1 == 1)
        }

        /// Why it is off.
        var words: String {
            switch why {
            case 1: "Il tempo è scaduto."
            case 2: "Fermato."
            case 3: "Gli occhiali hanno perso il telefono."
            case 4: "Gli occhiali non sentivano l'app da un po'."
            case 5: "Gli occhiali sono chiusi."
            case 6: "La batteria degli occhiali è sotto il 15 per cento."
            case 7: "Gli occhiali sono troppo caldi o troppo freddi."
            case 8: "Gli occhiali si sono appena accesi. Riprova tra circa un minuto."
            case 9: "Gli occhiali stanno ricevendo un aggiornamento."
            default: "Gli occhiali l'hanno chiuso."
            }
        }
    }
}

/// Puts the picture together again from the pieces.
struct MirrorViewer: Sendable {
    enum Seen: Sendable, Equatable {
        /// Not the last piece of its frame.
        case part
        case frame
        /// Something is missing: everything is passed over until all rows come again.
        case lost
    }

    private static let last: UInt8 = 1, whole: UInt8 = 2, most = 4096

    /// One byte a pixel, 0 to 15.
    private(set) var pixels = [UInt8](repeating: 0, count: MirrorWire.width * MirrorWire.height)
    private(set) var frames = 0
    /// Pictures the glasses showed and did not send, and frames that got lost.
    private(set) var passed = 0
    private(set) var lost = 0
    private var number: UInt16?
    /// The last number before a gap.
    private var before: UInt16?
    private var buffer: [UInt8] = []
    private var pieces = -1

    /// `nil` for any other message.
    mutating func take(_ message: Data) -> Seen? {
        let b = [UInt8](message)
        guard b.count >= 8, b[0] == 1, b[1] == 6, b[2] == 0x82 else { return nil }
        let now = UInt16(b[3]) | UInt16(b[4]) << 8, flags = b[6]
        if b[5] == 0 { (buffer, pieces) = ([], 0) }
        guard Int(b[5]) == pieces, buffer.count + b.count - 8 <= Self.most else { return gone() }
        buffer += b[8...]
        pieces += 1
        guard flags & Self.last != 0 else { return .part }
        guard flags & Self.whole != 0 || number.map({ $0 &+ 1 == now }) == true else { return gone() }
        // A large step is glasses that started again and count from the beginning.
        if let before, now &- before &- 1 < 1000 { lost += Int(now &- before &- 1) }
        (number, before) = (now, now)
        guard apply() else { return gone() }
        passed += Int(b[7])
        frames += 1
        return .frame
    }

    private mutating func gone() -> Seen {
        (number, pieces) = (nil, -1)
        return .lost
    }

    /// False if the frame is not one.
    private mutating func apply() -> Bool {
        let width = MirrorWire.width, height = MirrorWire.height
        let bytes = buffer, end = bytes.count
        return pixels.withUnsafeMutableBufferPointer { pixels in
            var at = 0, y = 0
            while at < end {
                let code = Int(bytes[at])
                at += 1
                if code < 0x80 {
                    y += code + 1
                } else if code < 0xC0 {
                    let count = (code & 63) + 1
                    guard y >= 1, y + count <= height else { return false }
                    for i in y * width..<(y + count) * width { pixels[i] = pixels[i - width] }
                    y += count
                } else {
                    guard code == 0xC0, y < height else { return false }
                    let row = y * width
                    var x = 0
                    while x < width {
                        guard at < end else { return false }
                        let run = Int(bytes[at]), kind = run >> 6, low = run & 63
                        at += 1
                        var count = kind == 2 ? low & 3 + 1 : low + 1
                        if kind == 2 ? low & 3 == 3 : kind < 2 && low == 63 {
                            guard at < end else { return false }
                            count = (kind == 2 ? 4 : 64) + Int(bytes[at])
                            at += 1
                        }
                        guard x + count <= width, kind != 1 || y > 0 else { return false }
                        let from = row + x
                        switch kind {
                        case 0: for i in from..<from + count { pixels[i] = 0 }
                        case 1: for i in from..<from + count { pixels[i] = pixels[i - width] }
                        case 2: for i in from..<from + count { pixels[i] = UInt8(low >> 2) }
                        default:
                            guard at + (count + 1) / 2 <= end else { return false }
                            for n in 0..<count { pixels[from + n] = n % 2 == 0 ? bytes[at + n / 2] >> 4 : bytes[at + n / 2] & 15 }
                            at += (count + 1) / 2
                        }
                        x += count
                    }
                    y += 1
                }
            }
            return y <= height
        }
    }
}

/// What waits to go to the relay. While nobody watches there, nothing does.
struct MirrorPost: Sendable {
    /// A relay this far behind has missed too much: what waits is dropped and all rows are asked for again.
    static let most = 64 * 1024

    struct Answer: Decodable, Sendable, Equatable {
        /// How many pages are open.
        var watching: Int
        /// One of them needs all rows.
        var key: Bool
    }

    private(set) var watching = 0
    private var waiting = Data()
    private var state: Data?
    var isEmpty: Bool { waiting.isEmpty }

    /// True if what waited was dropped.
    mutating func add(_ message: Data) -> Bool {
        if MirrorWire.State(message) != nil { state = message }
        guard watching > 0 else { return false }
        if waiting.count + message.count + 2 > Self.most {
            waiting = Data()
            return true
        }
        pack(message)
        return false
    }

    private mutating func pack(_ message: Data) {
        waiting += [UInt8(message.count & 0xFF), UInt8(message.count >> 8)]
        waiting += message
    }

    mutating func take() -> Data {
        defer { waiting = Data() }
        return waiting
    }

    /// True if the glasses are to send all rows again.
    mutating func answered(_ answer: Answer) -> Bool {
        let before = watching
        watching = answer.watching
        if watching == 0 { waiting = Data() }
        // Whoever comes first is told at once how things stand.
        if before == 0, watching > 0, let state { pack(state) }
        return watching > 0 && (answer.key || before == 0)
    }

    /// The relay did not answer.
    mutating func failed() { (watching, waiting) = (0, Data()) }

    static func address(_ base: URL) -> URL { base.appending(path: "mirror") }

    static func send(_ body: Data, to base: URL, in session: URLSession) async throws -> Answer {
        var request = URLRequest(url: base.appending(path: "api/mirror"))
        request.httpMethod = "POST"
        request.timeoutInterval = 5
        let (data, response) = try await RelayCall.data(for: request, body: body, in: session)
        guard let code = (response as? HTTPURLResponse)?.statusCode else { throw RelayError.unreachable }
        guard code == 200 else { throw RelayError.server(code, "") }
        guard let answer = try? JSONDecoder().decode(Answer.self, from: data) else { throw RelayError.decoding }
        return answer
    }

    /// The pages are told at once that it is over.
    static func over(at base: URL, in session: URLSession) async {
        var request = URLRequest(url: base.appending(path: "api/mirror"))
        request.httpMethod = "DELETE"
        request.timeoutInterval = 5
        _ = try? await session.data(for: request)
    }
}
