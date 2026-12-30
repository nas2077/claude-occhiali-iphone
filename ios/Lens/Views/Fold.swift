import SwiftUI

/// Two panes when the phone is open, one when it is closed.
///
/// `main` is always there and keeps its place, so what it holds (a pushed page, where it was
/// scrolled to, a test that is running) is not thrown away when the phone is folded or unfolded.
/// Open, `summary` comes in beside it on the leading side of the fold; `main` is told, and leaves
/// out what the summary now shows.
///
/// Open means a regular width with room for two panes at the text size in use. It is asked of the
/// space the app has, never of the model of phone, so it holds on any wide screen and falls back
/// to one pane beside another app or at the largest text sizes.
struct FoldSplit<Summary: View, Main: View>: View {
    @Environment(\.horizontalSizeClass) private var widthClass
    /// The narrowest a pane may be at the ordinary text size, grown with the text size.
    @ScaledMetric(relativeTo: .body) private var narrowest: CGFloat = 290
    @ViewBuilder var summary: () -> Summary
    @ViewBuilder var main: (_ open: Bool) -> Main

    var body: some View {
        GeometryReader { proxy in
            let panes = widthClass == .regular
                ? Fold.panes(width: proxy.size.width, fold: Fold.division(in: proxy), narrowest: narrowest)
                : nil
            HStack(spacing: 0) {
                if let panes {
                    summary()
                        .frame(width: panes.leading)
                        .environment(\.foldSide, .near)
                        // Read first: the summary, then what it is a summary of.
                        .accessibilitySortPriority(1)
                    // Nothing sits on the fold. The far pane starts as far from it as the near
                    // pane's panels end, so its title and its panels share one edge.
                    Color.clear.frame(width: panes.gutter + Fold.margin).accessibilityHidden(true)
                }
                main(panes != nil)
                    .frame(maxWidth: .infinity)
                    .environment(\.foldSide, panes != nil ? .far : .whole)
            }
            // One light for the whole screen, seen through the gutter too.
            .background(Backdrop())
        }
    }
}

extension EnvironmentValues {
    /// Which side of an open phone a view is on, or `.whole` when there is one pane.
    @Entry var foldSide = Fold.Side.whole
}

enum Fold {
    enum Side { case whole, near, far }

    /// What a screen of panels keeps clear at its edges.
    static let margin: CGFloat = 18
    /// The space kept clear down the middle when the system names no fold.
    static let gutter: CGFloat = 16

    struct Panes: Equatable {
        let leading: CGFloat
        let gutter: CGFloat
    }

    /// How the width divides, or nil when it is too narrow for two panes. Where the system says
    /// the view is divided (the fold of a hinge), the gutter is put there; otherwise in the middle.
    static func panes(width: CGFloat, fold: CGRect?, narrowest: CGFloat) -> Panes? {
        if let fold, fold.height > fold.width {
            let gap = max(fold.width, gutter)
            let leading = fold.midX - gap / 2
            guard leading >= narrowest, width - leading - gap >= narrowest else { return nil }
            return Panes(leading: leading, gutter: gap)
        }
        let leading = ((width - gutter) / 2).rounded(.down)
        return leading >= narrowest ? Panes(leading: leading, gutter: gutter) : nil
    }

    /// The fold across this view, in its own coordinates, where the system reports one. Asked for
    /// even while it is not in the way, so the panes do not jump as the phone opens the last bit.
    static func division(in proxy: GeometryProxy) -> CGRect? {
        #if compiler(>=6.4)
        if #available(iOS 27.1, *) {
            return proxy.reservedRegions(kind: .division, options: .includeInactive).first?.frame
        }
        #endif
        return nil
    }
}
