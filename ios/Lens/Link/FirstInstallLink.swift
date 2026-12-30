import Foundation

/// `FirstInstall` over a signed-in connection: the same questions, the same update path and the same guards
/// as for a package from the desktop.
enum FirstInstallLink {
    static func look(_ session: GlassesSession, _ packageBytes: Int) async throws -> InstallLook {
        do {
            let ready = try await FirmwareInstall.check(session, packageBytes: packageBytes)
            return InstallLook(firmware: ready.firmware, battery: ready.battery, problems: ready.custom ? [] : ready.notNow)
        } catch let failure as RNLink.Failure {
            throw InstallUnfamiliar(detail: failure.message)
        }
    }

    static func send(_ session: GlassesSession, _ package: InstallHandover, _ progress: @escaping @Sendable (InstallSending) -> Void) async throws {
        let files = try FirmwarePackage(version: package.version, manifest: package.list, members: package.members)
        let total = Double(max(1, files.totalBytes))
        try await FirmwareInstall.run(session, package: files, zipBytes: package.size, trialFrom: package.from) { step in
            switch step {
            case .sending(_, let sent): progress(.part(Double(sent) / total))
            case .glasses(let text): progress(.note(text))
            case .installing: progress(.installing)
            }
        }
    }
}
