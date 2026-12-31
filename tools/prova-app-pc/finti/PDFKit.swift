import Foundation
open class PDFPage: NSObject { public var string: String? { nil } }
open class PDFDocument: NSObject { public init?(url: URL) { nil }; public var isLocked: Bool { false }; public var pageCount: Int { 0 }; public func page(at i: Int) -> PDFPage? { nil } }
