import CryptoKit
import SwiftUI
import UIKit

/// Installs the audited firmware package from the desktop onto the glasses, from this phone.
/// The desktop only hands over the files; this phone talks to the glasses.
@MainActor
@Observable
final class FirmwareUpdater {
    enum Phase: Equatable {
        case idle
        case working(String)
        /// Checked and allowed to install.
        case ready
        case blocked([String])
        /// The glasses run the custom firmware already: this is not the way to update them.
        case custom
        case sending(Double)
        case installing
        case failed(String)
    }

    private(set) var phase: Phase = .idle
    private(set) var info: Relay.FirmwarePackageInfo?
    private(set) var glasses: FirmwareInstall.Readiness?
    private(set) var note = ""
    private var package: FirmwarePackage?

    var busy: Bool {
        switch phase {
        case .working, .sending: true
        default: false
        }
    }

    /// The first eight characters of the package's hash, which the owner types to confirm.
    var confirmation: String { String((info?.sha256 ?? "").prefix(8)) }

    private func load() async throws -> (Relay.FirmwarePackageInfo, FirmwarePackage) {
        if let info, let package { return (info, package) }
        guard let relay = Relay.current else { throw RelayError.badURL }
        phase = .working("Prendo il pacchetto dal tuo computer…")
        let info = try await relay.firmwarePackage()
        var members: [String: Data] = [:]
        var manifest = Data()
        for (index, member) in info.members.enumerated() {
            phase = .working("Prendo il file \(index + 1) di \(info.members.count)…")
            let data = try await relay.firmwareMember(member.name)
            guard data.count == member.size,
                  SHA256.hash(data: data).map({ String(format: "%02x", $0) }).joined() == member.sha256 else {
                throw RNLink.Failure("\(member.name) è arrivato danneggiato. Riprova.")
            }
            if member.name == "OtaFileInfo.json" { manifest = data } else { members[member.name] = data }
        }
        let package = try FirmwarePackage(version: info.version, manifest: manifest, members: members)
        self.info = info
        self.package = package
        return (info, package)
    }

    /// Run `work` on a fresh connection, with the dashboard link out of the way.
    private func withGlasses(_ work: (GlassesSession) async throws -> Void) async throws {
        phase = .working("Mi collego agli occhiali…")
        try await Self.alone(work)
    }

    static func alone(_ work: (GlassesSession) async throws -> Void) async throws {
        let link = GlassesLink.shared
        link.stop()
        defer { link.start() }
        let opened = try await link.openSession()
        defer { opened.link.close() }
        try await work(opened.session)
    }

    /// Download and verify the package, then ask the glasses whether they would take it. Writes nothing.
    func check() async {
        guard !busy else { return }
        do {
            let (info, package) = try await load()
            try await withGlasses { session in
                phase = .working("Chiedo agli occhiali…")
                let ready = try await FirmwareInstall.check(session, packageBytes: info.size)
                glasses = ready
                let problems = ready.problems(for: package)
                phase = ready.custom ? .custom : problems.isEmpty ? .ready : .blocked(problems)
            }
        } catch {
            phase = RelayCall.problem(error).map(Phase.failed) ?? .idle
        }
    }

    /// Send the package. This writes the glasses' firmware.
    func install(typed: String) async {
        guard !busy, let info, let package, !confirmation.isEmpty, typed.lowercased() == confirmation else { return }
        UIApplication.shared.isIdleTimerDisabled = true
        defer { UIApplication.shared.isIdleTimerDisabled = false }
        do {
            let total = Double(max(1, package.totalBytes))
            try await withGlasses { session in
                phase = .sending(0)
                try await FirmwareInstall.run(session, package: package, zipBytes: info.size) { step in
                    Task { @MainActor in
                        switch step {
                        case .sending(_, let sent): if case .sending = self.phase { self.phase = .sending(Double(sent) / total) }
                        case .glasses(let text): self.note = text
                        case .installing: self.phase = .installing
                        }
                    }
                }
                phase = .installing
            }
        } catch {
            phase = .failed(RelayCall.words(error))
        }
    }
}
