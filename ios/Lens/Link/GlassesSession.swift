import Foundation

/// Whatever carries bytes to and from the glasses: Bluetooth on the phone, a pipe in tests.
protocol LinkTransport: Sendable {
    /// The pairing descriptor. Its first six bytes are the glasses' address.
    func pairingInfo() async throws -> Data
    /// Send these bytes, split however the link needs.
    func send(_ data: Data) async throws
    /// Bytes from the glasses as they arrive. Ends when the link drops.
    func notifications() -> AsyncStream<Data>
}

/// One signed-in conversation with the glasses. Requests go one at a time; each is sent once.
actor GlassesSession {
    struct Status: Sendable, Equatable {
        var firmware: String?
        var battery: Int?
    }

    private let transport: any LinkTransport
    private let phone: Data
    private let random: @Sendable () -> Data
    private let timeout: Duration
    private var reader = RNLink.FrameReader()
    private var sequence: UInt16 = 2
    private var failure: RNLink.Failure?
    private var waiting: (id: Int, match: @Sendable (RNLink.Frame) -> Bool, done: CheckedContinuation<RNLink.Frame, any Error>)?
    private var waitID = 0
    /// Several storage answers being collected for one batch of questions (see `storage`).
    private var gathering: (id: Int, want: Int, got: [GlassesBackup.Answer], done: CheckedContinuation<[GlassesBackup.Answer], any Error>)?
    /// The glasses said, unasked, that there is sound waiting to be read (see `GlassesAudio`).
    private var nudged = false
    /// Pieces of blocks the glasses sent unasked (business 0xF4), in the order they came.
    private var pushed: [Data] = []
    /// How many storage questions these glasses take at once, once asked (see `storageWindow`).
    private var storageWindowKnown: Int?
    private var busy = false
    /// An update is being sent: one at a time.
    private var installing = false
    private var queue: [CheckedContinuation<Void, Never>] = []
    private var pump: Task<Void, Never>?
    private let actionSink: AsyncStream<GlassesWire.Action>.Continuation
    private let updateSink: AsyncStream<RNLink.Envelope>.Continuation

    /// What stock firmware asks for and reports during a firmware update. Ends when the link drops.
    nonisolated let updateMessages: AsyncStream<RNLink.Envelope>

    /// What the wearer does on the glasses, in order. Ends when the link drops.
    nonisolated let actions: AsyncStream<GlassesWire.Action>

    private let hostedSink: AsyncStream<HostedWire.Reply>.Continuation

    /// What the glasses say about hosted apps, and what is on their display. Ends when the link drops.
    nonisolated let hosted: AsyncStream<HostedWire.Reply>
    private let dashboardSink: AsyncStream<DashboardWire.Half>.Continuation
    /// What the glasses say of their dashboards without being asked.
    nonisolated let dashboardNews: AsyncStream<DashboardWire.Half>
    private let mirrorSink: AsyncStream<Data>.Continuation
    /// The mirror's messages (`MirrorWire`). Ends when the link drops.
    nonisolated let mirror: AsyncStream<Data>

    private let leggioSink: AsyncStream<LeggioWire.Risposta>.Continuation
    /// Cosa chiede e dove è arrivato il testo che si legge sugli occhiali. Finisce col collegamento.
    nonisolated let letture: AsyncStream<LeggioWire.Risposta>

    /// `phone` is six bytes that name this phone to the glasses.
    init(
        transport: any LinkTransport,
        phone: Data,
        timeout: Duration = .seconds(12),
        random: @escaping @Sendable () -> Data = { Data((0..<4).map { _ in UInt8.random(in: 0...255) }) }
    ) {
        self.transport = transport
        self.phone = phone
        self.timeout = timeout
        self.random = random
        (actions, actionSink) = AsyncStream.makeStream(of: GlassesWire.Action.self)
        (dashboardNews, dashboardSink) = AsyncStream.makeStream(of: DashboardWire.Half.self, bufferingPolicy: .bufferingNewest(8))
        (mirror, mirrorSink) = AsyncStream.makeStream(of: Data.self, bufferingPolicy: .bufferingNewest(256))
        (hosted, hostedSink) = AsyncStream.makeStream(of: HostedWire.Reply.self, bufferingPolicy: .bufferingNewest(64))
        (letture, leggioSink) = AsyncStream.makeStream(of: LeggioWire.Risposta.self, bufferingPolicy: .bufferingNewest(32))
        (updateMessages, updateSink) = AsyncStream.makeStream(of: RNLink.Envelope.self)
    }

    // MARK: Receiving

    private func startPump() {
        guard pump == nil else { return }
        let stream = transport.notifications()
        pump = Task { [weak self] in
            for await chunk in stream {
                await self?.receive(chunk)
            }
            await self?.fail(RNLink.Failure("Gli occhiali si sono scollegati."))
        }
    }

    private func receive(_ chunk: Data) {
        guard failure == nil else { return }
        let frames: [RNLink.Frame]
        do {
            frames = try reader.feed(chunk)
        } catch {
            return fail(error as? RNLink.Failure ?? RNLink.Failure("Gli occhiali hanno mandato qualcosa di illeggibile."))
        }
        for frame in frames {
            if frame.business == GlassesAudio.pushBusiness {
                // A piece of what the glasses heard, sent without being asked for.
                pushed.append(frame.payload)
            } else if var gathering, frame.business == RNLink.Business.diagnostics.rawValue,
               let answer = GlassesBackup.answer(in: frame.payload) {
                gathering.got.append(answer)
                if gathering.got.count >= gathering.want {
                    self.gathering = nil
                    gathering.done.resume(returning: gathering.got)
                } else {
                    self.gathering = gathering
                }
            } else if let waiting, waiting.match(frame) {
                self.waiting = nil
                waiting.done.resume(returning: frame)
            } else if frame.business == RNLink.Business.diagnostics.rawValue,
                      (try? RNLink.parseEnvelope(frame.payload))?.kind == 34 {
                // Not an answer to anything: no request waits for this kind, so none takes it for its own.
                nudged = true
            } else if frame.business == RNLink.Business.appUpdate.rawValue,
                      let envelope = try? RNLink.parseEnvelope(frame.payload),
                      let action = GlassesWire.action(from: envelope) {
                actionSink.yield(action)
            } else if frame.business == RNLink.Business.ota.rawValue,
                      let envelope = try? RNLink.parseEnvelope(frame.payload) {
                updateSink.yield(envelope)
            } else if let message = MirrorWire.body(of: frame) {
                mirrorSink.yield(message)
            } else if let half = DashboardWire.half(in: frame) {
                // Something changed: stored, chosen in the glasses' own Settings, or switched off.
                dashboardSink.yield(half)
            } else if let risposta = LeggioWire.risposta(in: frame) {
                leggioSink.yield(risposta)
            } else if let reply = HostedWire.reply(in: frame) {
                hostedSink.yield(reply)
            }
            // Anything else (status pushes, echoes nobody asked for) is not needed and is dropped.
        }
    }

    private func fail(_ error: RNLink.Failure) {
        guard failure == nil else { return }
        failure = error
        if let waiting {
            self.waiting = nil
            waiting.done.resume(throwing: error)
        }
        if let gathering {
            self.gathering = nil
            gathering.done.resume(throwing: error)
        }
        actionSink.finish()
        updateSink.finish()
        hostedSink.finish()
        dashboardSink.finish()
        mirrorSink.finish()
        leggioSink.finish()
    }

    private func timedOut(_ id: Int) {
        guard let waiting, waiting.id == id else { return }
        self.waiting = nil
        waiting.done.resume(throwing: RNLink.Failure("Gli occhiali non hanno risposto."))
    }

    /// Time is up for a batch of storage questions: what did arrive is handed back.
    private func gatherTimedOut(_ id: Int) {
        guard let gathering, gathering.id == id else { return }
        self.gathering = nil
        gathering.done.resume(returning: gathering.got)
    }

    func close() {
        pump?.cancel()
        fail(RNLink.Failure("Il collegamento è stato chiuso."))
    }

    // MARK: Sending

    private func lock() async {
        if busy {
            await withCheckedContinuation { queue.append($0) }
        } else {
            busy = true
        }
    }

    private func unlock() {
        if queue.isEmpty { busy = false } else { queue.removeFirst().resume() }
    }

    private func write(_ sequence: UInt16, _ business: RNLink.Business, _ payload: Data) async throws {
        if let failure { throw failure }
        try await transport.send(RNLink.frame(sequence: sequence, business: business, payload: payload))
    }

    private func nextSequence() -> UInt16 {
        defer { sequence &+= 1 }
        return sequence
    }

    /// Send one frame and wait for the first frame back that `match` accepts.
    private func request(
        _ business: RNLink.Business, _ payload: Data, sequence fixed: UInt16? = nil, patience: Duration? = nil,
        match: @escaping @Sendable (RNLink.Frame) -> Bool
    ) async throws -> RNLink.Frame {
        await lock()
        defer { unlock() }
        if let failure { throw failure }
        waitID += 1
        let id = waitID
        let timeout = patience ?? timeout
        let timer = Task { [weak self] in
            try? await Task.sleep(for: timeout)
            if !Task.isCancelled { await self?.timedOut(id) }
        }
        defer { timer.cancel() }
        let frame = RNLink.frame(sequence: fixed ?? nextSequence(), business: business, payload: payload)
        return try await withCheckedThrowingContinuation { done in
            // Listen before sending, so a fast answer is not missed.
            waiting = (id, match, done)
            Task {
                do {
                    try await self.transport.send(frame)
                } catch {
                    self.fail(RNLink.Failure("Non riesco a mandare agli occhiali."))
                }
            }
        }
    }

    /// Send a frame the glasses do not answer.
    private func post(_ business: RNLink.Business, _ payload: Data) async throws {
        await lock()
        defer { unlock() }
        try await write(nextSequence(), business, payload)
    }

    // MARK: Sign-in

    /// Prove to the glasses that this is a companion app, and check they are the glasses they say.
    func signIn(name: String = "Lens") async throws {
        startPump()
        let descriptor = try await transport.pairingInfo()
        guard descriptor.count == 20 else { throw RNLink.Failure("Questi non sembrano gli occhiali.") }
        let glasses = Data(descriptor.prefix(6))
        let pairing = RNLink.Business.pairing.rawValue

        let first = try await request(.pairing, RNLink.hello(phone: phone, name: name), sequence: 0) {
            $0.business == pairing && $0.payload.first == 17
        }
        let hello = try RNLink.container(first.payload, tag: 17)
        guard hello[17] == glasses, let version = hello[16], version == Data([1]) || version == Data([2]) else {
            throw RNLink.Failure("Gli occhiali hanno risposto come un altro dispositivo.")
        }
        guard (hello[26] ?? Data()).isEmpty, hello[25] == nil else {
            throw RNLink.Failure("Questi occhiali sono legati a un account. L'app entra solo come ospite.")
        }
        let mine = random()
        let challenge = RNLink.tlv(24, RNLink.tlv(16, mine) + RNLink.tlv(17, RNLink.proof(random: mine, phone: phone, glasses: glasses)))
        let second = try await request(.pairing, challenge, sequence: 1) {
            $0.business == pairing && $0.payload.first == 25
        }
        let answer = try RNLink.container(second.payload, tag: 25)
        guard let theirs = answer[16], answer[17] == RNLink.proof(random: theirs, phone: phone, glasses: glasses) else {
            throw RNLink.Failure("Gli occhiali non hanno superato il controllo di accesso.")
        }
    }

    // MARK: Dashboard

    private func app(kind: Int, json: String, data: Data = Data()) async throws -> RNLink.Envelope {
        let business = RNLink.Business.appUpdate.rawValue
        let frame = try await request(.appUpdate, RNLink.envelope(kind: kind, json: json, data: data)) { frame in
            frame.business == business && (try? RNLink.parseEnvelope(frame.payload))?.kind == kind
        }
        return try RNLink.parseEnvelope(frame.payload)
    }

    private func put(json: String, value: String, what: String) async throws {
        let data = Data(value.utf8)
        guard data.count <= GlassesWire.maxValueBytes else { throw RNLink.Failure("\(what) è troppo lungo per gli occhiali.") }
        let reply = try await app(kind: 5, json: json, data: data)
        guard reply.json["result"]?.bool == true else { throw RNLink.Failure("Gli occhiali hanno rifiutato \(what). Forse il loro firmware è più vecchio di questa app.") }
    }

    /// Set one text field of the dashboard.
    func put(_ field: GlassesWire.Field, _ value: String) async throws {
        try await put(json: "{\"field\":\"\(field.rawValue)\"}", value: value, what: field.rawValue)
    }

    /// Set row `index` of a list that has `count` rows at revision `rev`. `count` 0 empties the list.
    func put(row name: String, index: Int, count: Int, rev: Int, _ value: String) async throws {
        try await put(json: "{\"field\":\"\(name)\",\"index\":\(index),\"count\":\(count),\"rev\":\(rev)}", value: value, what: name)
    }

    /// A message about hosted apps (`HostedWire`). The glasses answer when they have shown it.
    func postHosted(_ messages: [Data]) async throws {
        for message in messages { try await post(.nativeApp, message) }
    }

    // MARK: Dashboards made in Lens (`DashboardWire`)

    /// Half of the slots on the glasses, and how things stand. Older firmware does not answer.
    func dashboards(part: Int, patience: Duration = .seconds(3)) async throws -> DashboardWire.Half {
        let frame = try await request(.nativeApp, DashboardWire.message(.list, [UInt8(clamping: part)]), patience: patience) { frame in
            DashboardWire.half(in: frame)?.part == part
        }
        guard let half = DashboardWire.half(in: frame) else { throw RNLink.Failure("Gli occhiali non hanno risposto.") }
        return half
    }

    /// Ask for something about a dashboard and wait for what became of it.
    func dashboard(_ ask: DashboardWire.Ask, _ rest: [UInt8] = []) async throws -> DashboardWire.Answer {
        try await dashboard(ask, DashboardWire.message(ask, rest), id: nil)
    }

    func dashboard(_ ask: DashboardWire.Ask, _ message: Data, id: UInt8?) async throws -> DashboardWire.Answer {
        let frame = try await request(.nativeApp, message) { frame in
            guard let answer = DashboardWire.answer(in: frame) else { return false }
            return answer.to == ask.rawValue && (id == nil || answer.id == id)
        }
        guard let answer = DashboardWire.answer(in: frame) else { throw RNLink.Failure("Gli occhiali non hanno risposto.") }
        return answer
    }

    // MARK: Clock, phone and settings

    func setClock(_ date: Date, calendar: Calendar = .current) async throws {
        let parts = calendar.dateComponents([.year, .month, .day, .weekday, .hour, .minute, .second], from: date)
        let year = UInt16(clamping: parts.year ?? 2000)
        // The glasses count Monday as 1 and Sunday as 7.
        let weekday = UInt8(((parts.weekday ?? 2) + 5) % 7 + 1)
        try await post(.system, Data([
            1, 0x01, UInt8(year & 0xFF), UInt8(year >> 8), UInt8(parts.month ?? 1), UInt8(parts.day ?? 1), weekday,
            UInt8(parts.hour ?? 0), UInt8(parts.minute ?? 0), UInt8(parts.second ?? 0),
        ]))
    }

    /// Tells the glasses the phone is here. They show "phone not connected" until they hear this.
    func setPhoneState(battery: Int, charging: Bool) async throws {
        try await post(.system, Data([1, 0x02, UInt8(clamping: max(0, battery)), charging ? 1 : 0, 1, 0]))
    }

    private static func isSettings(_ frame: RNLink.Frame) -> Bool {
        frame.business == RNLink.Business.system.rawValue && (12...13).contains(frame.payload.count) && frame.payload.prefix(2) == Data([1, 0x03])
    }

    /// The glasses' settings as they store them: twelve bytes, or thirteen when the firmware also
    /// has a screen height. Lens changes only its own.
    func readSettings() async throws -> Data {
        try await request(.system, Data([1, 0x06]), match: Self.isSettings).payload
    }

    /// Write settings and return what the glasses report back.
    func writeSettings(_ settings: Data) async throws -> Data {
        guard (12...13).contains(settings.count), settings.prefix(2) == Data([1, 0x03]) else { throw RNLink.Failure("Queste non sono impostazioni degli occhiali.") }
        return try await request(.system, settings, match: Self.isSettings).payload
    }

    /// The settings the glasses keep themselves (`OwnSettings`): change one, or with no change only
    /// ask. Returns all of them as they now stand. Firmware without them does not answer.
    func ownSettings(
        _ change: OwnSettings.Change? = nil, patience: Duration = .seconds(3), tag: UInt8 = OwnSettings.tag
    ) async throws -> OwnSettings {
        let frame = try await request(.system, OwnSettings.message(change, tag: tag), patience: patience) { frame in
            frame.business == RNLink.Business.system.rawValue && OwnSettings(frame.payload) != nil
        }
        guard let settings = OwnSettings(frame.payload) else { throw RNLink.Failure("Gli occhiali non hanno risposto.") }
        return settings
    }

    // MARK: Gesti, fila delle app, testi, ritorno a RayNeo (`Gesti.swift`)

    func gesti(_ gesto: Gesto? = nil, _ azione: Azione = .solito, patience: Duration = .seconds(3)) async throws -> Gesti {
        let frame = try await request(.system, Gesti.messaggio(gesto, azione), patience: patience) { frame in
            frame.business == RNLink.Business.system.rawValue && Gesti(frame.payload) != nil
        }
        guard let gesti = Gesti(frame.payload) else { throw RNLink.Failure("Gli occhiali non hanno risposto.") }
        return gesti
    }

    func filaApp(_ fila: [VoceMenu]? = nil, patience: Duration = .seconds(3)) async throws -> [VoceMenu] {
        let frame = try await request(.system, VoceMenu.messaggio(fila), patience: patience) { frame in
            frame.business == RNLink.Business.system.rawValue && VoceMenu.fila(frame.payload) != nil
        }
        guard let adesso = VoceMenu.fila(frame.payload) else { throw RNLink.Failure("Gli occhiali non hanno risposto.") }
        return adesso
    }

    func mandaTesto(_ messaggio: Data) async throws { try await post(.nativeApp, messaggio) }

    /// Gli occhiali si riavviano subito nel sistema originale di RayNeo.
    func tornaOriginale() async throws { try await post(.system, Gesti.tornaOriginale) }

    /// Ask the firmware-update service something and wait for its answer of the same kind.
    func update(kind: Int, json: String = "{}") async throws -> RNLink.Envelope {
        let business = RNLink.Business.ota.rawValue
        var payload = RNLink.envelope(kind: kind, json: json)
        payload.append(contentsOf: [0x22, 0x00])
        let frame = try await request(.ota, payload) { frame in
            frame.business == business && (try? RNLink.parseEnvelope(frame.payload))?.kind == kind
        }
        return try RNLink.parseEnvelope(frame.payload)
    }

    /// Answer something the glasses asked for during a firmware update.
    func answerUpdate(kind: Int, json: Data, data: Data = Data()) async throws {
        var payload = Data([0x08, 0x01, 0x10]) + RNLink.varint(kind)
        payload.append(0x1A)
        payload.append(RNLink.varint(json.count))
        payload.append(json)
        if !data.isEmpty || kind == 7 {
            payload.append(0x22)
            payload.append(RNLink.varint(data.count))
            payload.append(data)
        }
        try await post(.ota, payload)
    }

    /// The newest part of the glasses' own log, oldest line first.
    ///
    /// The glasses keep the last 16 KiB and number every byte they ever wrote. A request names
    /// the byte to start at; one from before what is kept is answered from the oldest byte kept,
    /// without saying so. So the end is found first (the first byte number that gets nothing
    /// back), and reading starts a little less than 16 KiB before it.
    func log() async throws -> Data {
        let business = RNLink.Business.diagnostics.rawValue
        func part(_ from: Int) async throws -> RNLink.Envelope {
            let frame = try await request(.diagnostics, RNLink.envelope(kind: 4, json: "{\"from\":\(from)}")) { frame in
                frame.business == business && (try? RNLink.parseEnvelope(frame.payload))?.kind == 4
            }
            return try RNLink.parseEnvelope(frame.payload)
        }
        var written = 0  // a byte number that has been written
        var end = 1      // becomes the first that has not
        while end < 1 << 31, try await !part(end).data.isEmpty {
            written = end
            end *= 2
        }
        while end - written > 1 {
            let middle = (written + end) / 2
            if try await part(middle).data.isEmpty { end = middle } else { written = middle }
        }
        var log = Data()
        let start = max(0, end - 15000)
        for _ in 0..<200 {
            let next = try await part(start + log.count)
            log.append(next.data)
            if next.data.isEmpty || next.json["more"]?.int != 1 { break }
        }
        return log
    }

    /// How listening through the glasses' microphone is going (`GlassesAudio.Status`). With
    /// `on` the glasses are also told to capture, or to stop.
    /// `push` asks for blocks to be sent as they are made, with no asking for each; `have` says
    /// which blocks of which start of the glasses the phone has safely (all below the number).
    func audioStatus(
        on: Bool? = nil, push: Bool? = nil, have: (boot: UInt32, below: UInt32)? = nil,
        slowClock: Bool? = nil,
        folded: (deeper: Bool, deepMinutes: Int, shipTest: Bool)? = nil
    ) async throws -> RNLink.Envelope {
        let business = RNLink.Business.diagnostics.rawValue
        let fields = [
            on.map { "\"on\":\($0 ? 1 : 0)" },
            // Glasses with an older build could be told to encode as Opus, and stay so until
            // they restart. Whoever sets the stream up says ADPCM (1); a newer build reads past it.
            on != nil || push != nil ? "\"codec\":\(GlassesAudio.adpcm)" : nil,
            push.map { "\"push\":\($0 ? 1 : 0)" }, have.map { "\"boot\":\($0.boot),\"ack\":\($0.below)" },
            // The processor at half pace (Maintenance). A firmware without it reads past the words.
            // The radio asleep between its events (`rsl`) drops the link: always told off.
            slowClock.map { "\"slow\":\($0 ? 1 : 0),\"rsl\":0" },
            // For folded glasses: a deeper rest, deep sleep after so many minutes (0 is off),
            // and, once, a test of ship mode. `dsd` 1 is deep sleep without stopping the
            // processor's clock, always: stopping it (2) is untried.
            folded.map { "\"dfr\":\($0.deeper ? 1 : 0),\"dsl\":\($0.deepMinutes),\"dsd\":1" + ($0.shipTest ? ",\"ship\":1" : "") },
        ].compactMap { $0 }
        let json = "{" + fields.joined(separator: ",") + "}"
        let frame = try await request(.diagnostics, RNLink.envelope(kind: 32, json: json)) { frame in
            frame.business == business && (try? RNLink.parseEnvelope(frame.payload))?.kind == 32
        }
        return try RNLink.parseEnvelope(frame.payload)
    }

    /// A piece of block `seq` of what the glasses heard, from byte `off`; blocks below `ack` are
    /// safely on the phone and may go. The answer says which block and byte it is really for.
    func audioRead(boot: UInt32, ack: UInt32, seq: UInt32, off: Int) async throws -> RNLink.Envelope {
        let business = RNLink.Business.diagnostics.rawValue
        let json = "{\"boot\":\(boot),\"ack\":\(ack),\"seq\":\(seq),\"off\":\(off)}"
        let frame = try await request(.diagnostics, RNLink.envelope(kind: 33, json: json)) { frame in
            frame.business == business && (try? RNLink.parseEnvelope(frame.payload))?.kind == 33
        }
        return try RNLink.parseEnvelope(frame.payload)
    }

    /// Whether the glasses have said there is sound waiting since this was last asked.
    /// The pieces the glasses have sent unasked since this was last called.
    func audioPushed() -> [Data] {
        defer { pushed.removeAll(keepingCapacity: true) }
        return pushed
    }

    func audioNudged() -> Bool {
        defer { nudged = false }
        return nudged
    }

    /// Ask the glasses' storage a few questions at once (a backup: `GlassesBackup`) and collect
    /// the answers. Each answer says what it answers, so their order does not matter. Returns
    /// fewer than were asked if some did not come within `patience`; reading changes nothing on
    /// the glasses, so asking again is always safe.
    func storage(_ asks: [GlassesBackup.Ask], patience: Duration = .seconds(4)) async throws -> [GlassesBackup.Answer] {
        guard !asks.isEmpty else { return [] }
        await lock()
        defer { unlock() }
        if let failure { throw failure }
        waitID += 1
        let id = waitID
        let timer = Task { [weak self] in
            try? await Task.sleep(for: patience)
            if !Task.isCancelled { await self?.gatherTimedOut(id) }
        }
        defer { timer.cancel() }
        let frames = asks.map { RNLink.frame(sequence: nextSequence(), business: .diagnostics, payload: RNLink.envelope(kind: $0.k, json: $0.j)) }
        return try await withCheckedThrowingContinuation { done in
            // Listen before sending, so a fast answer is not missed.
            gathering = (id, asks.count, [], done)
            Task {
                do {
                    for frame in frames { try await self.transport.send(frame) }
                } catch {
                    self.fail(RNLink.Failure("Non riesco a mandare agli occhiali."))
                }
            }
        }
    }

    /// How many storage questions to have in the air at once. io-local that sends its answers
    /// in long packets says so in its link report and takes more; older io-local gets the eight
    /// it always did. Asked once a connection.
    func storageWindow() async -> Int {
        if let storageWindowKnown { return storageWindowKnown }
        let business = RNLink.Business.diagnostics.rawValue
        let report = try? await request(.diagnostics, RNLink.envelope(kind: 1, json: "{}")) { frame in
            frame.business == business && (try? RNLink.parseEnvelope(frame.payload))?.kind == 1
        }
        let said = report.flatMap { try? RNLink.parseEnvelope($0.payload) }?.json["bwin"]?.int
        let window = min(max(said ?? GlassesBackup.window, 1), 24)
        storageWindowKnown = window
        return window
    }

    /// Send a new io-local build to glasses that are running io-local, which check it whole, write
    /// it over their own and restart. Nothing is written unless every byte arrived and its
    /// hashes match; the stock firmware beside it is never touched.
    ///
    /// Pieces go several at a time with one answer for the lot; the answer says which byte the
    /// glasses want next, so a piece lost on the way is simply sent again from there. An answer
    /// that does not come is waited for a little longer each time, and the sending goes on from the
    /// last byte the glasses said they have (`InvioAPezzi`), for as long as the link is there. Given
    /// up or called off, the glasses are told, so they go back to listening.
    func install(
        _ payload: Data, crc32: UInt32, sha256: String, progress: @escaping @Sendable (Double) -> Void
    ) async throws {
        guard !installing else { throw RNLink.Failure("Un aggiornamento sta già andando agli occhiali.") }
        installing = true
        defer { installing = false }
        do {
            try await send(update: payload, crc32: crc32, sha256: sha256, progress: progress)
        } catch {
            if failure == nil {
                // A beginning no glasses accept: it makes them forget the one under way.
                _ = try? await askUpdate(10, "{\"size\":\(UInt32.max),\"crc32\":0,\"sha256\":\"\(String(repeating: "0", count: 64))\"}", patience: .seconds(3))
            }
            throw (error as? Stopped).map { RNLink.Failure($0.why) } ?? error
        }
    }

    private func askUpdate(_ kind: Int, _ json: String, _ data: Data = Data(), patience: Duration? = nil) async throws -> RNLink.Envelope {
        let business = RNLink.Business.diagnostics.rawValue
        let frame = try await request(.diagnostics, RNLink.envelope(kind: kind, json: json, data: data), patience: patience) { frame in
            frame.business == business && (try? RNLink.parseEnvelope(frame.payload))?.kind == kind
        }
        return try RNLink.parseEnvelope(frame.payload)
    }

    private func send(update payload: Data, crc32: UInt32, sha256: String, progress: @escaping @Sendable (Double) -> Void) async throws {
        let bytes = [UInt8](payload)
        func begin() async throws -> RNLink.Envelope {
            let begun = try await askUpdate(10, "{\"size\":\(bytes.count),\"crc32\":\(crc32),\"sha256\":\"\(sha256)\"}")
            guard begun.json["ok"]?.int == 1 else { throw Stopped(why: Self.refusal(begun, size: bytes.count)) }
            return begun
        }
        let begun = try await begin()
        var sending = InvioAPezzi(lungo: bytes.count, pezzo: begun.json["chunk"]?.int ?? 200, finestra: begun.json["win"]?.int ?? 8)
        while true {
            try Task.checkCancellation()
            do {
                switch sending.prossima() {
                case .manda(let range, vuoleRisposta: false):
                    try await post(.diagnostics, RNLink.envelope(kind: 11, json: "{\"o\":\(range.lowerBound)}", data: Data(bytes[range])))
                    sending.partito()
                case .manda(let range, vuoleRisposta: true):
                    let answer = try await askUpdate(11, "{\"o\":\(range.lowerBound),\"a\":1}", Data(bytes[range]), patience: .seconds(6))
                    switch sending.risposta(prossimo: answer.json["next"]?.int, errore: answer.json["err"]?.string) {
                    case .avanti: progress(sending.parte)
                    case .daCapo: _ = try await begin()
                    case .basta:
                        let why = answer.json["err"]?.string
                        throw Stopped(why: why.map { "Gli occhiali hanno smesso di ricevere l'aggiornamento (\($0))." } ?? "L'aggiornamento continuava a perdersi per strada. Avvicina il telefono e riprova.")
                    }
                case .chiudi:
                    let done = try await askUpdate(12, "{\"commit\":1}")
                    guard done.json["ok"]?.int == 1 else { throw Stopped(why: Self.refusal(done, size: bytes.count)) }
                    return
                }
            } catch where error is Stopped || error is CancellationError {
                throw error
            } catch {
                // Only an answer that got lost is worth going on for: with the link gone there is no one to send to.
                guard failure == nil, let wait = sending.guasto() else { throw error }
                try await Task.sleep(for: .seconds(wait))
            }
        }
    }

    /// The glasses said no: asking again would not help.
    private struct Stopped: Error { let why: String }

    /// Why the glasses would not take an update, in words.
    private static func refusal(_ answer: RNLink.Envelope, size: Int) -> String {
        switch answer.json["err"]?.string {
        case "low_battery":
            "La batteria degli occhiali è al \(answer.json["bat"]?.int ?? 0)%. Prima caricali oltre il 20%."
        case "bad_size":
            if let most = answer.json["max"]?.int, size > most, most < 600_000 {
                "Il firmware degli occhiali è di prima che l'app potesse mandare aggiornamenti così grandi. Installa questo alla vecchia maniera, dopo un Roll Back; poi gli aggiornamenti si fanno da qui."
            } else {
                "Gli occhiali non accettano un aggiornamento di quelle dimensioni."
            }
        case "not_mux": "Questi occhiali non sono stati preparati per far girare il nostro sistema accanto al firmware originale."
        case "unsupported": "Il firmware degli occhiali non accetta aggiornamenti dall'app."
        case "sha256_mismatch", "crc32_mismatch", "begin_crc32_mismatch", "incomplete":
            "L'aggiornamento non è arrivato intero, quindi gli occhiali non l'hanno scritto. Riprova."
        case let other?: "Gli occhiali hanno rifiutato l'aggiornamento (\(other))."
        case nil: "Gli occhiali hanno rifiutato l'aggiornamento."
        }
    }

    /// Firmware name and battery, read-only.
    func status() async throws -> Status {
        let version = try await update(kind: 1).json["OsVersion"]?.string
        let battery = try await update(kind: 2).json["BatteryLevel"]?.int
        return Status(firmware: version, battery: battery)
    }
}
