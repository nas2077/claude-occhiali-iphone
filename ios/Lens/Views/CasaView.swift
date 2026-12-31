import SwiftUI

/// La prima pagina: gli occhiali grandi, quanta carica hanno, e le app che si usano di più.
struct CasaView: View {
    @State private var link = GlassesLink.shared
    @State private var vai = Vai.shared
    @State private var timers = Timers.shared

    var body: some View {
        @Bindable var vai = vai
        NavigationStack(path: $vai.casa) {
            Screen {
                HStack(alignment: .top) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("RayNeo iO").font(Theme.titolo).kerning(-1)
                        HStack(spacing: 7) {
                            Circle().fill(link.connected ? Theme.ok : Theme.tacca).frame(width: 8, height: 8).accessibilityHidden(true)
                            Text(stato).foregroundStyle(Theme.dim)
                        }
                    }
                    Spacer()
                    if link.connected, let carica = link.battery {
                        Text("\(carica)%").font(.system(.largeTitle, weight: .light).monospacedDigit()).kerning(-1).contentTransition(.numericText())
                            .accessibilityLabel("Carica \(carica) per cento")
                    }
                }
                .padding(.horizontal, 6).padding(.top, 14)

                OcchialiCheGirano().padding(.horizontal, -10).padding(.vertical, 26)

                if link.connected {
                    let carica = link.battery ?? 0
                    Tacche(quante: 50, piene: carica / 2, segno: max(0, carica / 2 - 1), alta: 30).padding(.horizontal, 6).padding(.bottom, 12)
                } else if case .waiting(let perche) = link.state {
                    Text(perche).font(.footnote).foregroundStyle(Theme.dim).multilineTextAlignment(.center).frame(maxWidth: .infinity).padding(.bottom, 8)
                }

                if link.connected, StockVersion(link.firmware ?? "") != .custom {
                    Button { vai.apri(.sistema) } label: {
                        Panel { RowLabel(symbol: "arrow.down.circle", title: "Metti il nostro sistema", detail: "Una volta sola, con gli occhiali in carica") }
                    }
                    .buttonStyle(.plain)
                }

                Panel {
                    ForEach(Array(vai.ordine.prefix(4).enumerated()), id: \.element) { n, pagina in
                        if n > 0 { Rule() }
                        Button { vai.apri(pagina) } label: { RowLabel(symbol: pagina.segno, title: pagina.nome) }.buttonStyle(.plain)
                    }
                }

                timer
            }
            .toolbar(.hidden, for: .navigationBar)
        }
    }

    private var stato: String {
        switch link.state {
        case .connected: "Collegati"
        case .searching: "Li cerco"
        case .waiting: "Non collegati"
        case .off: "Collegamento spento"
        }
    }

    @ViewBuilder
    private var timer: some View {
        if !timers.items.isEmpty {
            GroupName("Timer")
            Panel {
                ForEach(timers.items) { uno in
                    if uno.id != timers.items.first?.id { Rule() }
                    HStack(spacing: 14) {
                        Text(timerInterval: Date()...max(Date(), uno.end), countsDown: true).font(Theme.readout(.title2, weight: .medium))
                        Text(uno.name).foregroundStyle(Theme.dim).lineLimit(1)
                        Spacer()
                        Button { timers.cancel(uno.id) } label: { Image(systemName: "xmark").font(.footnote.weight(.bold)).foregroundStyle(Theme.dim).frame(width: 44, height: 44) }
                            .accessibilityLabel("Annulla il timer \(uno.name)")
                    }
                }
            }
        }
    }
}
