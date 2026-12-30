import UIKit

/// The glasses themselves, for `FirstInstall`, on a connection of its own.
struct FirstInstallGlasses: InstallGlasses {
    func look(packageBytes: Int) async throws -> InstallLook {
        var look: InstallLook?
        try await FirmwareUpdater.alone { look = try await FirstInstallLink.look($0, packageBytes) }
        guard let look else { throw RNLink.Failure("Gli occhiali non hanno risposto.") }
        return look
    }

    func send(_ package: InstallHandover, progress: @escaping @Sendable (InstallSending) -> Void) async throws {
        UIApplication.shared.isIdleTimerDisabled = true
        defer { UIApplication.shared.isIdleTimerDisabled = false }
        try await FirmwareUpdater.alone { try await FirstInstallLink.send($0, package, progress) }
    }
}
