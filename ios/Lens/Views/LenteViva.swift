import SwiftUI

/// Il disegno dei numeri sulla lente. I numeri d'ordine sono quelli del firmware (`grande::Cifre`).
enum Cifre: Int, CaseIterable, Identifiable {
    case alte, piene, tonde
    var id: Int { rawValue }
    var nome: String { self == .alte ? "Sottile" : self == .piene ? "Pieno" : "Tondo" }
    fileprivate var carattere: String { self == .alte ? "LenteAlte" : self == .piene ? "LentePiene" : "LenteTonde" }
    /// Quanto è alta una maiuscola, in parti del corpo.
    fileprivate var capo: CGFloat { self == .alte ? 0.655 : self == .piene ? 0.7275 : 0.705 }
}

extension Font {
    /// Le lettere della lente, alte `h` punti da una maiuscola alla base: la stessa misura che usa il firmware.
    static func lente(_ h: CGFloat, _ cifre: Cifre = .alte) -> Font { .custom(cifre.carattere, fixedSize: h / cifre.capo) }
}

/// La Home degli occhiali, disegnata con le misure del firmware (`draw` in `focus.rs`): 540 per 220, a sinistra il giorno, l'ora e la
/// prossima cosa, a destra il mese o gli impegni.
struct LenteViva: View {
    var cifre = Cifre.alte
    /// 0 il mese, 1 gli impegni, 2 niente.
    var accanto = 0
    static let forma = CGSize(width: 540, height: 220)

    private static let sinistra: CGFloat = 18, destra: CGFloat = 522, colonna: CGFloat = 326, accantoX: CGFloat = 350
    private static let media = 0.73, lieve = 0.45

    var body: some View {
        TimelineView(.everyMinute) { adesso in
            Canvas { tela, spazio in
                let k = spazio.width / Self.forma.width
                tela.scaleBy(x: k, y: k)
                let sola = accanto > 1, giorno = adesso.date
                let ora = giorno.formatted(.dateTime.hour(.defaultDigits(amPM: .omitted)).minute(.twoDigits).locale(Self.qui))
                // Come nel firmware: con le cifre più larghe l'ora si abbassa quanto basta, e resta a metà.
                let largaUno = tela.resolve(Text(ora).font(.lente(100, cifre))).measure(in: Self.immenso).width / 100
                let h = min(sola ? 128 : 104, ((sola ? Self.destra : Self.colonna) - Self.sinistra) / max(largaUno, 0.01))
                scrivi(ora, .lente(h, cifre), x: Self.sinistra - h * 0.03, base: (sola ? 111 : 104) + h / 2, in: tela)
                let data = giorno.formatted(.dateTime.weekday(.abbreviated).day().month(.abbreviated).locale(Self.qui))
                scrivi(data.prefix(1).uppercased() + data.dropFirst(), .lente(18), x: Self.sinistra, base: 34, in: tela)
                scrivi("Nessun impegno oggi", .lente(18), x: Self.sinistra, base: sola ? 206 : 200, luce: Self.media, in: tela)
                if accanto == 0 { mese(giorno, in: tela) } else if accanto == 1 { scrivi("Niente da fare", .lente(16), x: Self.accantoX, base: 34, luce: Self.lieve, in: tela) }
            }
        }
        .aspectRatio(Self.forma.width / Self.forma.height, contentMode: .fit)
        .foregroundStyle(Theme.lente)
        .accessibilityHidden(true)
    }

    /// Il mese intero, dal lunedì, con oggi in un tondo pieno.
    private func mese(_ oggi: Date, in tela: GraphicsContext) {
        let calendario = Calendar(identifier: .gregorian)
        let oggiN = calendario.component(.day, from: oggi), quanti = calendario.range(of: .day, in: .month, for: oggi)?.count ?? 30
        let nome = oggi.formatted(.dateTime.month(.wide).locale(Self.qui))
        let centro = { (colonna: Int) in Self.accantoX + 12.5 + CGFloat(colonna) * 24.5 }
        scrivi(nome.prefix(1).uppercased() + nome.dropFirst(), .lente(18), x: Self.accantoX + 6, base: 34, in: tela)
        for (n, iniziale) in ["L", "M", "M", "G", "V", "S", "D"].enumerated() { scrivi(iniziale, .lente(12), x: centro(n), base: 59, luce: Self.lieve, aMeta: true, in: tela) }
        // In che colonna cade il primo: la settimana comincia di lunedì.
        let primo = ((calendario.component(.weekday, from: oggi) + 5) % 7 - (oggiN - 1) % 7 + 7) % 7
        for giorno in 1...quanti {
            let posto = primo + giorno - 1, x = centro(posto % 7), y = 82 + CGFloat(posto / 7) * 24
            if giorno == oggiN { tela.fill(Path(ellipseIn: CGRect(x: x - 11.5, y: y - 11.5, width: 23, height: 23)), with: .color(Theme.lente)) }
            scrivi("\(giorno)", .lente(13), x: x, base: y + 6.5, luce: giorno == oggiN ? 1 : posto % 7 >= 5 ? Self.lieve : Self.media, colore: giorno == oggiN ? .black : Theme.lente, aMeta: true, in: tela)
        }
    }

    private static let qui = Locale(identifier: "it_IT")
    private static let immenso = CGSize(width: 4000, height: 4000)

    /// Una riga poggiata sulla sua base, da `x` o con `x` in mezzo.
    private func scrivi(_ parole: String, _ font: Font, x: CGFloat, base: CGFloat, luce: Double = 1, colore: Color = Theme.lente, aMeta: Bool = false, in tela: GraphicsContext) {
        let riga = tela.resolve(Text(parole).font(font).foregroundStyle(colore.opacity(luce)))
        let larga = aMeta ? riga.measure(in: Self.immenso).width / 2 : 0
        tela.draw(riga, at: CGPoint(x: x - larga, y: base - riga.firstBaseline(in: Self.immenso)), anchor: .topLeading)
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
                .accessibilityLabel("Orologio \(una.nome.lowercased())").accessibilityAddTraits(presa ? .isSelected : [])
            }
        }
        .padding(4)
        .background(Theme.line, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
    }
}
