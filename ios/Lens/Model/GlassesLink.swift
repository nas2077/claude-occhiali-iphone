import CryptoKit
import SwiftUI
import UIKit

/// What thinks for Lens, as the glasses bridge needs it: the desktop relay, or this phone, which has no agents.
struct RelayBackend: GlassesBackend {
    /// Il nome con cui saluta sulla lente.
    static let nomeKey = "comeTiChiami"
    var ia: String {
        get async {
            let nome = (UserDefaults.standard.string(forKey: Self.nomeKey) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            return await (ContiIA.shared.quale?.rawValue ?? "claude") + (nome.isEmpty ? "" : "\u{1F}" + GlassesWire.text(nome, bytes: 28))
        }
    }
    private var brain: any LensBrain {
        get throws {
            guard let brain = Brain.current else { throw RelayError.badURL }
            return brain
        }
    }
    private var relay: Relay {
        get throws {
            guard let relay = Relay.current else { throw RelayError.badURL }
            return relay
        }
    }

    func glance() async throws -> GlanceFeed {
        let feed = try await brain.glance()
        // Asked for from the desktop, so a fault can be looked into without a tap on the phone.
        if feed.wantLog == true { await GlassesLink.shared.sendLogWhenAsked() }
        return feed
    }
    func agents() async throws -> [AgentInfo] { try await brain.agents() }
    func recent() async throws -> [RecentMeeting] { try await brain.recent() }
    func todoDone(title: String) async throws { try await brain.todoDone(title) }
    func agentSummary(pane: String) async throws -> AgentSummary { try await relay.agentSummary(pane) }
    func agentAnswer(pane: String, choice: String, mark: String) async throws {
        try await relay.agentAnswer(pane, choice: choice, mark: mark)
    }
    func agentOutput(pane: String) async throws -> String { try await relay.agentOutput(pane) }
    func agentPrompt(pane: String, text: String) async throws { try await relay.agentPrompt(pane, text) }
    func ask(_ question: String) async throws -> String {
        // On the lens there is room for a few words of what went wrong.
        do {
            let words = try await brain.ask(question)
            await LetturaVoce.shared.leggi(words)
            return words
        } catch let error as AIError { throw RNLink.Failure(error.lens) }
    }
}

/// Keeps Lens connected to the glasses over Bluetooth and feeds their dashboard, with no other app
/// and no desktop Bluetooth in between. Needs the io-local firmware on the glasses.
@MainActor
@Observable
final class GlassesLink {
    static let shared = GlassesLink()

    enum State: Equatable {
        case off
        case searching
        case connected
        case waiting(String)
    }

    private static let enabledKey = "glassesDirectLink"
    private static let knownKey = "glassesPeripheral"
    nonisolated private static let nostriKey = "glassesNostri"
    private static let settingsKey = "glassesSettings"
    private static let phoneKey = "glassesPhoneID"
    private static let confirmKey = "glassesConfirmBeforeSending"

    private(set) var state: State = .off {
        didSet {
            if state == .connected { droppedAt = nil } else if oldValue == .connected { droppedAt = Date() }
        }
    }
    @ObservationIgnored private var droppedAt: Date?

    /// The glasses are connected, or were until a moment ago: a short drop does not count as the
    /// wearer having left them behind.
    var withWearer: Bool {
        state == .connected || droppedAt.map { Date().timeIntervalSince($0) < 120 } ?? false
    }
    private(set) var firmware: String?
    /// Collegati, ma col sistema di RayNeo o di un altro: si leggono nome e carica, il resto aspetta il nostro.
    private(set) var altroSistema = false
    private(set) var battery: Int?
    /// Gli occhiali hanno il nostro sistema; da scollegati vale l'ultima volta che si sono visti.
    var nostri: Bool { firmware.map { StockVersion($0) == .custom } ?? UserDefaults.standard.bool(forKey: Self.nostriKey) }
    private var session: GlassesSession?
    private var bridge: GlassesBridge?
    private var loop: Task<Void, Never>?
    /// Switching sound-keeping on by default, for the connection under way.
    @ObservationIgnored private var keepDefault: Task<Void, Never>?
    @ObservationIgnored private var copieRegistro: Task<Void, Never>?
    /// When the link under way was signed in and working.
    @ObservationIgnored private var readyAt: Date?

    var enabled: Bool {
        get { UserDefaults.standard.bool(forKey: Self.enabledKey) }
        set {
            UserDefaults.standard.set(newValue, forKey: Self.enabledKey)
            newValue ? start() : stop()
        }
    }

    var connected: Bool { state == .connected }

    /// Show the driving screen, or take it away with `.off`. Kept by the navigator, so a link
    /// that connects mid-drive is given the current one.
    func show(_ nav: NavFrame) {
        bridge?.post(.nav(nav))
    }

    /// Hand the glasses' dashboard something to show. Dropped when the glasses are not connected.
    func post(_ event: GlassesBridge.Event) {
        bridge?.post(event)
    }

    private var sendingLog = false

    /// The desktop asked for the log: read it and send it, once at a time and without waiting here.
    func sendLogWhenAsked() {
        guard !sendingLog else { return }
        sendingLog = true
        Task {
            defer { sendingLog = false }
            LinkJournal.note("the desktop asked for the glasses' log")
            try? await sendLog()
        }
    }

    /// The session a backup reads the glasses' storage through (`BackupRun`). Throws while the
    /// glasses are away; the backup waits and asks again.
    func storageSession() throws -> GlassesSession {
        try live()
    }

    /// Whether the glasses keep sound on their own storage while the phone is away.
    func keepsSound() async throws -> Bool {
        try await GlassesStorage.keeping(live()).keep
    }

    /// Switch keeping sound on the glasses on or off, from Maintenance. The choice is noted:
    /// an off made here is left alone from then on (`GlassesStorage.keepByDefault`). Switching
    /// it on runs the storage test first if it has not passed since the glasses were switched
    /// on, and then takes the stock firmware's data area for good.
    func keepSound(_ on: Bool) async throws {
        let session = try live()
        if on {
            try await GlassesStorage.switchKeepOn(session)
        } else {
            try await GlassesStorage.keep(session, on: false)
        }
        GlassesStorage.noteKeepChoice(on)
    }

    /// After each connection: the glasses keep sound unless that was switched off in
    /// Maintenance. Glasses that never did are not touched before the question was answered. They refuse in their first 75 seconds and during an update, so it is
    /// tried a few times while this connection lasts.
    /// Only once listening has been agreed to; `listeningAgreed` comes back here then.
    private func keepSoundByDefault(_ session: GlassesSession) {
        keepDefault?.cancel()
        guard ListeningConsent.agreed() else { return }
        keepDefault = Task { [weak self] in
            for attempt in 0..<5 {
                if attempt > 0 { try? await Task.sleep(for: .seconds(45)) }
                guard !Task.isCancelled, let self, self.session === session else { return }
                switch await GlassesStorage.keepByDefault(session) {
                case .alreadyOn, .leftOff:
                    return
                case .notAgreed:
                    if !UserDefaults.standard.bool(forKey: GlassesStorage.areaAskedKey) { FirstQuestions.shared.askArea() }
                    return
                case .switchedOn:
                    LinkJournal.note("the glasses now keep sound on their own storage (switched on by default)")
                    return
                case .notYet(let why):
                    LinkJournal.note("keeping sound on the glasses could not be switched on yet: \(why)")
                }
            }
        }
    }

    /// Listening was agreed to just now: what waited for that at the connection.
    func listeningAgreed() {
        if let session { keepSoundByDefault(session) }
    }

    /// Agreed just now that the glasses may take the maker's data area.
    func areaAgreed() {
        if let session { keepSoundByDefault(session) }
    }

    /// Erase the sound the glasses are holding for when the phone comes back.
    func forgetStoredSound() async throws {
        try await GlassesStorage.forget(live())
    }

    /// The trial of the glasses' extra memory (`ExtraMemory`): how it stands; one step of it, to
    /// its end; its clock let go. Each is written in the phone's log.
    func memoryState() async throws -> ExtraMemory.State {
        try await ExtraMemory.ask(live())
    }

    func memoryStep(_ step: ExtraMemory.Step, off: ExtraMemory.OffTime, progress: @escaping @Sendable (ExtraMemory.State) -> Void) async throws -> ExtraMemory.State {
        try await ExtraMemory.make(live(), step, off: off, note: { LinkJournal.note($0) }, progress: progress)
    }

    func checkMemoryPattern() async throws -> ExtraMemory.State {
        try await ExtraMemory.checkNow(live(), note: { LinkJournal.note($0) })
    }

    func releaseMemory() async throws -> ExtraMemory.State {
        try await ExtraMemory.release(live(), note: { LinkJournal.note($0) })
    }

    /// One step of setting up the glasses' compass (`CompassSetup`): asked, and waited for.
    func compassStep(_ step: CompassSetup.Step) async throws -> CompassSetup.State {
        try await CompassSetup.perform(live(), step)
    }

    /// Something for the glasses' compass other than a step of the set-up (`CompassSetup.send`).
    func compassSend(_ json: String) async throws -> CompassSetup.State {
        try await CompassSetup.send(live(), json)
    }

    /// Fetch the glasses' own log and hand it to the desktop, for working out what went wrong.
    func sendLog() async throws {
        let log = try await live().log()
        _ = try? await Relay.current?.saveGlassesLog(log)
    }

    /// Una copia del registro degli occhiali su questo telefono, a ogni collegamento e poi ogni cinque minuti: se si riavviano, quello
    /// che hanno scritto prima si può ancora leggere. Restano le ultime venti; non esce niente dal telefono.
    private func conservaRegistro(_ session: GlassesSession) {
        copieRegistro?.cancel()
        copieRegistro = Task { [weak self] in
            let cartella = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("glasses-log", isDirectory: true)
            try? FileManager.default.createDirectory(at: cartella, withIntermediateDirectories: true)
            let nome = Date().formatted(.verbatim("\(year: .defaultDigits)\(month: .twoDigits)\(day: .twoDigits)-\(hour: .twoDigits(clock: .twentyFourHour, hourCycle: .zeroBased))\(minute: .twoDigits)\(second: .twoDigits)", timeZone: .current, calendar: .current))
            var attesa = Duration.seconds(12), giro = 0
            while !Task.isCancelled {
                try? await Task.sleep(for: attesa)
                guard !Task.isCancelled, let self, self.session === session else { return }
                attesa = .seconds(300)
                guard !Aggiornamento.shared.alLavoro, let log = try? await session.log() else { continue }
                // Il primo resta com'era: è quello che racconta come si sono riaccesi.
                try? log.write(to: cartella.appendingPathComponent(giro == 0 ? "\(nome)-inizio.txt" : "\(nome)-poi.txt"))
                giro += 1
                let tutte = ((try? FileManager.default.contentsOfDirectory(atPath: cartella.path)) ?? []).sorted()
                for vecchia in tutte.dropLast(20) { try? FileManager.default.removeItem(at: cartella.appendingPathComponent(vecchia)) }
            }
        }
    }

    /// Which apps' phone notifications the glasses show. Kept here; the glasses are told again
    /// each time they connect.
    var notifications: NotifyApps.Choice {
        get {
            let store = UserDefaults.standard
            var choice = NotifyApps.Choice()
            choice.on = store.bool(forKey: "notifyOn")
            if let apps = store.stringArray(forKey: "notifyApps") { choice.apps = Set(apps) }
            choice.others = store.bool(forKey: "notifyOthers")
            return choice
        }
        set {
            let store = UserDefaults.standard
            store.set(newValue.on, forKey: "notifyOn")
            store.set(newValue.apps.sorted(), forKey: "notifyApps")
            store.set(newValue.others, forKey: "notifyOthers")
            bridge?.post(.notify(NotifyApps.rows(newValue)))
        }
    }

    /// Off: what you say is sent after three seconds unless you turn the crown. On: it waits for a press.
    var confirmBeforeSending: Bool {
        get {
            access(keyPath: \.confirmBeforeSending)
            return UserDefaults.standard.bool(forKey: Self.confirmKey)
        }
        set {
            withMutation(keyPath: \.confirmBeforeSending) {
                UserDefaults.standard.set(newValue, forKey: Self.confirmKey)
            }
            let bridge = bridge
            Task { await bridge?.setSendAfter(newValue ? nil : .seconds(3)) }
        }
    }

    /// Six bytes that name this phone to the glasses, made up once.
    private var phone: Data {
        if let saved = UserDefaults.standard.data(forKey: Self.phoneKey), saved.count == 6 { return saved }
        let made = Data((0..<6).map { _ in UInt8.random(in: 0...255) })
        UserDefaults.standard.set(made, forKey: Self.phoneKey)
        return made
    }

    func start() {
        guard enabled, loop == nil else { return }
        UIDevice.current.isBatteryMonitoringEnabled = true
        loop = Task { [weak self] in
            while !Task.isCancelled {
                // After a link that had been working, the glasses are asked for again at once:
                // in the background Lens runs only for a moment after the link ends, and a
                // connection asked for by then is one iOS holds while Lens sleeps.
                if await self?.connectOnce() == true { continue }
                // Otherwise a short wait, which iOS is asked to let run its length.
                let grace = UIApplication.shared.beginBackgroundTask(withName: "Glasses link")
                try? await Task.sleep(for: .seconds(5))
                guard grace != .invalid else { continue }
                Task {
                    try? await Task.sleep(for: .seconds(2))
                    UIApplication.shared.endBackgroundTask(grace)
                }
            }
        }
    }

    func stop() {
        loop?.cancel()
        loop = nil
        BluetoothCentral.shared.letGo()
        session = nil
        state = .off
    }

    /// A fresh, signed-in connection for one job outside the dashboard, such as a firmware update.
    /// The caller closes the link when done.
    func openSession() async throws -> (link: BluetoothLink, session: GlassesSession) {
        try? await Relay.current?.releaseGlasses()
        let known = UserDefaults.standard.string(forKey: Self.knownKey).flatMap(UUID.init(uuidString:))
        let link = BluetoothLink(known: known)
        do {
            let found = try await link.open()
            UserDefaults.standard.set(found.uuidString, forKey: Self.knownKey)
            // Stock firmware needs a moment after connecting before it answers.
            try await Task.sleep(for: .seconds(3))
            let session = GlassesSession(transport: link, phone: phone)
            try await session.signIn()
            try await Task.sleep(for: .seconds(2))
            return (link, session)
        } catch {
            link.close()
            throw error
        }
    }

    /// Returns whether the link had been working for a while before it ended.
    private func connectOnce() async -> Bool {
        Crumbs.mark("glasses: searching")
        state = .searching
        // The desktop can hold the glasses' one Bluetooth connection too. Ask it to let go,
        // without waiting for its answer: the glasses are asked for meanwhile.
        Task { try? await Relay.current?.releaseGlasses() }
        readyAt = nil
        let known = UserDefaults.standard.string(forKey: Self.knownKey).flatMap(UUID.init(uuidString:))
        let link = BluetoothLink(known: known)
        defer { link.close() }
        do {
            let found = try await link.open()
            UserDefaults.standard.set(found.uuidString, forKey: Self.knownKey)
            Crumbs.mark("glasses: found, signing in")
            let nostri = UserDefaults.standard.bool(forKey: Self.nostriKey)
            // Il sistema originale vuole un momento dopo il collegamento, prima di rispondere.
            if !nostri { try await Task.sleep(for: .seconds(3)) }
            let session = GlassesSession(transport: link, phone: phone)
            let bridge = GlassesBridge(
                session: session, backend: RelayBackend(), voice: PhoneMicrophone.shared,
                sendAfter: confirmBeforeSending ? nil : .seconds(1)
            )
            self.bridge = bridge
            bridge.post(.nav(Navigator.shared.frame))
            bridge.post(.notify(NotifyApps.rows(notifications)))
            bridge.post(.pause(until: ListeningPause.shared.until))
            bridge.post(.timers(Timers.shared.wire))
            let ticker = Task {
                while !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(15))
                    bridge.post(.refresh)
                }
            }
            defer {
                ticker.cancel()
                self.session = nil
                self.bridge = nil
                GlassesEars.shared.disconnected()
                HostedApps.shared.disconnected()
                Testi.shared.scollegato()
                GlassesMirror.shared.disconnected()
            }
            let level = UIDevice.current.batteryLevel
            let charging = [.charging, .full].contains(UIDevice.current.batteryState)
            try await bridge.run(battery: level < 0 ? 100 : Int(level * 100), charging: charging, nostri: nostri, altro: { [weak self] stato in
                // Ci hanno messo un po' a dirlo, ma è il nostro: si ricomincia da capo, come si deve.
                if let nome = stato?.firmware, StockVersion(nome) == .custom {
                    UserDefaults.standard.set(true, forKey: Self.nostriKey)
                    return link.close()
                }
                await self?.altri(stato)
            }) { [weak self] in
                Crumbs.mark("glasses: connected")
                await self?.ready(session)
            }
        } catch is CancellationError {
            return false
        } catch {
            LinkJournal.note("Lens gave the link up: \(error.localizedDescription)")
            if !Task.isCancelled { state = .waiting(error.localizedDescription) }
        }
        return readyAt.map { Date().timeIntervalSince($0) > 10 } ?? false
    }

    private func altri(_ stato: GlassesSession.Status?) {
        if state != .connected {
            readyAt = Date()
            (firmware, battery) = (nil, nil)
            LinkJournal.note("the glasses run another system (\(stato?.firmware ?? "no name given"))")
        }
        if let stato {
            UserDefaults.standard.set(false, forKey: Self.nostriKey)
            (firmware, battery) = (stato.firmware, stato.battery)
        }
        altroSistema = true
        state = .connected
    }

    private func ready(_ session: GlassesSession) async {
        altroSistema = false
        self.session = session
        own.connected()
        (gesti, filaApp) = (nil, nil)
        state = .connected
        readyAt = Date()
        Sveglia.suona()
        if let status = try? await session.status() {
            firmware = status.firmware
            battery = status.battery
            UserDefaults.standard.set(StockVersion(status.firmware ?? "") == .custom, forKey: Self.nostriKey)
        }
        // io-local starts with its own defaults every time. Put back what was last saved from Lens.
        if let saved = UserDefaults.standard.data(forKey: Self.settingsKey),
           let current = try? await session.readSettings(), current.count == saved.count, current != saved {
            _ = try? await session.writeSettings(saved)
        }
        Ahead.shared.glassesConnected()
        GlassesEars.shared.connected(session)
        keepSoundByDefault(session)
        conservaRegistro(session)
        CompassKeeper.shared.glassesConnected()
        HostedApps.shared.connected(session)
        Testi.shared.connesso(session)
        GlassesDashboards.shared.connected(session)
        GlassesMirror.shared.connected(session)
        await leggiGesti()
    }

    // MARK: Settings, straight to the glasses

    /// Send an io-local build to the glasses over this connection: the desktop's, or with `published` that
    /// release from GitHub. They check it, write it and restart; the connection ends there and Lens
    /// finds them again by itself.
    func install(_ offer: Relay.IoLocalUpdate, published: PublishedRelease? = nil, progress: @escaping @Sendable (Double) -> Void) async throws {
        let relay = Relay.current
        guard published != nil || relay != nil else { throw RelayError.badURL }
        let session = try live()
        let payload: Data
        if let published {
            payload = try await PublishedReleases().piece(.payload, of: published)
        } else {
            guard let relay else { throw RelayError.badURL }
            payload = try await relay.ioLocalPayload()
        }
        let hash = SHA256.hash(data: payload).map { String(format: "%02x", $0) }.joined()
        guard payload.count == offer.size, hash == offer.sha256 else {
            throw RNLink.Failure("L'aggiornamento è cambiato sul tuo computer mentre lo scaricavo. Controlla di nuovo.")
        }
        LinkJournal.note("sending \(offer.version) to the glasses")
        try await session.install(payload, crc32: offer.crc32, sha256: offer.sha256, progress: progress)
        LinkJournal.note("the glasses took \(offer.version) and are writing it")
    }

    private func live() throws -> GlassesSession {
        guard let session else { throw RNLink.Failure("Gli occhiali non sono collegati.") }
        return session
    }

    /// The settings saved on the glasses themselves, as they last said them. Not kept on this phone
    /// and never sent at a connection: the glasses are where they are right (`OwnSettings`).
    private(set) var own = OwnSettingsShown()

    /// Ask the glasses for them. Glasses that do not answer twice have none, and are not asked
    /// again until they next connect.
    func readOwnSettings() async {
        guard let session, connected, own.has != false else { return }
        for _ in 0..<(own.has == nil ? 2 : 1) {
            let turn = own.turn
            guard let settings = try? await session.ownSettings() else { continue }
            if session === self.session { own.answered(settings, turn: turn) }
            return
        }
        if session === self.session, connected, own.has == nil { own.unknown() }
    }

    func changeOwnSetting(_ change: OwnSettings.Change) async throws {
        let session = try live()
        own.changing(change)
        let turn = own.turn
        do {
            let settings = try await session.ownSettings(change)
            if session === self.session { own.answered(settings, turn: turn) }
        } catch {
            own.failed(turn: turn)
            throw error
        }
    }

    /// Cosa fanno i gesti e com'è la fila delle app, come l'hanno detto gli occhiali. Nil finché non rispondono: un firmware più vecchio non lo fa mai.
    private(set) var gesti: Gesti?
    private(set) var filaApp: [VoceMenu]?

    func leggiGesti() async {
        guard let session, connected else { return }
        if let nuovi = try? await session.gesti(), session === self.session { gesti = nuovi }
        if let nuova = try? await session.filaApp(), session === self.session { filaApp = nuova }
    }

    func cambia(_ gesto: Gesto, in azione: Azione) async throws {
        let session = try live(), prima = gesti
        gesti?[gesto] = azione
        do { gesti = try await session.gesti(gesto, azione) } catch { gesti = prima; throw error }
    }

    func cambiaFila(_ fila: [VoceMenu]) async throws {
        let session = try live(), prima = filaApp
        filaApp = fila
        do { filaApp = try await session.filaApp(fila) } catch { filaApp = prima; throw error }
    }

    /// Lascia il nostro sistema: gli occhiali ripartono con quello di RayNeo, che è rimasto lì accanto.
    func tornaOriginale() async throws {
        LinkJournal.note("back to the original system, asked for in Lens")
        try await live().tornaOriginale()
    }

    private static func settings(from raw: Data) -> GlassesSettings {
        let bytes = [UInt8](raw)
        return GlassesSettings(captionsEnabled: bytes[10] != 0, translationEnabled: bytes[11] != 0, headUpAngle: Int(bytes[8]))
    }

    func readSettings() async throws -> GlassesSettings {
        Self.settings(from: try await live().readSettings())
    }

    /// How the picture sits in front of the eyes.
    #if targetEnvironment(simulator)
    /// Occhiali collegati per finta, per le foto delle pagine.
    func fingi() {
        (state, firmware, battery, gesti, filaApp) = (.connected, "io-local 261231.1018", 82, Gesti(), VoceMenu.diSerie)
        if let suoi = OwnSettings(Data([1, OwnSettings.tag, 3, 0, 1, 1, 0, 0, 0, 0, 0])) { own.answered(suoi, turn: own.turn) }
        if UserDefaults.standard.string(forKey: "tappa") != nil { firmware = "1.0.8.22" }
    }
    #endif

    struct Picture: Equatable, Sendable {
        /// 0 near (about 1.5 m), 1 middle (about 2.5 m), 2 far.
        var distance: Int
        /// 0 to 255.
        var brightness: Int
        /// Where the picture sits on the panel, 0 to 60; nil when the firmware has no such setting.
        var row: Int?
    }

    private static func picture(from raw: Data) -> Picture {
        let bytes = [UInt8](raw)
        return Picture(distance: min(2, Int(bytes[3])), brightness: Int(bytes[4]), row: bytes.count > 12 ? min(60, Int(bytes[12])) : nil)
    }

    func readPicture() async throws -> Picture {
        Self.picture(from: try await live().readSettings())
    }

    /// Change only what Lens shows; whatever else the glasses have set stays as it is.
    func write(_ settings: GlassesSettings, picture: Picture? = nil) async throws -> (GlassesSettings, Picture) {
        let session = try live()
        var raw = [UInt8](try await session.readSettings())
        raw[8] = UInt8(clamping: min(60, max(0, settings.headUpAngle)))
        raw[10] = settings.captionsEnabled ? 1 : 0
        raw[11] = settings.translationEnabled ? 1 : 0
        if let picture {
            raw[3] = UInt8(min(2, max(0, picture.distance)))
            raw[4] = UInt8(clamping: picture.brightness)
            if raw.count > 12, let row = picture.row { raw[12] = UInt8(min(60, max(0, row))) }
        }
        let back = try await session.writeSettings(Data(raw))
        // io-local forgets its settings when it restarts, so Lens puts them back on the next connection.
        UserDefaults.standard.set(back, forKey: Self.settingsKey)
        return (Self.settings(from: back), Self.picture(from: back))
    }
}
