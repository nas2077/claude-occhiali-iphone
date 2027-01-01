import SwiftUI

/// I testi da leggere sugli occhiali.
struct TestiView: View {
    @State private var testi = Testi.shared
    @State private var sceglie = false
    @State private var nuovo: Testi.Testo?
    @State private var problema: String?

    var body: some View {
        Screen {
            if testi.tutti.isEmpty {
                Text("Un discorso, una ricetta, una lezione.\nSugli occhiali scorre da solo e la parola\nda dire si accende.").multilineTextAlignment(.center).foregroundStyle(Theme.dim).frame(maxWidth: .infinity).padding(.vertical, 60)
            } else {
                Panel {
                    ForEach(testi.tutti) { testo in
                        if testo.id != testi.tutti.first?.id { Rule() }
                        NavigationLink { TestoView(testo: testo) } label: { RowLabel(title: testo.nome, detail: sotto(testo)) }.buttonStyle(.plain)
                    }
                }
            }
            NavigationLink { TestoView(testo: Testi.Testo(titolo: "", testo: "")) } label: { Text("Nuovo testo") }.buttonStyle(SignalButton())
            Button("Apri un PDF o un file") { problema = nil; sceglie = true }.buttonStyle(QuietButton())
            if let problema { Panel { ProblemBanner(text: problema) } }
        }
        .navigationTitle("Teleprompter").navigationBarTitleDisplayMode(.inline)
        .fileImporter(isPresented: $sceglie, allowedContentTypes: TestoDaFile.tipi) { esito in
            do {
                let testo = try TestoDaFile.leggi(try esito.get())
                testi.salva(testo)
                nuovo = testo
            } catch { problema = error.localizedDescription }
        }
        .navigationDestination(item: $nuovo) { TestoView(testo: $0) }
    }

    private func sotto(_ testo: Testi.Testo) -> String {
        let segno = testi.segni[testo.id] ?? Segnalibro()
        if testo.id == testi.aperto { return "Sugli occhiali, letto il \(Int(segno.parte * 100))%" }
        if segno.finito { return "Letto tutto" }
        guard let parole = testi.parole[testo.id] else { return "" }
        if segno.aMeta { return "Letto il \(Int(segno.parte * 100))%, mancano \(Leggere.durata(parole: Int(Double(parole) * (1 - segno.parte)), passo: testi.passo))" }
        return "\(parole.formatted()) parole, \(Leggere.durata(parole: parole, passo: testi.passo))"
    }
}

/// Un testo: si scrive o si incolla, si prova il passo qui e si manda. Di un libro si vede il punto dove si è, coi capitoli.
struct TestoView: View {
    @State var testo: Testi.Testo
    @State private var testi = Testi.shared
    @State private var link = GlassesLink.shared
    @State private var prova: Date?
    @State private var brano = ""
    @State private var problema: String?
    @State private var chiede = false
    /// Il testo come lo vedono gli occhiali, e quello che c'è dentro: contati una volta, fuori dallo schermo.
    @State private var byte: [UInt8] = []
    @State private var indice = Leggere.Indice()
    @FocusState private var scrive: Bool
    @Environment(\.dismiss) private var esci

    /// Oltre questi byte (una dozzina di pagine) non si scrive più qui: una casella con dentro un libro blocca la pagina.
    private static let troppo = 24_000
    private var libro: Bool { testo.testo.utf8.count > Self.troppo }
    private var segno: Segnalibro { testi.segni[testo.id] ?? Segnalibro() }
    private var aperto: Bool { testi.aperto == testo.id }

    var body: some View {
        Screen {
            if let prova { LenteTesto(testo: brano, passo: testi.passo, da: prova) }
            if aperto || segno.byte > 0 { posizione }
            Panel {
                TextField("Titolo", text: $testo.titolo).font(.title3.weight(.semibold)).padding(.bottom, 10)
                if libro {
                    Text(byte.isEmpty ? "Apro il libro" : Leggere.brano(byte, segno.finito ? 0 : segno.byte, lungo: 700) + "…")
                        .foregroundStyle(byte.isEmpty ? Theme.dim : Theme.testo).lineLimit(prova == nil ? 12 : 4).frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    TextField("Scrivi o incolla qui", text: $testo.testo, axis: .vertical).lineLimit(prova == nil ? 8...18 : 4...8).focused($scrive)
                }
                if indice.capitoli.count > 1 {
                    Rule()
                    RigaScelta(titolo: "Capitolo", scelta: capitolo, voci: indice.capitoli.map { ($0.byte, $0.titolo, nil) })
                }
            }
            Panel {
                NamedSlider(title: "Passo", value: Binding(get: { Double(testi.passo) }, set: { testi.passo = Int($0) }), range: 60...240, step: 5, shown: "\(testi.passo) parole al minuto", low: "tortoise", high: "hare") { riapplica() }
                Rule()
                Text("Va avanti").padding(.bottom, 10)
                Linguette(scelta: Binding(get: { testi.modo }, set: { testi.modo = $0; riapplica() }), voci: ElencoTesti.Modo.allCases.map { ($0, $0.nome) })
                Rule()
                Text("Grandezza").padding(.bottom, 10)
                Linguette(scelta: Binding(get: { testi.carattere }, set: { testi.carattere = $0; riapplica() }), voci: [(18, "Piccola"), (22, "Media"), (26, "Grande")])
            }
            if let problema { Panel { ProblemBanner(text: problema) } }
            Button(!link.connected ? "Collega gli occhiali" : segno.aMeta ? "Continua dal \(Int(segno.parte * 100))%" : "Leggi sugli occhiali") { manda() }
                .buttonStyle(SignalButton()).disabled(!link.connected || vuoto)
            if segno.aMeta { Button("Ricomincia da capo") { vai(0) }.buttonStyle(QuietButton()) }
            Button(prova == nil ? "Provalo qui" : "Ferma la prova", action: provalo).buttonStyle(QuietButton()).disabled(vuoto)
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if testi.tutti.contains(where: { $0.id == testo.id }) {
                ToolbarItem(placement: .topBarTrailing) { Button { chiede = true } label: { Image(systemName: "trash") }.accessibilityLabel("Elimina") }
            }
        }
        .confirmationDialog("Eliminare questo testo?", isPresented: $chiede, titleVisibility: .visible) {
            Button("Elimina", role: .destructive) { let id = testo.id; testo.testo = ""; testo.titolo = ""; testi.togli(id); esci() }
        }
        // Mentre si scrive si aspetta una pausa.
        .task(id: testo.testo.utf8.count) {
            if !byte.isEmpty { try? await Task.sleep(for: .milliseconds(600)) }
            guard !Task.isCancelled else { return }
            let pronto = await Testi.pronto(testo.testo)
            let trovato = await Task.detached(priority: .utility) { Leggere.indice(pronto) }.value
            guard !Task.isCancelled else { return }
            (byte, indice) = (pronto, trovato)
        }
        .onDisappear(perform: salva)
    }

    /// Dove si è, e il telecomando mentre si legge.
    private var posizione: some View {
        Panel {
            HStack(alignment: .firstTextBaseline) {
                Text(segno.finito ? "Letto tutto" : "Letto il \(Int(segno.parte * 100))%").fontWeight(.medium)
                Spacer(minLength: 12)
                if !segno.finito, indice.parole > 0 {
                    Text("mancano \(Leggere.durata(parole: Int(Double(indice.parole) * (1 - segno.parte)), passo: testi.passo))").foregroundStyle(Theme.dim).multilineTextAlignment(.trailing)
                }
            }
            Tacche(quante: 50, piene: Int(segno.parte * 50)).padding(.top, 10)
            if aperto {
                HStack(spacing: 10) {
                    Button("Indietro") { salta(-30) }.accessibilityHint("Torna indietro di mezzo minuto")
                    Button("Avanti") { salta(60) }.accessibilityHint("Va avanti di un minuto")
                }
                .buttonStyle(QuietButton()).disabled(byte.isEmpty || !link.connected).padding(.top, 14)
                Text("Sugli occhiali un clic ferma e fa ripartire. La rotella va di una riga.").font(.footnote).foregroundStyle(Theme.dim).padding(.top, 12)
            }
        }
    }

    private var capitolo: Binding<Int> {
        Binding(get: { indice.capitolo(a: segno.byte)?.byte ?? -1 }, set: { vai($0) })
    }

    private var vuoto: Bool { !testo.testo.contains { !$0.isWhitespace } }
    private func salva() { if !vuoto, testi.tutti.first(where: { $0.id == testo.id }) != testo { testi.salva(testo) } }

    private func manda() {
        (scrive, problema) = (false, nil)
        salva()
        tenta { try await testi.manda(testo) }
    }

    private func vai(_ punto: Int) {
        (scrive, problema) = (false, nil)
        salva()
        tenta { try await testi.vai(testo, a: punto, su: max(byte.count, segno.lungo)) }
    }

    private func salta(_ secondi: Double) {
        vai(Leggere.salto(byte, segno.byte, secondi: secondi, passo: testi.passo))
    }

    private func riapplica() {
        guard aperto else { return }
        tenta { try await testi.riapplica() }
    }

    private func tenta(_ cosa: @escaping @MainActor () async throws -> Void) {
        Task { do { try await cosa() } catch { problema = error.localizedDescription } }
    }

    private func provalo() {
        scrive = false
        // Bastano le prime pagine da dove si è.
        if prova == nil { brano = byte.isEmpty ? String(testo.testo.prefix(4000)) : Leggere.brano(byte, segno.finito ? 0 : segno.byte, lungo: 4000) }
        withAnimation { prova = prova == nil ? Date() : nil }
    }
}

/// Come si vedrà sulla lente, col passo scelto: gli stessi tempi del firmware (`leggio.rs`).
struct LenteTesto: View {
    let testo: String
    let passo: Int
    let da: Date

    var body: some View {
        let parole = testo.split(whereSeparator: \.isWhitespace).map(String.init)
        TimelineView(.periodic(from: da, by: 0.05)) { adesso in
            let qui = Self.parola(parole, passo: passo, dopo: adesso.date.timeIntervalSince(da) - 1.2)
            // Una finestra di parole che va avanti a gruppi, così il testo resta fermo mentre si legge.
            let inizio = max(0, qui / 12 * 12 - 6), fine = min(parole.count, inizio + 30)
            Lente {
                Text(righe(parole, inizio..<max(inizio, fine), qui)).font(.lente(21)).lineSpacing(4).lineLimit(5).frame(height: 178, alignment: .topLeading).animation(.smooth(duration: 0.2), value: qui)
            }
        }
    }

    private func righe(_ parole: [String], _ quali: Range<Int>, _ qui: Int) -> AttributedString {
        quali.reduce(into: AttributedString()) { tutto, i in
            var una = AttributedString(parole[i])
            una.foregroundColor = Theme.lente.opacity(i < qui ? 0.47 : i == qui ? 1 : 0.73)
            tutto += una + AttributedString(" ")
        }
    }

    static func parola(_ parole: [String], passo: Int, dopo: TimeInterval) -> Int {
        let lettera = 60 / (Double(max(40, passo)) * 6)
        var resta = dopo
        for (i, parola) in parole.enumerated() {
            let coda = parola.last.map { ".!?…".contains($0) ? 6.0 : ",;:".contains($0) ? 3 : 0 } ?? 0
            resta -= (Double(parola.count) + 1 + coda) * lettera
            if resta < 0 { return i }
        }
        return max(0, parole.count - 1)
    }
}
