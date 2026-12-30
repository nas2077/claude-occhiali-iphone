import Foundation

/// What has to be right before Apple's testers get Lens: a yes before the first listening, the
/// assistant's name, and no crash page after a short visit.
@MainActor func consentTests() async {
    func fresh(_ body: (UserDefaults) throws -> Void) rethrows {
        let name = "lens-consent-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: name)!
        defer { defaults.removePersistentDomain(forName: name) }
        try body(defaults)
    }

    await test("a new install does not listen before it was agreed to, whatever is set up first") {
        try fresh { d in
            ListeningConsent.settle(in: d)
            try expect(!ListeningConsent.agreed(in: d) && !ListeningConsent.listens(in: d), "listening on a new install")
            try expect(ListeningConsent.shouldAsk(in: d), "not asked")
            // The relay's address is saved, the relay gives its wake phrase, and Lens ends before the question is answered.
            ListeningConsent.addressComing(in: d)
            d.set("https://relay.example.ts.net", forKey: RelayAddress.key)
            AssistantName.keepPhrase("Hey Claude", typed: false, in: d)
            ListeningConsent.settle(in: d)
            try expect(!ListeningConsent.listens(in: d) && ListeningConsent.shouldAsk(in: d), "taken for an install that was listening")
            // Not now: not listening, and not asked by itself again.
            d.set(true, forKey: ListeningConsent.askedKey)
            ListeningConsent.settle(in: d)
            try expect(!ListeningConsent.listens(in: d) && !ListeningConsent.shouldAsk(in: d), "after Not now")
            // Start listening.
            ListeningConsent.agree(in: d)
            try expect(ListeningConsent.listens(in: d) && !ListeningConsent.shouldAsk(in: d), "after agreeing")
            LensDefaults.listenAllDay.set(false, in: d)
            try expect(!ListeningConsent.listens(in: d), "the switch counts for nothing")
        }
        // Not now with the relay put off as well, and the address typed weeks later in Settings.
        try fresh { d in
            ListeningConsent.settle(in: d)
            d.set(true, forKey: ListeningConsent.askedKey)
            ListeningConsent.addressComing(in: d)
            d.set("https://relay.example.ts.net", forKey: RelayAddress.key)
            ListeningConsent.settle(in: d)
            try expect(!ListeningConsent.listens(in: d), "an address counted as a yes")
        }
    }

    await test("an install that was listening before there was a question goes on, and is not asked") {
        // The address typed; the switch never touched, or switched on by hand.
        for stored in [nil, true] as [Bool?] {
            try fresh { d in
                d.set("https://relay.example.ts.net:8460", forKey: RelayAddress.key)
                if let stored { LensDefaults.listenAllDay.set(stored, in: d) }
                ListeningConsent.settle(in: d)
                try expect(ListeningConsent.listens(in: d) && !ListeningConsent.shouldAsk(in: d), "stopped or asked")
                let when = d.double(forKey: ListeningConsent.key)
                try expect(when > 0, "not written down")
                // And at every opening after that, a new address or not.
                ListeningConsent.addressComing(in: d)
                ListeningConsent.settle(in: d)
                try expect(ListeningConsent.listens(in: d) && d.double(forKey: ListeningConsent.key) == when, "changed at a later opening")
            }
        }
        // A build that came with the address: only the relay's wake phrase shows it was in use.
        try fresh { d in
            d.set("Hey Claude", forKey: "wakePhrase")
            ListeningConsent.settle(in: d)
            try expect(ListeningConsent.listens(in: d), "an address from the build")
        }
        // Switched off by hand before: that is no yes, it stays off, and nothing comes up by itself.
        try fresh { d in
            d.set("https://relay.example.ts.net:8460", forKey: RelayAddress.key)
            LensDefaults.listenAllDay.set(false, in: d)
            ListeningConsent.settle(in: d)
            try expect(!ListeningConsent.agreed(in: d) && !ListeningConsent.shouldAsk(in: d), "off by hand")
        }
    }

    await test("the assistant goes by the relay's name for it, and a wake phrase that was typed is never changed") {
        func health(_ text: String) throws -> AssistantName { AssistantName(try JSONDecoder().decode(RelayAddress.Health.self, from: Data(text.utf8))) }
        let claude = try health(#"{"ok":true,"whisper":true,"model":"claude-opus-5-5"}"#)
        let other = try health(#"{"ok":true,"whisper":true,"model":"gpt-5.5","assistant":"Assistant"}"#)
        let old = try health(#"{"ok":true,"whisper":false}"#)
        try expect(claude.name == "Claude" && claude.usualPhrase == "Hey Claude" && claude.provider.contains("Anthropic") && old == claude, "\(claude)")
        try expect(other.name == "Assistant" && other.usualPhrase == "Hey Assistant" && other.provider.contains("gpt-5.5"), "\(other)")
        try fresh { d in
            try expect(AssistantName.saved(in: d).name == "Claude" && AssistantName.phrase(in: d) == "Hey Claude" && AssistantName.typedPhrase(in: d) == nil, "nothing stored")
            other.save(in: d)
            try expect(AssistantName.saved(in: d) == other && AssistantName.phrase(in: d) == "Hey Assistant", "another model")
            // As an earlier Lens stored it, nobody having chosen: it follows the relay.
            d.set("Hey Claude", forKey: "wakePhrase")
            try expect(AssistantName.typedPhrase(in: d) == nil, "the usual phrase taken for a typed one")
            // Typed, now or in an earlier Lens: held to.
            d.set("Okay Zorbina", forKey: "wakePhrase")
            try expect(AssistantName.typedPhrase(in: d) == "Okay Zorbina" && AssistantName.phrase(in: d) == "Okay Zorbina", "typed before")
            AssistantName.keepPhrase("Hey Claude", typed: true, in: d)
            try expect(AssistantName.typedPhrase(in: d) == "Hey Claude", "typed by hand")
            claude.save(in: d)
            try expect(AssistantName.saved(in: d) == AssistantName(), "back to Claude")
        }
        if let address = ProcessInfo.processInfo.environment["LENS_BACKUP_DESK"], let base = URL(string: address) {
            let found = await RelayAddress.health(base)
            try expect(found.map(AssistantName.init) != nil, "the relay's own health route was not understood")
        }
    }

    await test("opening Lens again soon after putting it away shows no crash page, and an opening that ended early does") {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("lens-opening-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let marker = OpeningMarker(folder: folder)
        try expect(!marker.begin(), "the first opening")
        // Put away after a moment, ended, and opened again, several times over.
        for _ in 0..<3 {
            marker.settled()
            try expect(!marker.begin(), "opened again after being put away")
        }
        // This one ends by itself while it opens.
        try expect(marker.begin(), "a crash while opening went unseen")
        try expect(marker.begin(), "a second one went unseen")
        marker.settled()
        try expect(!marker.begin(), "the page stayed after an opening that went well")
    }
}
