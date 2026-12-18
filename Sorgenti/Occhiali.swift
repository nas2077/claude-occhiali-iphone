import CoreBluetooth

/// Collegamento Bluetooth con gli occhiali (servizio RayNeo B81D, lo stesso usato dalla companion: iOS lo condivide).
/// Una connessione «in attesa» non scade mai: quando gli occhiali si riaccendono iOS sveglia l'app anche se era chiusa,
/// e dopo il riavvio del telefono la ripristina da solo (state restoration).
final class Occhiali: NSObject, CBCentralManagerDelegate, CBPeripheralDelegate {
    static let servizio = CBUUID(string: "B81D")
    var stato: ((Bool) -> Void)?
    private var centrale: CBCentralManager!
    private var occhiali: CBPeripheral?
    private let chiave = "occhiali-uuid"

    func avvia() {
        guard centrale == nil else { return }
        centrale = CBCentralManager(delegate: self, queue: .main, options: [
            CBCentralManagerOptionRestoreIdentifierKey: "it.anas.claude.occhiali",
            CBCentralManagerOptionShowPowerAlertKey: false])
    }

    func centralManager(_ c: CBCentralManager, willRestoreState dict: [String: Any]) {
        if let p = (dict[CBCentralManagerRestoredStatePeripheralsKey] as? [CBPeripheral])?.first { occhiali = p; p.delegate = self }
    }

    func centralManagerDidUpdateState(_ c: CBCentralManager) {
        guard c.state == .poweredOn else { stato?(false); return }
        cerca()
    }

    private func cerca() {
        if let p = occhiali { tieni(p); return }
        if let p = centrale.retrieveConnectedPeripherals(withServices: [Self.servizio]).first { tieni(p); return }
        if let s = UserDefaults.standard.string(forKey: chiave), let id = UUID(uuidString: s),
           let p = centrale.retrievePeripherals(withIdentifiers: [id]).first { tieni(p); return }
        centrale.scanForPeripherals(withServices: [Self.servizio])
    }

    private func tieni(_ p: CBPeripheral) {
        occhiali = p; p.delegate = self
        UserDefaults.standard.set(p.identifier.uuidString, forKey: chiave)
        if p.state == .connected { stato?(true) } else { centrale.connect(p, options: [CBConnectPeripheralOptionNotifyOnConnectionKey: false]) }
    }

    func centralManager(_ c: CBCentralManager, didDiscover p: CBPeripheral, advertisementData: [String: Any], rssi: NSNumber) {
        c.stopScan(); tieni(p)
    }
    func centralManager(_ c: CBCentralManager, didConnect p: CBPeripheral) { stato?(true); p.discoverServices([Self.servizio]) }
    func centralManager(_ c: CBCentralManager, didDisconnectPeripheral p: CBPeripheral, error: Error?) {
        stato?(false); c.connect(p)          // resta in attesa finché gli occhiali tornano
    }
    func centralManager(_ c: CBCentralManager, didFailToConnect p: CBPeripheral, error: Error?) {
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { c.connect(p) }
    }
}
