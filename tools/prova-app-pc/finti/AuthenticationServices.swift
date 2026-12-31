import Foundation
import UIKit
public class ASPresentationAnchor: NSObject { public override init() {} }
@MainActor public protocol ASWebAuthenticationPresentationContextProviding: NSObjectProtocol { func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor }
public struct ASWebAuthenticationSessionError: Error { public enum Code { case canceledLogin, presentationContextNotProvided, presentationContextInvalid }; public var code: Code; public static var canceledLogin: Code { .canceledLogin } }
@MainActor open class ASWebAuthenticationSession: NSObject {
    public typealias CompletionHandler = @Sendable (URL?, Error?) -> Void
    public init(url: URL, callbackURLScheme: String?, completionHandler: @escaping CompletionHandler) {}
    public weak var presentationContextProvider: (any ASWebAuthenticationPresentationContextProviding)?
    public var prefersEphemeralWebBrowserSession = false
    @discardableResult public func start() -> Bool { true }
    public func cancel() {}
}
