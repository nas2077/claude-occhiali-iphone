@preconcurrency import CoreBluetooth
import Foundation

/// The one Bluetooth central of this app, kept for as long as Lens runs and known to iOS by name,
/// so that iOS starts Lens again for the glasses if it had to end it in the background.
///
/// It also keeps a connection asked for between one `BluetoothLink` and the next: iOS holds such
/// a request for as long as it takes, with Lens asleep, and wakes Lens when the glasses answer.
/// Everything inside runs on `queue`, which is also where CoreBluetooth calls back.
final class BluetoothCentral: NSObject, CBCentralManagerDelegate, @unchecked Sendable {
    static let shared = BluetoothCentral()
    /// Called when iOS has started Lens again for the glasses; set by the app.
    nonisolated(unsafe) static var restored: (@Sendable () -> Void)?

    let queue = DispatchQueue(label: "lens.bluetooth")
    private var made: CBCentralManager?
    private var link: BluetoothLink?
    /// The glasses a connection is asked for (or held) with no link using it.
    private(set) var kept: CBPeripheral?
    /// `kept` came back from iOS already connected, from before Lens was ended.
    private var stale = false
    private var droppedAt: Date?

    /// Made on first use: making it is what asks for leave to use Bluetooth.
    var manager: CBCentralManager {
        if let made { return made }
        let new = CBCentralManager(
            delegate: self, queue: queue,
            options: [CBCentralManagerOptionRestoreIdentifierKey: (Bundle.main.bundleIdentifier ?? "lens") + ".central"]
        )
        made = new
        return new
    }

    /// Make the central now, so iOS can hand back what it kept. Call as Lens starts, and only
    /// when the link to the glasses is switched on.
    func wake() {
        queue.async { _ = self.manager }
    }

    /// Stop asking for the glasses: the link was switched off.
    func letGo() {
        queue.async {
            if let kept = self.kept { self.made?.cancelPeripheralConnection(kept) }
            self.kept = nil
            self.stale = false
            self.droppedAt = nil
        }
    }

    func attach(_ new: BluetoothLink) {
        if let old = link, old !== new { old.replaced() }
        link = new
        new.stateChanged(manager)
    }

    func detach(_ old: BluetoothLink) {
        guard link === old else { return }
        link = nil
        made?.stopScan()
    }

    /// The link ended without Lens asking: ask iOS for the glasses again at once, before anything else.
    func hold(_ peripheral: CBPeripheral) {
        kept = peripheral
        if droppedAt == nil { droppedAt = Date() }
        manager.connect(peripheral)
        LinkJournal.note("a connection to the glasses is left pending with iOS")
    }

    /// The link was closed on purpose. Not when another link has taken the glasses over meanwhile.
    func release(_ peripheral: CBPeripheral, by old: BluetoothLink) {
        guard link == nil || link === old else { return }
        made?.cancelPeripheralConnection(peripheral)
        if kept?.identifier == peripheral.identifier {
            kept = nil
            stale = false
            droppedAt = nil
        }
    }

    /// Whether this connection is one from before Lens was ended. Asked once.
    func takeStale(_ peripheral: CBPeripheral) -> Bool {
        defer { stale = false }
        return stale && kept?.identifier == peripheral.identifier
    }

    func centralManagerDidUpdateState(_ central: CBCentralManager) {
        link?.stateChanged(central)
    }

    func centralManager(_ central: CBCentralManager, willRestoreState state: [String: Any]) {
        let back = state[CBCentralManagerRestoredStatePeripheralsKey] as? [CBPeripheral] ?? []
        if let first = back.first {
            kept = first
            stale = first.state == .connected
        }
        let how = back.first.map { $0.state == .connected ? "gli occhiali ancora collegati" : "un collegamento in attesa" } ?? "niente tenuto"
        LinkJournal.note("restored by iOS: Lens was started again for the glasses (\(how))")
        Self.restored?()
    }

    func centralManager(_ central: CBCentralManager, didDiscover found: CBPeripheral, advertisementData: [String: Any], rssi: NSNumber) {
        link?.discovered(found, central)
    }

    func centralManager(_ central: CBCentralManager, didConnect connected: CBPeripheral) {
        if let droppedAt {
            LinkJournal.note(String(format: "the glasses answered again %.0f s after the link ended", Date().timeIntervalSince(droppedAt)))
            self.droppedAt = nil
        }
        if let link {
            link.connected(connected, central)
        } else if connected.identifier != kept?.identifier {
            central.cancelPeripheralConnection(connected)
        }
    }

    func centralManager(_ central: CBCentralManager, didFailToConnect failed: CBPeripheral, error: (any Error)?) {
        link?.failed(failed)
    }

    func centralManager(_ central: CBCentralManager, didDisconnectPeripheral gone: CBPeripheral, error: (any Error)?) {
        if let link {
            link.gone(gone, error, central)
        } else if gone.identifier == kept?.identifier {
            // Answered and lost again before a link took it up: keep asking.
            if droppedAt == nil { droppedAt = Date() }
            central.connect(gone)
        }
    }
}

/// One Bluetooth connection to the glasses. Make a new one for each attempt.
///
/// Everything inside runs on the central's queue, which is also where CoreBluetooth calls back.
final class BluetoothLink: NSObject, LinkTransport, @unchecked Sendable {
    private static let service = CBUUID(string: "B81D")
    private static let toGlasses = CBUUID(string: "EA8B70D5-2BD3-49AB-9C31-9C38B2C3C4F9")
    private static let fromGlasses = CBUUID(string: "7DB3E235-3608-41F3-A03C-955FCBD2EA4B")
    private static let pairing = CBUUID(string: "EA8B60C5-2BD3-49AB-9C31-9D38B1C5C5F9")

    private let central = BluetoothCentral.shared
    private var queue: DispatchQueue { central.queue }
    private let known: UUID?
    private let stream: AsyncStream<Data>
    private let sink: AsyncStream<Data>.Continuation
    private var peripheral: CBPeripheral?
    /// iOS has said the glasses are connected to this link.
    private var linked = false
    private var writer: CBCharacteristic?
    private var descriptor: CBCharacteristic?
    private var opening: CheckedContinuation<UUID, any Error>?
    private var reading: CheckedContinuation<Data, any Error>?
    private var waitingForRoom: [() -> Void] = []
    private var closed: RNLink.Failure?

    /// `known` is the glasses this phone connected to last time, if any.
    init(known: UUID?) {
        self.known = known
        (stream, sink) = AsyncStream.makeStream(of: Data.self)
    }

    /// Find the glasses and connect. Waits as long as it takes; `close()` ends the wait.
    /// Returns what iOS calls these glasses, to find them faster next time.
    func open() async throws -> UUID {
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { done in
                queue.async {
                    // Closed before it began: the task was cancelled.
                    if let closed = self.closed { return done.resume(throwing: closed) }
                    self.opening = done
                    self.central.attach(self)
                }
            }
        } onCancel: {
            close()
        }
    }

    func close() {
        queue.async { self.end(RNLink.Failure("Il collegamento è stato chiuso.")) }
    }

    /// Another link has been opened in this one's place.
    func replaced() {
        end(RNLink.Failure("Il collegamento è stato chiuso."))
    }

    /// `keep`: this was not Lens's doing, so a connection is asked for again at once and left
    /// with iOS, which holds it while Lens sleeps. Otherwise the connection is given up.
    private func end(_ reason: RNLink.Failure, keep: Bool = false) {
        guard closed == nil else { return }
        closed = reason
        if let peripheral {
            if keep { central.hold(peripheral) } else { central.release(peripheral, by: self) }
        }
        central.detach(self)
        opening?.resume(throwing: reason)
        opening = nil
        reading?.resume(throwing: reason)
        reading = nil
        let waiting = waitingForRoom
        waitingForRoom = []
        waiting.forEach { $0() }
        sink.finish()
    }

    // MARK: LinkTransport

    nonisolated func notifications() -> AsyncStream<Data> { stream }

    func pairingInfo() async throws -> Data {
        try await withCheckedThrowingContinuation { done in
            queue.async {
                if let closed = self.closed { return done.resume(throwing: closed) }
                guard let peripheral = self.peripheral, let descriptor = self.descriptor, self.reading == nil else {
                    return done.resume(throwing: RNLink.Failure("Gli occhiali non sono pronti."))
                }
                self.reading = done
                peripheral.readValue(for: descriptor)
            }
        }
    }

    func send(_ data: Data) async throws {
        var rest = data
        while !rest.isEmpty {
            let piece = rest
            let sent: Int = try await withCheckedThrowingContinuation { done in
                queue.async { self.write(piece, done) }
            }
            rest = rest.dropFirst(sent)
        }
    }

    /// Write as much of `data` as fits in one packet, once the radio has room for it.
    private func write(_ data: Data, _ done: CheckedContinuation<Int, any Error>) {
        if let closed { return done.resume(throwing: closed) }
        guard let peripheral, let writer else { return done.resume(throwing: RNLink.Failure("Gli occhiali non sono pronti.")) }
        guard peripheral.canSendWriteWithoutResponse else {
            waitingForRoom.append { [weak self] in
                if let self { self.write(data, done) } else { done.resume(throwing: RNLink.Failure("Il collegamento è stato chiuso.")) }
            }
            return
        }
        // Never more than 244 bytes: the glasses lose long messages sent in the largest packets a link offers.
        let size = min(data.count, peripheral.maximumWriteValueLength(for: .withoutResponse), 244)
        peripheral.writeValue(Data(data.prefix(size)), for: writer, type: .withoutResponse)
        done.resume(returning: size)
    }
}

extension BluetoothLink: CBPeripheralDelegate {
    /// The central's state, when this link is attached and whenever it changes after.
    func stateChanged(_ manager: CBCentralManager) {
        switch manager.state {
        case .poweredOn:
            guard peripheral == nil, closed == nil else { return }
            // Glasses already known to this phone can be connected to without scanning, which also
            // works while Lens is in the background. A connection already asked for comes first.
            let candidates = [central.kept].compactMap { $0 }
                + (known.map { manager.retrievePeripherals(withIdentifiers: [$0]) } ?? [])
                + manager.retrieveConnectedPeripherals(withServices: [Self.service])
            if let found = candidates.first {
                connect(found, manager)
            }
            // Scan as well: if the glasses now show up under a new identity, the remembered one never answers.
            if !linked { manager.scanForPeripherals(withServices: [Self.service]) }
        case .unauthorized:
            end(RNLink.Failure("L'app non può usare il Bluetooth. Attivalo in Impostazioni > Occhiali."))
        case .unsupported:
            end(RNLink.Failure("Questo dispositivo non ha il Bluetooth."))
        case .poweredOff:
            end(RNLink.Failure("Il Bluetooth è spento."))
        default:
            break
        }
    }

    private func connect(_ found: CBPeripheral, _ manager: CBCentralManager) {
        let previous = peripheral
        peripheral = found
        found.delegate = self
        if found.state == .connected, central.takeStale(found) {
            // Connected since before Lens was ended, and signed in to a session that is gone:
            // begun again, as every link begins. `gone` asks for it once this one has ended.
            LinkJournal.note("the connection iOS kept is begun afresh")
            manager.cancelPeripheralConnection(found)
            manager.connect(found)
        } else if found.state == .connected {
            // The glasses answered between the last link and this one.
            linked = true
            found.discoverServices([Self.service])
        } else {
            manager.connect(found)
        }
        if let previous, previous.identifier != found.identifier {
            manager.cancelPeripheralConnection(previous)
        }
    }

    func discovered(_ found: CBPeripheral, _ manager: CBCentralManager) {
        guard closed == nil else { return }
        guard let current = peripheral else { return connect(found, manager) }
        if current.identifier != found.identifier, current.state != .connected {
            connect(found, manager)
        }
    }

    func connected(_ connected: CBPeripheral, _ manager: CBCentralManager) {
        guard closed == nil, connected.identifier == peripheral?.identifier else { return manager.cancelPeripheralConnection(connected) }
        manager.stopScan()
        linked = true
        connected.discoverServices([Self.service])
    }

    func failed(_ failed: CBPeripheral) {
        guard failed.identifier == peripheral?.identifier else { return }
        end(RNLink.Failure("Non riesco a collegarmi agli occhiali."), keep: true)
    }

    func gone(_ gone: CBPeripheral, _ error: (any Error)?, _ manager: CBCentralManager) {
        guard gone.identifier == peripheral?.identifier, closed == nil else { return }
        guard linked else {
            // The end of a connection from before this link (one closed a moment ago): this
            // link's own is still to come, and is asked for again in case that took it along.
            manager.connect(gone)
            return
        }
        // Not this app's doing: the system or the glasses ended it. The system's reason is kept.
        let why = (error as NSError?).map { "\($0.domain) \($0.code): \($0.localizedDescription)" } ?? "no reason given"
        LinkJournal.note("the connection ended under Lens (\(why))")
        end(RNLink.Failure("Gli occhiali si sono scollegati."), keep: true)
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: (any Error)?) {
        guard let service = peripheral.services?.first(where: { $0.uuid == Self.service }) else {
            return end(RNLink.Failure("Questi non sembrano gli occhiali."))
        }
        peripheral.discoverCharacteristics([Self.toGlasses, Self.fromGlasses, Self.pairing], for: service)
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverCharacteristicsFor service: CBService, error: (any Error)?) {
        let found = service.characteristics ?? []
        writer = found.first { $0.uuid == Self.toGlasses }
        descriptor = found.first { $0.uuid == Self.pairing }
        guard writer != nil, descriptor != nil, let notifier = found.first(where: { $0.uuid == Self.fromGlasses }) else {
            return end(RNLink.Failure("Questi non sembrano gli occhiali."))
        }
        if notifier.isNotifying {
            opening?.resume(returning: peripheral.identifier)
            opening = nil
        } else {
            peripheral.setNotifyValue(true, for: notifier)
        }
    }

    func peripheral(_ peripheral: CBPeripheral, didUpdateNotificationStateFor characteristic: CBCharacteristic, error: (any Error)?) {
        guard error == nil, characteristic.isNotifying else {
            LinkJournal.note("subscribing failed (\(error?.localizedDescription ?? "not notifying"))")
            return end(RNLink.Failure("Gli occhiali non hanno voluto iniziare a parlare."))
        }
        opening?.resume(returning: peripheral.identifier)
        opening = nil
    }

    func peripheral(_ peripheral: CBPeripheral, didUpdateValueFor characteristic: CBCharacteristic, error: (any Error)?) {
        if characteristic.uuid == Self.pairing {
            if let value = characteristic.value, error == nil {
                reading?.resume(returning: value)
            } else {
                reading?.resume(throwing: RNLink.Failure("Gli occhiali non hanno detto chi sono."))
            }
            reading = nil
        } else if characteristic.uuid == Self.fromGlasses, let value = characteristic.value {
            sink.yield(value)
        }
    }

    func peripheralIsReady(toSendWriteWithoutResponse peripheral: CBPeripheral) {
        let waiting = waitingForRoom
        waitingForRoom = []
        waiting.forEach { $0() }
    }
}
