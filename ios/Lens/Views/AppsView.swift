import SwiftUI

/// Le app degli occhiali: si riordinano trascinandole, se ne aggiungono altre, e si sceglie cosa c'è sulla lente.
struct AppsView: View {
    @State private var vai = Vai.shared
    @State private var mie = HostedApps.shared
    @State private var conti = ContiIA.shared
    @State private var sopra: Vai.Pagina?
    @AppStorage(BrainMode.key) private var brain = ""
    private let colonne = Array(repeating: GridItem(.flexible(), spacing: 16, alignment: .top), count: 4)

    var body: some View {
        @Bindable var vai = vai
        NavigationStack(path: $vai.app) {
            Screen {
                LazyVGrid(columns: colonne, spacing: 22) {
                    ForEach(vai.ordine) { pagina in
                        Button { vai.apri(pagina) } label: { Tessera(nome: pagina.nome, segno: pagina.segno) }
                            .buttonStyle(.plain)
                            .scaleEffect(sopra == pagina ? 1.08 : 1)
                            .draggable(pagina.rawValue) { Image(systemName: pagina.segno).font(.title).frame(width: 78, height: 78).background(Theme.surface, in: RoundedRectangle(cornerRadius: 24, style: .continuous)) }
                            .dropDestination(for: String.self) { portate, _ in
                                guard let da = portate.first.flatMap(Vai.Pagina.init(rawValue:)) else { return false }
                                withAnimation(.spring(duration: 0.4, bounce: 0.25)) { vai.sposta(da, su: pagina) }
                                return true
                            } isTargeted: { dentro in
                                withAnimation(.spring(duration: 0.25)) { if dentro { sopra = pagina } else if sopra == pagina { sopra = nil } }
                            }
                    }
                    if brain != BrainMode.phone.rawValue {
                        Button { vai.apri(.riunioni) } label: { Tessera(nome: "Riunioni", segno: Vai.Pagina.riunioni.segno) }.buttonStyle(.plain)
                    }
                }
                .padding(.top, 8)

                if !mie.apps.isEmpty {
                    GroupName("Fatte da te")
                    LazyVGrid(columns: colonne, spacing: 22) {
                        ForEach(mie.apps) { una in
                            NavigationLink { MiaAppView(id: una.id) } label: { Tessera(nome: una.package.name, segno: "shippingbox") }.buttonStyle(.plain)
                        }
                        Button { vai.apri(.nuova) } label: { Tessera(nome: "Nuova", segno: "plus", vuota: true) }.buttonStyle(.plain)
                    }
                    .padding(.top, 4)
                } else {
                    Button { vai.apri(.nuova) } label: {
                        Panel { RowLabel(symbol: "plus", title: "Aggiungi un’app", detail: "La scrive \(conti.nome), o apri un file .rpk") }
                    }
                    .buttonStyle(.plain).padding(.top, 10)
                }

                Button { vai.apri(.fila) } label: {
                    Panel { RowLabel(symbol: "arrow.left.arrow.right", title: "Fila delle app", detail: "Cosa c’è nel menu degli occhiali e in che ordine") }
                }
                .buttonStyle(.plain)
            }
            .navigationTitle("App")
            .conPagine()
        }
    }
}

extension View {
    /// Le pagine che si aprono sopra una scheda.
    func conPagine() -> some View {
        navigationDestination(for: Vai.Pagina.self) { PaginaView(pagina: $0) }
    }
}

struct PaginaView: View {
    let pagina: Vai.Pagina
    var body: some View {
        switch pagina {
        case .strada: NavigateView()
        case .traduci: TraduciView()
        case .trascrivi: TrascriviView()
        case .testi: TestiView()
        case .giornata: EmptyView()
        case .avvisi: NotificationsView()
        case .schermate: DashboardCreatorView()
        case .specchio: MirrorView()
        case .mie: HostedAppsView()
        case .nuova: NuovaAppView()
        case .fila: FilaView()
        case .riunioni: RecordView()
        case .schermo: SchermoView()
        case .gesti: GestiView()
        case .voce: VoceView()
        case .occhiali: OcchialiView()
        case .aspetto: AspettoView()
        case .dati: DatiView()
        case .avanzate: SettingsView()
        case .manutenzione: MaintenanceView()
        case .sistema: FirmwareUpdateView()
        }
    }
}

/// Un'app nuova: si dice com'è e la scrive Claude, o si apre un file.
struct NuovaAppView: View {
    @State private var mie = HostedApps.shared
    @State private var idea = ""
    @State private var scrive: Task<Void, Never>?
    @State private var dice = ""
    @State private var problema: String?
    @State private var fatta: String?
    @State private var sceglie = false
    @FocusState private var punta: Bool
    private static let spunti = ["Conto alla rovescia grande", "Lancia due dadi", "Conta le vasche in piscina", "Metronomo che lampeggia"]

    var body: some View {
        Screen {
            Panel {
                TextField("Che app vuoi?", text: $idea, axis: .vertical).font(.title2.weight(.semibold)).lineLimit(2...6).focused($punta).padding(.bottom, 14)
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(Self.spunti, id: \.self) { spunto in
                            Button { idea = spunto } label: { Text(spunto).font(.subheadline.weight(.medium)).foregroundStyle(Theme.testo).padding(.horizontal, 15).frame(height: 38).background(Theme.line, in: Capsule()) }.buttonStyle(.plain)
                        }
                    }
                }
                .padding(.horizontal, -18).contentMargins(.horizontal, 18, for: .scrollContent)
            }
            Button { scrive == nil ? comincia() : ferma() } label: {
                if scrive != nil { HStack(spacing: 10) { ProgressView().tint(Theme.sopra); Text(dice) } } else { Text("Falla scrivere a \(ContiIA.shared.nome)") }
            }
            .buttonStyle(SignalButton()).disabled(idea.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            if let problema { Panel { ProblemBanner(text: problema) } }
            if let messaggio = mie.message { Text(messaggio).font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6) }

            GroupName("Hai già un’app?")
            Button { sceglie = true } label: { Panel { RowLabel(symbol: "folder", title: "Apri un file .rpk", detail: "Il formato delle app di questi occhiali") } }.buttonStyle(.plain)
        }
        .navigationTitle("Nuova app").navigationBarTitleDisplayMode(.inline)
        .fileImporter(isPresented: $sceglie, allowedContentTypes: [HostedApps.fileType, .zip]) { esito in
            let prima = Set(mie.apps.map(\.id))
            switch esito {
            case .success(let url):
                mie.open(url)
                fatta = mie.apps.first { !prima.contains($0.id) }?.id
            case .failure(let errore): mie.message = errore.localizedDescription
            }
        }
        .navigationDestination(item: $fatta) { MiaAppView(id: $0) }
        .onDisappear { mie.message = nil }
    }

    private func comincia() {
        (punta, problema, dice) = (false, nil, "\(ContiIA.shared.nome) la scrive")
        let voglio = idea.trimmingCharacters(in: .whitespacesAndNewlines)
        scrive = Task {
            do {
                fatta = try await Self.falla(voglio)
                idea = ""
            } catch is CancellationError {} catch { problema = error.localizedDescription }
            scrive = nil
        }
    }

    private func ferma() { scrive?.cancel() }

    /// Scritta, provata e messa fra le app. Torna il suo nome interno.
    @MainActor static func falla(_ voglio: String, da vecchia: AppFatta? = nil) async throws -> String {
        guard let mente = PhoneBrain.shared.setup.mente else { throw AIError(kind: .noKey, message: "Per scrivere un’app collega prima Claude o ChatGPT nella scheda IA.") }
        let fatta = try await AppFatta.scrivi(voglio, da: vecchia) { testo, regole in try await mente.chiedi(testo, sistema: regole) }
        try Task.checkCancellation()
        try HostedApps.shared.add(fatta.rpk())
        HostedApps.shared.message = nil
        return fatta.pacchetto
    }
}

/// Una delle app di Anas: come si apre, cambiarla parlando, darla ad altri, toglierla.
struct MiaAppView: View {
    let id: String
    @State private var mie = HostedApps.shared
    @State private var cambio = ""
    @State private var scrive = false
    @State private var problema: String?
    @State private var chiede = false
    @Environment(\.dismiss) private var esci

    var body: some View {
        Screen {
            if let una = mie.apps.first(where: { $0.id == id }) {
                Lente {
                    Text(una.package.name).font(.system(.largeTitle, weight: .semibold))
                    Text("Sugli occhiali: Le mie app, \(una.package.name)").font(.subheadline).opacity(0.65).padding(.top, 4)
                }
                if let guaio = mie.trouble[id] { Panel { ProblemBanner(text: guaio) } }
                if id.hasPrefix("local.anas.") {
                    Panel {
                        TextField("Cosa le cambio?", text: $cambio, axis: .vertical).font(.title3.weight(.medium)).lineLimit(1...5)
                    }
                    Button { cambia(una) } label: {
                        if scrive { HStack(spacing: 10) { ProgressView().tint(Theme.sopra); Text("\(ContiIA.shared.nome) la cambia") } } else { Text("Cambiala") }
                    }
                    .buttonStyle(SignalButton()).disabled(scrive || cambio.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
                if let problema { Panel { ProblemBanner(text: problema) } }
                Panel {
                    if let file = mie.fileDi(id) {
                        ShareLink(item: file) { RowLabel(symbol: "square.and.arrow.up", title: "Condividi il file .rpk", leads: false) }.buttonStyle(.plain)
                        Rule()
                    }
                    NavigationLink { HostedAppsView() } label: { RowLabel(symbol: "lock", title: "Permessi e dettagli", detail: "Versione \(una.package.version)") }.buttonStyle(.plain)
                    Rule()
                    Button { chiede = true } label: { HStack(spacing: 14) { Image(systemName: "trash").frame(width: 26); Text("Elimina").fontWeight(.medium); Spacer() }.foregroundStyle(Theme.alarm).frame(minHeight: 32).contentShape(Rectangle()) }.buttonStyle(.plain)
                }
                .confirmationDialog("Eliminare \(una.package.name) da questo telefono?", isPresented: $chiede, titleVisibility: .visible) {
                    Button("Elimina", role: .destructive) { esci(); mie.remove(id) }
                }
            }
        }
        .navigationBarTitleDisplayMode(.inline)
    }

    private func cambia(_ una: HostedApps.App) {
        let voglio = cambio.trimmingCharacters(in: .whitespacesAndNewlines)
        (scrive, problema) = (true, nil)
        Task {
            do {
                // Col nome di prima, così prende il suo posto.
                guard let mente = PhoneBrain.shared.setup.mente else { throw AIError(kind: .noKey, message: "Per cambiarla collega prima Claude o ChatGPT nella scheda IA.") }
                var nuova = try await AppFatta.scrivi(voglio, da: AppFatta(nome: una.package.name, codice: una.package.script)) { testo, regole in try await mente.chiedi(testo, sistema: regole) }
                nuova.nome = una.package.name
                try mie.add(nuova.rpk())
                (cambio, mie.message) = ("", nil)
            } catch { problema = error.localizedDescription }
            scrive = false
        }
    }
}

/// Il menu degli occhiali: quali voci ci sono e in che ordine.
struct FilaView: View {
    @State private var link = GlassesLink.shared
    @State private var problema: String?
    private var fila: [VoceMenu] { link.filaApp ?? VoceMenu.diSerie }
    private var mosse: [VoceMenu] { fila.filter { !$0.ferma } }
    private var fuori: [VoceMenu] { VoceMenu.allCases.filter { !$0.ferma && !fila.contains($0) } }

    var body: some View {
        List { Group {
            Section {
                ferma(.home)
                ForEach(mosse) { voce in
                    HStack(spacing: 14) {
                        Button { cambia(mosse.filter { $0 != voce }) } label: { Image(systemName: "minus.circle.fill").font(.title3).foregroundStyle(Theme.dim) }.buttonStyle(.borderless).accessibilityLabel("Togli \(voce.nome)")
                        nome(voce)
                    }
                }
                .onMove { da, a in
                    var nuove = mosse
                    nuove.move(fromOffsets: da, toOffset: a)
                    cambia(nuove)
                }
                ferma(.impostazioni)
            } footer: { Text(parole) }
            if !fuori.isEmpty {
                Section("Da aggiungere") {
                    ForEach(fuori) { voce in
                        Button { cambia(mosse + [voce]) } label: {
                            HStack(spacing: 14) { Image(systemName: "plus.circle.fill").font(.title3).foregroundStyle(Theme.testo); nome(voce) }
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            if let problema { Section { ProblemBanner(text: problema) } }
        }.listRowBackground(Theme.surface) }
        .contentMargins(.top, 10, for: .scrollContent).listSectionSpacing(14)
        .onBackdrop()
        .environment(\.editMode, .constant(.active))
        .disabled(link.filaApp == nil)
        .navigationTitle("Fila delle app").navigationBarTitleDisplayMode(.inline)
        .task { await link.leggiGesti() }
    }

    private var parole: String {
        if link.filaApp != nil { return "Trascina per cambiare ordine. Home e Impostazioni restano ai due capi, così ci torni sempre." }
        return link.connected ? "Per cambiarla serve l’ultima versione del nostro sistema: Regola, Occhiali." : "Collega gli occhiali per cambiarla."
    }

    private func nome(_ voce: VoceMenu) -> some View {
        HStack(spacing: 14) { Segno(voce.segno).frame(width: 26); Text(voce.nome).fontWeight(.medium) }.foregroundStyle(Theme.testo)
    }

    private func ferma(_ voce: VoceMenu) -> some View {
        HStack(spacing: 14) { Image(systemName: "lock.fill").font(.footnote).foregroundStyle(Theme.tacca).frame(width: 22); nome(voce).opacity(0.55) }
    }

    private func cambia(_ nuove: [VoceMenu]) {
        problema = nil
        Task { do { try await link.cambiaFila([.home] + nuove + [.impostazioni]) } catch { problema = error.localizedDescription } }
    }
}
