import SafariServices
import SwiftUI

/// L'IA: con quale conto risponde, e la conversazione. Si scrive qui o la si chiama a voce dagli occhiali.
struct IAView: View {
    @State private var chat = Chat.shared
    @State private var elenco = false
    @State private var scritto = ""
    @State private var pensa = false
    @State private var intanto = ""
    @State private var conti = ContiIA.shared
    @State private var schede = ProactiveCards.shared
    @State private var pausa = ListeningPause.shared
    @State private var frase = WakePhrase.shared
    @State private var lettura = LetturaVoce.shared
    @FocusState private var scrive: Bool
    private static let spunti = ["Portami a casa", "Cosa ho domani?", "Timer da 10 minuti", "Che tempo fa stasera?"]

    private var battute: [Chat.Detto] { chat.adesso }

    var body: some View {
        NavigationStack {
            ScrollViewReader { scorri in
                Screen {
                    if battute.isEmpty { benvenuto } else {
                        ForEach(battute) { riga($0) }
                        if pensa {
                            HStack(spacing: 10) { ProgressView(); Text(intanto.isEmpty ? "Ci penso" : intanto).foregroundStyle(Theme.dim) }.padding(.horizontal, 6)
                        }
                        Color.clear.frame(height: 1).id("fondo")
                    }
                }
                .onChange(of: battute) { _, _ in withAnimation(.smooth) { scorri.scrollTo("fondo", anchor: .bottom) } }
                .onChange(of: pensa) { _, _ in withAnimation(.smooth) { scorri.scrollTo("fondo", anchor: .bottom) } }
            }
            .navigationTitle(battute.isEmpty ? "IA" : conti.nome).navigationBarTitleDisplayMode(battute.isEmpty ? .large : .inline)
            .toolbar {
                if !chat.tutte.isEmpty {
                    ToolbarItem(placement: .topBarLeading) { Button { elenco = true } label: { Image(systemName: "clock.arrow.circlepath") }.accessibilityLabel("Le tue chat") }
                }
                if !battute.isEmpty {
                    ToolbarItem(placement: .topBarTrailing) { Button { withAnimation(.smooth) { chat.nuova() } } label: { Image(systemName: "square.and.pencil") }.accessibilityLabel("Nuova chat") }
                }
            }
            .safeAreaInset(edge: .bottom) { if conti.quale != nil { campo } }
            .task { await conti.guarda() }
            .sheet(isPresented: $elenco) { ElencoChat() }
        }
    }

    @ViewBuilder
    private var benvenuto: some View {
        ContiPannello()
        if conti.quale != nil { hey; prove; SicurePannello() }
    }

    @ViewBuilder
    private var hey: some View {
        GroupName("Dagli occhiali")
        Panel {
            Toggle(isOn: Binding(get: { schede.on }, set: { acceso in if acceso { schede.switchOn() } else { schede.on = false } })) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("«\(frase.phrase)»").fontWeight(.medium)
                    Text(stato).font(.footnote).foregroundStyle(Theme.dim)
                }
            }
            if let problema = schede.problem {
                Rule()
                ProblemBanner(text: problema)
            }
            if schede.on {
                Rule()
                Button { pausa.isPaused ? pausa.resume() : pausa.pause(minutes: 30) } label: {
                    RowLabel(symbol: pausa.isPaused ? "play.circle" : "pause.circle", title: pausa.isPaused ? "Riprendi ad ascoltare" : "Pausa di 30 minuti", leads: false)
                }
                .buttonStyle(.plain)
            }
            Rule()
            Toggle(isOn: $lettura.accesa) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Leggi le risposte a voce").fontWeight(.medium)
                    Text("Nelle cuffie, o dal telefono").font(.footnote).foregroundStyle(Theme.dim)
                }
            }
        }
        if let scheda = schede.latest {
            GroupName("L’ultima cosa detta sulla lente")
            Lente { Text(scheda.text).font(.lente(21)).lineSpacing(5) }
        }
    }

    @ViewBuilder
    private var prove: some View {
        GroupName("Prova a chiedere")
        Panel {
            ForEach(Array(Self.spunti.enumerated()), id: \.offset) { n, spunto in
                if n > 0 { Rule() }
                Button { manda(spunto) } label: {
                    HStack { Text(spunto).foregroundStyle(Theme.testo).fontWeight(.medium); Spacer(); Image(systemName: "arrow.up.right").font(.footnote.weight(.semibold)).foregroundStyle(Theme.dim) }
                        .frame(minHeight: 32).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
    }

    private var stato: String {
        if !schede.on { return "Spento: puoi chiamare con due clic" }
        if pausa.isPaused { return "In pausa" }
        return schede.listening ? "Ti ascolta dagli occhiali" : "Aspetta gli occhiali"
    }

    @ViewBuilder
    private func riga(_ battuta: Chat.Detto) -> some View {
        if battuta.mia {
            Text(battuta.testo).font(.title3).foregroundStyle(Theme.sopra).padding(.horizontal, 20).padding(.vertical, 13)
                .background(Theme.signal, in: RoundedRectangle(cornerRadius: 26, style: .continuous))
                .frame(maxWidth: .infinity, alignment: .trailing).padding(.leading, 50)
        } else {
            Text(battuta.testo).font(.title3).textSelection(.enabled).padding(.horizontal, 6).padding(.bottom, 8).frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var campo: some View {
        HStack(spacing: 8) {
            TextField("Chiedi a \(conti.nome)", text: $scritto, axis: .vertical).lineLimit(1...4).focused($scrive).submitLabel(.send)
                .onChange(of: scritto) { _, nuovo in if nuovo.hasSuffix("\n") { manda(nuovo) } }
            Button { manda(scritto) } label: { Image(systemName: "arrow.up").font(.headline).foregroundStyle(Theme.sopra).frame(width: 46, height: 46).background(Theme.signal, in: Circle()) }
                .disabled(pensa).accessibilityLabel("Manda")
        }
        .padding(.leading, 22).padding(6)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 29, style: .continuous))
        .shadow(color: .black.opacity(0.1), radius: 18, y: 8)
        .padding(.horizontal, 18).padding(.bottom, 8)
    }

    private func manda(_ testo: String) {
        let testo = testo.trimmingCharacters(in: .whitespacesAndNewlines)
        scritto = ""
        guard !testo.isEmpty, !pensa else { return }
        (scrive, pensa, intanto) = (false, true, "")
        let prima = chat.prima(), ia = conti.quale?.rawValue ?? ""
        chat.aggiungi(mia: true, testo, ia: ia)
        let questa = chat.aperta
        Task {
            var detto: String
            do {
                guard let mente = Brain.current else { throw RelayError.badURL }
                if !prima.isEmpty {
                    await PhoneBrain.shared.mind.riprendi(prima)
                    await PhoneBrain.shared.setup.filo.riprendi(prima)
                }
                detto = try await mente.ask(testo)
            } catch { detto = RelayCall.problem(error) ?? "Non è andata. Riprova." }
            // Se intanto se n'è aperta un'altra, la risposta va comunque in quella giusta.
            chat.aggiungi(mia: false, detto, ia: ia, in: questa)
            pensa = false
        }
    }
}

/// Le chat di prima: si riaprono e si continuano da dove erano.
private struct ElencoChat: View {
    @State private var chat = Chat.shared
    @State private var cerca = ""
    @State private var chiede = false
    @Environment(\.dismiss) private var chiudi

    private var trovate: [Chat.Una] {
        let parola = cerca.trimmingCharacters(in: .whitespaces)
        return parola.isEmpty ? chat.tutte : chat.tutte.filter { una in una.detti.contains { $0.testo.localizedStandardContains(parola) } }
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 14) {
                Text("Le tue chat").font(.title2.weight(.semibold)).padding(.horizontal, 6)
                HStack(spacing: 10) {
                    Image(systemName: "magnifyingglass").foregroundStyle(Theme.dim)
                    TextField("Cerca", text: $cerca).submitLabel(.search)
                }
                .padding(.horizontal, 18).frame(height: 50).background(Theme.surface, in: Capsule())
                ForEach(trovate) { una in
                    Panel(padding: 0) {
                        HStack(spacing: 0) {
                            Button { chat.apri(una); chiudi() } label: {
                                HStack(spacing: 14) {
                                    if let ia = IA(rawValue: una.ia) { Marchio(ia: ia, lato: 40) }
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(una.titolo).fontWeight(.medium).foregroundStyle(Theme.testo).lineLimit(2).multilineTextAlignment(.leading)
                                        Text(una.quando, format: .dateTime.day().month(.wide).hour().minute().locale(Locale(identifier: "it_IT"))).font(.footnote).foregroundStyle(Theme.dim)
                                    }
                                    Spacer(minLength: 0)
                                }
                                .padding(.leading, 18).padding(.vertical, 14).contentShape(Rectangle())
                            }
                            .buttonStyle(Premuto())
                            Button { withAnimation(.smooth) { chat.togli(una.id) } } label: { Image(systemName: "trash").foregroundStyle(Theme.dim).frame(width: 52, height: 60).contentShape(Rectangle()) }
                                .buttonStyle(Premuto()).accessibilityLabel("Elimina \(una.titolo)")
                        }
                    }
                }
                if trovate.isEmpty { Text("Nessuna chat con queste parole.").foregroundStyle(Theme.dim).padding(.horizontal, 6) }
                if cerca.isEmpty, chat.tutte.count > 1 { Button("Elimina tutte") { chiede = true }.buttonStyle(QuietButton(colour: Theme.alarm)).padding(.top, 6) }
            }
            .padding(.horizontal, 18).padding(.top, 30).padding(.bottom, 24)
        }
        .scrollDismissesKeyboard(.interactively)
        .confirmationDialog("Eliminare tutte le chat?", isPresented: $chiede, titleVisibility: .visible) {
            Button("Elimina", role: .destructive) { chat.toglile(); chiudi() }
        } message: { Text("Spariscono da questo telefono e non si recuperano.") }
        .presentationDetents([.medium, .large]).presentationDragIndicator(.visible).presentationCornerRadius(36).presentationBackground(Theme.ink)
        .conAspetto()
    }
}

/// I limiti dell'IA: ci sono, si vedono, e chi vuole li toglie.
private struct SicurePannello: View {
    @State private var conti = ContiIA.shared
    @State private var limiti = PhoneBrain.shared.setup.limiti

    var body: some View {
        GroupName("Limiti")
        Panel {
            RigaScelta(titolo: "Domande al giorno", sotto: limiti.alGiorno == nil ? "" : "Oggi \(limiti.fatteOggi())", scelta: $limiti.alGiorno, voci: [(nil, "Senza limite", nil), (20, "20", nil), (50, "50", nil), (100, "100", nil)])
            Rule()
            Toggle(isOn: $limiti.comanda) { Text("Può comandare gli occhiali").fontWeight(.medium) }
            if conti.quale == .chatgpt {
                Rule()
                Toggle(isOn: $limiti.impegni) { Text("Può vedere i tuoi impegni").fontWeight(.medium) }
                Rule()
                Toggle(isOn: $limiti.luogo) { Text("Può sapere dove sei").fontWeight(.medium) }
            }
        }
        .onChange(of: limiti) { _, nuovi in PhoneBrain.shared.setup.limiti = nuovi }
        .onAppear { limiti = PhoneBrain.shared.setup.limiti }
        if conti.quale == .claude {
            Text("Prima di mandare, cancellare o cambiare qualcosa Claude ti chiede conferma: basta dire sì.").font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
        }
    }
}

/// Le due IA: un tocco per entrare, un tocco per farle rispondere.
private struct ContiPannello: View {
    @State private var conti = ContiIA.shared
    @State private var aperto: IA?

    var body: some View {
        Panel(padding: 0) {
            ForEach(IA.allCases) { ia in
                if ia != IA.allCases.first { Rectangle().fill(Theme.line).frame(height: 1).padding(.leading, 78).padding(.trailing, 18) }
                riga(ia)
            }
        }
        .sensoryFeedback(.selection, trigger: conti.quale)
        .animation(.snappy, value: conti.quale)
        .animation(.smooth, value: conti.entra)
        if let problema = conti.problema { Panel { ProblemBanner(text: problema) } }
        if conti.quale == nil {
            Text("Tocca e accedi col tuo abbonamento. La password la scrivi solo sul loro sito.").font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
        }
        Color.clear.frame(height: 0)
            .sheet(item: $aperto) { FoglioConto(ia: $0) }
            .sheet(item: $conti.pagina, onDismiss: conti.chiusa) { PaginaSicura(url: $0.id).ignoresSafeArea() }
    }

    private func riga(_ ia: IA) -> some View {
        let scelta = conti.quale == ia
        return HStack(spacing: 0) {
            Button { conti.tocca(ia) } label: {
                HStack(spacing: 14) {
                    Marchio(ia: ia)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(ia.nome).font(.title3.weight(.semibold)).foregroundStyle(Theme.testo)
                        Text(sotto(ia)).font(.footnote).foregroundStyle(Theme.dim).lineLimit(1).truncationMode(.middle)
                    }
                    Spacer(minLength: 8)
                    if conti.entra == ia { ProgressView() } else if !conti.collegata(ia) {
                        Text("Accedi").font(.subheadline.weight(.semibold)).foregroundStyle(Theme.sopra).padding(.horizontal, 18).frame(height: 38).background(Theme.signal, in: Capsule())
                    } else {
                        Image(systemName: scelta ? "checkmark.circle.fill" : "circle").font(.title2).foregroundStyle(scelta ? Theme.testo : Theme.tacca)
                            .contentTransition(.symbolEffect(.replace)).accessibilityHidden(true)
                    }
                }
                .padding(.leading, 18).padding(.vertical, 16).contentShape(Rectangle())
            }
            .buttonStyle(Premuto()).accessibilityAddTraits(scelta ? .isSelected : [])
            if conti.collegata(ia) {
                Button { aperto = ia } label: { Image(systemName: "ellipsis").font(.body.weight(.semibold)).foregroundStyle(Theme.dim).frame(width: 48, height: 60).contentShape(Rectangle()) }
                    .buttonStyle(Premuto()).accessibilityLabel("Conto di \(ia.nome)")
            }
        }
        .padding(.trailing, conti.collegata(ia) ? 4 : 18)
    }

    private func sotto(_ ia: IA) -> String {
        if conti.entra == ia { return "Finisci sulla pagina di \(ia.nome)" }
        switch conti.stato(ia) {
        case .fuori: return ia == .claude ? "Abbonamento Claude" : "Abbonamento Plus o Pro"
        case .controllo: return "Collegato"
        case .dentro(let chi): return conti.quale == ia ? "Risponde adesso" : chi.isEmpty ? "Collegato" : "Collegato, tocca per usarlo"
        }
    }
}

/// Il logo vero, nel suo colore.
struct Marchio: View {
    let ia: IA
    var lato: CGFloat = 46
    var body: some View {
        Image(ia.rawValue).resizable().scaledToFit().frame(width: lato * 0.58, height: lato * 0.58)
            .foregroundStyle(ia == .claude ? Color(red: 0.851, green: 0.467, blue: 0.341) : Theme.testo)
            .frame(width: lato, height: lato)
            .background(Theme.ink, in: RoundedRectangle(cornerRadius: lato * 0.3, style: .continuous))
            .accessibilityHidden(true)
    }
}

/// Il conto di una delle due: chi è, quale modello, e come uscire.
private struct FoglioConto: View {
    let ia: IA
    @State private var conti = ContiIA.shared
    @State private var modelli = PhoneBrain.shared.setup.conto.elenco
    @Environment(\.dismiss) private var chiudi

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                HStack(spacing: 14) {
                    Marchio(ia: ia, lato: 56)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(ia.nome).font(.title2.weight(.semibold))
                        if case .dentro(let chi) = conti.stato(ia), !chi.isEmpty { Text(chi).font(.subheadline).foregroundStyle(Theme.dim).lineLimit(1).truncationMode(.middle) }
                    }
                }
                .padding(.horizontal, 6).padding(.bottom, 6)
                if ia == .chatgpt {
                    if modelli.count > 1 {
                        Panel { RigaScelta(titolo: "Modello", scelta: Binding(get: { PhoneBrain.shared.setup.conto.modello ?? "" }, set: { conti.modello($0) }), voci: modelli.map { ($0.id, $0.nome, nil) }) }
                    }
                    Panel {
                        Link(destination: URL(string: "https://chatgpt.com/settings/usage")!) { RowLabel(symbol: "chart.bar", title: "Quanto ne hai usato", detail: "Si apre su chatgpt.com") }
                        Rule()
                        Button { chiudi(); conti.collega(.chatgpt, nuovo: true) } label: { RowLabel(symbol: "person.crop.circle", title: "Usa un altro conto") }.buttonStyle(Premuto())
                    }
                    Text("A ChatGPT vanno le domande, la città e l’ora. Gli impegni solo quando chiedi di loro.").font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
                    Button("Esci") { chiudi(); conti.esciDaChatGPT() }.buttonStyle(QuietButton(colour: Theme.alarm))
                } else {
                    Text("È il tuo Claude di sempre, con la tua memoria e i tuoi connettori.").foregroundStyle(Theme.dim).padding(.horizontal, 6)
                    Button("Accedi di nuovo o cambia conto") { chiudi(); Task { try? await Task.sleep(for: .seconds(0.6)); conti.collega(.claude) } }.buttonStyle(QuietButton())
                }
            }
            .padding(.horizontal, 18).padding(.top, 30).padding(.bottom, 12)
        }
        .scrollBounceBehavior(.basedOnSize)
        .task { if ia == .chatgpt, let nuovi = try? await PhoneBrain.shared.setup.conto.modelli() { modelli = nuovi } }
        .presentationDetents(ia == .chatgpt ? [.height(470)] : [.height(270)])
        .presentationDragIndicator(.visible).presentationCornerRadius(36).presentationBackground(Theme.ink)
        .conAspetto()
    }
}

/// Una pagina di Safari dentro l'app: l'app non vede quello che ci si scrive.
private struct PaginaSicura: UIViewControllerRepresentable {
    let url: URL
    func makeUIViewController(context: Context) -> SFSafariViewController { SFSafariViewController(url: url) }
    func updateUIViewController(_ pagina: SFSafariViewController, context: Context) {}
}
