import Foundation
#if canImport(IoLocalCelt)
// In the app the C comes in through the bridging header; in the Mac test tool it is a module.
import IoLocalCelt
#endif

/// The glasses' own microphone, as Lens hears through it.
///
/// The glasses record into blocks of 2,048 bytes and keep them until the phone says it has them.
/// The phone asks for a block a few hundred bytes at a time, checks it, writes it to its own
/// disk, and only then tells the glasses the block can go. So nothing said is lost when the
/// link drops or Lens is closed: it is on the glasses or on the phone. In quiet the glasses
/// record nothing, and no blocks come; that is not a fault.
///
/// Nothing here touches Bluetooth or the microphone of the phone, so it runs the same in tests.
enum GlassesAudio {
    static let blockBytes = 2048
    /// One frame is 20 ms of sound: 320 samples at 16 kHz.
    static let frameSamples = 320
    static let frameMs = 20
    static let rate = 16_000

    // MARK: What the glasses say about the stream

    struct Status: Sendable, Equatable {
        /// What the glasses were last told: capture, or not. Off after each restart of the glasses.
        let want: Bool
        /// Whether they are capturing now.
        let capturing: Bool
        /// Why not, when they were told to and are not: "early", "update", "blocked", "test", "fault".
        let why: String?
        /// A number made up at each start of the glasses: block numbers mean nothing across it.
        let boot: UInt32
        /// The glasses' own clock, in milliseconds since they started.
        let now: UInt32
        /// Blocks `tail` up to `head` are finished and can be read.
        let tail: UInt32
        let head: UInt32
        /// Blocks written over before the phone had them, and times the microphone ran over.
        let lost: Int
        let overruns: Int
        /// Thousandths of the glasses' processor spent reading the microphone, and encoding.
        let reader: Int
        let encoder: Int
        /// The codec the glasses encode with now (1 ADPCM; 2 Opus, from an older build that
        /// was asked for it); nil from a firmware that only has ADPCM.
        let codec: Int?
        /// Whether the glasses send blocks as they are made, without being asked for each.
        let push: Bool
        /// How the battery trials stand on the glasses, from a firmware that has them: 1 the
        /// half-pace clock is allowed, 2 the clock is at half pace now, 4 the glasses gave that
        /// up as too slow; 8 the radio may sleep between its events, 16 the glasses gave that up.
        let power: Int?

        init?(_ answer: RNLink.Envelope) {
            func word(_ name: String) -> UInt32? { answer.json[name]?.int.flatMap { UInt32(exactly: $0) } }
            guard answer.json["ok"]?.int == 1, let boot = word("boot"), let now = word("now"),
                  let tail = word("tail"), let head = word("head") else { return nil }
            want = answer.json["want"]?.int == 1
            capturing = answer.json["cap"]?.int == 1
            why = answer.json["why"]?.string
            self.boot = boot
            self.now = now
            self.tail = tail
            self.head = head
            lost = answer.json["lost"]?.int ?? 0
            overruns = answer.json["over"]?.int ?? 0
            reader = answer.json["rd"]?.int ?? 0
            encoder = answer.json["enc"]?.int ?? 0
            codec = answer.json["codec"]?.int
            push = answer.json["push"]?.int == 1
            power = answer.json["pw"]?.int
        }

        /// Finished blocks the phone has not said it has.
        var waiting: Int { Int(head &- tail) }
    }

    // MARK: A block

    struct Block: Sendable, Equatable {
        let bytes: Data
        /// 1 is IMA ADPCM at 16 kHz, 2 is Opus (each frame one packet).
        let codec: UInt8
        let boot: UInt32
        let seq: UInt32
        /// The glasses' clock at the first sample in the block.
        let t0: UInt32
        let flags: UInt8

        /// Capture began or resumed with this block: something was not recorded before it.
        var gap: Bool { flags & 1 != 0 }
        /// Closed before it was full, because the speech ended.
        var closedEarly: Bool { flags & 4 != 0 }
        /// The glasses' encoder started afresh with this block's first frame.
        var fresh: Bool { flags & 8 != 0 }
        /// The block says which of its frames were loud enough at the glasses' microphone to be
        /// the wearer's own speech. A hint: someone else close and loud is marked too.
        var marked: Bool { flags & 0x10 != 0 }

        /// Whether frame `frame` (the frames of sound, in order) was loud enough to be the
        /// wearer's own speech; nil from a block that does not say. One bit a
        /// frame: the first 32 in bytes 16 to 19, the next 24 in bytes 21 to 23.
        func own(_ frame: Int) -> Bool? {
            guard marked else { return nil }
            guard frame >= 0, frame < 56 else { return false }
            return bytes[bytes.startIndex + (frame < 32 ? 16 : 17) + frame / 8] & (1 << (frame % 8)) != 0
        }

        /// A block as the glasses send it unasked: without the filling between its frames and
        /// its last four bytes. Nil unless it makes a whole block whose check matches.
        init?(packed: Data) {
            guard packed.count >= 28, packed.count <= GlassesAudio.blockBytes else { return nil }
            let body = packed.prefix(packed.count - 4)
            var whole = Data(body)
            whole.append(Data(repeating: 0xFF, count: 2044 - body.count))
            whole.append(packed.suffix(4))
            self.init(whole)
            // What it says it uses is what came.
            guard 24 + (Int(whole[2044]) | Int(whole[2045]) << 8) == body.count else { return nil }
        }

        /// Nil unless it is a whole block whose check matches.
        init?(_ data: Data) {
            let raw = [UInt8](data)
            guard raw.count == GlassesAudio.blockBytes, raw[0] == 0x41, raw[1] == 0x4F, raw[2] == 1 else { return nil }
            let check = UInt16(raw[2046]) | UInt16(raw[2047]) << 8
            guard RNLink.crc16(Data(raw[0..<2046])) == check else { return nil }
            guard Int(raw[2044]) | Int(raw[2045]) << 8 <= 2044 - 24 else { return nil }
            func word(_ at: Int) -> UInt32 { UInt32(raw[at]) | UInt32(raw[at + 1]) << 8 | UInt32(raw[at + 2]) << 16 | UInt32(raw[at + 3]) << 24 }
            bytes = data
            codec = raw[3]
            boot = word(4)
            seq = word(8)
            t0 = word(12)
            flags = raw[20]
        }

        enum Item: Sendable, Equatable {
            /// One frame of sound, still encoded.
            case frame(Data)
            /// This many frames of silence the glasses left out.
            case silence(Int)
        }

        /// What is in the block, in order.
        var items: [Item] {
            let raw = [UInt8](bytes)
            let end = 24 + (Int(raw[2044]) | Int(raw[2045]) << 8)
            var at = 24
            var found: [Item] = []
            while at < end {
                let size = Int(raw[at])
                if size == 0 {
                    guard at + 1 < end else { break }
                    found.append(.silence(Int(raw[at + 1])))
                    at += 2
                } else if size == 0xFF || at + 1 + size > end {
                    break
                } else {
                    found.append(.frame(Data(raw[(at + 1)..<(at + 1 + size)])))
                    at += 1 + size
                }
            }
            return found
        }
    }

    // MARK: Decoding

    /// IMA ADPCM as the glasses write it: each frame starts from the state it carries.
    enum IMA {
        private static let steps: [Int32] = [
            7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107,
            118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963,
            1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894,
            6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
            32767,
        ]
        private static let moves: [Int32] = [-1, -1, -1, -1, 2, 4, 6, 8]

        /// The 320 samples of one frame of 164 bytes, or nil if it is not such a frame.
        static func decode(_ frame: Data) -> [Int16]? {
            let raw = [UInt8](frame)
            guard raw.count == 4 + GlassesAudio.frameSamples / 2, raw[2] <= 88 else { return nil }
            var predictor = Int32(Int16(bitPattern: UInt16(raw[0]) | UInt16(raw[1]) << 8))
            var index = Int32(raw[2])
            var out = [Int16]()
            out.reserveCapacity(GlassesAudio.frameSamples)
            func step(_ code: UInt8) {
                let size = steps[Int(index)]
                var diff = size >> 3
                if code & 4 != 0 { diff += size }
                if code & 2 != 0 { diff += size >> 1 }
                if code & 1 != 0 { diff += size >> 2 }
                predictor = min(32767, max(-32768, code & 8 != 0 ? predictor - diff : predictor + diff))
                index = min(88, max(0, index + moves[Int(code & 7)]))
                out.append(Int16(predictor))
            }
            for byte in raw[4...] {
                step(byte & 0xF)
                step(byte >> 4)
            }
            return out
        }
    }

    /// A stretch of what a block holds, with the glasses' clock at its start.
    enum Stretch: Sendable, Equatable {
        case sound(at: UInt32, [Int16])
        /// Silence the glasses left out, in frames of 20 ms.
        case quiet(at: UInt32, frames: Int)
    }

    /// The RNLink business number of a piece of a block sent unasked. A piece is its number in
    /// the block, the block's number, how long the block is as sent, and then bytes.
    static let pushBusiness: UInt8 = 0xF4

    /// Puts the pieces of pushed blocks together. Piece 0 starts a block; the others must
    /// follow in order, or what there is of the block is dropped (the glasses send it again
    /// after a lost link, and it can be asked for).
    struct Assembler {
        private var seq: UInt32 = 0
        private var total = 0
        private var next = -1
        private var data = Data()

        /// A finished block, if this piece ends one.
        mutating func take(_ piece: Data) -> Block? {
            let raw = [UInt8](piece)
            guard raw.count > 7 else { return nil }
            let index = Int(raw[0])
            let of = UInt32(raw[1]) | UInt32(raw[2]) << 8 | UInt32(raw[3]) << 16 | UInt32(raw[4]) << 24
            let size = Int(raw[5]) | Int(raw[6]) << 8
            if index == 0 {
                (seq, total, next, data) = (of, size, 0, Data())
            }
            guard index == next, of == seq, size == total, data.count + raw.count - 7 <= total else {
                next = -1
                return nil
            }
            data.append(contentsOf: raw[7...])
            next += 1
            guard data.count == total else { return nil }
            next = -1
            return Block(packed: data)
        }
    }

    /// The codec numbers a block can carry.
    static let adpcm: UInt8 = 1
    static let opus: UInt8 = 2

    /// Opus as the glasses write it: libopus's own decoder (its CELT layer, the only one the
    /// glasses use), built into the app. It carries on from one packet to the next.
    final class Opus {
        private let state: UnsafeMutableRawPointer

        init?() {
            let size = Int(io_local_celt_decoder_size())
            guard size > 0 else { return nil }
            state = UnsafeMutableRawPointer.allocate(byteCount: size, alignment: 16)
            guard io_local_celt_decoder_init(state) == 0 else {
                state.deallocate()
                return nil
            }
        }

        deinit { state.deallocate() }

        /// Forget what came before: the next packet is the first of a stream.
        func reset() { _ = io_local_celt_decoder_reset(state) }

        /// The 320 samples of one packet, or nil if it is not one the glasses make.
        func decode(_ packet: Data) -> [Int16]? {
            guard !packet.isEmpty else { return nil }
            var out = [Int16](repeating: 0, count: GlassesAudio.frameSamples)
            let got = packet.withUnsafeBytes { raw in
                out.withUnsafeMutableBufferPointer { pcm in
                    io_local_celt_decode(state, raw.bindMemory(to: UInt8.self).baseAddress, Int32(raw.count), pcm.baseAddress)
                }
            }
            return Int(got) == GlassesAudio.frameSamples ? out : nil
        }
    }

    /// Blocks into sound, one after another. An ADPCM block stands alone. Opus carries on from
    /// block to block, so the blocks of one stretch of speech go through one of these in order;
    /// it starts afresh where a block says the glasses did, or is not the one after the last.
    struct Decoder {
        private var opus: Opus?
        private var last: (boot: UInt32, seq: UInt32)?
        /// For the block last decoded, if it says: whether the wearer was speaking in each
        /// 20 ms of each stretch of sound that came out, in the same order.
        private(set) var own: [[Bool]]?

        init() {}

        /// A block as sound: frames next to each other are one stretch. A frame this app cannot
        /// decode (another codec, or damage the check did not catch) is silence of the same length.
        mutating func decode(_ block: Block) -> [Stretch] {
            if block.codec == GlassesAudio.opus {
                if opus == nil { opus = Opus() }
                if block.fresh || last?.boot != block.boot || last?.seq != block.seq &- 1 { opus?.reset() }
                last = (block.boot, block.seq)
            }
            var out: [Stretch] = []
            var at = block.t0
            var sound: [Int16] = []
            var soundAt = at
            var marks: [Bool] = []
            var allMarks: [[Bool]] = []
            var number = 0
            func close() {
                if !sound.isEmpty {
                    out.append(.sound(at: soundAt, sound))
                    allMarks.append(marks)
                }
                sound = []
                marks = []
            }
            defer { own = block.marked ? allMarks : nil }
            for item in block.items {
                switch item {
                case .frame(let frame):
                    defer { number += 1 }
                    let samples: [Int16]? = switch block.codec {
                    case GlassesAudio.adpcm: IMA.decode(frame)
                    case GlassesAudio.opus: opus?.decode(frame)
                    default: nil
                    }
                    if let samples {
                        if sound.isEmpty { soundAt = at }
                        sound.append(contentsOf: samples)
                        marks.append(block.own(number) ?? false)
                    } else {
                        close()
                        out.append(.quiet(at: at, frames: 1))
                    }
                    at &+= UInt32(frameMs)
                case .silence(let frames):
                    close()
                    out.append(.quiet(at: at, frames: frames))
                    at &+= UInt32(frames * frameMs)
                }
            }
            close()
            return out
        }
    }

    /// One block as sound, on its own. (Blocks that follow each other go through one `Decoder`.)
    static func decode(_ block: Block) -> [Stretch] {
        var decoder = Decoder()
        return decoder.decode(block)
    }

    /// How long a block runs, in milliseconds, left-out silence included.
    static func span(_ block: Block) -> Int {
        block.items.reduce(0) { total, item in
            switch item {
            case .frame: total + frameMs
            case .silence(let frames): total + frames * frameMs
            }
        }
    }

    // MARK: Which blocks the phone has

    /// Block numbers the phone has, as runs. Live blocks and older ones are fetched side by
    /// side, so what it has is not one run.
    struct Have: Codable, Sendable, Equatable {
        private(set) var runs: [[UInt32]] = []

        func contains(_ seq: UInt32) -> Bool { runs.contains { $0[0] <= seq && seq < $0[1] } }

        mutating func insert(_ seq: UInt32) {
            guard !contains(seq) else { return }
            runs.append([seq, seq + 1])
            runs.sort { $0[0] < $1[0] }
            var joined: [[UInt32]] = []
            for run in runs {
                if let last = joined.last, last[1] >= run[0] {
                    joined[joined.count - 1][1] = max(last[1], run[1])
                } else {
                    joined.append(run)
                }
            }
            runs = joined
        }

        /// The lowest number from `from` up that the phone does not have.
        func firstMissing(from: UInt32) -> UInt32 {
            var at = from
            for run in runs where run[0] <= at && at < run[1] { at = run[1] }
            return at
        }

        /// Forget numbers below `seq`: the glasses no longer have them either.
        mutating func drop(below seq: UInt32) {
            runs = runs.compactMap { $0[1] <= seq ? nil : [max($0[0], seq), $0[1]] }
        }
    }

    // MARK: On the phone's disk

    /// Where blocks are kept until they have been used: one file a block. A live block's file
    /// goes as soon as it has been listened to; an older one's when the desktop has it.
    struct Store: Sendable {
        let folder: URL

        /// What is remembered between connections: for each start of the glasses, what their
        /// clock was against the phone's, and which blocks the phone has had.
        struct Memory: Codable, Sendable, Equatable {
            var boot: UInt32 = 0
            var have = Have()
            /// Phone time, in milliseconds since 1970, when each start's clock read 0.
            var offsets: [String: Int64] = [:]
        }

        struct Kept: Sendable, Equatable {
            let url: URL
            let boot: UInt32
            let seq: UInt32
        }

        init(folder: URL) {
            self.folder = folder
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        }

        private func url(_ boot: UInt32, _ seq: UInt32, live: Bool) -> URL {
            folder.appendingPathComponent(String(format: "%08x-%010u.", boot, seq) + (live ? "live" : "blk"))
        }

        /// Writes a block whole, or throws: the glasses are not told the phone has it until this returns.
        func keep(_ block: Block, live: Bool) throws {
            try block.bytes.write(to: url(block.boot, block.seq, live: live), options: .atomic)
        }

        func remove(_ block: Block, live: Bool) {
            try? FileManager.default.removeItem(at: url(block.boot, block.seq, live: live))
        }

        /// A live block that was never listened to (Lens was closed first) is an older block now.
        func adopt() {
            let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
            for file in files where file.pathExtension == "live" {
                let target = file.deletingPathExtension().appendingPathExtension("blk")
                try? FileManager.default.removeItem(at: target)
                try? FileManager.default.moveItem(at: file, to: target)
            }
        }

        /// The older blocks waiting to go to the desktop, in the order they were recorded within
        /// each start of the glasses.
        func waiting() -> [Kept] {
            let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
            return files.filter { $0.pathExtension == "blk" }.compactMap { file -> Kept? in
                let parts = file.deletingPathExtension().lastPathComponent.split(separator: "-")
                guard parts.count == 2, let boot = UInt32(parts[0], radix: 16), let seq = UInt32(parts[1]) else { return nil }
                return Kept(url: file, boot: boot, seq: seq)
            }.sorted { ($0.boot, $0.seq) < ($1.boot, $1.seq) }
        }

        func block(_ kept: Kept) -> Block? {
            (try? Data(contentsOf: kept.url)).flatMap { Block($0) }
        }

        var memory: Memory {
            get {
                (try? Data(contentsOf: folder.appendingPathComponent("memory.json")))
                    .flatMap { try? JSONDecoder().decode(Memory.self, from: $0) } ?? Memory()
            }
            nonmutating set {
                guard let data = try? JSONEncoder().encode(newValue) else { return }
                try? data.write(to: folder.appendingPathComponent("memory.json"), options: .atomic)
            }
        }

        static func key(_ boot: UInt32) -> String { String(format: "%08x", boot) }
    }

    // MARK: Reading

    /// What the reader tells whoever listens.
    struct Listener: Sendable {
        /// Whether the glasses should be capturing now: listening is on and not paused.
        var wanted: @Sendable () async -> Bool = { true }
        /// Whether the glasses' processor may go at half pace; nil says nothing about it.
        var slowClock: @Sendable () async -> Bool? = { nil }
        /// How folded glasses may rest; nil says nothing about it.
        var folded: @Sendable () async -> (deeper: Bool, deepMinutes: Int, shipTest: Bool)? = { nil }
        /// Each answer about the stream.
        var status: @Sendable (Status) async -> Void = { _ in }
        /// A whole block, already on the phone's disk. `live` blocks were finished after this
        /// connection began; the others were recorded before it and come when there is nothing live.
        /// `offset` is the phone's time, in milliseconds since 1970, when the glasses' clock read 0.
        var block: @Sendable (Block, _ live: Bool, _ offset: Int64) async -> Void = { _, _, _ in }
    }

    /// Thrown when the glasses' firmware has no stream to read.
    static let unsupported = RNLink.Failure("Il firmware degli occhiali non manda quello che sente il microfono.")

    /// Reads the stream until the link drops (which throws) or the task is cancelled.
    ///
    /// One request is made at a time and the session takes requests in turn, so the dashboard's
    /// own traffic goes between them. `rest` is how long to wait when there is nothing new;
    /// `often` is how often to ask how the stream is doing; `wall` is the phone's clock.
    /// With `push` the glasses are asked to send blocks as they are made; a firmware that
    /// cannot is asked for each block as before.
    static func listen(
        _ session: GlassesSession, store: Store, to listener: Listener, push: Bool = true,
        rest: Duration = .milliseconds(300), often: Duration = .seconds(10),
        wall: @escaping @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) }
    ) async throws {
        let clock = ContinuousClock()
        var memory = store.memory
        var boot: UInt32?
        var tail: UInt32 = 0, head: UInt32 = 0
        /// The next live block, and where the older ones end.
        var live: UInt32 = 0, olderEnd: UInt32 = 0
        var capturing = false, why: String?
        var told: Bool?
        var asked = clock.now - often
        var empty = 0
        /// Whether the glasses send blocks unasked; the block being put together; blocks taken
        /// that the glasses have not been told of; and when a piece last came.
        var pushing = false
        var assembler = Assembler()
        var untold = 0
        var pieceAt = clock.now - .seconds(60)

        /// Ask how the stream is, telling the glasses to capture or not when that has changed.
        func status(_ want: Bool) async throws {
            let before = wall()
            let answer: RNLink.Envelope
            do {
                let have = boot.map { (boot: $0, below: min(memory.have.firstMissing(from: tail), live)) }
                answer = try await session.audioStatus(
                    on: told == want ? nil : want, push: push, have: have,
                    slowClock: await listener.slowClock(), folded: await listener.folded())
                untold = 0
            } catch let failure as RNLink.Failure where failure.message == "Gli occhiali non hanno risposto." && boot == nil {
                // Never an answer about the stream: a firmware from before there was one.
                throw unsupported
            }
            let after = wall()
            guard let now = Status(answer) else { throw unsupported }
            asked = clock.now
            // Told, unless they restarted in between and have forgotten.
            told = now.want == want ? want : nil
            if boot != now.boot {
                boot = now.boot
                if memory.boot != now.boot {
                    memory.boot = now.boot
                    memory.have = Have()
                }
                // Everything finished before now was recorded while the phone was not reading.
                olderEnd = now.head
                live = now.head
            }
            tail = now.tail
            head = now.head
            capturing = now.capturing
            why = now.why
            pushing = now.push
            memory.have.drop(below: tail)
            memory.offsets[Store.key(now.boot)] = (before + after) / 2 - Int64(now.now)
            // A handful of starts is plenty to place whatever is still on disk.
            if memory.offsets.count > 8 {
                let kept = Set(store.waiting().map { Store.key($0.boot) }).union([Store.key(now.boot)])
                memory.offsets = memory.offsets.filter { kept.contains($0.key) }
            }
            store.memory = memory
            await listener.status(now)
        }

        /// One block, read to its end. Nil when there is nothing at `seq` yet, or the glasses
        /// have restarted. The glasses may answer with a later block than the one asked for,
        /// when that one has been written over: what they say they sent is what is taken.
        func fetch(_ wanted: UInt32) async throws -> Block? {
            guard let boot else { return nil }
            var seq = wanted
            var data = Data()
            var tries = 0
            while true {
                try Task.checkCancellation()
                let ack = min(memory.have.firstMissing(from: tail), live)
                let answer = try await session.audioRead(boot: boot, ack: ack, seq: seq, off: data.count)
                guard answer.json["ok"]?.int == 1,
                      let from = answer.json["boot"]?.int, let sent = answer.json["seq"]?.int.flatMap({ UInt32(exactly: $0) }),
                      let off = answer.json["off"]?.int, answer.json["size"]?.int == answer.data.count else { throw unsupported }
                if let t = answer.json["tail"]?.int.flatMap({ UInt32(exactly: $0) }) { tail = t }
                if let h = answer.json["head"]?.int.flatMap({ UInt32(exactly: $0) }) { head = h }
                capturing = answer.json["cap"]?.int == 1
                guard from == Int(boot) else {
                    // The glasses restarted: ask what they are now.
                    asked = clock.now - often
                    told = nil
                    return nil
                }
                if sent != seq || off != data.count {
                    seq = sent
                    data.removeAll()
                    guard off == 0 else { continue }
                }
                if answer.data.isEmpty { return nil }
                data.append(answer.data)
                guard data.count >= blockBytes else { continue }
                if let block = Block(data), block.boot == boot, block.seq == seq { return block }
                // Damaged on the way: once more from its start, then it is given up.
                tries += 1
                data.removeAll()
                if tries >= 2 {
                    memory.have.insert(seq)
                    return nil
                }
            }
        }

        func take(_ block: Block, live isLive: Bool) async throws {
            try store.keep(block, live: isLive)
            memory.have.insert(block.seq)
            store.memory = memory
            await listener.block(block, isLive, memory.offsets[Store.key(block.boot)] ?? wall() - Int64(block.t0))
        }

        store.adopt()
        while true {
            try Task.checkCancellation()
            let want = await listener.wanted()
            // Asked again sooner while the glasses are getting going, or have not been told.
            let starting = want && !capturing && why == nil
            if clock.now - asked >= (told != want ? .seconds(1) : starting ? .milliseconds(500) : often) {
                try await status(want)
            }
            var got = false
            if pushing {
                // The glasses send blocks as they finish them: put the pieces together.
                for piece in await session.audioPushed() {
                    pieceAt = clock.now
                    guard let block = assembler.take(piece), block.boot == boot else { continue }
                    if !memory.have.contains(block.seq), block.seq >= tail {
                        try await take(block, live: block.seq >= olderEnd)
                        untold += 1
                    }
                    live = max(live, block.seq + 1)
                    head = max(head, block.seq + 1)
                    got = true
                }
                // They are told what the phone has, so that they can let it go and send more:
                // after a few blocks, or once what was being said has stopped coming.
                if untold >= 8 || (untold > 0 && clock.now - pieceAt >= .milliseconds(700)) {
                    try await status(want)
                }
                if got {
                    empty = 0
                    continue
                }
                // A block that did not come whole, with nothing more coming: ask for it.
                let missing = memory.have.firstMissing(from: tail)
                if missing < head, clock.now - pieceAt >= .seconds(2), let block = try await fetch(missing) {
                    try await take(block, live: block.seq >= olderEnd)
                    untold += 1
                    live = max(live, block.seq + 1)
                    continue
                }
                // Looked at often while something is being said, less often in quiet.
                try await Task.sleep(for: clock.now - pieceAt < .seconds(3) ? .milliseconds(40) : min(rest, .milliseconds(150)))
                continue
            }
            if capturing || head > live {
                if let block = try await fetch(live) {
                    // A block from before this connection can turn up here if the glasses wrote over some.
                    try await take(block, live: block.seq >= olderEnd)
                    live = max(live, block.seq + 1)
                    got = true
                }
            }
            if !got {
                let older = memory.have.firstMissing(from: tail)
                if older < olderEnd, let block = try await fetch(older) {
                    if block.seq >= live { live = block.seq + 1 }
                    try await take(block, live: false)
                    got = true
                }
            }
            if got {
                empty = 0
                await Task.yield()
                continue
            }
            // Nothing new. In a long quiet the glasses say when there is something (a nudge), so
            // they need not be asked as often.
            empty += 1
            let until = clock.now + (empty > 30 ? rest * 3 : rest)
            while clock.now < until {
                if await session.audioNudged() { break }
                if await listener.wanted() != want { break }
                try await Task.sleep(for: .milliseconds(100))
            }
        }
    }

    // MARK: Sound for the desktop

    /// A WAV file of 16 kHz mono samples.
    static func wav(_ samples: [Int16]) -> Data {
        var file = Data(capacity: 44 + samples.count * 2)
        func put32(_ value: Int) { withUnsafeBytes(of: UInt32(value).littleEndian) { file.append(contentsOf: $0) } }
        func put16(_ value: Int) { withUnsafeBytes(of: UInt16(value).littleEndian) { file.append(contentsOf: $0) } }
        file.append(contentsOf: Array("RIFF".utf8)); put32(36 + samples.count * 2)
        file.append(contentsOf: Array("WAVEfmt ".utf8)); put32(16); put16(1); put16(1)
        put32(rate); put32(rate * 2); put16(2); put16(16)
        file.append(contentsOf: Array("data".utf8)); put32(samples.count * 2)
        for sample in samples { withUnsafeBytes(of: sample.littleEndian) { file.append(contentsOf: $0) } }
        return file
    }

    /// A run of older blocks as one piece of sound for the desktop, with when it began.
    struct Piece: Sendable, Equatable {
        /// The glasses' clock at its first sample.
        let at: UInt32
        var samples: [Int16]
        /// How many blocks, from the first given, went into it.
        var blocks: Int
        /// For each sample, whether the glasses marked it loud enough to be the wearer's (see `ownQuery`).
        var own: [UInt8] = []
    }

    /// Whose a sample is, where the glasses said: not the wearer's, the wearer's, or not said.
    static let ownNo: UInt8 = 0, ownYes: UInt8 = 1, ownUnknown: UInt8 = 2

    /// What goes to the desktop with a piece of sound whose samples are marked like that:
    /// how many 20 ms it runs to, a full stop, and a hex digit for each four of them, the
    /// earliest in the digit's highest bit, set where the wearer was speaking. Nil when the
    /// glasses said nothing about any of it.
    static func ownQuery(_ own: [UInt8]) -> String? {
        guard own.contains(where: { $0 != ownUnknown }) else { return nil }
        let frames = (own.count + frameSamples - 1) / frameSamples
        var digits = [UInt8](repeating: 0, count: (frames + 3) / 4)
        for frame in 0..<frames {
            let part = own[(frame * frameSamples)..<min((frame + 1) * frameSamples, own.count)]
            let yes = part.count(where: { $0 == ownYes }), no = part.count(where: { $0 == ownNo })
            if yes > no { digits[frame / 4] |= 8 >> UInt8(frame % 4) }
        }
        return "\(frames)." + digits.map { String($0, radix: 16) }.joined()
    }

    /// The longest quiet between two blocks that stays inside one piece, and the most quiet put
    /// in for it; and the longest a piece runs.
    static let joinMs = 3000
    static let pieceMs = 60_000

    /// The first piece in `blocks` (one start of the glasses, in order): it ends where capture
    /// began again, at a block that is not the next one, at a long quiet, or when it is long enough.
    static func piece(from blocks: [Block]) -> Piece? {
        guard let first = blocks.first else { return nil }
        var piece = Piece(at: first.t0, samples: [], blocks: 0)
        var end = first.t0
        var previous: UInt32?
        var decoder = Decoder()
        for block in blocks {
            if let previous {
                let quiet = Int(Int32(bitPattern: block.t0 &- end))
                if block.seq != previous + 1 || block.gap || quiet > joinMs || quiet < -frameMs { break }
                if piece.samples.count * 1000 / rate >= pieceMs { break }
                if quiet > 0 { piece.samples.append(contentsOf: [Int16](repeating: 0, count: quiet * rate / 1000)) }
            }
            let stretches = decoder.decode(block)
            var sounds = 0
            for stretch in stretches {
                switch stretch {
                case .sound(_, let samples):
                    piece.samples.append(contentsOf: samples)
                    // Nobody's while the glasses left it out; whose the glasses said where they did.
                    piece.own.append(contentsOf: [UInt8](repeating: decoder.own == nil ? ownUnknown : ownNo, count: piece.samples.count - samples.count - piece.own.count))
                    if let marks = decoder.own?[sounds] {
                        for mark in marks { piece.own.append(contentsOf: [UInt8](repeating: mark ? ownYes : ownNo, count: frameSamples)) }
                    } else {
                        piece.own.append(contentsOf: [UInt8](repeating: ownUnknown, count: samples.count))
                    }
                    sounds += 1
                case .quiet(_, let frames): piece.samples.append(contentsOf: [Int16](repeating: 0, count: min(frames * frameMs, joinMs) * rate / 1000))
                }
            }
            end = block.t0 &+ UInt32(span(block))
            previous = block.seq
            piece.blocks += 1
        }
        return piece
    }
}
