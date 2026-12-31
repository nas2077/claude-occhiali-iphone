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
                        NavigationLink { TestoView(testo: testo) } label: {
                            RowLabel(title: testo.nome, detail: testo.id == testi.aperto ? "Sugli occhiali, letto il \(Int(testi.letto * 100))%" : "\(testo.parole) parole, \(max(1, testo.parole / testi.passo)) min")
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            NavigationLink { TestoView(testo: Testi.Testo(titolo: "", testo: "")) } label: { Text("Nuovo testo") }.buttonStyle(SignalButton())
            Button("Apri un PDF o un file") { problema = nil; sceglie = true }.buttonStyle(QuietButton())
            if let problema { Panel { ProblemBanner(text: problema) } }
        }
        .navigationTitle("Testi").navigationBarTitleDisplayMode(.inline)
        .fileImporter(isPresented: $sceglie, allowedContentTypes: TestoDaFile.tipi) { esito in
            do {
                let testo = try TestoDaFile.leggi(try esito.get())
                testi.salva(testo)
                nuovo = testo
            } catch { problema = error.localizedDescription }
        }
        .navigationDestination(item: $nuovo) { TestoView(testo: $0) }
    }
}

/// Un testo: si scrive o si incolla, si prova il passo qui e si manda.
struct TestoView: View {
    @State var testo: Testi.Testo
    @State private var testi = Testi.shared
    @State private var link = GlassesLink.shared
    @State private var prova: Date?
    @State private var problema: String?
    @State private var chiede = false
    @FocusState private var scrive: Bool
    @Environment(\.dismiss) private var esci

    var body: some View {
        Screen {
            if let prova { LenteTesto(testo: testo.testo, passo: testi.passo, da: prova) }
            Panel {
                TextField("Titolo", text: $testo.titolo).font(.title3.weight(.semibold)).padding(.bottom, 10)
                TextField("Scrivi o incolla qui", text: $testo.testo, axis: .vertical).lineLimit(prova == nil ? 8...18 : 4...8).focused($scrive)
            }
            Panel {
                NamedSlider(title: "Passo", value: Binding(get: { Double(testi.passo) }, set: { testi.passo = Int($0) }), range: 60...240, step: 5, shown: "\(testi.passo) parole al minuto", low: "tortoise", high: "hare") {}
                Rule()
                Text("Grandezza").padding(.bottom, 10)
                Linguette(scelta: Binding(get: { testi.carattere }, set: { testi.carattere = $0 }), voci: [(18, "Piccola"), (22, "Media"), (26, "Grande")])
            }
            if let problema { Panel { ProblemBanner(text: problema) } }
            Button(link.connected ? "Leggi sugli occhiali" : "Collega gli occhiali") { manda() }
                .buttonStyle(SignalButton()).disabled(!link.connected || vuoto)
            Button(prova == nil ? "Provalo qui" : "Ferma la prova") { scrive = false; withAnimation { prova = prova == nil ? Date() : nil } }.buttonStyle(QuietButton()).disabled(vuoto)
            if testi.aperto == testo.id {
                VStack(spacing: 8) {
                    Tacche(quante: 50, piene: Int(testi.letto * 50))
                    Text("Letto il \(Int(testi.letto * 100))%. Clic: fermo e via. Gira: una riga indietro o avanti.").font(.footnote).foregroundStyle(Theme.dim)
                }
                .padding(.horizontal, 6).padding(.top, 6)
            }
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
        .onDisappear(perform: salva)
    }

    private var vuoto: Bool { testo.testo.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    private func salva() { if !vuoto, testi.tutti.first(where: { $0.id == testo.id }) != testo { testi.salva(testo) } }

    private func manda() {
        (scrive, problema) = (false, nil)
        salva()
        Task { do { try await testi.manda(testo) } catch { problema = error.localizedDescription } }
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
                Text(righe(parole, inizio..<max(inizio, fine), qui)).font(.title2.weight(.medium)).lineSpacing(5).lineLimit(6).frame(height: 178, alignment: .topLeading).animation(.smooth(duration: 0.2), value: qui)
            }
        }
    }

    private func righe(_ parole: [String], _ quali: Range<Int>, _ qui: Int) -> AttributedString {
        quali.reduce(into: AttributedString()) { tutto, i in
            var una = AttributedString(parole[i])
            una.foregroundColor = Theme.lente.opacity(i < qui ? 0.4 : i == qui ? 1 : 0.72)
            if i == qui { una.underlineStyle = .single }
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
