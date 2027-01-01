import SwiftUI

/// Come sta l'immagine e quando si accende: letto dagli occhiali e mandato mentre si muove il cursore.
@MainActor @Observable
final class Schermo {
    static let shared = Schermo()
    var immagine: GlassesLink.Picture?
    var scelte = GlassesSettings()
    var problema: String?
    @ObservationIgnored private var salva = false
    @ObservationIgnored private var ancora = false

    func leggi() async {
        let link = GlassesLink.shared
        problema = nil
        guard link.connected else { return immagine = nil }
        #if targetEnvironment(simulator)
        if UserDefaults.standard.bool(forKey: "foto") { return (immagine, scelte.headUpAngle) = (.init(distance: 1, brightness: 200, row: 26), 25) }
        #endif
        if let adesso = try? await link.readSettings() { scelte = adesso }
        immagine = try? await link.readPicture()
    }

    func manda() {
        guard GlassesLink.shared.connected else { return }
        guard !salva else { return ancora = true }
        salva = true
        Task {
            repeat {
                ancora = false
                problema = nil
                do { (scelte, immagine) = try await GlassesLink.shared.write(scelte, picture: immagine) } catch { problema = error.localizedDescription }
            } while ancora
            salva = false
        }
    }
}

struct RegolaView: View {
    @State private var vai = Vai.shared
    @State private var link = GlassesLink.shared

    var body: some View {
        @Bindable var vai = vai
        NavigationStack(path: $vai.regola) {
            Screen {
                Button { vai.regola = [.occhiali] } label: {
                    Panel {
                        HStack(spacing: 16) {
                            VStack(alignment: .leading, spacing: 3) {
                                Text("RayNeo iO").font(.title2.weight(.semibold)).foregroundStyle(Theme.testo)
                                Text(link.connected ? [nomeSistema(link.firmware), link.battery.map { "\($0)%" }].compactMap { $0 }.joined(separator: ", ") : "Non collegati").font(.subheadline).foregroundStyle(Theme.dim).multilineTextAlignment(.leading)
                            }
                            Spacer(minLength: 0)
                            Lato().frame(width: 132)
                        }
                        .contentShape(Rectangle())
                    }
                }
                .buttonStyle(.plain)
                gruppo([(.schermo, "Luce, altezza, distanza, alza la testa"), (.gesti, "Cosa fanno rotella e tempia"), (.voce, "Come lo chiami e cosa ascolta")])
                gruppo([(.dati, "Calendario, meteo, promemoria"), (.avvisi, "Le notifiche del telefono"), (.aspetto, nil)])
                gruppo([(.avanzate, "Lingue, nomi, privacy")])
            }
            .navigationTitle("Regola")
            .conPagine()
        }
    }

    private func gruppo(_ voci: [(pagina: Vai.Pagina, sotto: String?)]) -> some View {
        Panel {
            ForEach(voci, id: \.pagina) { voce in
                if voce.pagina != voci.first?.pagina { Rule() }
                NavigationLink(value: voce.pagina) { RowLabel(symbol: voce.pagina.segno, title: voce.pagina.nome, detail: voce.sotto ?? "") }.buttonStyle(.plain)
            }
        }
    }
}

/// Gli occhiali di profilo.
struct Lato: View {
    @Environment(\.colorScheme) private var schema
    var body: some View { if let foto = Foto.una(schema == .dark ? "lato-s" : "lato-g") { Image(uiImage: foto).resizable().scaledToFit().accessibilityHidden(true) } }
}

struct SchermoView: View {
    @State private var link = GlassesLink.shared
    @State private var schermo = Schermo.shared

    var body: some View {
        Screen {
            if let problema = schermo.problema { Panel { ProblemBanner(text: problema) { Task { await schermo.leggi() } } } }
            if let adesso = schermo.immagine {
                prova(adesso)
                Panel {
                    NamedSlider(title: "Luce", value: Binding(get: { Double(adesso.brightness) }, set: { schermo.immagine?.brightness = Int($0.rounded()) }), range: 10...255,
                                shown: "\(Int((Double(adesso.brightness) / 255 * 100).rounded()))%", low: "sun.min", high: "sun.max", done: schermo.manda)
                    if let auto = link.own.values?.luceAuto {
                        Toggle("Luce automatica", isOn: Binding(get: { auto }, set: { suo(.luceAuto($0)) })).fontWeight(.medium).padding(.top, 14)
                    }
                    if let riga = adesso.row {
                        Rule()
                        NamedSlider(title: "Altezza", value: Binding(get: { Double(60 - riga) }, set: { schermo.immagine?.row = 60 - Int($0.rounded()) }), range: 0...60, step: 2,
                                    shown: riga > 40 ? "bassa" : riga < 20 ? "alta" : "al centro", low: "arrow.down.to.line", high: "arrow.up.to.line", done: schermo.manda)
                    }
                    Rule()
                    Text("Distanza").fontWeight(.medium).padding(.bottom, 10)
                    Linguette(scelta: Binding(get: { adesso.distance }, set: { schermo.immagine?.distance = $0; schermo.manda() }), voci: [(0, "1,5 metri"), (1, "2,5 metri"), (2, "5 metri")])
                }
                if let cifre {
                    Panel {
                        Text("Orologio").fontWeight(.medium).padding(.bottom, 10)
                        SceltaCifre(scelta: Binding(get: { cifre }, set: { cambia($0) }))
                        if let accanto {
                            Rule()
                            Text("Accanto all’ora").fontWeight(.medium).padding(.bottom, 10)
                            Linguette(scelta: Binding(get: { accanto }, set: { suo(.accanto($0)) }), voci: [(0, "Il mese"), (1, "Gli impegni"), (2, "Niente")])
                        }
                    }
                }
                testa
                if let suoi = link.own.values { movimento(suoi) }
            } else {
                Text(link.altroSistema && link.connected ? "Per regolare lo schermo serve il nostro sistema: Regola, Occhiali, Sistema." : link.connected ? "Leggo gli occhiali" : "Collega gli occhiali per regolare lo schermo.").foregroundStyle(Theme.dim).frame(maxWidth: .infinity).padding(.vertical, 60)
                if !link.connected { testa.opacity(0.4).allowsHitTesting(false) }
            }
        }
        .navigationTitle("Schermo").navigationBarTitleDisplayMode(.inline)
        .task(id: link.connected) { await schermo.leggi(); await link.readOwnSettings() }
    }

    /// Il disegno dei numeri che hanno adesso gli occhiali; nil se il loro sistema non lo sa cambiare.
    private var cifre: Cifre? {
        #if targetEnvironment(simulator)
        if UserDefaults.standard.bool(forKey: "foto") { return .alte }
        #endif
        return link.own.values?.cifre.flatMap(Cifre.init(rawValue:))
    }

    /// Cosa hanno adesso gli occhiali accanto all'ora; nil se il loro sistema non lo sa cambiare.
    private var accanto: Int? {
        #if targetEnvironment(simulator)
        if UserDefaults.standard.bool(forKey: "foto") { return 0 }
        #endif
        return link.own.values?.accanto
    }

    private func cambia(_ nuove: Cifre) { suo(.cifre(nuove.rawValue)) }

    private func suo(_ cambio: OwnSettings.Change) {
        schermo.problema = nil
        Task { do { try await link.changeOwnSetting(cambio) } catch { schermo.problema = error.localizedDescription } }
    }

    private func movimento(_ suoi: OwnSettings) -> some View {
        Panel {
            Text("Movimento").fontWeight(.medium).padding(.bottom, 10)
            Linguette(scelta: Binding(get: { suoi.fullMotion }, set: { suo(.fullMotion($0)) }), voci: [(true, "Completo"), (false, "Ridotto")])
        }
        .disabled(!link.own.usable(connected: link.connected))
    }

    /// La lente com'è adesso: più luce, più verde; più in alto, più su.
    private func prova(_ adesso: GlassesLink.Picture) -> some View {
        let luce = 0.25 + 0.75 * Double(adesso.brightness) / 255
        return ZStack {
            RoundedRectangle(cornerRadius: 28, style: .continuous).fill(.black)
            LenteViva(cifre: cifre ?? .alte, accanto: accanto ?? 0)
            .opacity(luce)
            .padding(.horizontal, 22)
            .scaleEffect([1, 0.9, 0.78][min(2, max(0, adesso.distance))])
            .offset(y: adesso.row.map { (Double($0) - 30) * 0.5 } ?? 0)
            .animation(.smooth, value: adesso)
            .animation(.smooth, value: cifre)
            .animation(.smooth, value: accanto)
        }
        .frame(height: 188).accessibilityHidden(true)
    }

    private var testa: some View {
        Panel {
            Text("Alza la testa").font(.title3.weight(.semibold))
            Text("e la lente si accende").foregroundStyle(Theme.dim)
            Profilo(gradi: Double(schermo.scelte.headUpAngle)).frame(height: 170).padding(.vertical, 8)
            NamedSlider(title: "Angolo", value: Binding(get: { Double(schermo.scelte.headUpAngle) }, set: { schermo.scelte.headUpAngle = Int($0.rounded()) }), range: 0...60,
                        shown: "\(schermo.scelte.headUpAngle)°", low: "arrow.right", high: "arrow.up.right", done: schermo.manda)
        }
    }
}

/// Gli occhiali di profilo che si alzano fino all'angolo scelto, sull'arco dei gradi.
private struct Profilo: View {
    let gradi: Double

    var body: some View {
        GeometryReader { spazio in
            let perno = CGPoint(x: spazio.size.width * 0.12, y: spazio.size.height * 0.86), raggio = min(spazio.size.width * 0.8, spazio.size.height * 1.05)
            Canvas { tela, _ in
                for grado in stride(from: 0, through: 60, by: 5) {
                    let a = Double(grado) * .pi / 180, lungo: CGFloat = grado % 15 == 0 ? 14 : 8
                    var tacca = Path()
                    tacca.move(to: CGPoint(x: perno.x + cos(a) * raggio, y: perno.y - sin(a) * raggio))
                    tacca.addLine(to: CGPoint(x: perno.x + cos(a) * (raggio + lungo), y: perno.y - sin(a) * (raggio + lungo)))
                    tela.stroke(tacca, with: .color(Double(grado) <= gradi ? Theme.testo : Theme.tacca), style: StrokeStyle(lineWidth: 3, lineCap: .round))
                }
            }
            Lato()
                .frame(width: raggio * 0.86)
                .rotationEffect(.degrees(-gradi), anchor: UnitPoint(x: 0, y: 0.5))
                .position(x: perno.x + raggio * 0.43, y: perno.y)
                .animation(.snappy, value: gradi)
        }
        .accessibilityHidden(true)
    }
}

struct GestiView: View {
    @State private var link = GlassesLink.shared
    @State private var problema: String?

    var body: some View {
        Screen {
            if let problema { Panel { ProblemBanner(text: problema) } }
            let gesti = link.gesti ?? Gesti()
            GroupName("Rotella")
            Panel {
                riga(.gira, gesti)
                Rule(); riga(.clic, gesti)
                Rule(); riga(.doppio, gesti)
                Rule(); riga(.lungo, gesti)
            }
            GroupName("Tempia")
            Panel { riga(.tempia, gesti) }
            Text(link.gesti != nil ? "Gira, Un clic e Tieni premuto cambiano solo nella home. Dentro un’app la rotella scorre, un clic apre e tenerla premuta porta sempre alla home." : link.connected ? "Per cambiarli aggiorna gli occhiali: Regola, Occhiali, Sistema." : "Collega gli occhiali per cambiarli.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
            if let suoi = link.own.values {
                GroupName("Come gira")
                Panel {
                    if let verso = suoi.verso { scelta("Verso", verso, [(0, "Naturale"), (1, "Inverso")]) { .verso($0) }; Rule() }
                    scelta("Scatto", suoi.crown, [(0, "Leggero"), (1, "Medio"), (2, "Duro")]) { .crown($0) }
                }
                .disabled(!link.own.usable(connected: link.connected))
            }
            if link.gesti != nil, link.gesti != Gesti() {
                Button("Rimetti quelli di serie") { for gesto in Gesto.allCases { cambia(gesto, .solito) } }.buttonStyle(QuietButton())
            }
        }
        .navigationTitle("Gesti").navigationBarTitleDisplayMode(.inline)
        .task(id: link.connected) { await link.leggiGesti(); await link.readOwnSettings() }
    }

    private func scelta(_ nome: String, _ adesso: Int, _ voci: [(valore: Int, nome: String)], _ cambio: @escaping (Int) -> OwnSettings.Change) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(nome).fontWeight(.medium)
            Linguette(scelta: Binding(get: { adesso }, set: { suo(cambio($0)) }), voci: voci)
        }
    }

    private func suo(_ cambio: OwnSettings.Change) {
        problema = nil
        Task { do { try await link.changeOwnSetting(cambio) } catch { problema = error.localizedDescription } }
    }

    private func riga(_ gesto: Gesto, _ gesti: Gesti) -> some View {
        // Quello che il gesto fa già di suo sta in cima, e non si ripete più sotto.
        let doppione: Azione? = switch gesto { case .doppio: .claude; case .clic: .app; case .gira: .niente; default: nil }
        let voci = gesto.scelte.filter { $0 != doppione }.map { azione in
            (valore: azione, nome: azione.nome(per: gesto), segno: azione == .solito ? (doppione?.segno ?? azione.segno) : azione.segno) as (valore: Azione, nome: String, segno: String?)
        }
        return RigaScelta(titolo: gesto.nome, scelta: Binding(get: { gesti[gesto] == doppione ? .solito : gesti[gesto] }, set: { cambia(gesto, $0) }), voci: voci)
            .disabled(link.gesti == nil).opacity(link.gesti == nil ? 0.5 : 1)
    }

    private func cambia(_ gesto: Gesto, _ azione: Azione) {
        problema = nil
        Task { do { try await link.cambia(gesto, in: azione) } catch { problema = error.localizedDescription } }
    }
}

struct VoceView: View {
    @State private var schede = ProactiveCards.shared
    @AppStorage(RelayBackend.nomeKey) private var nome = ""

    var body: some View {
        Modulo {
            WakePhraseSection()
            Section {
                TextField("Il tuo nome", text: $nome).textContentType(.givenName).autocorrectionDisabled().submitLabel(.done)
            } footer: { Text("Con due clic ti saluta così sulla lente.") }
            Section {
                Toggle("Ascolta la frase", isOn: Binding(get: { schede.on }, set: { acceso in if acceso { schede.switchOn() } else { schede.on = false } }))
            } footer: { Text("Quando smetti di parlare la domanda parte da sola. Gira la rotella per annullare.") }
            Section { NavigationLink { ListeningReadView() } label: { RowLabel(symbol: "ear", title: "Cosa fa l’ascolto") } }
        }
        .onBackdrop()
        .navigationTitle("Voce").navigationBarTitleDisplayMode(.inline)
    }
}

struct AspettoView: View {
    @AppStorage(Aspetto.chiave) private var scelto = Aspetto.telefono.rawValue

    var body: some View {
        Screen {
            OcchialiCheGirano().padding(.vertical, 30)
            Linguette(scelta: $scelto, voci: [(Aspetto.telefono.rawValue, "Automatico"), (Aspetto.chiaro.rawValue, "Chiaro"), (Aspetto.scuro.rawValue, "Scuro")])
        }
        .navigationTitle("Aspetto").navigationBarTitleDisplayMode(.inline)
    }
}

/// Gli occhiali: quanto sono carichi, se sono collegati, e da qui il loro sistema.
struct OcchialiView: View {
    @State private var link = GlassesLink.shared
    @State private var giro = Aggiornamento.shared

    var body: some View {
        Screen {
            OcchialiCheGirano().padding(.vertical, 18)
            Panel {
                dato("Carica", link.connected ? link.battery.map { "\($0)%" } ?? "" : "Non collegati")
                Rule()
                Toggle("Collegali a questo telefono", isOn: Binding(get: { link.enabled }, set: { link.enabled = $0 })).fontWeight(.medium)
            }
            Panel {
                NavigationLink(value: Vai.Pagina.sistema) { RowLabel(symbol: "arrow.down.circle", title: "Sistema", detail: sistema) }.buttonStyle(.plain)
                Rule()
                NavigationLink(value: Vai.Pagina.manutenzione) { RowLabel(symbol: "wrench.and.screwdriver", title: "Manutenzione", detail: "Bussola, audio, batteria") }.buttonStyle(.plain)
            }
        }
        .navigationTitle("Occhiali").navigationBarTitleDisplayMode(.inline)
        .task(id: link.firmware) { if link.nostri { await giro.guarda() } }
    }

    private var sistema: String {
        guard link.nostri else { return "Metti il nostro, una volta sola" }
        return switch giro.passo {
        case .pronto: "C’è una versione nuova"
        case .invio, .riavvio: "Si sta aggiornando"
        case .aggiornati, .fatto: "Aggiornato"
        case .cerca, .guaio: nomeSistema(link.firmware) ?? ""
        }
    }
}

/// Quello che il telefono dà agli occhiali per la schermata.
struct DatiView: View {
    @State private var feed = DashboardFeed.shared

    var body: some View {
        Screen {
            Panel {
                Toggle("Calendario", isOn: Binding(get: { feed.calendarEnabled }, set: { si in Task { await feed.setCalendar(si) } }))
                Rule()
                Toggle("Meteo", isOn: Binding(get: { feed.weatherEnabled }, set: { si in Task { await feed.setWeather(si) } }))
                Rule()
                Toggle("Quando partire per il prossimo impegno", isOn: Binding(get: { feed.travelEnabled }, set: { si in Task { await feed.setTravel(si) } }))
            }
            .fontWeight(.medium)
            Text(feed.status).font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
            Button("Aggiorna adesso") { Task { await feed.send(force: true) } }.buttonStyle(QuietButton())
            Link("Meteo: Open-Meteo.com", destination: URL(string: "https://open-meteo.com/")!).font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
        }
        .navigationTitle("Cosa si vede").navigationBarTitleDisplayMode(.inline)
    }
}

/// Il nome del sistema come lo dice l'app: il nostro si chiama «Nostro».
func nomeSistema(_ nome: String?) -> String? {
    nome.map { $0.replacingOccurrences(of: "io-local", with: "Nostro").replacingOccurrences(of: "iOrange", with: "Nostro") }
}
