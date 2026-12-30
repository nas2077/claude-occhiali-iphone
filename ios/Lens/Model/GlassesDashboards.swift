import Foundation
import Observation

/// The dashboards on the glasses, as the glasses last said; and one on its way to them.
@MainActor @Observable
final class GlassesDashboards {
    static let shared = GlassesDashboards()

    /// `nil` until these glasses have answered; those with older firmware never do.
    private(set) var state: DashboardWire.State?
    /// What is being sent from the creator, until a place has been chosen for it and it is there.
    private(set) var sending: (layout: Data, name: String)?
    /// How far that is, once it has begun.
    private(set) var progress: Double?
    /// Something is being changed on the glasses.
    private(set) var working = false
    var problem: String?
    var listShown = false

    @ObservationIgnored private var desk: DashboardDesk?
    @ObservationIgnored private var asked: CheckedContinuation<Bool, Never>?
    @ObservationIgnored private var news: Task<Void, Never>?

    /// Whether the glasses are here and can show a dashboard made in Lens.
    var canPreview: Bool { state != nil && GlassesLink.shared.connected }

    func connected(_ session: GlassesSession) {
        news?.cancel()
        state = nil
        let desk = DashboardDesk(session: session)
        self.desk = desk
        news = Task {
            // Asked twice before they count as glasses that cannot.
            var known = await desk.state()
            if known == nil { known = await desk.state() }
            if Task.isCancelled { return }
            state = known
            for await half in session.dashboardNews { state?.take(half) }
        }
    }

    func preview(_ layout: Data, page: Int) async throws {
        try await here().preview(layout, page: page)
    }

    func endPreview() async { await desk?.endPreview() }

    /// Ask where it is to go, and put it there. True when it is there and the home page; false
    /// when the sheet was closed instead.
    func send(_ layout: Data, name: String) async throws -> Bool {
        _ = try here()
        guard asked == nil else { return false }
        problem = nil
        sending = (layout, name)
        listShown = true
        return await withCheckedContinuation { asked = $0 }
    }

    /// The place chosen for what is being sent.
    func put(in slot: Int) async {
        guard let sending else { return }
        progress = 0
        await change { desk in
            try await desk.store(sending.layout, in: slot) { done in Task { @MainActor in if self.progress != nil { self.progress = done } } }
            try await desk.use(slot)
        }
        progress = nil
        guard problem == nil else { return }
        finish(true)
        listShown = false
    }

    func use(_ slot: Int) async { await change { try await $0.use(slot) } }
    func delete(_ slot: Int) async { await change { try await $0.delete(slot) } }
    func rename(_ slot: Int, to name: String) async { await change { try await $0.rename(slot, to: name) } }

    /// The sheet is gone.
    func closed() {
        problem = nil
        finish(false)
    }

    private func finish(_ done: Bool) {
        sending = nil
        asked?.resume(returning: done)
        asked = nil
    }

    private func here() throws -> DashboardDesk {
        guard GlassesLink.shared.connected, let desk else { throw DashboardFiles.Problem(words: "Gli occhiali non sono collegati.") }
        guard state != nil else { throw DashboardFiles.Problem(words: NoCustomDashboards.words) }
        return desk
    }

    private func change(_ work: (DashboardDesk) async throws -> Void) async {
        guard !working else { return }
        working = true
        problem = nil
        defer { working = false }
        do {
            let desk = try here()
            try await work(desk)
            if let now = await desk.state() { state = now }
        } catch { problem = error.localizedDescription }
    }
}
