import Foundation

/// Copying the glasses' two flash chips to the desktop, for safe keeping.
///
/// The phone only carries. The desktop decides what to ask the glasses, the glasses answer a few
/// hundred bytes at a time, and each answer goes straight to the desktop: nothing is kept here.
/// What has arrived is on the desktop's disk, so a dropped link, a locked phone or a closed app
/// all continue from where they were. Nothing is ever written to the glasses.
enum GlassesBackup {
    /// One question for the glasses' storage: a kind (20 to 23 for a backup, 24 to 26 for the
    /// store of sound) and its JSON.
    struct Ask: Decodable, Sendable, Equatable {
        let k: Int
        let j: String
    }

    /// One answer, as the glasses sent it.
    struct Answer: Sendable {
        let kind: Int
        let json: Data
        let data: Data

        /// As the desktop reads it: kind, the two lengths, the JSON, the bytes.
        var packed: Data {
            var out = Data([UInt8(truncatingIfNeeded: kind),
                            UInt8(json.count & 0xFF), UInt8(json.count >> 8),
                            UInt8(data.count & 0xFF), UInt8(data.count >> 8)])
            out.append(json)
            out.append(data)
            return out
        }
    }

    /// What the desktop says after each batch: what to ask next and how far along it is.
    struct Step: Decodable, Sendable {
        let id: String?
        let requests: [Ask]
        let phase: String
        let line: String
        let progress: Double
        let eta: Int?
        let done: Bool
        let complete: Bool?
        let folder: String?
        /// The desktop cannot go on, and `line` says why.
        let failed: Bool?
    }

    /// What to show while it runs.
    struct Progress: Sendable, Equatable {
        var line: String
        var fraction: Double
        /// Seconds left, once enough has been carried to tell.
        var eta: Int?
        /// The link or the desktop is away and it is waiting for them.
        var waiting = false
    }

    /// The answer in a diagnostics frame, if it is one of the storage kinds, or one asked the
    /// same way (`CompassSetup`, `ExtraMemory`). The JSON is kept as sent, so the desktop reads exactly what the glasses wrote.
    static func answer(in payload: Data) -> Answer? {
        let bytes = [UInt8](payload)
        var at = 0
        func varint() -> Int? {
            var value = 0
            for shift in stride(from: 0, to: 35, by: 7) {
                guard at < bytes.count else { return nil }
                let byte = bytes[at]
                at += 1
                value |= Int(byte & 127) << shift
                if byte < 128 { return value }
            }
            return nil
        }
        var kind: Int?, json = Data(), data = Data()
        while at < bytes.count {
            guard let key = varint() else { return nil }
            switch (key >> 3, key & 7) {
            case (1, 0): guard varint() != nil else { return nil }
            case (2, 0): kind = varint()
            case (3, 2), (4, 2):
                guard let size = varint(), size <= bytes.count - at else { return nil }
                if key >> 3 == 3 { json = Data(bytes[at..<(at + size)]) } else { data = Data(bytes[at..<(at + size)]) }
                at += size
            default: return nil
            }
        }
        guard let kind, (20...29).contains(kind) || kind == CompassSetup.kind || kind == ExtraMemory.kind else { return nil }
        return Answer(kind: kind, json: json, data: data)
    }

    private struct Silent: Error {}

    /// How many questions are in the air at once. The glasses answer each in a few milliseconds
    /// and hold their answers until the radio has room, so this only has to be small enough that
    /// questions never pile up on their side: the same as an update's pieces. io-local that
    /// sends long packets asks for more (`GlassesSession.storageWindow`).
    static let window = 8

    /// Runs a backup to its end. `link` gives the session to the glasses, or throws while they
    /// are away; `patience` is how long to wait for them or the desktop before giving up, and
    /// `answerWait` how long to wait for the answers to one handful of questions.
    static func run(
        link: @escaping @Sendable () async throws -> GlassesSession,
        desk: any BackupDesk,
        patience: Duration = .seconds(900),
        pause: Duration = .seconds(2),
        answerWait: Duration = .seconds(4),
        report: @escaping @Sendable (Progress) -> Void
    ) async throws -> Step {
        var id: String?
        var answers = Data()
        var shown = Progress(line: "Chiedo agli occhiali cosa sono", fraction: 0)
        var waitingSince: ContinuousClock.Instant?
        var silent = 0
        let clock = ContinuousClock()

        /// Notes a wait, and says whether patience has run out.
        func waited() -> Bool {
            let since = waitingSince ?? clock.now
            waitingSince = since
            shown.waiting = true
            report(shown)
            return clock.now - since > patience
        }

        while true {
            try Task.checkCancellation()
            let step: Step
            do {
                step = try await desk.next(id: id, answers: answers)
            } catch is CancellationError {
                throw CancellationError()
            } catch {
                // The desktop is away. What was gathered is kept and offered again.
                if waited() { throw RNLink.Failure("Non ho raggiunto il tuo computer. Quello che è stato copiato resta; ricomincia per andare avanti.") }
                try await Task.sleep(for: pause)
                continue
            }
            answers = Data()
            id = step.id
            shown.line = step.line
            shown.fraction = step.progress
            shown.eta = step.eta
            if step.done {
                shown.waiting = false
                report(shown)
                return step
            }
            if step.failed == true { throw RNLink.Failure(step.line) }
            do {
                let session = try await link()
                // Glasses that send long packets take more questions at once.
                let window = await session.storageWindow()
                var heard = 0
                for start in stride(from: 0, to: step.requests.count, by: window) {
                    try Task.checkCancellation()
                    let asks = Array(step.requests[start..<min(start + window, step.requests.count)])
                    let got = try await session.storage(asks, patience: answerWait)
                    for answer in got { answers.append(answer.packed) }
                    heard += got.count
                    // Fewer answers than questions: something was lost. The desktop works out what.
                    if got.count < asks.count { break }
                }
                if heard == 0 {
                    // Connected, and silent: firmware from before it could answer these.
                    silent += 1
                    if silent >= 4 { throw GlassesBackup.Silent() }
                    continue
                }
                silent = 0
                waitingSince = nil
                shown.waiting = false
                report(shown)
            } catch is GlassesBackup.Silent {
                throw RNLink.Failure("Gli occhiali non hanno risposto. Aggiorna il sistema e riprova.")
            } catch is CancellationError {
                throw CancellationError()
            } catch {
                // The glasses went away. Hand over what did arrive, then begin again by asking
                // them what they are, so nothing is ever filed under the wrong glasses.
                if !answers.isEmpty { _ = try? await desk.next(id: id, answers: answers) }
                answers = Data()
                id = nil
                if waited() { throw RNLink.Failure("Gli occhiali sono rimasti irraggiungibili. Quello che è stato copiato resta; ricomincia per andare avanti.") }
                try await Task.sleep(for: pause)
            }
        }
    }
}

/// Where the answers go and the questions come from: the relay on the desktop.
protocol BackupDesk: Sendable {
    func next(id: String?, answers: Data) async throws -> GlassesBackup.Step
}

/// The relay's backup route.
struct HTTPBackupDesk: BackupDesk {
    let base: URL
    /// How many questions to be given at a time.
    var batch = 48

    private static let session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 30
        config.waitsForConnectivity = false
        config.httpCookieAcceptPolicy = .never
        config.urlCache = nil
        return URLSession(configuration: config)
    }()

    func next(id: String?, answers: Data) async throws -> GlassesBackup.Step {
        guard var parts = URLComponents(url: base, resolvingAgainstBaseURL: false) else { throw RNLink.Failure("L'indirizzo del tuo computer non è utilizzabile.") }
        parts.path = "/api/glasses-backup/next"
        parts.queryItems = [URLQueryItem(name: "n", value: String(batch))] + (id.map { [URLQueryItem(name: "id", value: $0)] } ?? [])
        guard let url = parts.url else { throw RNLink.Failure("L'indirizzo del tuo computer non è utilizzabile.") }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        let (data, response) = try await Self.session.upload(for: request, from: answers)
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw RNLink.Failure("Il tuo computer non ha accettato il backup.")
        }
        return try JSONDecoder().decode(GlassesBackup.Step.self, from: data)
    }
}
