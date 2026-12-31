import SwiftUI

/// Il disegno dei numeri sulla lente. I numeri d'ordine sono quelli del firmware (`grande::Cifre`).
enum Cifre: Int, CaseIterable, Identifiable {
    case alte, piene, tonde
    var id: Int { rawValue }
    var nome: String { self == .alte ? "Alti" : self == .piene ? "Pieni" : "Tondi" }
    fileprivate var carattere: String { self == .alte ? "LenteAlte" : self == .piene ? "LentePiene" : "LenteTonde" }
    /// Quanto è alta una maiuscola, in parti del corpo.
    fileprivate var capo: CGFloat { self == .alte ? 0.655 : self == .piene ? 0.7275 : 0.705 }
}

extension Font {
    /// Le lettere della lente, alte `h` punti da una maiuscola alla base: la stessa misura che usa il firmware.
    static func lente(_ h: CGFloat, _ cifre: Cifre = .alte) -> Font { .custom(cifre.carattere, fixedSize: h / cifre.capo) }
}

/// La Home degli occhiali, disegnata con le misure del firmware (`focus.rs`, `draw_ora`): 540 per 220, ora a sinistra, giorno a destra.
struct LenteViva: View {
    var cifre = Cifre.alte
    static let forma = CGSize(width: 540, height: 220)

    var body: some View {
        TimelineView(.everyMinute) { adesso in
            Canvas { tela, spazio in
                let k = spazio.width / Self.forma.width
                tela.scaleBy(x: k, y: k)
                let ora = adesso.date.formatted(.dateTime.hour(.defaultDigits(amPM: .omitted)).minute(.twoDigits).locale(Self.qui))
                // Come nel firmware: alta 176, meno se con queste cifre non ci starebbe.
                let largaUno = tela.resolve(Text(ora).font(.lente(100, cifre))).measure(in: Self.immenso).width / 100
                let h = min(176, 358 / max(largaUno, 0.01)), colonna = max(h, 132)
                let larga = scrivi(ora, .lente(h, cifre), x: 14, base: 110 + h / 2, in: tela)
                let x = max(380, 14 + larga + 26)
                scrivi(adesso.date.formatted(.dateTime.weekday(.abbreviated).day().month(.abbreviated).locale(Self.qui)), .lente(24), x: x, base: 110 - colonna / 2 + 24, in: tela)
                tela.opacity = 0.73
                scrivi("Oggi libero", .lente(24), x: x, base: 110 + colonna / 2, in: tela)
            }
        }
        .aspectRatio(Self.forma.width / Self.forma.height, contentMode: .fit)
        .foregroundStyle(Theme.lente)
        .accessibilityHidden(true)
    }

    private static let qui = Locale(identifier: "it_IT")
    private static let immenso = CGSize(width: 4000, height: 4000)

    /// Una riga poggiata sulla sua base. Dà quanto è larga.
    @discardableResult
    private func scrivi(_ parole: String, _ font: Font, x: CGFloat, base: CGFloat, in tela: GraphicsContext) -> CGFloat {
        let riga = tela.resolve(Text(parole).font(font).foregroundStyle(Theme.lente))
        let misura = riga.measure(in: Self.immenso)
        tela.draw(riga, at: CGPoint(x: x, y: base - riga.firstBaseline(in: Self.immenso)), anchor: .topLeading)
        return misura.width
    }
}

/// I tre disegni dei numeri, ognuno scritto con le sue cifre.
struct SceltaCifre: View {
    @Binding var scelta: Cifre
    @Namespace private var spazio

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Cifre.allCases) { una in
                let presa = una == scelta
                Button { withAnimation(.snappy) { scelta = una } } label: {
                    VStack(spacing: 8) {
                        Text("28").font(.lente(34, una)).frame(height: 40)
                        Text(una.nome).font(.subheadline.weight(presa ? .semibold : .medium))
                    }
                    .foregroundStyle(presa ? Theme.testo : Theme.dim)
                    .frame(maxWidth: .infinity, minHeight: 92)
                    .background { if presa { RoundedRectangle(cornerRadius: 20, style: .continuous).fill(Theme.rilievo).shadow(color: .black.opacity(0.12), radius: 5, y: 2).matchedGeometryEffect(id: "presa", in: spazio) } }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Numeri \(una.nome.lowercased())").accessibilityAddTraits(presa ? .isSelected : [])
            }
        }
        .padding(4)
        .background(Theme.line, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
    }
}
