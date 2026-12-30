@_exported import Foundation
@_exported import CoreGraphics
@_exported import Observation
@_exported import UniformTypeIdentifiers
@_exported import UIKit
@MainActor @preconcurrency public protocol View { associatedtype Body: View; @ViewBuilder @MainActor @preconcurrency var body: Body { get } }
public struct Prim: View { nonisolated init() {}; public var body: Never { fatalError() } }
extension Never: View { public var body: Never { fatalError() } }
extension Optional: View where Wrapped: View { public var body: Never { fatalError() } }
@resultBuilder public struct ViewBuilder { public static func buildExpression<V: View>(_ v: V) -> V { v }; public static func buildBlock() -> EmptyView { .init() }; public static func buildBlock<V: View>(_ v: V) -> V { v }; public static func buildBlock<each V: View>(_ v: repeat each V) -> TupleView<(repeat each V)> { .init() }; public static func buildIf<V: View>(_ v: V?) -> V? { v }; public static func buildEither<T: View, F: View>(first: T) -> _Cond<T, F> { .init() }; public static func buildEither<T: View, F: View>(second: F) -> _Cond<T, F> { .init() }; public static func buildLimitedAvailability<V: View>(_ v: V) -> AnyView { .init(v) } }
public struct TupleView<T>: View { nonisolated init() {}; public var body: Never { fatalError() } }
public struct _Cond<T, F>: View { nonisolated init() {}; public var body: Never { fatalError() } }
public struct EmptyView: View { nonisolated public init() {}; public var body: Never { fatalError() } }
public struct AnyView: View { nonisolated public init<V: View>(_ v: V) {}; public var body: Never { fatalError() } }
public struct LocalizedStringKey: Equatable, ExpressibleByStringInterpolation { public init(_ s: String) {}; public init(stringLiteral s: String) {}; public init(stringInterpolation s: StringInterpolation) {}
 public struct StringInterpolation: StringInterpolationProtocol { public init(literalCapacity: Int, interpolationCount: Int) {}; public mutating func appendLiteral(_ s: String) {}; public mutating func appendInterpolation(_ s: String) {}; public mutating func appendInterpolation<T: CustomStringConvertible>(_ s: T) {}; public mutating func appendInterpolation(_ t: Text) {}; public mutating func appendInterpolation(_ t: Image) {}; public mutating func appendInterpolation(_ d: Date, style: Text.DateStyle) {}; public mutating func appendInterpolation<F: FormatStyle>(_ v: F.FormatInput, format: F) where F.FormatInput: Equatable, F.FormatOutput == String {} } }
public struct Text: View, Equatable, Sendable { nonisolated public init(_ k: LocalizedStringKey, tableName: String? = nil) {}; @_disfavoredOverload nonisolated public init<S: StringProtocol>(_ s: S) {}; nonisolated public init(verbatim: String) {}; nonisolated public init(_ a: AttributedString) {}; nonisolated public init(_ i: Image) {}; nonisolated public init(_ d: Date, style: DateStyle) {}; nonisolated public init(timerInterval: ClosedRange<Date>, pauseTime: Date? = nil, countsDown: Bool = true, showsHours: Bool = true) {}; nonisolated public init<F: FormatStyle>(_ v: F.FormatInput, format: F) where F.FormatInput: Equatable, F.FormatOutput == String {}
 public struct DateStyle: Sendable { public static let timer = Self(), relative = Self(), time = Self(), date = Self(), offset = Self() }; public enum Case: Sendable { case uppercase, lowercase }; public enum TruncationMode: Sendable { case head, tail, middle }
 nonisolated public static func + (a: Text, b: Text) -> Text { a }; public var body: Never { fatalError() }
 nonisolated public func font(_ f: Font?) -> Text { self }; nonisolated public func foregroundStyle<S: ShapeStyle>(_ s: S) -> Text { self }; nonisolated public func foregroundColor(_ c: Color?) -> Text { self }; nonisolated public func bold() -> Text { self }; nonisolated public func italic() -> Text { self }; nonisolated public func fontWeight(_ w: Font.Weight?) -> Text { self }; nonisolated public func monospacedDigit() -> Text { self }; nonisolated public func tracking(_ f: CGFloat) -> Text { self }; nonisolated public func kerning(_ f: CGFloat) -> Text { self } }
public struct Font: Sendable, Hashable { public enum TextStyle: Sendable, CaseIterable { case largeTitle, title, title2, title3, headline, subheadline, body, callout, footnote, caption, caption2 }; public struct Weight: Sendable, Hashable { public static let ultraLight = Self(), thin = Self(), light = Self(), regular = Self(), medium = Self(), semibold = Self(), bold = Self(), heavy = Self(), black = Self() }; public enum Design: Sendable { case `default`, serif, rounded, monospaced }; public enum Width: Sendable { case compressed, condensed, standard, expanded }
 public static let largeTitle = Self(), title = Self(), title2 = Self(), title3 = Self(), headline = Self(), subheadline = Self(), body = Self(), callout = Self(), footnote = Self(), caption = Self(), caption2 = Self(); public static func system(size: CGFloat, weight: Weight? = nil, design: Design? = nil) -> Font { .init() }; public static func system(_ s: TextStyle, design: Design? = nil, weight: Weight? = nil) -> Font { .init() }; public static func custom(_ n: String, size: CGFloat, relativeTo: TextStyle) -> Font { .init() }; public static func custom(_ n: String, size: CGFloat) -> Font { .init() }; public static func custom(_ n: String, fixedSize: CGFloat) -> Font { .init() }; public func weight(_ w: Weight) -> Font { self }; public func bold() -> Font { self }; public func italic() -> Font { self }; public func monospacedDigit() -> Font { self }; public func monospaced() -> Font { self }; public func width(_ w: Width) -> Font { self }; public init(_ f: UIFont) {}; init() {} }
public protocol ShapeStyle: Sendable {}
public struct Color: ShapeStyle, View, Hashable { public enum RGBColorSpace: Sendable { case sRGB, displayP3, sRGBLinear }; nonisolated public init(_ s: RGBColorSpace = .sRGB, red: Double, green: Double, blue: Double, opacity: Double = 1) {}; nonisolated public init(_ s: RGBColorSpace = .sRGB, white: Double, opacity: Double = 1) {}; nonisolated public init(uiColor: UIColor) {}; nonisolated public init(_ n: String) {}; public static let red = Self(""), green = Self(""), blue = Self(""), orange = Self(""), yellow = Self(""), white = Self(""), black = Self(""), clear = Self(""), gray = Self(""), primary = Self(""), secondary = Self(""), accentColor = Self(""), mint = Self(""), teal = Self(""), pink = Self(""), purple = Self(""); nonisolated public func opacity(_ d: Double) -> Color { self }; public var body: Never { fatalError() }; public var gradient: AnyGradient { .init() } }
public struct AnyGradient: ShapeStyle {}
public struct HierarchicalShapeStyle: ShapeStyle {}
public struct AnyShapeStyle: ShapeStyle { public init<S: ShapeStyle>(_ s: S) {} }
public struct Material: ShapeStyle { public static let ultraThinMaterial = Self(), thinMaterial = Self(), regularMaterial = Self() }
public extension ShapeStyle where Self == Color { static var red: Color { .red }; static var green: Color { .green }; static var blue: Color { .blue }; static var orange: Color { .orange }; static var yellow: Color { .yellow }; static var white: Color { .white }; static var black: Color { .black }; static var clear: Color { .clear }; static var gray: Color { .gray }; static var accentColor: Color { .accentColor } }
public extension ShapeStyle where Self == HierarchicalShapeStyle { static var primary: Self { .init() }; static var secondary: Self { .init() }; static var tertiary: Self { .init() }; static var quaternary: Self { .init() } }
public extension ShapeStyle where Self == Material { static var ultraThinMaterial: Self { .init() }; static var thinMaterial: Self { .init() }; static var regularMaterial: Self { .init() } }
public extension ShapeStyle where Self == TintShapeStyle { static var tint: Self { .init() } }
public struct TintShapeStyle: ShapeStyle {}
public struct Gradient: ShapeStyle { public struct Stop: Sendable { public init(color: Color, location: CGFloat) {} }; public init(colors: [Color]) {}; public init(stops: [Stop]) {} }
public struct LinearGradient: ShapeStyle, View { nonisolated public init(colors: [Color], startPoint: UnitPoint, endPoint: UnitPoint) {}; nonisolated public init(stops: [Gradient.Stop], startPoint: UnitPoint, endPoint: UnitPoint) {}; nonisolated public init(gradient: Gradient, startPoint: UnitPoint, endPoint: UnitPoint) {}; public var body: Never { fatalError() } }
public struct RadialGradient: ShapeStyle, View { nonisolated public init(colors: [Color], center: UnitPoint, startRadius: CGFloat, endRadius: CGFloat) {}; nonisolated public init(stops: [Gradient.Stop], center: UnitPoint, startRadius: CGFloat, endRadius: CGFloat) {}; public var body: Never { fatalError() } }
public struct UnitPoint: Sendable, Hashable { public init(x: CGFloat, y: CGFloat) {}; public static let top = Self(x:0,y:0), bottom = top, leading = top, trailing = top, center = top, topLeading = top, topTrailing = top, bottomLeading = top, bottomTrailing = top, zero = top }
public protocol Shape: View, Sendable { nonisolated func path(in r: CGRect) -> Path }
public extension Shape { var body: Never { fatalError() }; nonisolated func fill<S: ShapeStyle>(_ s: S) -> some View { Prim() }; nonisolated func stroke<S: ShapeStyle>(_ s: S, lineWidth: CGFloat = 1) -> some View { Prim() }; nonisolated func stroke<S: ShapeStyle>(_ s: S, style: StrokeStyle) -> some View { Prim() }; nonisolated func trim(from: CGFloat = 0, to: CGFloat = 1) -> Self { self }; nonisolated func strokeBorder<S: ShapeStyle>(_ s: S, lineWidth: CGFloat = 1) -> some View { Prim() }; nonisolated func strokeBorder<S: ShapeStyle>(_ s: S, style: StrokeStyle) -> some View { Prim() } }
public struct StrokeStyle: Sendable { public init(lineWidth: CGFloat = 1, lineCap: CGLineCap = .butt, lineJoin: CGLineJoin = .miter, miterLimit: CGFloat = 10, dash: [CGFloat] = [], dashPhase: CGFloat = 0) {} }
public struct Path: Shape { nonisolated public init() {}; nonisolated public init(_ c: (inout Path) -> Void) {}; nonisolated public init(roundedRect: CGRect, cornerRadius: CGFloat) {}; nonisolated public init(ellipseIn: CGRect) {}; nonisolated public init(_ r: CGRect) {}; nonisolated public func path(in r: CGRect) -> Path { self }; nonisolated public mutating func move(to: CGPoint) {}; nonisolated public mutating func addLine(to: CGPoint) {}; nonisolated public mutating func closeSubpath() {}; nonisolated public mutating func addRect(_ r: CGRect) {}; nonisolated public mutating func addArc(center: CGPoint, radius: CGFloat, startAngle: Angle, endAngle: Angle, clockwise: Bool) {}; nonisolated public mutating func addQuadCurve(to: CGPoint, control: CGPoint) {}; nonisolated public mutating func addCurve(to: CGPoint, control1: CGPoint, control2: CGPoint) {} }
public enum RoundedCornerStyle: Sendable { case circular, continuous }
public struct Rectangle: Shape { nonisolated public init() {}; nonisolated public func path(in r: CGRect) -> Path { .init() } }
public struct Circle: Shape { nonisolated public init() {}; nonisolated public func path(in r: CGRect) -> Path { .init() } }
public struct Ellipse: Shape { nonisolated public init() {}; nonisolated public func path(in r: CGRect) -> Path { .init() } }
public struct Capsule: Shape { nonisolated public init(style: RoundedCornerStyle = .continuous) {}; nonisolated public func path(in r: CGRect) -> Path { .init() } }
public struct RoundedRectangle: Shape { nonisolated public init(cornerRadius: CGFloat, style: RoundedCornerStyle = .continuous) {}; nonisolated public func path(in r: CGRect) -> Path { .init() } }
public extension Shape where Self == Rectangle { static var rect: Rectangle { .init() } }
public extension Shape where Self == Circle { static var circle: Circle { .init() } }
public extension Shape where Self == Capsule { static var capsule: Capsule { .init() } }
public extension Shape where Self == RoundedRectangle { static func rect(cornerRadius: CGFloat, style: RoundedCornerStyle = .continuous) -> RoundedRectangle { .init(cornerRadius: 0) } }
public struct Image: View, Equatable, Sendable { nonisolated public init(systemName: String) {}; nonisolated public init(_ n: String, bundle: Bundle? = nil) {}; nonisolated public init(uiImage: UIImage) {}; nonisolated public init(decorative: CGImage, scale: CGFloat) {}; nonisolated public init(_ c: CGImage, scale: CGFloat, label: Text) {}; public enum Scale: Sendable { case small, medium, large }; public enum Interpolation: Sendable { case none, low, medium, high }; nonisolated public func resizable() -> Image { self }; nonisolated public func interpolation(_ i: Interpolation) -> Image { self }; nonisolated public func renderingMode(_ m: Mode?) -> Image { self }; public enum Mode: Sendable { case template, original }; public var body: Never { fatalError() } }
public extension View { func resizable() -> some View { Prim() }; func scaledToFit() -> some View { Prim() }; func scaledToFill() -> some View { Prim() } }
public struct Label<T: View, I: View>: View { nonisolated public init(@ViewBuilder title: () -> T, @ViewBuilder icon: () -> I) {}; public var body: Never { fatalError() } }
public extension Label where T == Text, I == Image { nonisolated init(_ k: LocalizedStringKey, systemImage: String) { self.init(title: { Text("") }, icon: { Image("") }) }; @_disfavoredOverload nonisolated init<S: StringProtocol>(_ k: S, systemImage: String) { self.init(title: { Text("") }, icon: { Image("") }) } }
public struct Button<L: View>: View { public enum _X {}; nonisolated public init(action: @escaping @MainActor () -> Void, @ViewBuilder label: () -> L) {}; nonisolated public init(role: ButtonRole?, action: @escaping @MainActor () -> Void, @ViewBuilder label: () -> L) {}; public var body: Never { fatalError() } }
public struct ButtonRole: Sendable, Equatable { public static let destructive = Self(), cancel = Self() }
public extension Button where L == Text { nonisolated init(_ k: LocalizedStringKey, action: @escaping @MainActor () -> Void) { self.init(action: action, label: { Text("") }) }; @_disfavoredOverload nonisolated init<S: StringProtocol>(_ k: S, action: @escaping @MainActor () -> Void) { self.init(action: action, label: { Text("") }) }; nonisolated init(_ k: LocalizedStringKey, role: ButtonRole?, action: @escaping @MainActor () -> Void) { self.init(action: action, label: { Text("") }) }; @_disfavoredOverload nonisolated init<S: StringProtocol>(_ k: S, role: ButtonRole?, action: @escaping @MainActor () -> Void) { self.init(action: action, label: { Text("") }) } }
public extension Button where L == Label<Text, Image> { nonisolated init(_ k: LocalizedStringKey, systemImage: String, role: ButtonRole? = nil, action: @escaping @MainActor () -> Void) { self.init(action: action, label: { Label("", systemImage: "") }) }; @_disfavoredOverload nonisolated init<S: StringProtocol>(_ k: S, systemImage: String, role: ButtonRole? = nil, action: @escaping @MainActor () -> Void) { self.init(action: action, label: { Label("", systemImage: "") }) } }
public struct Section<P, C, F>: View { nonisolated init(_ x: Int) {}; public var body: Never { fatalError() } }
public extension Section where P: View, C: View, F: View { nonisolated init(@ViewBuilder content: () -> C, @ViewBuilder header: () -> P, @ViewBuilder footer: () -> F) { self.init(0) } }
public extension Section where P == EmptyView, C: View, F: View { nonisolated init(@ViewBuilder content: () -> C, @ViewBuilder footer: () -> F) { self.init(0) } }
public extension Section where P: View, C: View, F == EmptyView { nonisolated init(@ViewBuilder content: () -> C, @ViewBuilder header: () -> P) { self.init(0) } }
public extension Section where P == EmptyView, C: View, F == EmptyView { nonisolated init(@ViewBuilder content: () -> C) { self.init(0) } }
public extension Section where P == Text, C: View, F == EmptyView { nonisolated init(_ k: LocalizedStringKey, @ViewBuilder content: () -> C) { self.init(0) }; @_disfavoredOverload nonisolated init<S: StringProtocol>(_ k: S, @ViewBuilder content: () -> C) { self.init(0) } }
public struct ForEach<D: RandomAccessCollection, I: Hashable, C>: View { nonisolated init(_ x: Int) {}; public var body: Never { fatalError() } }
public protocol DynamicViewContent: View {}
extension ForEach: DynamicViewContent where C: View {}
public extension DynamicViewContent { func onDelete(perform: ((IndexSet) -> Void)?) -> some DynamicViewContent { self }; func onMove(perform: ((IndexSet, Int) -> Void)?) -> some DynamicViewContent { self } }
public extension ForEach where C: View { nonisolated init(_ d: D, id: KeyPath<D.Element, I>, @ViewBuilder content: @escaping (D.Element) -> C) { self.init(0) } }
public extension ForEach where C: View, D.Element: Identifiable, I == D.Element.ID { nonisolated init(_ d: D, @ViewBuilder content: @escaping (D.Element) -> C) { self.init(0) } }
public extension ForEach where C: View, D == Range<Int>, I == Int { nonisolated init(_ d: Range<Int>, @ViewBuilder content: @escaping (Int) -> C) { self.init(0) } }
public extension ForEach where C: View { nonisolated init<T: MutableCollection & RandomAccessCollection>(_ d: Binding<T>, @ViewBuilder content: @escaping (Binding<T.Element>) -> C) where T.Element: Identifiable, D == [T.Element], I == T.Element.ID { self.init(0) } }
@propertyWrapper @dynamicMemberLookup public struct Binding<V> { public init(get: @escaping @isolated(any) @Sendable () -> V, set: @escaping @isolated(any) @Sendable (V) -> Void) { fatalError() }; public init?(_ b: Binding<V?>) { nil }; public static func constant(_ v: V) -> Binding<V> { fatalError() }; public var wrappedValue: V { get { fatalError() } nonmutating set {} }; public var projectedValue: Binding<V> { self }; public subscript<S>(dynamicMember k: WritableKeyPath<V, S>) -> Binding<S> { fatalError() }; public func animation(_ a: Animation? = nil) -> Self { self } }
@propertyWrapper public struct State<V> { public init(wrappedValue: V) {}; public init(initialValue: V) {}; public var wrappedValue: V { get { fatalError() } nonmutating set {} }; public var projectedValue: Binding<V> { fatalError() } }
public extension State where V: ExpressibleByNilLiteral { init() { self.init(wrappedValue: nil) } }
@dynamicMemberLookup @propertyWrapper public struct Bindable<V: AnyObject & Observable> { public init(wrappedValue: V) {}; public init(_ v: V) {}; public var wrappedValue: V { fatalError() }; public var projectedValue: Bindable<V> { self }; public subscript<S>(dynamicMember k: ReferenceWritableKeyPath<V, S>) -> Binding<S> { fatalError() } }
@propertyWrapper public struct FocusState<V: Hashable> { @propertyWrapper public struct Binding { public init() {}; public var wrappedValue: V { get { fatalError() } nonmutating set {} }; public var projectedValue: Self { self } }; public var wrappedValue: V { get { fatalError() } nonmutating set {} }; public var projectedValue: Binding { fatalError() }; public init() {} }
@propertyWrapper public struct AppStorage<V> { public var wrappedValue: V { get { fatalError() } nonmutating set {} }; public var projectedValue: Binding<V> { fatalError() }; init(_ x: Int) {} }
public extension AppStorage where V == Bool { init(wrappedValue: V, _ k: String, store: UserDefaults? = nil) { self.init(0) } }
public extension AppStorage where V == Int { init(wrappedValue: V, _ k: String, store: UserDefaults? = nil) { self.init(0) } }
public extension AppStorage where V == Double { init(wrappedValue: V, _ k: String, store: UserDefaults? = nil) { self.init(0) } }
public extension AppStorage where V == String { init(wrappedValue: V, _ k: String, store: UserDefaults? = nil) { self.init(0) } }
public extension AppStorage where V: RawRepresentable, V.RawValue == String { init(wrappedValue: V, _ k: String, store: UserDefaults? = nil) { self.init(0) } }
@propertyWrapper public struct Environment<V> { public init(_ k: KeyPath<EnvironmentValues, V>) {}; public init(_ t: V.Type) where V: AnyObject & Observable {}; public var wrappedValue: V { fatalError() } }
@propertyWrapper public struct ScaledMetric<V: BinaryFloatingPoint> { public init(wrappedValue: V, relativeTo: Font.TextStyle) {}; public init(wrappedValue: V) {}; public var wrappedValue: V { fatalError() } }
@propertyWrapper public struct GestureState<V> { public init(wrappedValue: V) {}; public var wrappedValue: V { fatalError() }; public var projectedValue: GestureState<V> { self } }
@propertyWrapper public struct UIApplicationDelegateAdaptor<D: NSObject> { public init(_ t: D.Type = D.self) {}; public var wrappedValue: D { fatalError() } }
public protocol EnvironmentKey { associatedtype Value; static var defaultValue: Value { get } }
public struct EnvironmentValues: Sendable { public subscript<K: EnvironmentKey>(k: K.Type) -> K.Value { get { fatalError() } set {} }; public var dismiss: DismissAction { fatalError() }; public var openURL: OpenURLAction { get { fatalError() } set {} }; public var scenePhase: ScenePhase { get { fatalError() } set {} }; public var isEnabled: Bool { get { true } set {} }; public var colorScheme: ColorScheme { get { fatalError() } set {} }; public var accessibilityReduceMotion: Bool { false }; public var accessibilityReduceTransparency: Bool { false }; public var accessibilityDifferentiateWithoutColor: Bool { false }; public var dynamicTypeSize: DynamicTypeSize { get { fatalError() } set {} }; public var horizontalSizeClass: UserInterfaceSizeClass? { get { nil } set {} }; public var verticalSizeClass: UserInterfaceSizeClass? { get { nil } set {} }; public var locale: Locale { get { fatalError() } set {} }; public var isPresented: Bool { false }; public var displayScale: CGFloat { get { 1 } set {} }; public var layoutDirection: LayoutDirection { get { .leftToRight } set {} } }
public enum LayoutDirection: Sendable { case leftToRight, rightToLeft }
@MainActor public struct DismissAction { public func callAsFunction() {} }
@MainActor public struct OpenURLAction { public func callAsFunction(_ u: URL) {} }
public enum ScenePhase: Comparable, Sendable { case background, inactive, active }
public enum ColorScheme: Sendable { case light, dark }
public enum UserInterfaceSizeClass: Sendable { case compact, regular }
public enum DynamicTypeSize: Comparable, Sendable { case xSmall, small, medium, large, xLarge, xxLarge, xxxLarge, accessibility1, accessibility2, accessibility3, accessibility4, accessibility5; public var isAccessibilitySize: Bool { false } }
public enum Visibility: Sendable { case automatic, visible, hidden }
public enum Edge: Sendable { case top, leading, bottom, trailing; public struct Set: OptionSet, Sendable { public let rawValue: Int; public init(rawValue: Int) { self.rawValue = rawValue }; public static let top = Self(rawValue: 1), leading = Self(rawValue: 2), bottom = Self(rawValue: 4), trailing = Self(rawValue: 8), horizontal = Self(rawValue: 10), vertical = Self(rawValue: 5), all = Self(rawValue: 15) } }
public enum VerticalEdge: Sendable { case top, bottom }
public enum HorizontalEdge: Sendable { case leading, trailing }
public enum Axis: Sendable { case horizontal, vertical; public struct Set: OptionSet, Sendable { public let rawValue: Int; public init(rawValue: Int) { self.rawValue = rawValue }; public static let horizontal = Self(rawValue: 1), vertical = Self(rawValue: 2) } }
public struct EdgeInsets: Sendable, Equatable { public init() {}; public init(top: CGFloat, leading: CGFloat, bottom: CGFloat, trailing: CGFloat) {} }
public struct HorizontalAlignment: Sendable, Equatable { public static let leading = Self(), center = Self(), trailing = Self() }
public struct VerticalAlignment: Sendable, Equatable { public static let top = Self(), center = Self(), bottom = Self(), firstTextBaseline = Self(), lastTextBaseline = Self() }
public struct Alignment: Sendable, Equatable { public static let center = Self(), leading = Self(), trailing = Self(), top = Self(), bottom = Self(), topLeading = Self(), topTrailing = Self(), bottomLeading = Self(), bottomTrailing = Self(), leadingFirstTextBaseline = Self() }
public enum TextAlignment: Sendable { case leading, center, trailing }
public enum ContentMode: Sendable { case fit, fill }
public struct NavigationBarItem { public enum TitleDisplayMode: Sendable { case automatic, inline, large } }
public struct AccessibilityChildBehavior: Sendable { public static let ignore = Self(), combine = Self(), contain = Self() }
public struct AccessibilityTraits: SetAlgebra, Sendable { public init() {}; public static let isHeader = Self(), isButton = Self(), isSelected = Self(), isImage = Self(), updatesFrequently = Self(), isStaticText = Self(); public typealias Element = Self; public typealias ArrayLiteralElement = Self; public func contains(_ m: Self) -> Bool { false }; public func union(_ o: Self) -> Self { self }; public func intersection(_ o: Self) -> Self { self }; public func symmetricDifference(_ o: Self) -> Self { self }; public mutating func insert(_ n: Self) -> (inserted: Bool, memberAfterInsert: Self) { (true, n) }; public mutating func remove(_ n: Self) -> Self? { nil }; public mutating func update(with n: Self) -> Self? { nil }; public mutating func formUnion(_ o: Self) {}; public mutating func formIntersection(_ o: Self) {}; public mutating func formSymmetricDifference(_ o: Self) {} }
public struct TextInputAutocapitalization: Sendable { public static var never: Self { .init() }; public static var words: Self { .init() }; public static var sentences: Self { .init() }; public static var characters: Self { .init() } }
public struct SubmitTriggers: OptionSet, Sendable { public let rawValue: Int; public init(rawValue: Int) { self.rawValue = rawValue }; public static let text = Self(rawValue: 1), search = Self(rawValue: 2) }
public struct SubmitLabel: Sendable { public static var done: Self { .init() }; public static var go: Self { .init() }; public static var send: Self { .init() }; public static var search: Self { .init() }; public static var next: Self { .init() }; public static var `continue`: Self { .init() }; public static var `return`: Self { .init() }; public static var join: Self { .init() }; public static var route: Self { .init() } }
public struct ScrollDismissesKeyboardMode: Sendable { public static var interactively: Self { .init() }; public static var immediately: Self { .init() }; public static var never: Self { .init() } }
public protocol TextSelectability {}; public struct EnabledTextSelectability: TextSelectability {}; public extension TextSelectability where Self == EnabledTextSelectability { static var enabled: Self { .init() } }
public struct SafeAreaRegions: OptionSet, Sendable { public let rawValue: Int; public init(rawValue: Int) { self.rawValue = rawValue }; public static let all = Self(rawValue: 3), container = Self(rawValue: 1), keyboard = Self(rawValue: 2) }
public struct ToolbarPlacement: Sendable { public static var navigationBar: Self { .init() }; public static var tabBar: Self { .init() } }
public struct ToolbarItemPlacement: Sendable { public static let automatic = Self(), topBarTrailing = Self(), topBarLeading = Self(), confirmationAction = Self(), cancellationAction = Self(), primaryAction = Self(), principal = Self(), bottomBar = Self(), keyboard = Self(), destructiveAction = Self(), navigationBarTrailing = Self(), navigationBarLeading = Self() }
@MainActor @preconcurrency public protocol ToolbarContent {}
public struct ToolbarItem<C: View>: ToolbarContent { nonisolated public init(placement: ToolbarItemPlacement = .automatic, @ViewBuilder content: () -> C) {} }
public struct ToolbarItemGroup<C: View>: ToolbarContent { nonisolated public init(placement: ToolbarItemPlacement = .automatic, @ViewBuilder content: () -> C) {} }
public struct _TB: ToolbarContent {}
@resultBuilder public struct ToolbarContentBuilder { public static func buildExpression<C: ToolbarContent>(_ c: C) -> C { c }; public static func buildBlock<each C: ToolbarContent>(_ c: repeat each C) -> _TB { .init() }; public static func buildIf<C: ToolbarContent>(_ c: C?) -> _TB { .init() }; public static func buildEither<C: ToolbarContent>(first: C) -> _TB { .init() }; public static func buildEither<C: ToolbarContent>(second: C) -> _TB { .init() } }
public struct Animation: Sendable, Equatable { public static let `default` = Self(), linear = Self(), easeInOut = Self(), easeOut = Self(), easeIn = Self(), spring = Self(), bouncy = Self(), snappy = Self(), smooth = Self(); public static func linear(duration: Double) -> Self { .init() }; public static func easeInOut(duration: Double) -> Self { .init() }; public static func easeOut(duration: Double) -> Self { .init() }; public static func easeIn(duration: Double) -> Self { .init() }; public static func spring(response: Double = 0.5, dampingFraction: Double = 0.8, blendDuration: Double = 0) -> Self { .init() }; public static func snappy(duration: Double) -> Self { .init() }; public static func smooth(duration: Double) -> Self { .init() }; public func repeatForever(autoreverses: Bool = true) -> Self { self }; public func delay(_ d: Double) -> Self { self } }
public func withAnimation<R>(_ a: Animation? = .default, _ b: () throws -> R) rethrows -> R { try b() }
public struct AnyTransition { public static let opacity = Self(); public static func move(edge: Edge) -> Self { .init() }; public func combined(with: Self) -> Self { self } }
public struct Angle: Sendable, Equatable { public static func degrees(_ d: Double) -> Self { .init() }; public static func radians(_ d: Double) -> Self { .init() }; public init(degrees: Double) {}; public init(radians: Double) {}; init() {} }
public enum ControlSize: Sendable { case mini, small, regular, large }
public enum Prominence: Sendable { case standard, increased }
public struct RedactionReasons: OptionSet, Sendable { public let rawValue: Int; public init(rawValue: Int) { self.rawValue = rawValue }; public static let placeholder = Self(rawValue: 1) }
public struct SymbolRenderingMode: Sendable { public static let hierarchical = Self(), monochrome = Self() }
public struct SensoryFeedback: Sendable, Equatable { public static let selection = Self(), success = Self(), impact = Self() }
public struct PresentationDetent: Hashable, Sendable { public static let medium = Self(), large = Self() }
@MainActor public protocol ViewModifier { associatedtype Body: View; typealias Content = Prim; @ViewBuilder func body(content: Content) -> Body }
@MainActor public protocol ButtonStyle { associatedtype Body: View; typealias Configuration = ButtonStyleConfiguration; @ViewBuilder func makeBody(configuration: Configuration) -> Body }
public struct ButtonStyleConfiguration { public let label: Prim; public let isPressed: Bool; public let role: ButtonRole? }
@MainActor public protocol PrimitiveButtonStyle {}
public struct PlainButtonStyle: PrimitiveButtonStyle { nonisolated public init() {} }; public struct BorderedButtonStyle: PrimitiveButtonStyle { nonisolated public init() {} }; public struct BorderedProminentButtonStyle: PrimitiveButtonStyle { nonisolated public init() {} }; public struct BorderlessButtonStyle: PrimitiveButtonStyle { nonisolated public init() {} }
public extension PrimitiveButtonStyle where Self == PlainButtonStyle { static var plain: Self { .init() } }
public extension PrimitiveButtonStyle where Self == BorderedButtonStyle { static var bordered: Self { .init() } }
public extension PrimitiveButtonStyle where Self == BorderedProminentButtonStyle { static var borderedProminent: Self { .init() } }
public extension PrimitiveButtonStyle where Self == BorderlessButtonStyle { static var borderless: Self { .init() } }
public protocol PickerStyle {}; public struct SegmentedPickerStyle: PickerStyle {}; public struct MenuPickerStyle: PickerStyle {}; public struct InlinePickerStyle: PickerStyle {}; public struct WheelPickerStyle: PickerStyle {}; public struct NavigationLinkPickerStyle: PickerStyle {}
public extension PickerStyle where Self == SegmentedPickerStyle { static var segmented: Self { .init() } }
public extension PickerStyle where Self == MenuPickerStyle { static var menu: Self { .init() } }
public extension PickerStyle where Self == InlinePickerStyle { static var inline: Self { .init() } }
public extension PickerStyle where Self == WheelPickerStyle { static var wheel: Self { .init() } }
public extension PickerStyle where Self == NavigationLinkPickerStyle { static var navigationLink: Self { .init() } }
public protocol LabelStyle {}; public struct TitleOnly: LabelStyle {}; public struct IconOnly: LabelStyle {}; public struct TitleAndIcon: LabelStyle {}
public extension LabelStyle where Self == TitleOnly { static var titleOnly: Self { .init() } }
public extension LabelStyle where Self == IconOnly { static var iconOnly: Self { .init() } }
public extension LabelStyle where Self == TitleAndIcon { static var titleAndIcon: Self { .init() } }
public protocol ListStyle {}; public struct PlainL: ListStyle {}; public struct Inset: ListStyle {}
public extension ListStyle where Self == PlainL { static var plain: Self { .init() } }
public extension ListStyle where Self == Inset { static var insetGrouped: Self { .init() } }
public protocol TabViewStyle {}; public protocol ToggleStyle {}
@MainActor public protocol Gesture { associatedtype Value }
@MainActor public struct DragGesture: Gesture { public struct Value: Equatable, Sendable { public var translation: CGSize; public var location: CGPoint; public var startLocation: CGPoint; public var predictedEndTranslation: CGSize }; nonisolated public init(minimumDistance: CGFloat = 10) {} }
@MainActor public struct _G<V>: Gesture { public typealias Value = V; nonisolated init() {} }
public extension Gesture { func onChanged(_ a: @escaping (Value) -> Void) -> _G<Value> { .init() }; func onEnded(_ a: @escaping (Value) -> Void) -> _G<Value> { .init() } }
@MainActor public protocol UIViewRepresentable: View where Body == Never { associatedtype UIViewType: UIView; associatedtype Coordinator = Void; typealias Context = UIViewRepresentableContext<Self>; func makeUIView(context: Context) -> UIViewType; func updateUIView(_ v: UIViewType, context: Context); func makeCoordinator() -> Coordinator }
public extension UIViewRepresentable { var body: Never { fatalError() } }
public extension UIViewRepresentable where Coordinator == Void { func makeCoordinator() {} }
@MainActor public struct UIViewRepresentableContext<R: UIViewRepresentable> { public var coordinator: R.Coordinator { fatalError() } }
@MainActor public protocol UIViewControllerRepresentable: View where Body == Never { associatedtype UIViewControllerType: UIViewController; associatedtype Coordinator = Void; typealias Context = UIViewControllerRepresentableContext<Self>; func makeUIViewController(context: Context) -> UIViewControllerType; func updateUIViewController(_ v: UIViewControllerType, context: Context); func makeCoordinator() -> Coordinator }
public extension UIViewControllerRepresentable { var body: Never { fatalError() } }
public extension UIViewControllerRepresentable where Coordinator == Void { func makeCoordinator() {} }
@MainActor public struct UIViewControllerRepresentableContext<R: UIViewControllerRepresentable> { public var coordinator: R.Coordinator { fatalError() } }
@MainActor public protocol Scene { associatedtype Body: Scene; var body: Body { get } }
extension Never: Scene {}
public struct WindowGroup<C: View>: Scene { nonisolated public init(@ViewBuilder content: () -> C) {}; public var body: Never { fatalError() } }
@MainActor public protocol App { associatedtype Body: Scene; var body: Body { get }; init() }
public extension App { static func main() {} }
@MainActor public struct GeometryProxy { public var size: CGSize { fatalError() }; public var safeAreaInsets: EdgeInsets { fatalError() } }
public struct GridItem: Sendable { public enum Size: Sendable { case flexible(minimum: CGFloat = 10, maximum: CGFloat = 1), adaptive(minimum: CGFloat, maximum: CGFloat = 1), fixed(CGFloat) }; public init(_ s: Size = .flexible(), spacing: CGFloat? = nil, alignment: Alignment? = nil) {} }
public struct TimelineViewDefaultContext { public let date: Date }
public protocol TimelineSchedule {}; public struct PeriodicSchedule: TimelineSchedule {}; public struct AnimSchedule: TimelineSchedule {}
public extension TimelineSchedule where Self == PeriodicSchedule { static func periodic(from: Date, by: Double) -> Self { .init() } }
public extension TimelineSchedule where Self == AnimSchedule { static var animation: Self { .init() }; static func animation(minimumInterval: Double? = nil, paused: Bool = false) -> Self { .init() } }
public struct NavigationPath { public init() {}; public mutating func append<V: Hashable>(_ v: V) {}; public mutating func removeLast(_ n: Int = 1) {}; public var isEmpty: Bool { true }; public var count: Int { 0 } }
@MainActor public struct ScrollViewProxy { public func scrollTo<I: Hashable>(_ i: I, anchor: UnitPoint? = nil) {} }
public struct GraphicsContext { public enum Shading { case color(Color) }; public func fill(_ p: Path, with: Shading) {}; public func stroke(_ p: Path, with: Shading, lineWidth: CGFloat = 1) {}; public func stroke(_ p: Path, with: Shading, style: StrokeStyle) {}; public func draw(_ i: Image, in: CGRect) {}; public func draw(_ t: Text, at: CGPoint, anchor: UnitPoint = .center) {} }
@MainActor @preconcurrency public struct VStack<C: View>: View { nonisolated public init(alignment: HorizontalAlignment = .center, spacing: CGFloat? = nil, @ViewBuilder content: () -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct LazyVStack<C: View>: View { nonisolated public init(alignment: HorizontalAlignment = .center, spacing: CGFloat? = nil, @ViewBuilder content: () -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct HStack<C: View>: View { nonisolated public init(alignment: VerticalAlignment = .center, spacing: CGFloat? = nil, @ViewBuilder content: () -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct ZStack<C: View>: View { nonisolated public init(alignment: Alignment = .center, @ViewBuilder content: () -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct Group<C: View>: View { nonisolated public init(@ViewBuilder content: () -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct Form<C: View>: View { nonisolated public init(@ViewBuilder content: () -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct ScrollView<C: View>: View { nonisolated public init(_ a: Axis.Set = .vertical, showsIndicators: Bool = true, @ViewBuilder content: () -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct ViewThatFits<C: View>: View { nonisolated public init(in: Axis.Set = .vertical, @ViewBuilder content: () -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct LazyVGrid<C: View>: View { nonisolated public init(columns: [GridItem], alignment: HorizontalAlignment = .center, spacing: CGFloat? = nil, @ViewBuilder content: () -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct GeometryReader<C: View>: View { nonisolated public init(@ViewBuilder content: @escaping (GeometryProxy) -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct ScrollViewReader<C: View>: View { nonisolated public init(@ViewBuilder content: @escaping (ScrollViewProxy) -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct TimelineView<S: TimelineSchedule, C: View>: View { nonisolated public init(_ s: S, @ViewBuilder content: @escaping (TimelineViewDefaultContext) -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct Canvas: View { nonisolated public init(opaque: Bool = false, renderer: @escaping (inout GraphicsContext, CGSize) -> Void) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct Spacer: View { nonisolated public init(minLength: CGFloat? = nil) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct Divider: View { nonisolated public init() {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct NavigationStack<C: View>: View { nonisolated public init(@ViewBuilder root: () -> C) {}; nonisolated public init(path: Binding<NavigationPath>, @ViewBuilder root: () -> C) {}; nonisolated public init<E: Hashable>(path: Binding<[E]>, @ViewBuilder root: () -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct List<C: View>: View { nonisolated public init(@ViewBuilder content: () -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct TabView<S: Hashable, C: View>: View { nonisolated public init(selection: Binding<S>, @ViewBuilder content: () -> C) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct TextEditor: View { nonisolated public init(text: Binding<String>) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct SecureField: View { nonisolated public init(_ k: LocalizedStringKey, text: Binding<String>, prompt: Text? = nil) {}; @_disfavoredOverload nonisolated public init<S: StringProtocol>(_ k: S, text: Binding<String>, prompt: Text? = nil) {}; public var body: Never { fatalError() } }
@MainActor @preconcurrency public struct TextField: View { nonisolated public init(_ k: LocalizedStringKey, text: Binding<String>, axis: Axis = .horizontal) {}; nonisolated public init(_ k: LocalizedStringKey, text: Binding<String>, prompt: Text?, axis: Axis = .horizontal) {}; @_disfavoredOverload nonisolated public init<S: StringProtocol>(_ k: S, text: Binding<String>, prompt: Text? = nil, axis: Axis = .horizontal) {}; nonisolated public init<F: ParseableFormatStyle>(_ k: LocalizedStringKey, value: Binding<F.FormatInput>, format: F, prompt: Text? = nil) where F.FormatOutput == String {}; public var body: Never { fatalError() } }
public struct Toggle<L: View>: View { nonisolated init(_ x: Int) {}; nonisolated public init(isOn: Binding<Bool>, @ViewBuilder label: () -> L) {}; public var body: Never { fatalError() } }
public extension Toggle where L == Text { nonisolated init(_ k: LocalizedStringKey, isOn: Binding<Bool>) { self.init(0) }; @_disfavoredOverload nonisolated init<S: StringProtocol>(_ k: S, isOn: Binding<Bool>) { self.init(0) } }
public struct Picker<L: View, V: Hashable, C: View>: View { nonisolated init(_ x: Int) {}; nonisolated public init(selection: Binding<V>, @ViewBuilder content: () -> C, @ViewBuilder label: () -> L) {}; public var body: Never { fatalError() } }
public extension Picker where L == Text { nonisolated init(_ k: LocalizedStringKey, selection: Binding<V>, @ViewBuilder content: () -> C) { self.init(0) }; @_disfavoredOverload nonisolated init<S: StringProtocol>(_ k: S, selection: Binding<V>, @ViewBuilder content: () -> C) { self.init(0) } }
public struct LabeledContent<L: View, C: View>: View { nonisolated init(_ x: Int) {}; nonisolated public init(@ViewBuilder content: () -> C, @ViewBuilder label: () -> L) {}; public var body: Never { fatalError() } }
public extension LabeledContent where L == Text { nonisolated init(_ k: LocalizedStringKey, @ViewBuilder content: () -> C) { self.init(0) }; @_disfavoredOverload nonisolated init<S: StringProtocol>(_ k: S, @ViewBuilder content: () -> C) { self.init(0) } }
public extension LabeledContent where L == Text, C == Text { nonisolated init<V: StringProtocol>(_ k: LocalizedStringKey, value: V) { self.init(0) }; @_disfavoredOverload nonisolated init<S: StringProtocol, V: StringProtocol>(_ k: S, value: V) { self.init(0) } }
public struct NavigationLink<L: View, D: View>: View { nonisolated init(_ x: Int) {}; nonisolated public init(@ViewBuilder destination: () -> D, @ViewBuilder label: () -> L) {}; public var body: Never { fatalError() } }
public extension NavigationLink where L == Text { nonisolated init(_ k: LocalizedStringKey, @ViewBuilder destination: () -> D) { self.init(0) }; @_disfavoredOverload nonisolated init<S: StringProtocol>(_ k: S, @ViewBuilder destination: () -> D) { self.init(0) } }
public extension NavigationLink where D == Never { nonisolated init<P: Hashable>(value: P?, @ViewBuilder label: () -> L) { self.init(0) } }
public extension NavigationLink { nonisolated init(destination: D, @ViewBuilder label: () -> L) { self.init(0) } }
public struct Link<L: View>: View { nonisolated public init(destination: URL, @ViewBuilder label: () -> L) {}; public var body: Never { fatalError() } }
public extension Link where L == Text { nonisolated init(_ k: LocalizedStringKey, destination: URL) { self.init(destination: destination, label: { Text("") }) }; @_disfavoredOverload nonisolated init<S: StringProtocol>(_ k: S, destination: URL) { self.init(destination: destination, label: { Text("") }) } }
public struct Menu<L: View, C: View>: View { nonisolated init(_ x: Int) {}; nonisolated public init(@ViewBuilder content: () -> C, @ViewBuilder label: () -> L) {}; public var body: Never { fatalError() } }
public extension Menu where L == Text { nonisolated init(_ k: LocalizedStringKey, @ViewBuilder content: () -> C) { self.init(0) } }
public struct DisclosureGroup<L: View, C: View>: View { nonisolated init(_ x: Int) {}; nonisolated public init(@ViewBuilder content: @escaping () -> C, @ViewBuilder label: () -> L) {}; nonisolated public init(isExpanded: Binding<Bool>, @ViewBuilder content: @escaping () -> C, @ViewBuilder label: () -> L) {}; public var body: Never { fatalError() } }
public extension DisclosureGroup where L == Text { nonisolated init(_ k: LocalizedStringKey, @ViewBuilder content: @escaping () -> C) { self.init(0) }; nonisolated init(_ k: LocalizedStringKey, isExpanded: Binding<Bool>, @ViewBuilder content: @escaping () -> C) { self.init(0) } }
public struct ProgressView<L: View>: View { nonisolated init(_ x: Int) {}; public var body: Never { fatalError() } }
public extension ProgressView where L == EmptyView { nonisolated init() { self.init(0) }; nonisolated init<V: BinaryFloatingPoint>(value: V?, total: V = 1) { self.init(0) } }
public extension ProgressView where L == Text { nonisolated init(_ k: LocalizedStringKey) { self.init(0) }; @_disfavoredOverload nonisolated init<S: StringProtocol>(_ k: S) { self.init(0) }; nonisolated init<V: BinaryFloatingPoint>(_ k: LocalizedStringKey, value: V?, total: V = 1) { self.init(0) }; @_disfavoredOverload nonisolated init<S: StringProtocol, V: BinaryFloatingPoint>(_ k: S, value: V?, total: V = 1) { self.init(0) } }
public struct ContentUnavailableView<L: View, D: View, A: View>: View { nonisolated init(_ x: Int) {}; nonisolated public init(@ViewBuilder label: () -> L, @ViewBuilder description: () -> D = { EmptyView() }, @ViewBuilder actions: () -> A = { EmptyView() }) {}; public var body: Never { fatalError() } }
public extension ContentUnavailableView where L == Label<Text, Image>, D == Text?, A == EmptyView { nonisolated init(_ k: LocalizedStringKey, systemImage: String, description: Text? = nil) { self.init(0) }; @_disfavoredOverload nonisolated init<S: StringProtocol>(_ k: S, systemImage: String, description: Text? = nil) { self.init(0) } }
public struct ShareLink<L: View>: View { nonisolated public init<T>(item: T, subject: Text? = nil, message: Text? = nil, @ViewBuilder label: () -> L) {}; public var body: Never { fatalError() } }
public extension ShareLink where L == Label<Text, Image> { nonisolated init<T>(_ k: LocalizedStringKey, item: T) { self.init(item: item, label: { Label("", systemImage: "") }) }; nonisolated init<T>(item: T) { self.init(item: item, label: { Label("", systemImage: "") }) } }
public struct Slider<L: View>: View { nonisolated public init<V: BinaryFloatingPoint>(value: Binding<V>, in: ClosedRange<V> = 0...1, step: V.Stride = 1, onEditingChanged: @escaping (Bool) -> Void = { _ in }) where V.Stride: BinaryFloatingPoint, L == EmptyView {}; nonisolated public init<V: BinaryFloatingPoint>(value: Binding<V>, in: ClosedRange<V> = 0...1, step: V.Stride = 1, @ViewBuilder label: () -> L, onEditingChanged: @escaping (Bool) -> Void = { _ in }) where V.Stride: BinaryFloatingPoint {}; public var body: Never { fatalError() } }
public struct Stepper<L: View>: View { nonisolated public init<V: Strideable>(value: Binding<V>, in: ClosedRange<V>, step: V.Stride = 1, @ViewBuilder label: () -> L) {}; public var body: Never { fatalError() } }
public extension Stepper where L == Text { nonisolated init<V: Strideable>(_ k: LocalizedStringKey, value: Binding<V>, in r: ClosedRange<V>, step: V.Stride = 1) { self.init(value: value, in: r, step: step, label: { Text("") }) }; @_disfavoredOverload nonisolated init<S: StringProtocol, V: Strideable>(_ k: S, value: Binding<V>, in r: ClosedRange<V>, step: V.Stride = 1) { self.init(value: value, in: r, step: step, label: { Text("") }) } }
public extension View {
  nonisolated func font(_ f: Font?) -> some View { Prim() }
  nonisolated func bold(_ b: Bool = true) -> some View { Prim() }
  nonisolated func italic() -> some View { Prim() }
  nonisolated func monospacedDigit() -> some View { Prim() }
  nonisolated func fontWeight(_ w: Font.Weight?) -> some View { Prim() }
  nonisolated func padding(_ e: Edge.Set = .all, _ l: CGFloat? = nil) -> some View { Prim() }
  nonisolated func padding(_ l: CGFloat) -> some View { Prim() }
  nonisolated func padding(_ i: EdgeInsets) -> some View { Prim() }
  nonisolated func disabled(_ b: Bool) -> some View { Prim() }
  nonisolated func frame(width: CGFloat? = nil, height: CGFloat? = nil, alignment: Alignment = .center) -> some View { Prim() }
  nonisolated func frame(minWidth: CGFloat? = nil, idealWidth: CGFloat? = nil, maxWidth: CGFloat? = nil, minHeight: CGFloat? = nil, idealHeight: CGFloat? = nil, maxHeight: CGFloat? = nil, alignment: Alignment = .center) -> some View { Prim() }
  nonisolated func buttonStyle<S: ButtonStyle>(_ s: S) -> some View { Prim() }
  nonisolated func buttonStyle<S: PrimitiveButtonStyle>(_ s: S) -> some View { Prim() }
  nonisolated func navigationTitle(_ t: LocalizedStringKey) -> some View { Prim() }
  nonisolated func navigationTitle(_ t: Text) -> some View { Prim() }
  @_disfavoredOverload nonisolated func navigationTitle<S: StringProtocol>(_ t: S) -> some View { Prim() }
  nonisolated func foregroundStyle<S: ShapeStyle>(_ s: S) -> some View { Prim() }
  nonisolated func foregroundColor(_ c: Color?) -> some View { Prim() }
  nonisolated func background<S: ShapeStyle>(_ s: S, ignoresSafeAreaEdges: Edge.Set = .all) -> some View { Prim() }
  nonisolated func background<S: ShapeStyle, T: Shape>(_ s: S, in t: T) -> some View { Prim() }
  nonisolated func background<V: View>(alignment: Alignment = .center, @ViewBuilder content: () -> V) -> some View { Prim() }
  nonisolated func background<V: View>(_ v: V, alignment: Alignment = .center) -> some View { Prim() }
  nonisolated func overlay<V: View>(alignment: Alignment = .center, @ViewBuilder content: () -> V) -> some View { Prim() }
  nonisolated func overlay<V: View>(_ v: V, alignment: Alignment = .center) -> some View { Prim() }
  nonisolated func onChange<T: Equatable>(of v: T, initial: Bool = false, _ a: @escaping (T, T) -> Void) -> some View { Prim() }
  nonisolated func onChange<T: Equatable>(of v: T, initial: Bool = false, _ a: @escaping () -> Void) -> some View { Prim() }
  nonisolated func task(priority: TaskPriority = .medium, @_inheritActorContext _ a: @escaping @Sendable () async -> Void) -> some View { Prim() }
  nonisolated func task<T: Equatable>(id: T, priority: TaskPriority = .medium, @_inheritActorContext _ a: @escaping @Sendable () async -> Void) -> some View { Prim() }
  nonisolated func navigationBarTitleDisplayMode(_ m: NavigationBarItem.TitleDisplayMode) -> some View { Prim() }
  nonisolated func fixedSize() -> some View { Prim() }
  nonisolated func fixedSize(horizontal: Bool, vertical: Bool) -> some View { Prim() }
  nonisolated func accessibilityHidden(_ b: Bool) -> some View { Prim() }
  nonisolated func accessibilityLabel(_ t: Text) -> some View { Prim() }
  nonisolated func accessibilityLabel(_ t: LocalizedStringKey) -> some View { Prim() }
  @_disfavoredOverload nonisolated func accessibilityLabel<S: StringProtocol>(_ t: S) -> some View { Prim() }
  nonisolated func accessibilityValue(_ t: Text) -> some View { Prim() }
  nonisolated func accessibilityValue(_ t: LocalizedStringKey) -> some View { Prim() }
  @_disfavoredOverload nonisolated func accessibilityValue<S: StringProtocol>(_ t: S) -> some View { Prim() }
  nonisolated func accessibilityHint(_ t: LocalizedStringKey) -> some View { Prim() }
  @_disfavoredOverload nonisolated func accessibilityHint<S: StringProtocol>(_ t: S) -> some View { Prim() }
  nonisolated func accessibilityElement(children: AccessibilityChildBehavior = .ignore) -> some View { Prim() }
  nonisolated func accessibilityAddTraits(_ t: AccessibilityTraits) -> some View { Prim() }
  nonisolated func accessibilitySortPriority(_ d: Double) -> some View { Prim() }
  nonisolated func textInputAutocapitalization(_ t: TextInputAutocapitalization?) -> some View { Prim() }
  nonisolated func toolbar<C: ToolbarContent>(@ToolbarContentBuilder content: () -> C) -> some View { Prim() }
  nonisolated func toolbar<C: View>(@ViewBuilder content: () -> C) -> some View { Prim() }
  nonisolated func onAppear(perform a: (() -> Void)? = nil) -> some View { Prim() }
  nonisolated func onDisappear(perform a: (() -> Void)? = nil) -> some View { Prim() }
  nonisolated func confirmationDialog<A: View, M: View>(_ t: LocalizedStringKey, isPresented: Binding<Bool>, titleVisibility: Visibility = .automatic, @ViewBuilder actions: () -> A, @ViewBuilder message: () -> M) -> some View { Prim() }
  nonisolated func confirmationDialog<A: View>(_ t: LocalizedStringKey, isPresented: Binding<Bool>, titleVisibility: Visibility = .automatic, @ViewBuilder actions: () -> A) -> some View { Prim() }
  @_disfavoredOverload nonisolated func confirmationDialog<S: StringProtocol, A: View, M: View>(_ t: S, isPresented: Binding<Bool>, titleVisibility: Visibility = .automatic, @ViewBuilder actions: () -> A, @ViewBuilder message: () -> M) -> some View { Prim() }
  @_disfavoredOverload nonisolated func confirmationDialog<S: StringProtocol, A: View>(_ t: S, isPresented: Binding<Bool>, titleVisibility: Visibility = .automatic, @ViewBuilder actions: () -> A) -> some View { Prim() }
  nonisolated func confirmationDialog<A: View, M: View, T>(_ t: LocalizedStringKey, isPresented: Binding<Bool>, titleVisibility: Visibility = .automatic, presenting: T?, @ViewBuilder actions: (T) -> A, @ViewBuilder message: (T) -> M) -> some View { Prim() }
  nonisolated func alert<A: View>(_ t: LocalizedStringKey, isPresented: Binding<Bool>, @ViewBuilder actions: () -> A) -> some View { Prim() }
  nonisolated func alert<A: View, M: View>(_ t: LocalizedStringKey, isPresented: Binding<Bool>, @ViewBuilder actions: () -> A, @ViewBuilder message: () -> M) -> some View { Prim() }
  @_disfavoredOverload nonisolated func alert<S: StringProtocol, A: View, M: View>(_ t: S, isPresented: Binding<Bool>, @ViewBuilder actions: () -> A, @ViewBuilder message: () -> M) -> some View { Prim() }
  nonisolated func autocorrectionDisabled(_ b: Bool = true) -> some View { Prim() }
  nonisolated func sheet<C: View>(isPresented: Binding<Bool>, onDismiss: (() -> Void)? = nil, @ViewBuilder content: @escaping () -> C) -> some View { Prim() }
  nonisolated func sheet<I: Identifiable, C: View>(item: Binding<I?>, onDismiss: (() -> Void)? = nil, @ViewBuilder content: @escaping (I) -> C) -> some View { Prim() }
  nonisolated func pickerStyle<S: PickerStyle>(_ s: S) -> some View { Prim() }
  nonisolated func onSubmit(of: SubmitTriggers = .text, _ a: @escaping () -> Void) -> some View { Prim() }
  nonisolated func submitLabel(_ l: SubmitLabel) -> some View { Prim() }
  nonisolated func refreshable(@_inheritActorContext action: @escaping @Sendable () async -> Void) -> some View { Prim() }
  nonisolated func contentShape<S: Shape>(_ s: S, eoFill: Bool = false) -> some View { Prim() }
  nonisolated func tag<V: Hashable>(_ v: V) -> some View { Prim() }
  nonisolated func tabItem<V: View>(@ViewBuilder _ l: () -> V) -> some View { Prim() }
  nonisolated func opacity(_ d: Double) -> some View { Prim() }
  nonisolated func lineLimit(_ n: Int?) -> some View { Prim() }
  nonisolated func lineLimit(_ r: ClosedRange<Int>) -> some View { Prim() }
  nonisolated func lineLimit(_ r: PartialRangeFrom<Int>) -> some View { Prim() }
  nonisolated func lineLimit(_ r: PartialRangeThrough<Int>) -> some View { Prim() }
  nonisolated func lineLimit(_ n: Int, reservesSpace: Bool) -> some View { Prim() }
  nonisolated func environment<V>(_ k: WritableKeyPath<EnvironmentValues, V>, _ v: V) -> some View { Prim() }
  nonisolated func environment<T: AnyObject & Observable>(_ o: T?) -> some View { Prim() }
  nonisolated func tint(_ c: Color?) -> some View { Prim() }
  nonisolated func tint<S: ShapeStyle>(_ s: S) -> some View { Prim() }
  nonisolated func safeAreaInset<V: View>(edge: VerticalEdge, alignment: HorizontalAlignment = .center, spacing: CGFloat? = nil, @ViewBuilder content: () -> V) -> some View { Prim() }
  nonisolated func navigationDestination<D: Hashable, C: View>(for d: D.Type, @ViewBuilder destination: @escaping (D) -> C) -> some View { Prim() }
  nonisolated func navigationDestination<V: View>(isPresented: Binding<Bool>, @ViewBuilder destination: () -> V) -> some View { Prim() }
  nonisolated func navigationDestination<D: Hashable, C: View>(item: Binding<D?>, @ViewBuilder destination: @escaping (D) -> C) -> some View { Prim() }
  nonisolated func interactiveDismissDisabled(_ b: Bool = true) -> some View { Prim() }
  nonisolated func focused(_ b: FocusState<Bool>.Binding) -> some View { Prim() }
  nonisolated func focused<V: Hashable>(_ b: FocusState<V>.Binding, equals: V) -> some View { Prim() }
  nonisolated func shadow(color: Color = .black, radius: CGFloat, x: CGFloat = 0, y: CGFloat = 0) -> some View { Prim() }
  nonisolated func preferredColorScheme(_ c: ColorScheme?) -> some View { Prim() }
  nonisolated func navigationBarBackButtonHidden(_ b: Bool = true) -> some View { Prim() }
  nonisolated func multilineTextAlignment(_ a: TextAlignment) -> some View { Prim() }
  nonisolated func minimumScaleFactor(_ f: CGFloat) -> some View { Prim() }
  nonisolated func fileImporter(isPresented: Binding<Bool>, allowedContentTypes: [UTType], onCompletion: @escaping (Result<URL, any Error>) -> Void) -> some View { Prim() }
  nonisolated func animation<V: Equatable>(_ a: Animation?, value: V) -> some View { Prim() }
  nonisolated func animation(_ a: Animation?) -> some View { Prim() }
  nonisolated func scrollDismissesKeyboard(_ m: ScrollDismissesKeyboardMode) -> some View { Prim() }
  nonisolated func lineSpacing(_ f: CGFloat) -> some View { Prim() }
  nonisolated func labelsHidden() -> some View { Prim() }
  nonisolated func keyboardType(_ k: UIKeyboardType) -> some View { Prim() }
  nonisolated func id<I: Hashable>(_ i: I) -> some View { Prim() }
  nonisolated func textSelection<S: TextSelectability>(_ s: S) -> some View { Prim() }
  nonisolated func textContentType(_ t: UITextContentType?) -> some View { Prim() }
  nonisolated func scrollContentBackground(_ v: Visibility) -> some View { Prim() }
  nonisolated func scaleEffect(_ s: CGFloat) -> some View { Prim() }
  nonisolated func scaleEffect(x: CGFloat = 1, y: CGFloat = 1, anchor: UnitPoint = .center) -> some View { Prim() }
  nonisolated func scaleEffect(_ s: CGFloat, anchor: UnitPoint) -> some View { Prim() }
  nonisolated func onOpenURL(perform a: @escaping (URL) -> Void) -> some View { Prim() }
  nonisolated func offset(x: CGFloat = 0, y: CGFloat = 0) -> some View { Prim() }
  nonisolated func listRowBackground<V: View>(_ v: V?) -> some View { Prim() }
  nonisolated func listRowInsets(_ e: EdgeInsets?) -> some View { Prim() }
  nonisolated func listRowSeparator(_ v: Visibility) -> some View { Prim() }
  nonisolated func labelStyle<S: LabelStyle>(_ s: S) -> some View { Prim() }
  nonisolated func ignoresSafeArea(_ r: SafeAreaRegions = .all, edges: Edge.Set = .all) -> some View { Prim() }
  nonisolated func contextMenu<V: View>(@ViewBuilder menuItems: () -> V) -> some View { Prim() }
  nonisolated func aspectRatio(_ r: CGFloat? = nil, contentMode: ContentMode) -> some View { Prim() }
  nonisolated func allowsHitTesting(_ b: Bool) -> some View { Prim() }
  nonisolated func clipShape<S: Shape>(_ s: S) -> some View { Prim() }
  nonisolated func clipped() -> some View { Prim() }
  nonisolated func monospaced(_ b: Bool = true) -> some View { Prim() }
  nonisolated func tracking(_ f: CGFloat) -> some View { Prim() }
  nonisolated func kerning(_ f: CGFloat) -> some View { Prim() }
  nonisolated func textCase(_ c: Text.Case?) -> some View { Prim() }
  nonisolated func layoutPriority(_ d: Double) -> some View { Prim() }
  nonisolated func toolbarBackground(_ v: Visibility, for: ToolbarPlacement...) -> some View { Prim() }
  nonisolated func toolbarBackground<S: ShapeStyle>(_ s: S, for: ToolbarPlacement...) -> some View { Prim() }
  nonisolated func toolbarColorScheme(_ c: ColorScheme?, for: ToolbarPlacement...) -> some View { Prim() }
  nonisolated func toolbar(_ v: Visibility, for: ToolbarPlacement...) -> some View { Prim() }
  nonisolated func gesture<G: Gesture>(_ g: G) -> some View { Prim() }
  nonisolated func simultaneousGesture<G: Gesture>(_ g: G) -> some View { Prim() }
  nonisolated func modifier<M: ViewModifier>(_ m: M) -> some View { Prim() }
  nonisolated func dynamicTypeSize(_ r: PartialRangeThrough<DynamicTypeSize>) -> some View { Prim() }
  nonisolated func dynamicTypeSize(_ r: ClosedRange<DynamicTypeSize>) -> some View { Prim() }
  nonisolated func transition(_ t: AnyTransition) -> some View { Prim() }
  nonisolated func rotationEffect(_ a: Angle) -> some View { Prim() }
  nonisolated func zIndex(_ d: Double) -> some View { Prim() }
  nonisolated func controlSize(_ c: ControlSize) -> some View { Prim() }
  nonisolated func listStyle<S: ListStyle>(_ s: S) -> some View { Prim() }
  nonisolated func tabViewStyle<S: TabViewStyle>(_ s: S) -> some View { Prim() }
  nonisolated func toggleStyle<S: ToggleStyle>(_ s: S) -> some View { Prim() }
  nonisolated func onReceive<P>(_ p: P, perform: @escaping (Any) -> Void) -> some View { Prim() }
  nonisolated func onTapGesture(count: Int = 1, perform: @escaping () -> Void) -> some View { Prim() }
  nonisolated func onLongPressGesture(minimumDuration: Double = 0.5, perform: @escaping () -> Void) -> some View { Prim() }
  nonisolated func sensoryFeedback<T: Equatable>(_ f: SensoryFeedback, trigger: T) -> some View { Prim() }
  nonisolated func searchable(text: Binding<String>, prompt: LocalizedStringKey = "") -> some View { Prim() }
  nonisolated func badge(_ n: Int) -> some View { Prim() }
  nonisolated func imageScale(_ s: Image.Scale) -> some View { Prim() }
  nonisolated func symbolRenderingMode(_ s: SymbolRenderingMode?) -> some View { Prim() }
  nonisolated func hidden() -> some View { Prim() }
  nonisolated func underline(_ b: Bool = true) -> some View { Prim() }
  nonisolated func truncationMode(_ m: Text.TruncationMode) -> some View { Prim() }
  nonisolated func statusBarHidden(_ b: Bool = true) -> some View { Prim() }
  nonisolated func persistentSystemOverlays(_ v: Visibility) -> some View { Prim() }
  nonisolated func headerProminence(_ p: Prominence) -> some View { Prim() }
  nonisolated func containerRelativeFrame(_ a: Axis.Set) -> some View { Prim() }
  nonisolated func redacted(reason: RedactionReasons) -> some View { Prim() }
  nonisolated func drawingGroup() -> some View { Prim() }
  nonisolated func blur(radius: CGFloat) -> some View { Prim() }
  nonisolated func mask<V: View>(@ViewBuilder _ v: () -> V) -> some View { Prim() }
  nonisolated func swipeActions<V: View>(edge: HorizontalEdge = .trailing, allowsFullSwipe: Bool = true, @ViewBuilder content: () -> V) -> some View { Prim() }
  nonisolated func onMove(perform: ((IndexSet, Int) -> Void)?) -> some View { Prim() }
  nonisolated func position(x: CGFloat = 0, y: CGFloat = 0) -> some View { Prim() }
  nonisolated func presentationDetents(_ d: Set<PresentationDetent>) -> some View { Prim() }
}