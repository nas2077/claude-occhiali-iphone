import CryptoKit
import Foundation
import Observation
import UIKit
import UniformTypeIdentifiers

/// The apps the owner has put into Lens for the glasses: their files, what each was allowed,
/// and the one that is running. An app comes from a file on this phone or from the owner's own
/// desktop; Lens fetches none from anywhere else, and asks no store for any.
@MainActor @Observable
final class HostedApps {
    static let shared = HostedApps()

    struct App: Identifiable, Equatable {
        var package: HostedPackage
        var allowed: HostedAllowed
        /// What the owner filled in for it.
        var settings: HostedSettings
        nonisolated var id: String { package.id }
    }

    /// A device whose certificate this phone does not know: the owner is shown its fingerprint.
    struct Question: Equatable { var app: String, home: HostedHome, fingerprint: String }

    struct OnDesktop: Codable, Sendable, Equatable { var name: String, size: Int }

    private(set) var apps: [App] = []
    private(set) var state: HostedRunner.State = .none
    /// Why an app last stopped, by package.
    private(set) var trouble: [String: String] = [:]
    /// What an app that holds a secret printed, by package. Kept here only, and only while Lens runs.
    private(set) var printed: [String: [String]] = [:]
    /// How it went when an address at home was tried, by package and address.
    private(set) var homeSays: [String: String] = [:]
    var question: Question?
    /// Something to say about the last file opened.
    var message: String?
    /// A file was opened from outside Lens: show the page.
    var showPage = false

    nonisolated static let fileType = UTType(filenameExtension: "rpk") ?? .data
    private static let allowedKey = "hostedAppsAllowed"
    private let folder: URL
    private let calendar = NextEntries()
    private let values = HostedValues(defaults: .standard, vault: HostedKeychain())
    @ObservationIgnored private var storages: [String: HostedStorage] = [:]
    private var runner: HostedRunner?
    private var running: Task<Void, Never>?

    private init() {
        folder = URL.applicationSupportDirectory.appending(path: "HostedApps", directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let kept = UserDefaults.standard.data(forKey: Self.allowedKey).flatMap { try? JSONDecoder().decode([String: HostedAllowed].self, from: $0) } ?? [:]
        let files = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil).filter { $0.pathExtension == "rpk" }
        // By the files' names: one that cannot be read just now still has an owner.
        if let files { values.keepOnly(Set(files.map { $0.deletingPathExtension().lastPathComponent })) }
        for file in files ?? [] {
            guard let data = try? Data(contentsOf: file), let package = try? HostedPackage(data) else { continue }
            let hash = Self.hash(data)
            let allowed = kept[package.id].flatMap { $0.file == hash ? $0 : nil } ?? HostedAllowed(file: hash)
            apps.append(App(package: package, allowed: allowed, settings: values.settings(package.id, package.fields)))
        }
        sort()
        // What apps saved a moment ago is written before iOS may put Lens to sleep.
        NotificationCenter.default.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { for storage in HostedApps.shared.storages.values { storage.flush() } }
        }
    }

    // MARK: Putting apps in and out

    /// Take in a file chosen or shared on this phone.
    func open(_ url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        do {
            // Not read whole before it is known to be small enough.
            let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
            guard size <= HostedPackage.maxFileBytes else { throw HostedPackage.Problem(words: "Il file supera i 4 MB, troppo per un'app.") }
            try add(Data(contentsOf: url))
        } catch { message = error.localizedDescription }
        // iOS copies a shared file into Lens's Inbox, and it is Lens that has to clear it away.
        if url.deletingLastPathComponent().lastPathComponent == "Inbox" { try? FileManager.default.removeItem(at: url) }
    }

    func onDesktop() async throws -> [OnDesktop] {
        guard let relay = Relay.current else { throw RelayError.badURL }
        return try await relay.hostedApps()
    }

    func fetch(_ app: OnDesktop) async {
        do {
            guard let relay = Relay.current else { throw RelayError.badURL }
            try add(await relay.hostedApp(app.name))
        } catch { message = RelayCall.problem(error) }
    }

    func add(_ data: Data) throws {
        let package = try HostedPackage(data)
        let old = apps.firstIndex { $0.id == package.id }
        guard old != nil || apps.count < HostedWire.maxApps else {
            throw HostedPackage.Problem(words: "Gli occhiali elencano al massimo \(HostedWire.maxApps) app. Prima rimuovine una.")
        }
        let hash = Self.hash(data)
        if let old, apps[old].allowed.file == hash {
            message = "\(package.name) c'è già."
            return
        }
        if let old {
            let before = apps[old].package.signer
            // Before the file is there: should this fail, the old one stays with what is its own.
            try values.replaced(package.id, package.fields, sameMaker: before != .none && before == package.signer)
        }
        try data.write(to: file(package.id), options: .atomic)
        if let old { apps.remove(at: old) }
        apps.append(App(package: package, allowed: HostedAllowed(file: hash), settings: values.settings(package.id, package.fields)))
        (trouble[package.id], printed[package.id]) = (nil, nil)
        let lost = package.fields.contains { $0.kind == .secret } ? "quello che le avevi consentito è stato cancellato, e i segreti vanno riscritti a meno che non l'abbia firmata la stessa chiave" : "quello che le avevi consentito è stato cancellato"
        message = old == nil ? "\(package.name) è fra le tue app." : "\(package.name) è aggiornata: \(lost)."
        LinkJournal.note("app \(package.id) \(package.version): \(old == nil ? "added" : "replaced")")
        sort()
        changed()
    }

    /// Il suo file, da dare ad altri.
    func fileDi(_ id: String) -> URL? { let dove = file(id); return FileManager.default.fileExists(atPath: dove.path) ? dove : nil }

    func remove(_ id: String) {
        try? FileManager.default.removeItem(at: file(id))
        apps.removeAll { $0.id == id }
        (trouble[id], printed[id]) = (nil, nil)
        homeSays = homeSays.filter { !$0.key.hasPrefix(id + " ") }
        do {
            try values.remove(id)
            try storage(id).remove()
        } catch { message = "L'app è rimossa, ma non tutto quello che aveva salvato: \(error.localizedDescription)" }
        storages[id] = nil
        changed()
    }

    // MARK: What it is given

    /// Take what was filled in; the app hears of it at once if it runs.
    func fill(_ id: String, _ new: [String: HostedValue]) throws {
        guard let at = apps.firstIndex(where: { $0.id == id }) else { return }
        let package = apps[at].package
        defer {
            apps[at].settings = values.settings(id, package.fields)
            // Leave for an address goes with the address.
            apps[at].allowed.keepOnly(package.named(apps[at].settings))
            changed()
        }
        try values.keep(new, app: id, package.fields)
    }

    /// How much an app has saved for itself.
    func saved(_ id: String) -> Int { storage(id).bytes }

    func clearSaved(_ id: String) {
        do { try storage(id).erase() } catch { message = error.localizedDescription }
    }

    private func storage(_ id: String) -> HostedStorage {
        if let there = storages[id] { return there }
        let new = HostedStorage(folder: folder.appending(path: "Saved", directoryHint: .isDirectory).appending(path: id, directoryHint: .isDirectory))
        storages[id] = new
        return new
    }

    /// An address on the home network. Trying it here also brings up iOS's own question, which
    /// it asks only while Lens is on the screen.
    func allowHome(_ id: String, _ home: HostedHome, _ on: Bool) {
        let place = id + " " + home.origin
        homeSays[place] = nil
        guard on else { return allowHome(id, home, pin: nil) }
        if !home.secure { allowHome(id, home, pin: "") }
        homeSays[place] = "La provo"
        Task {
            var says = "Risponde."
            do {
                try await HostedFetch.knock(home, pin: "")
                if home.secure { allowHome(id, home, pin: "") }
            } catch HostedHomeTrouble.untrusted(let fingerprint) {
                says = "Questo telefono non conosce il suo certificato."
                question = Question(app: id, home: home, fingerprint: fingerprint)
            } catch {
                says = "È acceso, ma ora c'è un problema: \((error as? HostedNet.Refusal)?.detta ?? error.localizedDescription)."
                // Its certificate is looked at again with every request.
                if home.secure { allowHome(id, home, pin: "") }
            }
            homeSays[place] = says
        }
    }

    func agree(_ question: Question) {
        allowHome(question.app, question.home, pin: question.fingerprint)
        homeSays[question.app + " " + question.home.origin] = "Si accetta solo questo certificato."
    }

    private func allowHome(_ id: String, _ home: HostedHome, pin: String?) {
        // It may have been changed, or the app removed, while the device was tried.
        guard let app = apps.first(where: { $0.id == id }), app.package.named(app.settings).contains(home) else { return }
        change(id) { $0.home[home.origin] = pin }
        LinkJournal.note("app \(id): \(home.origin) \(pin == nil ? "no longer approved" : "approved")")
    }

    func allow(_ id: String, host: String, _ on: Bool) {
        change(id) { if on { $0.hosts.insert(host) } else { $0.hosts.remove(host) } }
        LinkJournal.note("app \(id): \(host) \(on ? "approved" : "no longer approved")")
    }

    func allowCalendar(_ id: String, _ on: Bool) { change(id) { $0.calendar = on } }

    private func change(_ id: String, _ how: (inout HostedAllowed) -> Void) {
        guard let at = apps.firstIndex(where: { $0.id == id }) else { return }
        how(&apps[at].allowed)
        changed()
    }

    private func file(_ id: String) -> URL { folder.appending(path: id + ".rpk") }
    private func sort() { apps.sort { $0.package.name.localizedStandardCompare($1.package.name) == .orderedAscending } }
    private static func hash(_ data: Data) -> String { SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined() }

    private func changed() {
        if let data = try? JSONEncoder().encode(Dictionary(uniqueKeysWithValues: apps.map { ($0.id, $0.allowed) })) {
            UserDefaults.standard.set(data, forKey: Self.allowedKey)
        }
        offer()
    }

    // MARK: On the glasses

    /// The calendar entries Lens has read anyway for the dashboard, for apps allowed to see them.
    func keep(_ entries: [HostedSandbox.Entry]) { calendar.set(entries) }

    func connected(_ session: GlassesSession) {
        running?.cancel()
        // Secrets could not be read if Lens was started before the phone was first unlocked.
        for at in apps.indices { apps[at].settings = values.settings(apps[at].id, apps[at].package.fields) }
        let runner = HostedRunner(session: session, note: { LinkJournal.note($0) }, console: { id, words in
            Task { @MainActor in HostedApps.shared.printed[id] = (HostedApps.shared.printed[id] ?? []).suffix(29) + [words] }
        }) { state in
            Task { @MainActor in HostedApps.shared.now(state) }
        }
        self.runner = runner
        running = Task { await runner.run() }
        offer()
    }

    /// The link ended, and the app with it.
    func disconnected() {
        running?.cancel()
        (running, runner, state) = (nil, nil, .none)
    }

    private func now(_ state: HostedRunner.State) {
        self.state = state
        switch state {
        case .running(let id): trouble[id] = nil
        case .stopped(let id, let why): trouble[id] = why
        default: break
        }
    }

    private func offer() {
        guard let runner else { return }
        let calendar = calendar
        let next: @Sendable (Int) -> [HostedSandbox.Entry] = { calendar.next($0) }
        var offers: [HostedRunner.App] = []
        for (at, app) in apps.enumerated() {
            let package = app.package
            let sees = package.wantsCalendar && app.allowed.calendar
            offers.append(.init(
                offer: .init(id: UInt16(at + 1), icon: HostedCanvas.iconID(package.icon) ?? 0, name: package.name),
                package: package, grants: .init(
                    hosts: app.allowed.hosts,
                    homes: Dictionary(uniqueKeysWithValues: package.named(app.settings).compactMap { home in app.allowed.home[home.origin].map { (home, $0) } }),
                    settings: app.settings, storage: storage(app.id), calendar: sees ? next : nil
                )
            ))
        }
        Task { await runner.offer(offers) }
    }
}

/// The next calendar entries, set by the dashboard feed and read from an app's own queue.
private final class NextEntries: @unchecked Sendable {
    private let lock = NSLock()
    private var entries: [HostedSandbox.Entry] = []
    func set(_ new: [HostedSandbox.Entry]) { lock.withLock { entries = new } }
    func next(_ count: Int) -> [HostedSandbox.Entry] {
        let now = Date().timeIntervalSince1970 * 1000
        return Array(lock.withLock { entries }.filter { $0.end > now }.prefix(count))
    }
}
