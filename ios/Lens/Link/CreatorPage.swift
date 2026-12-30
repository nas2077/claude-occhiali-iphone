import Foundation
import WebKit

/// The dashboard creator: one HTML file from inside the app, in a web view that can reach nothing.
/// Five things each keep it in. A rule list blocks every request there is. Only the first load is
/// let through, so the page cannot be left. The page's own policy (`default-src 'none'`) allows no
/// address. Links do nothing: a tapped one makes WebKit open a connection before it asks whether
/// it may, and no rule list sees that. And WebRTC, which no rule list covers either, is taken away
/// before the page's script runs.
/// The one way out is the `lens` message, answered by `answer`.
@MainActor
final class CreatorPage: NSObject {
    typealias Answer = @MainActor ([String: Any]) async throws -> Any?

    let web: WKWebView
    private let html: String
    private let answer: Answer
    private var opening = false, loaded = false
    private var waiting: [CheckedContinuation<Void, Never>] = []

    static let blockAll = #"[{"trigger":{"url-filter":".*"},"action":{"type":"block"}}]"#
    static let takeAway = """
    for (const k of ["RTCPeerConnection", "webkitRTCPeerConnection", "RTCDataChannel", "WebTransport"]) \
    Object.defineProperty(window, k, { value: undefined, writable: false, configurable: false });
    for (const k of ["click", "auxclick"]) window.addEventListener(k, (e) => { if (e.composedPath().some((n) => n.localName === "a" || n.localName === "area")) e.preventDefault(); }, true);
    """

    /// Throws when the rule list cannot be made: then there is no page, not one without the block.
    init(html: String, answer: @escaping Answer) async throws {
        guard let store = WKContentRuleListStore.default(),
              let rules = try await store.compileContentRuleList(forIdentifier: "creator-blocks-all", encodedContentRuleList: Self.blockAll)
        else { throw DashboardFiles.Problem(words: "The page could not be closed off from the network, so it was not opened.") }
        let setup = WKWebViewConfiguration()
        setup.websiteDataStore = .nonPersistent()
        setup.preferences.javaScriptCanOpenWindowsAutomatically = false
        setup.userContentController.add(rules)
        setup.userContentController.addUserScript(WKUserScript(source: Self.takeAway, injectionTime: .atDocumentStart, forMainFrameOnly: false))
        web = WKWebView(frame: CGRect(x: 0, y: 0, width: 390, height: 844), configuration: setup)
        self.html = html
        self.answer = answer
        super.init()
        // The controller keeps what it is given, so it is given something that does not keep this.
        setup.userContentController.addScriptMessageHandler(Weakly(self), contentWorld: .page, name: "lens")
        web.navigationDelegate = self
        web.uiDelegate = self
        load()
    }

    private func load() {
        opening = true
        loaded = false
        web.loadHTMLString(html, baseURL: nil)
    }

    private func ready() async {
        if !loaded { await withCheckedContinuation { waiting.append($0) } }
    }

    /// Put a file's text on the table, once the page is ready for it.
    func open(_ text: String) async throws {
        await ready()
        _ = try await web.callAsyncJavaScript("await startUp; return await lensOpen(text)", arguments: ["text": text], in: nil, contentWorld: .page)
    }

    /// Today's data for the sample day "My day right now". The page keeps it in memory only.
    func show(day: [String: Any]) async throws {
        await ready()
        _ = try await web.callAsyncJavaScript("await startUp; lensDay(day)", arguments: ["day": day], in: nil, contentWorld: .page)
    }

    /// Whether each change is to be shown on the glasses. Beginning again shows it as it is now.
    func preview(_ on: Bool) async {
        await ready()
        _ = try? await web.callAsyncJavaScript("await startUp; lensLive(on)", arguments: ["on": on], in: nil, contentWorld: .page)
    }

    fileprivate func asked(_ message: WKScriptMessage) async -> (Any?, String?) {
        guard message.frameInfo.isMainFrame, let body = message.body as? [String: Any], body["do"] is String else { return (nil, "Not understood.") }
        do { return (try await answer(body) ?? NSNull(), nil) } catch { return (nil, error.localizedDescription) }
    }
}

private final class Weakly: NSObject, WKScriptMessageHandlerWithReply {
    weak var page: CreatorPage?
    init(_ page: CreatorPage) { self.page = page }
    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage,
                               replyHandler: @escaping @MainActor @Sendable (Any?, String?) -> Void) {
        Task { @MainActor in
            guard let page else { return replyHandler(nil, "The page is closed.") }
            let (value, problem) = await page.asked(message)
            replyHandler(value, problem)
        }
    }
}

extension CreatorPage: WKNavigationDelegate, WKUIDelegate {
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler: @escaping @MainActor @Sendable (WKNavigationActionPolicy) -> Void) {
        let first = opening && action.targetFrame?.isMainFrame == true && action.request.url?.absoluteString == "about:blank"
        if first { opening = false }
        decisionHandler(first ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        loaded = true
        waiting.forEach { $0.resume() }
        waiting = []
    }

    /// No second window.
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration, for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? { nil }

    /// Never the phone's microphone or camera.
    func webView(_ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin, initiatedByFrame frame: WKFrameInfo, type: WKMediaCaptureType,
                 decisionHandler: @escaping @MainActor @Sendable (WKPermissionDecision) -> Void) { decisionHandler(.deny) }

    /// iOS ends a page that is out of sight when it needs the memory. The draft brings it back.
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { load() }
}
