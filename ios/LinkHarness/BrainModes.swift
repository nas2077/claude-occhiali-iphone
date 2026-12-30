import Foundation

/// Working with the relay or on the phone alone: nothing changes for who has a relay, and nothing is lost by changing.
@MainActor func brainModeTests() async {
    await test("an install from before there was a choice goes on with its relay, and changing keeps its address") {
        let name = "lens-mode-\(UUID().uuidString)"
        let d = UserDefaults(suiteName: name)!
        defer { d.removePersistentDomain(forName: name) }
        d.set("https://relay.example.ts.net", forKey: RelayAddress.key)
        try expect(BrainMode.saved(in: d) == .relay, "not the relay")
        d.set("something else", forKey: BrainMode.key)
        try expect(BrainMode.saved(in: d) == .relay, "a word it does not know")
        BrainMode.phone.save(in: d)
        try expect(BrainMode.saved(in: d) == .phone && RelayAddress.saved(in: d)?.host() == "relay.example.ts.net", "the address is gone")
        BrainMode.relay.save(in: d)
        try expect(BrainMode.saved(in: d) == .relay, "not back")
        try expect(!BrainMode.isPhone && RelayAddress.missing == "Set the relay address in Settings.", RelayAddress.missing)
    }

    await test("on the phone alone nothing is listened to before it was agreed to, whatever is set up first") {
        let name = "lens-mode-\(UUID().uuidString)"
        let d = UserDefaults(suiteName: name)!
        defer { d.removePersistentDomain(forName: name) }
        // As `BrainSwitch` does it, and then a phrase of one's own.
        ListeningConsent.addressComing(in: d)
        BrainMode.phone.save(in: d)
        AssistantName.keepPhrase("Hey Jarvis", typed: true, in: d)
        ListeningConsent.settle(in: d)
        try expect(!ListeningConsent.listens(in: d) && ListeningConsent.shouldAsk(in: d), "taken for an install that was listening")
    }

    await test("sound waiting for the relay is put aside while Lens works without one, and comes back with its clock") {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("lens-aside-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let store = GlassesAudio.Store(folder: folder)
        func lay(_ name: String) throws { try Data(name.utf8).write(to: folder.appendingPathComponent(name)) }
        try lay("0000000a-0000000001.blk")
        try lay("0000000a-0000000002.blk")
        store.memory = .init(boot: 10, offsets: ["0000000a": 1000])
        store.setAside(true)
        try expect(store.waiting().isEmpty, "still in the way")
        // Weeks without the relay: the glasses start again, and their old clock is forgotten.
        store.memory = .init(boot: 11, offsets: ["0000000b": 2000])
        try lay("0000000b-0000000001.blk")
        // Pressed twice: nothing is lost.
        store.setAside(true)
        store.setAside(false)
        try expect(store.waiting().map(\.boot) == [10, 10, 11], "\(store.waiting().map(\.boot))")
        try expect(store.memory.boot == 11 && store.memory.offsets == ["0000000a": 1000, "0000000b": 2000], "\(store.memory.offsets)")
        try expect(!FileManager.default.fileExists(atPath: folder.appendingPathComponent("for-relay").path), "left behind")
        store.setAside(false)
        try expect(store.waiting().count == 3, "nothing was aside, and something changed")
    }
}
