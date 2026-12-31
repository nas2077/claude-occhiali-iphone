import SwiftUI
import UIKit

/// L'aspetto scelto da Anas: bianco e nero, chiaro o scuro, poche parole. Il colore c'è solo dove dice qualcosa: verde se
/// gli occhiali sono collegati, rosso se c'è un guaio. Quello che si vede sulla lente resta verde su nero, come dal vero.
enum Theme {
    private static func due(_ chiaro: UInt32, _ scuro: UInt32) -> Color {
        func tinta(_ n: UInt32) -> UIColor { UIColor(red: CGFloat(n >> 16 & 255) / 255, green: CGFloat(n >> 8 & 255) / 255, blue: CGFloat(n & 255) / 255, alpha: 1) }
        return Color(uiColor: UIColor { $0.userInterfaceStyle == .dark ? tinta(scuro) : tinta(chiaro) })
    }

    /// Il fondo delle pagine.
    static let ink = due(0xECEAE9, 0x141418)
    /// Le parole.
    static let testo = due(0x161618, 0xF3F1F5)
    /// Icone, tasti pieni e scelte fatte: lo stesso inchiostro delle parole.
    static let signal = testo
    /// Le parole sopra un tasto pieno.
    static let sopra = due(0xF8F7F6, 0x161618)
    static let ok = due(0x1F9D57, 0x4FD98A)
    static let alarm = due(0xC8372D, 0xFF6157)
    static let surface = due(0xF8F7F6, 0x242529)
    static let line = due(0xE2E0DF, 0x34353B)
    static let dim = due(0x6A6A70, 0xA3A2AA)
    static let tacca = due(0xC9C7C6, 0x4A4B52)
    static let deep = surface
    /// La linguetta presa, sopra il suo solco.
    static let rilievo = due(0xF8F7F6, 0x55565E)
    /// Il verde della lente.
    static let lente = Color(red: 0.385, green: 1, blue: 0.65)

    static let titolo = Font.system(.largeTitle, weight: .semibold)
    static let heading = Font.system(.title3, weight: .semibold)
    static let label = Font.system(.headline, weight: .semibold)
    static func readout(_ style: Font.TextStyle, weight: Font.Weight = .regular) -> Font { .system(style, weight: weight).monospacedDigit() }

    @MainActor static func install() {
        let large = UIFont.systemFont(ofSize: 36, weight: .semibold), small = UIFont.systemFont(ofSize: 17, weight: .semibold)
        let open = UINavigationBarAppearance()
        open.configureWithTransparentBackground()
        let scrolled = UINavigationBarAppearance()
        scrolled.configureWithDefaultBackground()
        for look in [open, scrolled] {
            look.largeTitleTextAttributes = [.font: UIFontMetrics(forTextStyle: .largeTitle).scaledFont(for: large), .kern: -1.2]
            look.titleTextAttributes = [.font: UIFontMetrics(forTextStyle: .headline).scaledFont(for: small), .kern: -0.2]
        }
        UINavigationBar.appearance().scrollEdgeAppearance = open
        UINavigationBar.appearance().standardAppearance = scrolled
        UINavigationBar.appearance().compactAppearance = scrolled
    }
}

/// Chiaro, scuro, o come il telefono.
enum Aspetto: String, CaseIterable {
    case telefono, chiaro, scuro
    static let chiave = "aspetto"
    var schema: ColorScheme? { self == .chiaro ? .light : self == .scuro ? .dark : nil }
    var nome: String { self == .chiaro ? "Chiaro" : self == .scuro ? "Scuro" : "Come il telefono" }
}

private struct ConAspetto: ViewModifier {
    @AppStorage(Aspetto.chiave) private var scelto = Aspetto.telefono.rawValue
    func body(content: Content) -> some View { content.preferredColorScheme(Aspetto(rawValue: scelto)?.schema) }
}

extension View {
    func conAspetto() -> some View { modifier(ConAspetto()) }
}

/// La fila di tacche: la carica, la giornata, un percorso. `piene` conta da sinistra; `segno` è quella di adesso.
struct Tacche: View {
    var quante = 48
    var piene = 0
    var segno: Int?
    var altezze: [Double]?
    var alta: CGFloat = 26

    var body: some View {
        GeometryReader { spazio in
            let passo = spazio.size.width / CGFloat(max(1, quante))
            ForEach(0..<quante, id: \.self) { i in
                let qui = i == segno, forza = altezze.map { $0.indices.contains(i) ? $0[i] : 0 }
                let alto = qui ? alta : forza.map { alta * (0.24 + 0.7 * $0) } ?? alta * 0.62
                Capsule()
                    .fill(qui ? Theme.ok : (forza.map { $0 > 0 } ?? (i < piene)) ? Theme.testo : Theme.tacca)
                    .frame(width: min(3, passo * 0.5), height: alto)
                    .position(x: passo * (CGFloat(i) + 0.5), y: alta - alto / 2)
            }
        }
        .frame(height: alta)
        .accessibilityHidden(true)
    }
}

/// Il fondo di ogni pagina.
struct Backdrop: View {
    var body: some View { Theme.ink.ignoresSafeArea() }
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
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 28, style: .continuous))
            .shadow(color: .black.opacity(0.05), radius: 14, y: 6)
    }
}

/// The name above a group of panels.
struct GroupName: View {
    let text: String
    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text)
            .font(Theme.label)
            .foregroundStyle(Theme.testo)
            .padding(.top, 12)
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
                Text(title).foregroundStyle(Theme.testo).fontWeight(.medium)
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
            .foregroundStyle(Theme.sopra)
            .frame(maxWidth: .infinity, minHeight: 56)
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
                        .font(.system(size: 52, weight: .light, design: .default))
                        .minimumScaleFactor(0.6)
                        .lineLimit(1)
                    Spacer(minLength: 12)
                    Text(weather).font(Theme.readout(.footnote)).multilineTextAlignment(.trailing)
                }
                Text(moment.date, format: .dateTime.weekday(.wide).month(.wide).day())
                    .font(Theme.readout(.footnote))
                Spacer(minLength: 10)
                Rectangle().fill(Theme.lente.opacity(0.35)).frame(height: 1)
                Text(next).font(Theme.readout(.footnote)).lineLimit(1).padding(.top, 8)
                Text(foot).font(Theme.readout(.caption)).opacity(0.7).lineLimit(1)
            }
        }
        .foregroundStyle(Theme.lente)
        .padding(20)
        .frame(maxWidth: .infinity)
        .frame(height: 204)
        .background(.black, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 24, style: .continuous).strokeBorder(Theme.lente.opacity(live ? 0.45 : 0.18)))
        .shadow(color: Theme.lente.opacity(live ? 0.28 : 0), radius: 0)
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
            // Il passo si conta qui: con `step:` iOS disegna una fila di puntini sotto la barra.
            Slider(value: Binding(get: { value.wrappedValue }, set: { value.wrappedValue = min(range.upperBound, max(range.lowerBound, ($0 / step).rounded() * step)) }), in: range) {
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
