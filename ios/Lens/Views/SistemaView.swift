import SwiftUI

// Il sistema degli occhiali: a che versione sono, l'aggiornamento, il primo passaggio al nostro e il ritorno a quello di RayNeo.

/// A che punto è l'aggiornamento. Sta qui e non nella pagina: chi esce e rientra lo ritrova dov'era.
@MainActor @Observable
final class Aggiornamento {
    static let shared = Aggiornamento()

    enum Passo: Equatable {
        case cerca, aggiornati, pronto, invio(Double), riavvio, fatto, guaio(String)
    }

    private(set) var passo = Passo.cerca
    /// Il guaio è di un aggiornamento partito, e non del solo guardare che versione c'è.
    private(set) var fallito = false
    private(set) var offerta: Relay.IoLocalUpdate?
    /// La versione che sta dentro l'app, quando non c'è un computer a dare la sua.
    private(set) var pubblicata: PublishedRelease?

    /// Cosa c'è di nuovo in questa versione, una riga per cosa.
    var novita: [String] { (pubblicata?.notes ?? "").split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty } }

    var alLavoro: Bool {
        switch passo {
        case .invio, .riavvio: true
        default: false
        }
    }

    /// Guarda che versione c'è da dare e la confronta con quella degli occhiali.
    func guarda() async {
        #if targetEnvironment(simulator)
        if finto() { return }
        #endif
        if offerta == nil {
            do {
                if let relay = Relay.current { offerta = try await relay.ioLocalUpdate() } else {
                    let release = try await PublishedReleases().latest()
                    (offerta, pubblicata) = (.init(release), release)
                }
            } catch where RelayCall.calledOff(error) { return } catch { return passo = .guaio(RelayCall.words(error)) }
        }
        confronta()
    }

    func riprova() async {
        (offerta, pubblicata, passo, fallito) = (nil, nil, .cerca, false)
        await guarda()
    }

    private func confronta() {
        guard let offerta, let adesso = GlassesLink.shared.firmware else { return }
        switch passo {
        case .invio: return
        case .riavvio:
            if adesso == offerta.version { passo = .fatto }
            return
        case .fatto where adesso == offerta.version: return
        default: break
        }
        guard let pubblicata else { return passo = adesso == offerta.version ? .aggiornati : .pronto }
        passo = pubblicata.version.standing(on: adesso) == .newer ? .pronto : .aggiornati
    }

    func manda() {
        guard let offerta, !alLavoro else { return }
        (passo, fallito) = (.invio(0), false)
        UIApplication.shared.isIdleTimerDisabled = true
        Task {
            defer { UIApplication.shared.isIdleTimerDisabled = false }
            do {
                try await GlassesLink.shared.install(offerta, published: pubblicata) { parte in
                    Task { @MainActor in if case .invio(let prima) = self.passo, parte > prima { self.passo = .invio(parte) } }
                }
                passo = .riavvio
                try? await Task.sleep(for: .seconds(180))
                if passo == .riavvio {
                    (passo, fallito) = (.guaio("Gli occhiali non sono tornati con la versione nuova. Hanno ancora quella di prima, intera: puoi riprovare."), true)
                }
            } catch { (passo, fallito) = (.guaio(RelayCall.words(error)), true) }
        }
    }

    #if targetEnvironment(simulator)
    /// `-passo pronto`: lo stato da fotografare.
    private func finto() -> Bool {
        guard let nome = UserDefaults.standard.string(forKey: "passo") else { return false }
        offerta = .init(version: "io-local 270101.0900", size: 1, sha256: "", crc32: 0)
        passo = switch nome {
        case "pronto": .pronto
        case "invio": .invio(0.42)
        case "riavvio": .riavvio
        case "guaio": .guaio("Il collegamento si è interrotto a metà. Gli occhiali hanno ancora la versione di prima.")
        default: .aggiornati
        }
        return true
    }
    #endif
}

/// Una pagina sola per il sistema: quello che mostra dipende da cosa hanno dentro gli occhiali.
struct SistemaView: View {
    @State private var link = GlassesLink.shared

    var body: some View {
        if link.nostri { AggiornaView() } else { FirmwareUpdateView() }
    }
}

/// Dove si è arrivati, detto in grande: gli occhiali, una frase, e le tacche che si riempiono.
struct Passaggio: View {
    let titolo: String
    var parole = ""
    var parte: Double?
    var gira = false
    var guaio = false

    var body: some View {
        Panel(padding: 22) {
            Lato().frame(width: 190).frame(maxWidth: .infinity).padding(.top, 8).padding(.bottom, 26)
            HStack(alignment: gira ? .center : .firstTextBaseline, spacing: 12) {
                Text(titolo).font(.title2.weight(.semibold)).foregroundStyle(guaio ? Theme.alarm : Theme.testo)
                Spacer(minLength: 0)
                if let parte { Text("\(Int(parte * 100))%").font(.title2.weight(.light).monospacedDigit()).contentTransition(.numericText()) } else if gira { ProgressView() }
            }
            if !parole.isEmpty { Text(parole).foregroundStyle(Theme.dim).padding(.top, 6).fixedSize(horizontal: false, vertical: true) }
            if let parte { Tacche(quante: 48, piene: Int((parte * 48).rounded(.down)), alta: 26).padding(.top, 20) }
        }
        .accessibilityElement(children: .combine)
        .animation(.smooth, value: parte)
    }
}

/// Gli occhiali hanno già il nostro sistema.
private struct AggiornaView: View {
    @State private var link = GlassesLink.shared
    @State private var giro = Aggiornamento.shared

    var body: some View {
        Screen {
            testa
            switch giro.passo {
            case .pronto:
                Button("Aggiorna") { giro.manda() }.buttonStyle(SignalButton()).disabled(!link.connected)
                novita
            case .guaio:
                Button("Riprova") { Task { await giro.riprova() } }.buttonStyle(SignalButton())
            case .aggiornati, .fatto: novita
            default: EmptyView()
            }
            if !giro.alLavoro {
                if let pubblicata = giro.pubblicata, !pubblicata.earlier.isEmpty {
                    Panel { NavigationLink { PublishedVersionsView(newest: pubblicata) } label: { RowLabel(symbol: "clock.arrow.circlepath", title: "Altre versioni") }.buttonStyle(.plain) }
                }
                RitornoView()
            }
        }
        .navigationTitle("Sistema").navigationBarTitleDisplayMode(.inline)
        .task(id: link.firmware) { await giro.guarda() }
    }

    private var testa: some View {
        let nuova = nomeSistema(giro.offerta?.version) ?? "", adesso = nomeSistema(link.firmware) ?? ""
        return switch giro.passo {
        case .cerca: Passaggio(titolo: link.connected ? "Un momento" : "Non collegati", parole: link.connected ? "Guardo che versione hanno." : "Apri gli occhiali e tienili vicino al telefono.", gira: link.connected)
        case .aggiornati: Passaggio(titolo: "Sono aggiornati", parole: adesso)
        case .pronto: Passaggio(titolo: "C’è una versione nuova", parole: link.connected ? "\(nuova), al posto della \(adesso.replacingOccurrences(of: "Nostro ", with: "")). Ci vogliono un paio di minuti." : "Apri gli occhiali e tienili vicino al telefono per metterla.")
        case .invio(let parte): Passaggio(titolo: "La mando", parole: "Tieni aperta l’app e gli occhiali vicini.", parte: parte)
        case .riavvio: Passaggio(titolo: "Si riavviano", parole: "La lente resta spenta fino a un minuto. Si ricollegano da soli.", gira: true)
        case .fatto: Passaggio(titolo: "Fatto", parole: "Gli occhiali hanno \(nuova).")
        case .guaio(let perche): Passaggio(titolo: "Non è andata", parole: perche, guaio: true)
        }
    }

    @ViewBuilder private var novita: some View {
        if !giro.novita.isEmpty {
            GroupName("Cosa cambia")
            Panel {
                ForEach(giro.novita, id: \.self) { riga in
                    if riga != giro.novita.first { Rule() }
                    Text(riga)
                }
            }
        }
    }
}

/// Lascia il nostro sistema e torna a quello originale.
private struct RitornoView: View {
    @State private var link = GlassesLink.shared
    @State private var ritorno = RitornoRayNeo.fermo
    @State private var problema: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            GroupName("Il sistema di RayNeo")
            Text(ritorno == .riavviati ? "Gli occhiali stanno ripartendo con il sistema di RayNeo. Per rimettere il nostro si passa da questa pagina." : "È rimasto negli occhiali, intatto. Si riavviano e riparte lui; il nostro si può rimettere quando vuoi.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
            if let problema { Panel { ProblemBanner(text: problema) } }
            TieniPremuto(ritorno == .aspetta ? "Si riavviano" : "Tieni premuto per tornare a RayNeo", colore: Theme.alarm) { torna() }
                .disabled(!link.connected || ritorno == .aspetta)
        }
        .onChange(of: link.connected) { _, collegati in
            ritorno = ritorno.dopo(0, collegati: collegati)
            // Tornati qui: si può richiedere.
            if collegati { ritorno = .fermo }
        }
        .task(id: ritorno) {
            guard ritorno == .aspetta else { return }
            try? await Task.sleep(for: .seconds(RitornoRayNeo.scadenza))
            guard !Task.isCancelled, ritorno.dopo(RitornoRayNeo.scadenza, collegati: link.connected) == .perso else { return }
            // Gli occhiali non rispondono a questo messaggio: se dopo un minuto sono ancora qui, non è arrivato.
            (problema, ritorno) = ("Gli occhiali non si sono riavviati: il messaggio si è perso. Tienili vicini al telefono e riprova.", .fermo)
        }
    }

    private func torna() {
        (problema, ritorno) = (nil, .aspetta)
        Task { do { try await link.tornaOriginale() } catch { (problema, ritorno) = (error.localizedDescription, .fermo) } }
    }
}
