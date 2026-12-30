import Foundation
public class JSValue { public func call(withArguments: [Any]!) -> JSValue! { nil }; public var isString: Bool { false }; public var isObject: Bool { false }; public var isUndefined: Bool { false }; public func toString() -> String! { nil }; public func objectForKeyedSubscript(_ k: Any!) -> JSValue! { nil } }
public class JSContext { public init!() {}; public var exception: JSValue!; public func evaluateScript(_ s: String!) -> JSValue! { nil }; public func objectForKeyedSubscript(_ k: Any!) -> JSValue! { nil } }
