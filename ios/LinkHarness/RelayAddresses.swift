import Foundation

/// The relay's address: what may be typed, what is kept, and what is said when there is none.
@MainActor func relayAddressTests() async {
    await test("a relay address is taken as a host, a host with a port or an https address, and nothing else") {
        for (typed, wanted) in [
            ("relay.example.ts.net", "https://relay.example.ts.net"),
            ("relay.example.ts.net:8460", "https://relay.example.ts.net:8460"),
            ("https://relay.example.ts.net:8460", "https://relay.example.ts.net:8460"),
            ("https://relay.example.ts.net:8460/", "https://relay.example.ts.net:8460"),
            ("  relay.example.ts.net:8460 \n", "https://relay.example.ts.net:8460"),
            ("HTTPS://Relay.Example.ts.net/api/health?x=1", "https://relay.example.ts.net"),
            ("desk", "https://desk"), ("192.0.2.7:8460", "https://192.0.2.7:8460"), ("[2001:db8::7]:8460", "https://[2001:db8::7]:8460"),
        ] {
            let got = RelayAddress.normal(typed)?.absoluteString
            try expect(got == wanted, "\(typed) became \(got ?? "nothing")")
        }
        for typed in ["", "   ", "https://", "http://relay.example.ts.net", "ftp://relay.example.ts.net", "my relay", "relay..ts.net",
                      "relay.example.ts.net:", "relay.example.ts.net:0", "relay.example.ts.net:70000", "relay:port", "me@relay.example.ts.net", "-relay"] {
            try expect(RelayAddress.normal(typed) == nil, "\(typed) was taken")
        }
    }

    await test("without a relay address Lens asks once; one typed before is kept and not asked for") {
        let name = "lens-relay-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: name)!
        defer { defaults.removePersistentDomain(forName: name) }
        try expect(RelayAddress.saved(in: defaults) == nil && RelayAddress.shouldAsk(in: defaults), "a new install")
        defaults.set(true, forKey: RelayAddress.askedKey)
        try expect(RelayAddress.saved(in: defaults) == nil && !RelayAddress.shouldAsk(in: defaults), "put off, and asked again")
        defaults.removeObject(forKey: RelayAddress.askedKey)
        defaults.set("", forKey: RelayAddress.key)
        try expect(RelayAddress.shouldAsk(in: defaults), "an emptied field is no address")
        // As an earlier Lens stored it.
        defaults.set("https://relay.example.ts.net:8460", forKey: RelayAddress.key)
        try expect(RelayAddress.saved(in: defaults)?.host() == "relay.example.ts.net" && !RelayAddress.shouldAsk(in: defaults), "typed before")
    }

    await test("checking a relay address says whether a relay is there, and why not") {
        let bell = try Doorbell()
        defer { bell.stop() }
        for _ in 0..<100 where bell.port == 0 { try await Task.sleep(for: .milliseconds(20)) }
        let other = await RelayAddress.check(URL(string: "http://127.0.0.1:\(bell.port)")!)
        try expect(!other.reached && other.words.contains("not a relay"), other.words)
        let nobody = await RelayAddress.check(URL(string: "http://127.0.0.1:1")!)
        try expect(!nobody.reached && nobody.words.contains("nothing answers"), nobody.words)
        try expect(RelayAddress.why(.cannotFindHost).contains("spelling") && RelayAddress.why(status: 403).contains("refused"), "the reasons")
        if let address = ProcessInfo.processInfo.environment["LENS_BACKUP_DESK"], let base = URL(string: address) {
            let relay = await RelayAddress.check(base)
            try expect(relay.reached && relay.words.hasPrefix("Reached"), relay.words)
        }
    }
}
