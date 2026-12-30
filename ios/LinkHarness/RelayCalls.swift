import Foundation

/// What a screen says after a request to the relay: nothing when it was called off, the reason when it failed.
@MainActor func relayCallTests() async {
    await test("a relay request called off half way leaves no problem to show; a real failure still does") {
        // A relay that takes the connection and never answers.
        let listener = socket(AF_INET, SOCK_STREAM, 0)
        defer { close(listener) }
        var address = sockaddr_in()
        address.sin_family = sa_family_t(AF_INET)
        address.sin_addr.s_addr = inet_addr("127.0.0.1")
        var size = socklen_t(MemoryLayout<sockaddr_in>.size)
        let ready = withUnsafeMutablePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(listener, $0, size) == 0 && listen(listener, 8) == 0 && getsockname(listener, $0, &size) == 0 }
        }
        try expect(ready, "no listener")
        let silent = URLRequest(url: URL(string: "http://127.0.0.1:\(UInt16(bigEndian: address.sin_port))/api/memory")!)
        let session = URLSession(configuration: .ephemeral)

        /// As a screen does it: the old problem goes when a try starts, and only a failure brings one.
        func load(_ request: URLRequest, body: Data? = nil) async -> (shown: String?, error: (any Error)?) {
            do {
                _ = try await RelayCall.data(for: request, body: body, in: session)
                return (nil, nil)
            } catch { return (RelayCall.problem(error), error) }
        }

        var post = silent
        post.httpMethod = "POST"
        for (request, body) in [(silent, nil), (post, Data("{}".utf8))] as [(URLRequest, Data?)] {
            // The page was left.
            let task = Task { await load(request, body: body) }
            try await Task.sleep(for: .milliseconds(300))
            task.cancel()
            let left = await task.value
            try expect(left.error is CancellationError && left.shown == nil, "left: \(left)")
        }
        // Called off by the system, while whoever asked still waits.
        let waiting = Task { await load(silent) }
        try await Task.sleep(for: .milliseconds(300))
        await session.allTasks.forEach { $0.cancel() }
        let dropped = await waiting.value
        try expect(dropped.error is CancellationError && dropped.shown == nil, "dropped: \(dropped)")

        // Nobody answers, and one that takes too long: both are failures.
        let nobody = await load(URLRequest(url: URL(string: "http://127.0.0.1:1/api/memory")!))
        try expect(nobody.shown?.hasPrefix("Can't reach your relay") == true, "nobody: \(nobody)")
        var short = silent
        short.timeoutInterval = 1
        let late = await load(short)
        try expect(late.shown?.hasPrefix("Can't reach your relay") == true, "late: \(late)")
        try expect(RelayCall.problem(RelayError.server(500, "The disk is full.")) == "The disk is full.", "the relay's own words")
    }
}
