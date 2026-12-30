import SwiftUI
import UIKit

/// How Lens looks: the phone side of a green-on-black display, so it is dark, with one signal
/// green, wide headings and readouts set like the glasses set theirs.
enum Theme {
    static let ink = Color(red: 0.027, green: 0.035, blue: 0.039)
    static let signal = Color(red: 0.36, green: 0.92, blue: 0.58)
    static let deep = Color(red: 0.035, green: 0.36, blue: 0.20)
    static let alarm = Color(red: 1.0, green: 0.38, blue: 0.34)
    static let surface = Color.white.opacity(0.06)
    static let line = Color.white.opacity(0.10)
    static let dim = Color.white.opacity(0.60)

    static let heading = Font.system(.title3, weight: .bold).width(.expanded)
    static let label = Font.system(.subheadline, weight: .semibold).width(.expanded)
    static func readout(_ style: Font.TextStyle, weight: Font.Weight = .regular) -> Font {
        .system(style, design: .monospaced, weight: weight)
    }

    /// Titles in the navigation bar are set wide, like the headings.
    @MainActor static func install() {
        let large = UIFont.systemFont(ofSize: 34, weight: .bold, width: .expanded)
        let small = UIFont.systemFont(ofSize: 16, weight: .semibold, width: .expanded)
        let open = UINavigationBarAppearance()
        open.configureWithTransparentBackground()
        let scrolled = UINavigationBarAppearance()
        scrolled.configureWithDefaultBackground()
        for look in [open, scrolled] {
            look.largeTitleTextAttributes = [.font: UIFontMetrics(forTextStyle: .largeTitle).scaledFont(for: large)]
            look.titleTextAttributes = [.font: UIFontMetrics(forTextStyle: .headline).scaledFont(for: small)]
        }
        UINavigationBar.appearance().scrollEdgeAppearance = open
        UINavigationBar.appearance().standardAppearance = scrolled
        UINavigationBar.appearance().compactAppearance = scrolled
    }
}

/// What every screen sits on: near-black, lit faintly from the top corner.
struct Backdrop: View {
    @Environment(\.foldSide) private var side

    var body: some View {
        ZStack {
            Theme.ink
            // With the phone open the light still comes from the one corner of the screen, so
            // each pane draws its share of it and not a light of its own.
            RadialGradient(colors: [Theme.signal.opacity(0.17), .clear],
                           center: UnitPoint(x: side == .near ? 1.85 : side == .far ? 0.8 : 0.9, y: -0.05),
                           startRadius: 0, endRadius: 460)
        }
        .ignoresSafeArea()
    }
}

/// A scrolling screen of panels.
struct Screen<Content: View>: View {
    @Environment(\.foldSide) private var side
    @ViewBuilder var content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) { content }
                // Across the fold the pane already starts clear of it, in line with its title.
                .padding(.leading, side == .far ? 0 : 18)
                .padding(.trailing, 18)
                .padding(.top, 6)
                .padding(.bottom, 28)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(Backdrop())
    }
}

/// A raised block that holds one group of things.
struct Panel<Content: View>: View {
    var padding: CGFloat = 18
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) { content }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(padding)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 24, style: .continuous).strokeBorder(Theme.line))
    }
}

/// The name above a group of panels.
struct GroupName: View {
    let text: String
    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text)
            .font(Theme.label)
            .foregroundStyle(Theme.dim)
            .padding(.top, 10)
            .padding(.leading, 6)
            .accessibilityAddTraits(.isHeader)
    }
}

/// A line between rows in a panel.
struct Rule: View {
    var body: some View { Rectangle().fill(Theme.line).frame(height: 1).padding(.vertical, 14) }
}

/// One tappable line in a panel: a symbol, a name, an optional second line, and where it leads.
struct RowLabel: View {
    var symbol: String?
    let title: String
    var detail: String = ""
    var leads = true

    var body: some View {
        HStack(spacing: 14) {
            if let symbol {
                Image(systemName: symbol)
                    .font(.body.weight(.medium))
                    .foregroundStyle(Theme.signal)
                    .frame(width: 26)
                    .accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(title).foregroundStyle(.white)
                if !detail.isEmpty { Text(detail).font(.footnote).foregroundStyle(Theme.dim) }
            }
            .multilineTextAlignment(.leading)
            Spacer(minLength: 8)
            if leads {
                Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Theme.dim)
                    .accessibilityHidden(true)
            }
        }
        .frame(minHeight: 32)
        .contentShape(Rectangle())
    }
}

/// The one main action on a screen.
struct SignalButton: ButtonStyle {
    var colour = Theme.signal
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.headline)
            .foregroundStyle(.black)
            .frame(maxWidth: .infinity, minHeight: 54)
            .background(colour.opacity(enabled ? 1 : 0.35), in: Capsule())
            .opacity(configuration.isPressed ? 0.7 : 1)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

/// An action beside the main one.
struct QuietButton: ButtonStyle {
    var colour = Theme.signal
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.headline)
            .foregroundStyle(colour.opacity(enabled ? 1 : 0.4))
            .frame(maxWidth: .infinity, minHeight: 54)
            .background(Theme.surface, in: Capsule())
            .overlay(Capsule().strokeBorder(Theme.line))
            .opacity(configuration.isPressed ? 0.6 : 1)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

extension View {
    /// A system form or list on the app's own background.
    func onBackdrop() -> some View {
        modifier(OnBackdrop())
    }
}

private struct OnBackdrop: ViewModifier {
    @Environment(\.foldSide) private var side

    func body(content: Content) -> some View {
        if side == .far {
            // In line with the pane's title, as a screen of panels is.
            content.contentMargins(.leading, 0, for: .scrollContent)
                .scrollContentBackground(.hidden).background(Backdrop())
        } else {
            content.scrollContentBackground(.hidden).background(Backdrop())
        }
    }
}

/// The glasses' dashboard in small: the time, the weather and what is next, drawn the way the
/// glasses draw them. Dimmed when the glasses are not connected.
struct LensDisplay: View {
    let live: Bool
    let weather: String
    let next: String
    let foot: String

    var body: some View {
        TimelineView(.everyMinute) { moment in
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline) {
                    Text(moment.date, format: .dateTime.hour().minute())
                        .font(.system(size: 52, weight: .light, design: .monospaced))
                        .minimumScaleFactor(0.6)
                        .lineLimit(1)
                    Spacer(minLength: 12)
                    Text(weather).font(Theme.readout(.footnote)).multilineTextAlignment(.trailing)
                }
                Text(moment.date, format: .dateTime.weekday(.wide).month(.wide).day())
                    .font(Theme.readout(.footnote))
                Spacer(minLength: 10)
                Rectangle().fill(Theme.signal.opacity(0.35)).frame(height: 1)
                Text(next).font(Theme.readout(.footnote)).lineLimit(1).padding(.top, 8)
                Text(foot).font(Theme.readout(.caption)).opacity(0.7).lineLimit(1)
            }
        }
        .foregroundStyle(Theme.signal)
        .padding(20)
        .frame(maxWidth: .infinity)
        .frame(height: 204)
        .background(.black, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 24, style: .continuous).strokeBorder(Theme.signal.opacity(live ? 0.45 : 0.18)))
        .shadow(color: Theme.signal.opacity(live ? 0.28 : 0), radius: 28, y: 6)
        .opacity(live ? 1 : 0.5)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("La schermata degli occhiali. \(weather). \(next). \(foot)")
    }
}

/// Something went wrong, said once, the same way everywhere: an icon and words, not colour alone,
/// and a way to try again where there is one.
struct ProblemBanner: View {
    let text: String
    var retry: (() -> Void)?
    private var unset: Bool { text == RelayAddress.missing }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            // No relay address yet is not a fault: said calmly, and trying again would not help.
            Image(systemName: unset ? "info.circle" : "exclamationmark.triangle.fill").foregroundStyle(unset ? Theme.dim : Theme.alarm)
            Text(text).font(.callout).foregroundStyle(unset ? AnyShapeStyle(Theme.dim) : AnyShapeStyle(.primary))
            Spacer(minLength: 0)
            if let retry, !unset {
                Button("Riprova", action: retry).font(.callout.weight(.semibold))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}

/// A slider with its name and value in words above it. It reports once, when the finger lifts.
struct NamedSlider: View {
    let title: String
    let value: Binding<Double>
    let range: ClosedRange<Double>
    var step: Double = 1
    let shown: String
    let low: String
    let high: String
    let done: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(title)
                Spacer()
                Text(shown).font(Theme.readout(.body)).foregroundStyle(Theme.signal)
            }
            Slider(value: value, in: range, step: step) {
                Text(title)
            } minimumValueLabel: {
                Image(systemName: low).foregroundStyle(Theme.dim).accessibilityHidden(true)
            } maximumValueLabel: {
                Image(systemName: high).foregroundStyle(Theme.dim).accessibilityHidden(true)
            } onEditingChanged: { editing in
                if !editing { done() }
            }
            .accessibilityValue(shown)
        }
    }
}
