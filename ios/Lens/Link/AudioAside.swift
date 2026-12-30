import Foundation

extension GlassesAudio.Store {
    /// Sound still waiting for the relay is put aside while Lens works without one, and put back when it works with one again.
    /// When it was recorded is only known with the clock of that start of the glasses, so that goes along.
    func setAside(_ away: Bool) {
        let files = FileManager.default
        let aside = GlassesAudio.Store(folder: folder.appendingPathComponent("for-relay", isDirectory: true))
        let (from, to) = away ? (self, aside) : (aside, self)
        for one in from.waiting() {
            let target = to.folder.appendingPathComponent(one.url.lastPathComponent)
            try? files.removeItem(at: target)
            try? files.moveItem(at: one.url, to: target)
        }
        var memory = to.memory
        memory.offsets.merge(from.memory.offsets) { mine, theirs in away ? theirs : mine }
        to.memory = memory
        if !away { try? files.removeItem(at: aside.folder) }
    }
}
