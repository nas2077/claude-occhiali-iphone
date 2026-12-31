import SwiftUI
import UIKit

// I pezzi che tornano in tutte le pagine nuove.

/// Le foto degli occhiali che stanno dentro l'app.
@MainActor enum Foto {
    private static var pronte: [String: UIImage] = [:]
    private static var fogli: [String: [UIImage]] = [:]

    static func una(_ nome: String) -> UIImage? {
        if let pronta = pronte[nome] { return pronta }
        guard let dove = Bundle.main.url(forResource: nome, withExtension: "webp") ?? Bundle.main.url(forResource: nome, withExtension: "webp", subdirectory: "foto"),
              let foto = UIImage(contentsOfFile: dove.path) else { return nil }
        pronte[nome] = foto
        return foto
    }

    /// Le 37 pose del giro, tagliate dal foglio di cinque per otto.
    static func giro(_ scuro: Bool) -> [UIImage] {
        let nome = scuro ? "giro-s" : "giro-g"
        if let pronte = fogli[nome] { return pronte }
        guard let foglio = una(nome)?.preparingForDisplay()?.cgImage else { return [] }
        let largo = CGFloat(foglio.width) / 5, alto = CGFloat(foglio.height) / 8
        var pose: [UIImage] = []
        for i in 0..<37 {
            let x = CGFloat(i % 5) * largo, y = CGFloat(i / 5) * alto
            let taglio = CGRect(x: x + 1, y: y + 1, width: largo - 2, height: alto - 2)
            if let una = foglio.cropping(to: taglio) { pose.append(UIImage(cgImage: una)) }
        }
        pronte[nome] = nil
        fogli[nome] = pose
        return pose
    }
}

/// Gli occhiali che girano col dito, e da soli quando si apre la pagina.
struct OcchialiCheGirano: View {
    @Environment(\.colorScheme) private var schema
    @Environment(\.accessibilityReduceMotion) private var fermo
    @State private var posa = 10.0
    @State private var presa: Double?
    @State private var corsa = Fotogrammi()

    var body: some View {
        let pose = Foto.giro(schema == .dark)
        Group {
            if pose.isEmpty { Image(systemName: "eyeglasses").font(.system(size: 90, weight: .ultraLight)) } else {
                Image(uiImage: pose[min(pose.count - 1, max(0, Int(posa.rounded())))]).resizable().scaledToFit()
            }
        }
        .frame(maxWidth: .infinity)
        .contentShape(Rectangle())
        .gesture(
            DragGesture(minimumDistance: 12)
                .onChanged { dito in
                    guard abs(dito.translation.width) > abs(dito.translation.height) || presa != nil else { return }
                    corsa.ferma()
                    let da = presa ?? posa
                    presa = da
                    posa = stretta(da + dito.translation.width / 9)
                }
                .onEnded { dito in
                    presa = nil
                    lancia(dito.velocity.width / 9)
                }
        )
        .onAppear {
            guard !fermo, posa == 10 else { return }
            posa = 34
            let molla = Spring.smooth(duration: 1)
            corsa.muovi(per: 1.6) { posa = stretta(34 + molla.value(target: -24.0, time: $0)) }
        }
        .accessibilityLabel("I tuoi occhiali")
    }

    private func stretta(_ p: Double) -> Double { min(36, max(0, p)) }

    /// Lasciati andare rallentano come una lista di iOS: ogni millesimo di secondo resta il 99,8% della velocità.
    private func lancia(_ velocita: Double) {
        guard !fermo, abs(velocita) > 2 else { return }
        let da = posa, resta = Double(UIScrollView.DecelerationRate.normal.rawValue)
        corsa.muovi(per: 3) { posa = stretta(da + velocita * (pow(resta, $0 * 1000) - 1) / (1000 * log(resta))) }
    }
}

/// Un movimento disegnato a ogni fotogramma dello schermo, 120 al secondo dove si può.
@MainActor
final class Fotogrammi: NSObject {
    private var orologio: CADisplayLink?
    private var inizio = 0.0, durata = 0.0
    private var passo: (Double) -> Void = { _ in }

    /// `passo` riceve i secondi passati, e per ultimo `secondi`.
    func muovi(per secondi: Double, _ passo: @escaping (Double) -> Void) {
        ferma()
        (inizio, durata, self.passo) = (CACurrentMediaTime(), secondi, passo)
        let uno = CADisplayLink(target: self, selector: #selector(batte))
        uno.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        uno.add(to: .main, forMode: .common)
        orologio = uno
    }

    func ferma() {
        orologio?.invalidate()
        orologio = nil
    }

    @objc private func batte(_ orologio: CADisplayLink) {
        let passati = min(durata, max(0, orologio.targetTimestamp - inizio))
        passo(passati)
        if passati >= durata { ferma() }
    }
}

/// Un'app nella griglia: il segno nella sua tessera e il nome sotto.
struct Tessera: View {
    let nome: String
    let segno: String
    var vuota = false

    var body: some View {
        VStack(spacing: 8) {
            quadro
                .frame(maxWidth: .infinity).aspectRatio(1, contentMode: .fit)
                .overlay { Segno(segno, lato: 27).font(.system(size: 25, weight: .medium)).foregroundStyle(Theme.testo) }
            Text(nome).font(.footnote.weight(.medium)).foregroundStyle(Theme.testo).lineLimit(1).minimumScaleFactor(0.8)
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private var quadro: some View {
        let forma = RoundedRectangle(cornerRadius: 24, style: .continuous)
        if vuota { forma.strokeBorder(Theme.tacca, style: StrokeStyle(lineWidth: 1.5, dash: [5, 5])) } else {
            forma.fill(Theme.surface).shadow(color: .black.opacity(0.05), radius: 12, y: 5)
        }
    }
}

/// Un segno per nome: quelli di Apple, o il logo vero di un'IA.
struct Segno: View {
    let nome: String
    var lato: CGFloat
    init(_ nome: String, lato: CGFloat = 20) { (self.nome, self.lato) = (nome, lato) }
    var body: some View {
        if IA(rawValue: nome) != nil { Image(nome).resizable().scaledToFit().frame(width: lato, height: lato) } else { Image(systemName: nome) }
    }
}

/// Le stesse `Section` di un modulo di iOS, disegnate con le nostre schede: così ogni pagina è uguale alle altre.
struct Modulo<Righe: View>: View {
    @ViewBuilder var righe: Righe
    var body: some View {
        if #available(iOS 18, *) {
            Screen { ForEach(sections: righe) { Sezione(una: $0) } }.buttonStyle(RigaTasto())
        } else {
            Form { Group { righe }.listRowBackground(Theme.surface) }
        }
    }

    @available(iOS 18, *)
    private struct Sezione: View {
        let una: SectionConfiguration
        var body: some View {
            VStack(alignment: .leading, spacing: 10) {
                if !una.header.isEmpty { una.header.font(Theme.label).foregroundStyle(Theme.testo).padding(.top, 10).padding(.leading, 6).accessibilityAddTraits(.isHeader) }
                if !una.content.isEmpty {
                    Panel {
                        ForEach(una.content) { riga in
                            if riga.id != una.content.first?.id { Rule() }
                            riga.frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                }
                if !una.footer.isEmpty { una.footer.font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6).padding(.bottom, 4) }
            }
        }
    }
}

/// Un tasto dentro una scheda: tutta la riga si preme.
private struct RigaTasto: ButtonStyle {
    @Environment(\.isEnabled) private var attivo
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.fontWeight(.medium)
            .foregroundStyle(configuration.role == .destructive ? Theme.alarm : Theme.testo)
            .frame(maxWidth: .infinity, minHeight: 32, alignment: .leading).contentShape(Rectangle())
            .opacity(attivo ? 1 : 0.4)
            .modifier(SottoIlDito(preso: configuration.isPressed))
    }
}

/// Il tasto per le cose serie: va tenuto finché non è pieno. Lasciato prima si svuota, e non succede niente.
struct TieniPremuto: View {
    let parole: String
    var colore: Color
    let fatto: () -> Void
    @State private var pieno = 0.0
    @State private var compiuto = false
    @State private var volte = 0
    @Environment(\.isEnabled) private var attivo
    private static let secondi = 1.4

    init(_ parole: String, colore: Color = Theme.signal, fatto: @escaping () -> Void) { (self.parole, self.colore, self.fatto) = (parole, colore, fatto) }

    var body: some View {
        scritta.foregroundStyle(colore)
            .background(Theme.surface)
            .overlay {
                // Le stesse parole sul pieno, scoperte da sinistra: restano leggibili a ogni punto.
                scritta.foregroundStyle(Theme.sopra).background(colore)
                    .mask(alignment: .leading) { GeometryReader { spazio in Rectangle().frame(width: spazio.size.width * pieno) } }
            }
            .clipShape(Capsule())
            .overlay(Capsule().strokeBorder(Theme.line))
            .opacity(attivo ? 1 : 0.4)
            .scaleEffect(pieno > 0 && !compiuto ? 0.97 : 1)
            .contentShape(Capsule())
            .onLongPressGesture(minimumDuration: Self.secondi, maximumDistance: 80) {
                compiuto = true
                volte += 1
                withAnimation(.smooth(duration: 0.3)) { pieno = 0 }
                fatto()
            } onPressingChanged: { preso in
                if preso {
                    compiuto = false
                    withAnimation(.linear(duration: Self.secondi)) { pieno = 1 }
                } else if !compiuto { withAnimation(.smooth(duration: 0.35)) { pieno = 0 } }
            }
            .sensoryFeedback(.success, trigger: volte)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(parole)
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { if attivo { fatto() } }
    }

    private var scritta: some View { Text(parole).font(.headline).lineLimit(1).minimumScaleFactor(0.8).padding(.horizontal, 20).frame(maxWidth: .infinity, minHeight: 56) }
}

/// Una riga o una tessera che si preme: si scurisce subito e torna con la molla di Apple.
struct Premuto: ButtonStyle {
    var stringe = false
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.modifier(SottoIlDito(preso: configuration.isPressed, stringe: stringe))
    }
}

struct SottoIlDito: ViewModifier {
    let preso: Bool
    var stringe = false
    @Environment(\.accessibilityReduceMotion) private var fermo
    func body(content: Content) -> some View {
        content.opacity(preso ? 0.55 : 1).scaleEffect(preso && stringe && !fermo ? 0.94 : 1)
            // Al tocco è immediato; al rilascio torna piano, come nei tasti di sistema.
            .animation(preso ? .snappy(duration: 0.12) : .smooth(duration: 0.35), value: preso)
    }
}

/// L'interruttore nostro: nero acceso nel chiaro, bianco acceso nello scuro.
struct Interruttore: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View { Corpo(voce: configuration) }

    private struct Corpo: View {
        let voce: ToggleStyleConfiguration
        @Environment(\.isEnabled) private var attivo

        var body: some View {
            Button { withAnimation(.snappy) { voce.isOn.toggle() } } label: {
                HStack(spacing: 14) {
                    voce.label.frame(maxWidth: .infinity, alignment: .leading)
                    Capsule().fill(voce.isOn ? Theme.signal : Theme.tacca)
                        .frame(width: 54, height: 32)
                        .overlay(alignment: voce.isOn ? .trailing : .leading) {
                            Circle().fill(voce.isOn ? Theme.sopra : Color.white).shadow(color: .black.opacity(0.18), radius: 2, y: 1).padding(3)
                        }
                }
                .opacity(attivo ? 1 : 0.45)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .sensoryFeedback(.selection, trigger: voce.isOn)
            .accessibilityRepresentation { Toggle(isOn: voce.$isOn) { voce.label }.toggleStyle(.switch) }
        }
    }
}

/// Una riga con il nome a sinistra e la scelta a destra. Le voci si aprono in un foglio nostro.
struct RigaScelta<Valore: Hashable>: View {
    let titolo: String
    var sotto = ""
    @Binding var scelta: Valore
    let voci: [(valore: Valore, nome: String, segno: String?)]
    @State private var aperta = false

    var body: some View {
        Button { aperta = true } label: {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(titolo).fontWeight(.medium).foregroundStyle(Theme.testo)
                    if !sotto.isEmpty { Text(sotto).font(.footnote).foregroundStyle(Theme.dim) }
                }
                Spacer(minLength: 8)
                Text(voci.first { $0.valore == scelta }?.nome ?? "Scegli").foregroundStyle(Theme.dim).multilineTextAlignment(.trailing)
                Image(systemName: "chevron.up.chevron.down").font(.caption.weight(.semibold)).foregroundStyle(Theme.dim).accessibilityHidden(true)
            }
            .frame(minHeight: 32).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(titolo)
        .accessibilityValue(voci.first { $0.valore == scelta }?.nome ?? "")
        .sheet(isPresented: $aperta) { foglio }
        #if targetEnvironment(simulator)
        .task { if UserDefaults.standard.string(forKey: "foglio") == titolo { aperta = true } }
        #endif
    }

    private var foglio: some View {
        FoglioScelta(titolo: titolo, scelta: $scelta, voci: voci)
            .presentationDetents(altezze)
            .presentationDragIndicator(.visible)
            .presentationCornerRadius(36)
            .presentationBackground(Theme.ink)
            .conAspetto()
    }

    private var altezze: Set<PresentationDetent> {
        if voci.count > 7 { return [.medium, .large] }
        let alto = CGFloat(104 + voci.count * 58)
        return [.height(alto)]
    }
}

/// Il foglio con le voci: una riga ciascuna, la spunta su quella presa.
private struct FoglioScelta<Valore: Hashable>: View {
    let titolo: String
    @Binding var scelta: Valore
    let voci: [(valore: Valore, nome: String, segno: String?)]
    @Environment(\.dismiss) private var chiudi

    var body: some View {
        ScrollViewReader { scorri in
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    Text(titolo).font(Theme.heading).foregroundStyle(Theme.testo).padding(.horizontal, 6).padding(.bottom, 14)
                    VStack(spacing: 0) {
                        ForEach(voci, id: \.valore) { voce in
                            let presa = voce.valore == scelta
                            Button { scelta = voce.valore; chiudi() } label: {
                                HStack(spacing: 14) {
                                    if let segno = voce.segno { Segno(segno).frame(width: 26) }
                                    Text(voce.nome).fontWeight(presa ? .semibold : .regular)
                                    Spacer(minLength: 8)
                                    if presa { Image(systemName: "checkmark").fontWeight(.semibold) }
                                }
                                .foregroundStyle(Theme.testo).padding(.horizontal, 20).frame(minHeight: 58).contentShape(Rectangle())
                            }
                            .buttonStyle(.plain).id(voce.valore).accessibilityAddTraits(presa ? .isSelected : [])
                        }
                    }
                    .background(Theme.surface, in: RoundedRectangle(cornerRadius: 28, style: .continuous))
                }
                .padding(.horizontal, 18).padding(.top, 28).padding(.bottom, 12)
            }
            .scrollBounceBehavior(.basedOnSize)
            .onAppear { if voci.count > 7 { scorri.scrollTo(scelta, anchor: .center) } }
        }
        .sensoryFeedback(.selection, trigger: scelta)
    }
}

/// Tre o quattro scelte in fila, con quella presa in rilievo.
struct Linguette<Valore: Hashable>: View {
    @Binding var scelta: Valore
    let voci: [(valore: Valore, nome: String)]
    @Namespace private var spazio

    var body: some View {
        HStack(spacing: 0) {
            ForEach(voci, id: \.valore) { voce in
                let presa = voce.valore == scelta
                Button { withAnimation(.snappy) { scelta = voce.valore } } label: {
                    Text(voce.nome).font(.subheadline.weight(presa ? .semibold : .medium)).lineLimit(1).minimumScaleFactor(0.8)
                        .foregroundStyle(presa ? Theme.testo : Theme.dim)
                        .frame(maxWidth: .infinity, minHeight: 42)
                        .background { if presa { Capsule().fill(Theme.rilievo).shadow(color: .black.opacity(0.12), radius: 5, y: 2).matchedGeometryEffect(id: "presa", in: spazio) } }
                        .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(presa ? .isSelected : [])
            }
        }
        .padding(4)
        .background(Theme.line, in: Capsule())
    }
}

/// Quello che si vede sulla lente, in piccolo: verde su nero, come dal vero.
struct Lente<Dentro: View>: View {
    @ViewBuilder var dentro: Dentro
    var body: some View {
        VStack(alignment: .leading, spacing: 0) { dentro }
            .foregroundStyle(Theme.lente)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(20)
            .background(.black, in: RoundedRectangle(cornerRadius: 28, style: .continuous))
    }
}

/// La barra tonda in fondo alle pagine che ascoltano: a sinistra lo stato, a destra il tasto.
struct BarraVoce: View {
    let parole: String
    var acceso = false
    var spento = false
    let nome: String
    let premi: () -> Void

    var body: some View {
        HStack(spacing: 16) {
            Text(parole).foregroundStyle(acceso ? Theme.testo : Theme.dim).lineLimit(2).font(acceso ? .body.weight(.medium) : .body)
            Spacer(minLength: 8)
            Button(action: premi) {
                Image(systemName: acceso ? "stop.fill" : "mic.fill").font(.title3.weight(.semibold)).foregroundStyle(Theme.sopra)
                    .contentTransition(.symbolEffect(.replace))
                    .frame(width: 60, height: 60).background(Theme.signal.opacity(spento ? 0.35 : 1), in: Circle())
            }
            .buttonStyle(.plain).disabled(spento).accessibilityLabel(nome)
        }
        .padding(.leading, 24).padding(8)
        .background(Theme.surface, in: Capsule())
        .shadow(color: .black.opacity(0.1), radius: 18, y: 8)
        .padding(.horizontal, 18).padding(.bottom, 8)
    }
}
