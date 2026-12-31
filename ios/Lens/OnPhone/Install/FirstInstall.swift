import Foundation
import Observation

/// What glasses on RayNeo's firmware said to the four questions that change nothing.
struct InstallLook: Equatable, Sendable {
    var firmware: String
    var battery: Int
    /// Why not now, whatever the version: battery, room, another update.
    var problems: [String]
}

/// A finished package on its way to the glasses.
struct InstallHandover: Sendable {
    /// The firmware name the glasses are told to expect.
    var version: String
    var list: Data
    var members: [String: Data]
    /// Of the package as one zip, which is what the glasses make room for.
    var size: Int
    /// What the glasses said they run when the user agreed. The install starts from no other.
    var from: String
}

enum InstallSending: Equatable, Sendable {
    case part(Double)
    case note(String)
    /// The glasses have everything and restart to install it.
    case installing
}

/// The glasses did not answer the questions in the way Lens knows. Not for a connection that failed.
struct InstallUnfamiliar: LocalizedError, Equatable {
    var detail: String
    var errorDescription: String? { "Questi occhiali non hanno risposto alle domande sugli aggiornamenti come l'app si aspetta (\(detail)) Non è cambiato niente." }
}

/// The glasses' side of a first install: the app's own link, or a stand-in in the tests.
@MainActor protocol InstallGlasses {
    /// Reads only. Throws `InstallUnfamiliar` when they were reached but answered oddly or not at all.
    func look(packageBytes: Int) async throws -> InstallLook
    /// Writes firmware. Checks battery, room, version and state once more before it starts.
    func send(_ package: InstallHandover, progress: @escaping @Sendable (InstallSending) -> Void) async throws
}

/// The first install of io-local with nothing but this phone, a step at a time. Each step that costs
/// something waits for the user. Nothing is written to the glasses before `install`, and nothing stays on the
/// phone's disk after a package is made, or not made.
@MainActor @Observable
final class FirstInstall {
    enum Stage: Equatable {
        case start
        case working(String, Double?)
        /// There is no install from here.
        case stopped(String)
        case custom
        /// Charge them, or wait, and look again.
        case notReady([String])
        /// La 1.0.8.13 originale: prima va portata alla 1.0.8.22, anche lei originale.
        case older(String)
        /// A newer version than 1.0.8.22: the warning, and a second yes.
        case trial(String)
        case consent
        /// The download broke off and can go on where it was.
        case paused(String)
        case ready
        case sending(Double)
        case installing
        case failed(String)
    }

    enum Source: Equatable, Sendable {
        case download(mobileData: Bool)
        case chosen(URL)
    }

    static let trialWord = "prova"
    /// Da scrivere per mettere la 1.0.8.22 originale di RayNeo.
    static let raiseWord = "originale"
    static let firstWarning = "Non lasciare che l'app di RayNeo aggiorni gli occhiali prima di installare il nostro sistema. È fatto per la versione 1.0.8.22 di RayNeo. Da una versione più nuova l'installazione è solo una prova."
    static func trialWarning(_ version: String) -> String {
        "I tuoi occhiali hanno la versione \(version) di RayNeo. Questo li riporta alla 1.0.8.22, con il nostro sistema accanto. Pochissimi hanno provato a tornare indietro da una versione più nuova. Gli occhiali possono rifiutare, e allora non cambia niente. Se va male potrebbero non accendersi più, e forse non si torna indietro. Fallo solo se puoi accettare di perderli."
    }
    /// What the glasses are first asked to have room for; the real size is asked before the install.
    static let usualSize = 12_500_000

    private(set) var stage = Stage.start
    private(set) var look: InstallLook?
    private(set) var release: PublishedRelease?
    /// What the glasses say while they fetch.
    private(set) var note = ""

    let stock: StockFile
    private let glasses: any InstallGlasses
    private let releases: PublishedReleases
    private let folder: URL
    private let layout: InstallLayout
    private let freeSpace: @Sendable (URL) -> Int64?

    /// Si sta mettendo la 1.0.8.22 originale, senza niente di nostro.
    private(set) var raising = false

    private var source: Source?
    private var pieces: (mux: Data, payload: Data)?
    private var mark = StockFile.Mark()
    private var package: InstallHandover?

    init(
        glasses: any InstallGlasses, releases: PublishedReleases = PublishedReleases(), stock: StockFile = StockFile(),
        folder: URL = FileManager.default.temporaryDirectory.appendingPathComponent("lens-first-install", isDirectory: true),
        layout: InstallLayout = InstallLayout(),
        freeSpace: @escaping @Sendable (URL) -> Int64? = {
            (try? $0.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]))?.volumeAvailableCapacityForImportantUsage
        }
    ) {
        // Nothing is deleted here: SwiftUI makes and drops these while another one is at work in the folder.
        (self.glasses, self.releases, self.stock, self.folder, self.layout, self.freeSpace) = (glasses, releases, stock, folder, layout, freeSpace)
    }

    #if targetEnvironment(simulator)
    /// `-tappa pronto`: la pagina da fotografare.
    func fingi(_ nome: String?) {
        look = InstallLook(firmware: "1.0.8.22", battery: 82, problems: [])
        switch nome {
        case "file": stage = .consent
        case "pronto": stage = .ready
        case "invio": stage = .sending(0.42)
        case "prova": stage = .trial("1.0.9.1")
        default: look = nil
        }
    }
    #endif

    /// Something is under way that leaving the page would break off.
    var busy: Bool {
        switch stage {
        case .working, .sending: true
        default: false
        }
    }

    /// The first eight characters of the finished firmware's hash, given back to confirm.
    var confirmation: String { raising ? Self.raiseWord : String((release?.install.image.sha256 ?? "").prefix(8)) }

    // MARK: Before anything is fetched

    /// The page is shown: what a Lens that was ended half way left goes.
    func opened() { if stage == .start { clear() } }

    /// Ask the glasses what they are. Nothing is fetched and nothing is written.
    func begin() async {
        guard !busy, stage != .installing else { return }
        drop()
        stage = .working("Chiedo agli occhiali…", nil)
        do {
            let look = try await glasses.look(packageBytes: Self.usualSize)
            try Task.checkCancellation()
            self.look = look
            let version = StockVersion(look.firmware)
            if version == .custom { stage = .custom } else if let stop = version.stop { stage = .stopped(stop) } else if !look.problems.isEmpty {
                stage = .notReady(look.problems)
            } else if case .older(let name) = version { stage = .older(name) } else if case .newer(let name) = version { stage = .trial(name) } else { stage = .consent }
        } catch let odd as InstallUnfamiliar {
            stage = .stopped(odd.localizedDescription)
        } catch {
            end(error, "Chiedo agli occhiali")
        }
    }

    /// Dalla 1.0.8.13 alla 1.0.8.22, tutte e due di RayNeo.
    func raise() {
        guard case .older = stage else { return }
        raising = true
        stage = .consent
    }

    /// The word under the trial warning.
    func accept(_ typed: String) {
        guard case .trial = stage, Self.isTrialWord(typed) else { return }
        stage = .consent
    }

    static func isTrialWord(_ typed: String) -> Bool { typed.trimmingCharacters(in: .whitespaces).lowercased() == trialWord }

    /// "Not now", on any page before the install.
    func decline() {
        guard !busy, stage != .installing else { return }
        drop()
        stage = .start
    }

    // MARK: Making the package

    /// The user agreed to one of the two ways to get RayNeo's file.
    func agree(_ source: Source) async {
        guard stage == .consent else { return }
        self.source = source
        await prepare()
    }

    /// Go on with a download that broke off.
    func carryOn(mobileData: Bool) async {
        guard case .paused = stage, case .download = source else { return }
        source = .download(mobileData: mobileData)
        await prepare()
    }

    private func prepare() async {
        guard let source, let from = look?.firmware else { return }
        if raising { return await prepareOriginal(source, from: from) }
        var step = "Leggo il nostro firmware"
        let files = FileManager.default
        do {
            stage = .working("\(step)…", nil)
            try files.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
            // Our own small files first: without them RayNeo's server need not be asked at all.
            if release == nil || pieces == nil {
                let release = try await releases.latest()
                pieces = (try await releases.piece(.mux, of: release), try await releases.piece(.payload, of: release))
                self.release = release
            }
            guard let release, let pieces else { return }

            step = "Controllo lo spazio libero"
            let stockCopy = folder.appendingPathComponent("rayneo.zip")
            let needed = InstallBuilder.spaceNeeded(for: release.install) + Int64(release.install.stock.size - StockFile.length(stockCopy))
            if let free = freeSpace(folder), free < needed {
                throw InstallFault.damaged("Servono \(needed / 1_000_000 + 1) MB liberi, e questo iPhone ne ha \(max(0, free) / 1_000_000).")
            }

            step = "Scarico il file di RayNeo"
            switch source {
            case .download(let mobileData):
                stage = .working("\(step)…", 0)
                let show = "\(step)…"
                try await stock.download(to: stockCopy, mark: mark, mobileData: mobileData) { part in
                    Task { @MainActor in
                        // One that comes late must not bring this stage back, or the bar down.
                        if case .working(show, let before?) = self.stage, part > before { self.stage = .working(show, part) }
                    }
                }
            case .chosen(let url):
                stage = .working("Controllo il file…", nil)
                try await stock.take(url, to: stockCopy)
            }

            step = "Preparo il pacchetto"
            stage = .working("\(step)…", nil)
            let (mux, payload) = (folder.appendingPathComponent("mux.bin"), folder.appendingPathComponent("payload.bin"))
            try pieces.mux.write(to: mux)
            try pieces.payload.write(to: payload)
            var builder = InstallBuilder(stock: stockCopy, mux: mux, payload: payload, release: release.install, output: folder.appendingPathComponent("package.zip"))
            builder.workIn = folder
            builder.layout = layout
            builder.freeSpace = freeSpace
            let made = try await builder.build { now in
                Task { @MainActor in if case .working(_, nil) = self.stage, self.package == nil { self.stage = .working("\(now.rawValue)…", nil) } }
            }
            let contents = try await Task.detached(priority: .userInitiated) { try made.contents() }.value
            try Task.checkCancellation()
            package = InstallHandover(version: made.version, list: contents.list, members: contents.members, size: made.size, from: from)
            self.pieces = nil
            clear()
            stage = .ready
        } catch let problem as InstallWebProblem where problem.passes && step == "Scarico il file di RayNeo" {
            stage = .paused("\(problem.localizedDescription) Quello che è arrivato resta finché questa pagina è aperta.")
        } catch {
            end(error, step)
        }
    }

    /// Il file di RayNeo così com'è: controllato per intero, senza toccarne un byte.
    private func prepareOriginal(_ source: Source, from: String) async {
        let step = "Scarico il file di RayNeo", copy = folder.appendingPathComponent("rayneo.zip")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
            switch source {
            case .download(let mobileData):
                let show = "\(step)…"
                stage = .working(show, 0)
                try await stock.download(to: copy, mark: mark, mobileData: mobileData) { part in
                    Task { @MainActor in
                        if case .working(show, let before?) = self.stage, part > before { self.stage = .working(show, part) }
                    }
                }
            case .chosen(let url):
                stage = .working("Controllo il file…", nil)
                try await stock.take(url, to: copy)
            }
            stage = .working("Preparo il pacchetto…", nil)
            let names = layout
            let contents = try await Task.detached(priority: .userInitiated) { () throws -> (list: Data, members: [String: Data]) in
                let zip = try InstallZip(copy)
                var members: [String: Data] = [:]
                for member in zip.members where member.name != names.listMember { members[member.name] = try zip.read(member.name) }
                return (try zip.read(names.listMember), members)
            }.value
            try Task.checkCancellation()
            package = InstallHandover(version: StockVersion.supportedName, list: contents.list, members: contents.members, size: stock.size, from: from)
            clear()
            stage = .ready
        } catch let problem as InstallWebProblem where problem.passes {
            stage = .paused("\(problem.localizedDescription) Quello che è arrivato resta finché questa pagina è aperta.")
        } catch {
            end(error, step)
        }
    }

    // MARK: The install

    /// Hand the package to the glasses. This writes their firmware.
    func install(typed: String) async {
        guard stage == .ready, let package, !confirmation.isEmpty, typed.trimmingCharacters(in: .whitespaces).lowercased() == confirmation else { return }
        stage = .sending(0)
        note = ""
        do {
            try await glasses.send(package) { news in
                Task { @MainActor in
                    guard case .sending(let before) = self.stage else { return }
                    switch news {
                    case .part(let part): if part > before { self.stage = .sending(part) }
                    case .note(let text): self.note = text
                    case .installing: self.stage = .installing
                    }
                }
            }
            self.package = nil
            stage = .installing
        } catch {
            stage = .failed("Invio agli occhiali: \(error is CancellationError ? "È stato fermato." : error.localizedDescription)")
        }
    }

    /// Dopo la 1.0.8.22 originale: si guarda di nuovo cosa hanno gli occhiali.
    func beginAgain() async {
        guard stage == .installing, raising else { return }
        drop()
        stage = .start
        await begin()
    }

    /// After a failure: with a finished package still here only the sending is done again, which asks the
    /// glasses everything once more; otherwise from the beginning.
    func again() async {
        guard case .failed = stage else { return }
        if package != nil { stage = .ready } else { await begin() }
    }

    /// The page is left. Nothing stays on the disk or in memory.
    func close() {
        guard !busy else { return }
        drop()
        if stage != .installing { stage = .start }
    }

    private func end(_ error: any Error, _ step: String) {
        drop()
        if error is CancellationError { stage = .start; return }
        // A problem of the builder names its own step.
        stage = .failed(error is InstallProblem ? error.localizedDescription
            : "\(step): \((error as? InstallFault)?.words ?? error.localizedDescription) Agli occhiali non è stato mandato niente.")
    }

    private func drop() {
        clear()
        raising = false
        (source, pieces, package, release, look, note, mark) = (nil, nil, nil, nil, nil, "", StockFile.Mark())
    }

    private func clear() { try? FileManager.default.removeItem(at: folder) }
}
