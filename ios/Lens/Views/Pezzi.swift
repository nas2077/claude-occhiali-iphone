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
    @State private var corsa: Task<Void, Never>?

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
                    corsa?.cancel()
                    let da = presa ?? posa
                    presa = da
                    posa = stretta(da + dito.translation.width / 9)
                }
                .onEnded { dito in
                    presa = nil
                    lancia((dito.predictedEndTranslation.width - dito.translation.width) / 9)
                }
        )
        .onAppear {
            guard !fermo, posa == 10 else { return }
            posa = 34
            muovi(per: 1.7) { 34 - 24 * $0 }
        }
        .accessibilityLabel("I tuoi occhiali")
    }

    private func stretta(_ p: Double) -> Double { min(36, max(0, p)) }

    private func lancia(_ di: Double) {
        let da = posa
        guard !fermo, abs(di) > 0.5 else { return }
        muovi(per: 0.9) { da + di * $0 }
    }

    /// Un movimento che rallenta: `dove` riceve da 0 a 1.
    private func muovi(per secondi: Double, _ dove: @escaping (Double) -> Double) {
        corsa?.cancel()
        corsa = Task { @MainActor in
            let inizio = Date()
            while !Task.isCancelled {
                let k = min(1, Date().timeIntervalSince(inizio) / secondi)
                posa = stretta(dove(1 - pow(1 - k, 4)))
                if k >= 1 { return }
                try? await Task.sleep(for: .milliseconds(16))
            }
        }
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
                .overlay { Image(systemName: segno).font(.system(size: 25, weight: .medium)).foregroundStyle(Theme.testo) }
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

/// Un modulo di iOS con le righe del colore delle nostre schede.
struct Modulo<Righe: View>: View {
    @ViewBuilder var righe: Righe
    var body: some View {
        Form { Group { righe }.listRowBackground(Theme.surface) }
    }
}

/// L'interruttore nostro: nero acceso nel chiaro, bianco acceso nello scuro.
struct Interruttore: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View { Corpo(voce: configuration) }

    private struct Corpo: View {
        let voce: ToggleStyleConfiguration
        @Environment(\.isEnabled) private var attivo

        var body: some View {
            Button { withAnimation(.spring(duration: 0.3, bounce: 0.25)) { voce.isOn.toggle() } } label: {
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
                                    if let segno = voce.segno { Image(systemName: segno).frame(width: 26) }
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
                Button { withAnimation(.spring(duration: 0.35, bounce: 0.2)) { scelta = voce.valore } } label: {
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
