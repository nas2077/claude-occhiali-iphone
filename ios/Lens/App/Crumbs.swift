import Foundation
import MachO
import SwiftUI
import UIKit

/// A trail of what Lens was doing as it opened, written straight to a file so it survives the
/// app ending, and what ended it if that can be caught. If Lens ended within moments of opening,
/// the next opening shows that trail instead of doing the same thing again.
enum Crumbs {
    nonisolated(unsafe) private static var file: Int32 = -1
    nonisolated(unsafe) private static var began = Date()
    /// What the last opening wrote, when it ended before it had settled.
    nonisolated(unsafe) private(set) static var lastRun = ""
    nonisolated(unsafe) private(set) static var endedWhileOpening = false
    nonisolated(unsafe) private static var hasSettled = false

    private static var folder: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
    }

    /// Call first thing, once.
    static func begin() {
        #if targetEnvironment(simulator)
        // Le foto aprono e chiudono l'app ogni pochi secondi.
        if UserDefaults.standard.bool(forKey: "foto") { return }
        #endif
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let trail = folder.appendingPathComponent("opening-trail.txt")
        if OpeningMarker(folder: folder).begin() {
            lastRun = (try? String(contentsOf: trail, encoding: .utf8)) ?? "Non è stato scritto niente."
            endedWhileOpening = true
        }
        file = open(trail.path, O_WRONLY | O_CREAT | O_TRUNC, 0o644)
        began = Date()
        let build = Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "?"
        mark("build \(build), iOS \(ProcessInfo.processInfo.operatingSystemVersionString), slide \(String(_dyld_get_image_vmaddr_slide(0), radix: 16))")
        NSSetUncaughtExceptionHandler { problem in
            Crumbs.mark("EXCEPTION \(problem.name.rawValue): \(problem.reason ?? "")\n"
                + problem.callStackSymbols.prefix(24).joined(separator: "\n"))
        }
        for number in [SIGTRAP, SIGABRT, SIGSEGV, SIGBUS, SIGILL, SIGFPE] {
            signal(number) { number in
                let stack = Thread.callStackReturnAddresses.prefix(40).map { String($0.uintValue, radix: 16) }
                Crumbs.mark("SIGNAL \(number) on \(Thread.isMainThread ? "the main thread" : "another thread")\n"
                    + stack.joined(separator: " "))
                signal(number, SIG_DFL)
                raise(number)
            }
        }
        // Still here after this long: it opened.
        DispatchQueue.main.asyncAfter(deadline: .now() + 15) { settled("stayed open") }
        // Put away, or swiped away, before that: it had opened, and may end at any moment now.
        for (name, words) in [(UIApplication.didEnterBackgroundNotification, "put away"), (UIApplication.willTerminateNotification, "closed")] {
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: nil) { _ in settled(words) }
        }
    }

    /// Lens has opened, or was put away by hand, or was started by iOS in the background, where it
    /// may be put to sleep and ended within moments: what ends it now is no opening gone wrong.
    static func settled(_ how: String) {
        guard !hasSettled else { return }
        hasSettled = true
        OpeningMarker(folder: folder).settled()
        mark(how)
    }

    static func mark(_ text: String) {
        guard file >= 0 else { return }
        let line = String(format: "%6.3f ", Date().timeIntervalSince(began)) + text + "\n"
        line.withCString { _ = write(file, $0, strlen($0)) }
    }
}

/// Shown instead of the app when the last opening ended before it settled.
struct OpeningTroubleView: View {
    let normally: () -> Void
    @State private var sent = ""

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text("L'app si è chiusa mentre si apriva").font(.title2.bold())
                Text("Ecco cosa stava facendo. Questa volta non è partito niente, quindi resta aperta.")
                    .foregroundStyle(.secondary)
                Button("Manda al tuo computer") {
                    sent = "Invio"
                    Task {
                        do {
                            guard let relay = Relay.current else { throw RelayError.badURL }
                            // The desktop keeps it where it keeps the glasses' log.
                            _ = try await relay.saveGlassesLog(Data(("LENS CLOSED WHILE OPENING\n" + Crumbs.lastRun).utf8))
                            sent = "Mandato"
                        } catch {
                            sent = Relay.current == nil ? "Non c'è ancora l'indirizzo del tuo computer. Va bene anche uno screenshot di questa pagina." : "Non riesco a raggiungere il tuo computer. Va bene anche uno screenshot di questa pagina."
                        }
                    }
                }
                .buttonStyle(.borderedProminent)
                if !sent.isEmpty { Text(sent).font(.footnote) }
                Button("Apri l'app normalmente", action: normally).buttonStyle(.bordered)
                Text(Crumbs.lastRun)
                    .font(.system(size: 11, design: .monospaced))
                    .textSelection(.enabled)
            }
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}
