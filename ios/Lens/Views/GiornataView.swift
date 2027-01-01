import SwiftUI

/// La giornata: quello che si è detto, in momenti, coi riassunti e le cose da ricordare. Sta tutto su questo telefono.
struct GiornataView: View {
    @State private var viva = GiornataViva.shared
    @State private var pausa = ListeningPause.shared
    @State private var link = GlassesLink.shared
    @State private var giorno = ""
    @State private var scritto = ""
    @State private var risposta: String?
    @State private var domanda = ""
    @State private var pensa = false
    @FocusState private var scrive: Bool

    private var quale: String { giorno.isEmpty ? viva.oggiGiorno : giorno }
    private var oggi: Bool { quale == viva.oggiGiorno }

    var body: some View {
        NavigationStack {
            let momenti = viva.momenti(quale).filter { !$0.righe.isEmpty }
            let mostrati = Giornata.cerca(momenti, scritto)
            Screen {
                ascolto
                riga(momenti)
                chiedi
                if let problema = viva.problema { Text(problema).font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6) }
                daRicordare(momenti)
                if mostrati.isEmpty {
                    Text(momenti.isEmpty ? (viva.attiva ? "Ancora niente." : "Accendi l’ascolto e quello che dici\ndiventa la tua giornata.") : "Niente con queste parole.\nPremi la freccia per chiederlo a \(ContiIA.shared.nome).")
                        .multilineTextAlignment(.center).foregroundStyle(Theme.dim).frame(maxWidth: .infinity).padding(.vertical, 36)
                } else {
                    GroupName("Momenti")
                    Panel {
                        ForEach(mostrati.reversed()) { m in
                            if m.id != mostrati.last?.id { Rule() }
                            NavigationLink { MomentoView(id: m.id, giorno: quale) } label: { RigaMomento(m: m) }.buttonStyle(.plain)
                        }
                    }
                }
            }
            .navigationTitle(titolo)
            .toolbar {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    Button { sposta(1) } label: { Image(systemName: "chevron.left") }.disabled(vicino(1) == nil).accessibilityLabel("Giorno prima")
                    Button { sposta(-1) } label: { Image(systemName: "chevron.right") }.disabled(oggi).accessibilityLabel("Giorno dopo")
                }
            }
        }
    }

    private var titolo: String {
        if oggi { return "Life Log" }
        return data(quale).map { let t = Giornata.giornoParlato($0); return t.prefix(1).uppercased() + t.dropFirst() } ?? quale
    }

    private func data(_ giorno: String) -> Date? {
        let p = giorno.split(separator: "-").compactMap { Int($0) }
        return p.count == 3 ? Calendar.current.date(from: DateComponents(year: p[0], month: p[1], day: p[2], hour: 12)) : nil
    }

    private func vicino(_ passo: Int) -> String? {
        let tutti = (viva.giorni.contains(viva.oggiGiorno) ? [] : [viva.oggiGiorno]) + viva.giorni
        guard let i = tutti.firstIndex(of: quale), tutti.indices.contains(i + passo) else { return nil }
        return tutti[i + passo]
    }

    private func sposta(_ passo: Int) {
        guard let nuovo = vicino(passo) else { return }
        giorno = nuovo == viva.oggiGiorno ? "" : nuovo
        risposta = nil
    }

    private var stato: String {
        if !viva.attiva { return "Spento" }
        if pausa.isPaused { return "In pausa" }
        if link.connected, link.altroSistema { return "Serve il nostro sistema" }
        return link.connected ? "In ascolto dagli occhiali" : "Aspetto gli occhiali"
    }

    @ViewBuilder
    private var ascolto: some View {
        if oggi {
            Toggle(isOn: Binding(get: { viva.attiva }, set: { viva.attiva = $0 })) {
                HStack(spacing: 8) {
                    if viva.attiva, link.connected, !link.altroSistema, !pausa.isPaused { Circle().fill(Theme.ok).frame(width: 8, height: 8).accessibilityHidden(true) }
                    Text(stato).foregroundStyle(Theme.dim)
                }
            }
            .padding(.horizontal, 6)
        }
    }

    private func riga(_ momenti: [Momento]) -> some View {
        let calendario = Calendar.current, giorno = data(quale) ?? Date()
        let sei = calendario.date(bySettingHour: 6, minute: 0, second: 0, of: giorno) ?? giorno
        let da = min(sei, momenti.first?.da ?? sei), a = calendario.startOfDay(for: giorno).addingTimeInterval(86_400)
        let adesso = Int(Date().timeIntervalSince(da) / a.timeIntervalSince(da) * 56)
        return VStack(spacing: 6) {
            Tacche(quante: 56, segno: oggi ? adesso : nil, altezze: Giornata.fette(momenti, da: da, a: a, quante: 56), alta: 54)
            HStack {
                Text(Giornata.ora(da))
                Spacer()
                Text("24:00")
            }
            .font(Theme.readout(.footnote)).foregroundStyle(Theme.dim)
        }
        .padding(.horizontal, 4)
        .accessibilityElement()
        .accessibilityLabel("\(momenti.count) momenti")
    }

    @ViewBuilder
    private var chiedi: some View {
        HStack(spacing: 8) {
            TextField("Cerca o chiedi", text: $scritto).focused($scrive).submitLabel(.send).onSubmit(manda)
            Button(action: manda) { Image(systemName: "arrow.up").font(.headline).foregroundStyle(Theme.sopra).frame(width: 44, height: 44).background(Theme.signal, in: Circle()) }
                .accessibilityLabel("Chiedi a \(ContiIA.shared.nome)")
        }
        .padding(.leading, 20).padding(5)
        .background(Theme.surface, in: Capsule())
        if pensa || risposta != nil {
            Panel {
                Text(domanda).font(.subheadline).foregroundStyle(Theme.dim)
                if pensa { ProgressView().padding(.top, 10) } else { Text(risposta ?? "").font(.title3.weight(.medium)).textSelection(.enabled).padding(.top, 4) }
            }
        }
    }

    private func manda() {
        let testo = scritto.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !testo.isEmpty, !pensa else { return }
        (domanda, scritto, scrive, pensa, risposta) = (testo, "", false, true, nil)
        Task {
            do { risposta = try await viva.chiedi(testo) } catch { risposta = error.localizedDescription }
            pensa = false
        }
    }

    @ViewBuilder
    private func daRicordare(_ momenti: [Momento]) -> some View {
        let cose = momenti.flatMap { m in m.ricorda.indices.filter { !m.ricorda[$0].fatta }.map { (m, $0) } }
        if !cose.isEmpty, scritto.isEmpty {
            GroupName("Da ricordare")
            Panel {
                ForEach(Array(cose.enumerated()), id: \.offset) { n, cosa in
                    if n > 0 { Rule() }
                    Spunta(cosa: cosa.0.ricorda[cosa.1]) { viva.spunta(cosa.0, cosa.1) }
                }
            }
        }
    }
}

private struct Spunta: View {
    let cosa: Momento.Cosa
    let tocca: () -> Void
    var body: some View {
        Button(action: tocca) {
            HStack(spacing: 14) {
                Image(systemName: cosa.fatta ? "checkmark.circle.fill" : "circle").font(.title3).foregroundStyle(cosa.fatta ? Theme.testo : Theme.tacca)
                Text(cosa.testo).foregroundStyle(cosa.fatta ? Theme.dim : Theme.testo).multilineTextAlignment(.leading)
                Spacer(minLength: 0)
            }
            .frame(minHeight: 32).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(cosa.fatta ? .isSelected : [])
    }
}

private struct RigaMomento: View {
    let m: Momento
    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 14) {
            Text(Giornata.ora(m.da)).font(Theme.readout(.subheadline)).foregroundStyle(Theme.dim)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    if m.registrata { Image(systemName: "mic").font(.footnote).foregroundStyle(Theme.dim).accessibilityLabel("Trascrizione") }
                    Text(m.nome).fontWeight(.semibold)
                }
                Text(!m.breve.isEmpty ? m.breve : m.fermo ? durata : "Adesso").font(.subheadline).foregroundStyle(Theme.dim)
            }
            .multilineTextAlignment(.leading)
            Spacer(minLength: 4)
            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Theme.dim).accessibilityHidden(true)
        }
        .foregroundStyle(Theme.testo).contentShape(Rectangle())
    }

    private var durata: String {
        let minuti = Int((m.a.timeIntervalSince(m.da) / 60).rounded())
        return minuti < 1 ? "Meno di un minuto" : "\(minuti) min"
    }
}

/// Un momento intero: riassunto, cose da ricordare, tutte le parole.
struct MomentoView: View {
    let id: String
    let giorno: String
    @State private var viva = GiornataViva.shared
    @State private var chiede = false
    @Environment(\.dismiss) private var esci

    var body: some View {
        Screen {
            if let m = viva.momento(id, giorno) {
                Text("\(Giornata.ora(m.da)) · \(Giornata.ora(m.a))").font(Theme.readout(.subheadline)).foregroundStyle(Theme.dim).padding(.horizontal, 4)
                Text(m.nome).font(Theme.titolo).padding(.horizontal, 4)
                if !m.breve.isEmpty { Text(m.breve).font(.title3).padding(.horizontal, 4) }
                if m.fermo, !m.riassunto, viva.problema == nil { ProgressView().frame(maxWidth: .infinity).padding() }
                if !m.ricorda.isEmpty {
                    Panel {
                        ForEach(m.ricorda.indices, id: \.self) { i in
                            if i > 0 { Rule() }
                            Spunta(cosa: m.ricorda[i]) { viva.spunta(m, i) }
                        }
                    }
                }
                GroupName("Le parole")
                Panel {
                    VStack(alignment: .leading, spacing: 14) {
                        ForEach(Array(m.righe.enumerated()), id: \.offset) { n, riga in
                            VStack(alignment: .leading, spacing: 1) {
                                if n == 0 || m.righe[n - 1].chi != riga.chi { Text(nome(riga.chi)).font(.footnote.weight(.semibold)).foregroundStyle(Theme.dim) }
                                Text(riga.testo).textSelection(.enabled)
                            }
                        }
                    }
                }
                HStack(spacing: 10) {
                    ShareLink(item: ([m.nome, m.breve].filter { !$0.isEmpty } + [m.testo()]).joined(separator: "\n\n")) { Label("Condividi", systemImage: "square.and.arrow.up") }.buttonStyle(QuietButton())
                    Button("Dimentica") { chiede = true }.buttonStyle(QuietButton(colour: Theme.alarm))
                }
                .confirmationDialog("Cancellare questo momento da questo telefono? Non si recupera.", isPresented: $chiede, titleVisibility: .visible) {
                    Button("Cancella", role: .destructive) {
                        esci()
                        viva.dimentica(m)
                    }
                }
            }
        }
        .navigationBarTitleDisplayMode(.inline)
    }

    private func nome(_ chi: Momento.Chi) -> String { chi == .tu ? "Tu" : chi == .altri ? "Altri" : "Voce" }
}

/// Trascrivi: si preme, si parla, e resta un testo col riassunto. Sente dal microfono degli occhiali.
struct TrascriviView: View {
    @State private var viva = GiornataViva.shared
    @State private var link = GlassesLink.shared
    @State private var fatta: String?

    private var tutte: [(giorno: String, m: Momento)] {
        viva.giorni.prefix(30).flatMap { g in viva.momenti(g).filter { $0.registrata && $0.fermo }.reversed().map { (g, $0) } }
    }

    var body: some View {
        let corrente = viva.registrazione.flatMap { id in viva.oggi.first { $0.id == id } }
        Screen {
            if let corrente {
                VStack(alignment: .leading, spacing: 14) {
                    if corrente.righe.isEmpty { Text("Ti ascolto").foregroundStyle(Theme.dim) }
                    ForEach(Array(corrente.righe.suffix(8).enumerated()), id: \.offset) { n, riga in
                        Text(riga.testo).foregroundStyle(n == min(8, corrente.righe.count) - 1 ? Theme.testo : Theme.dim)
                    }
                }
                .font(.title2.weight(.semibold)).padding(4)
            } else if tutte.isEmpty {
                Text("Premi il tasto e parla.\nLe parole escono qui e sulla lente.").multilineTextAlignment(.center).foregroundStyle(Theme.dim).frame(maxWidth: .infinity).padding(.vertical, 60)
            } else {
                Panel {
                    ForEach(Array(tutte.enumerated()), id: \.element.m.id) { n, una in
                        if n > 0 { Rule() }
                        NavigationLink { MomentoView(id: una.m.id, giorno: una.giorno) } label: {
                            RowLabel(title: una.m.nome, detail: "\(Giornata.giornoParlato(una.m.da)), \(Giornata.ora(una.m.da))")
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
        .navigationTitle("Trascrivi")
        .navigationBarTitleDisplayMode(.inline)
        .navigationDestination(item: $fatta) { MomentoView(id: $0, giorno: viva.oggiGiorno) }
        .safeAreaInset(edge: .bottom) {
            HStack(spacing: 16) {
                if let corrente {
                    TimelineView(.periodic(from: .now, by: 1)) { ora in
                        let s = max(0, Int(ora.date.timeIntervalSince(corrente.da)))
                        Text(viva.finisce ? "Ultime parole…" : String(format: "%d:%02d", s / 60, s % 60)).font(Theme.readout(.title3, weight: .medium))
                    }
                } else {
                    Text(!link.connected ? "Collega gli occhiali" : link.altroSistema ? "Serve il nostro sistema" : "Pronto").foregroundStyle(Theme.dim)
                }
                Spacer()
                Button {
                    if corrente == nil { viva.trascrivi() } else { Task { fatta = await viva.basta() } }
                } label: {
                    RoundedRectangle(cornerRadius: corrente == nil ? 13 : 6).fill(Theme.alarm).frame(width: corrente == nil ? 26 : 22, height: corrente == nil ? 26 : 22)
                        .frame(width: 64, height: 64).background(Theme.signal, in: Circle())
                }
                .disabled(viva.finisce || (corrente == nil && (!link.connected || link.altroSistema)))
                .accessibilityLabel(corrente == nil ? "Trascrivi" : "Ferma")
            }
            .padding(.leading, 22).padding(12)
            .background(Theme.surface, in: Capsule())
            .shadow(color: .black.opacity(0.08), radius: 16, y: 6)
            .padding(.horizontal, 18).padding(.bottom, 8)
        }
    }
}
