import SwiftUI

/// The apps that Lens runs for the glasses: put one in, see where it came from, say what it may
/// reach, take it out.
struct HostedAppsView: View {
    @State private var store = HostedApps.shared
    @State private var feed = DashboardFeed.shared
    @State private var choosing = false
    @State private var desktop: [HostedApps.OnDesktop]?
    @State private var desktopSays: String?
    @State private var asking = false
    @State private var filling: HostedApps.App?

    var body: some View {
        Modulo {
            if let message = store.message {
                Section { Text(message) }
            }
            if !HostedSandbox.canStopRunaways {
                Section { Text("Questo iOS non permette di fermare un'app bloccata, quindi le app non vengono avviate.").foregroundStyle(Theme.alarm) }
            }

            Section {
                Button("Scegli un file su questo telefono", systemImage: "folder") { choosing = true }
                Button("Cerca sul mio computer", systemImage: "desktopcomputer") { Task { await look() } }.disabled(asking)
                if let desktopSays { Text(desktopSays).font(.footnote).foregroundStyle(Theme.dim) }
                ForEach(desktop ?? [], id: \.name) { app in
                    Button("Aggiungi \(app.name)", systemImage: "plus") { Task { await store.fetch(app) } }
                }
            } header: { Text("Aggiungi un'app") } footer: {
                Text("Un'app è un file .rpk. Il suo codice gira qui sul telefono, e gli occhiali disegnano solo quello che manda. Non ha rete, a meno che tu non consenta un indirizzo qui sotto. Non può mai usare microfono, contatti, foto o posizione. Gli indirizzi in Cina e quelli di RayNeo o TCL sono sempre rifiutati.")
            }

            ForEach(store.apps) { app in section(app) }
        }
        .onBackdrop()
        .navigationTitle("Le mie app").navigationBarTitleDisplayMode(.inline)
        .fileImporter(isPresented: $choosing, allowedContentTypes: [HostedApps.fileType, .zip]) { result in
            switch result {
            case .success(let url): store.open(url)
            case .failure(let error): store.message = error.localizedDescription
            }
        }
        .sheet(item: $filling) { HostedSetupView(app: $0) }
        .alert("Un certificato che questo telefono non conosce", isPresented: Binding(get: { store.question != nil }, set: { if !$0 { store.question = nil } }), presenting: store.question) { question in
            Button("Accetta solo questo") { store.agree(question) }
            Button("Annulla", role: .cancel) {}
        } message: { question in
            Text("\(question.home.origin) si è fatto il certificato da solo. Se puoi, confronta questa impronta SHA-256 con quella sul dispositivo:\n\n\(question.fingerprint.uppercased())")
        }
        .onDisappear { store.message = nil }
    }

    @ViewBuilder
    private func section(_ app: HostedApps.App) -> some View {
        let package = app.package
        Section {
            LabeledContent(package.name, value: status(app.id))
            LabeledContent("Versione", value: package.version)
            VStack(alignment: .leading, spacing: 2) {
                Text(package.signer.words)
                Text(package.id).font(.footnote).foregroundStyle(Theme.dim)
            }
            if let trouble = store.trouble[app.id] { Text(trouble).font(.footnote).foregroundStyle(Theme.alarm) }
            if !package.fields.isEmpty {
                Button("Configura", systemImage: "slider.horizontal.3") { filling = app }
                if !app.settings.missing.isEmpty {
                    Text("Ancora da compilare: \(app.settings.missing.joined(separator: ", "))").font(.footnote).foregroundStyle(Theme.alarm)
                }
            }
            if package.wantsCalendar {
                Toggle("Vede i miei prossimi appuntamenti", isOn: Binding(get: { app.allowed.calendar }, set: { store.allowCalendar(app.id, $0) }))
                if app.allowed.calendar, !feed.calendarEnabled {
                    Text("Il calendario è spento nelle impostazioni dell'app, quindi non riceve appuntamenti.").font(.footnote).foregroundStyle(Theme.dim)
                }
            }
            ForEach(package.hosts, id: \.self) { host in
                Toggle("Contatta \(host)", isOn: Binding(get: { app.allowed.hosts.contains(host) }, set: { store.allow(app.id, host: host, $0) }))
            }
            ForEach(package.named(app.settings).sorted { $0.origin < $1.origin }, id: \.self) { home in
                Toggle(isOn: Binding(get: { app.allowed.home[home.origin] != nil }, set: { store.allowHome(app.id, home, $0) })) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Parla con \(home.origin)")
                        Text("Questa app può parlare con questo dispositivo sulla rete di casa.\(home.secure ? "" : " Quello che viene mandato lì non è cifrato.")").font(.footnote).foregroundStyle(Theme.dim)
                        if let says = store.homeSays[app.id + " " + home.origin] { Text(says).font(.footnote).foregroundStyle(Theme.dim) }
                    }
                }
            }
            if app.settings.holdsSecret, !package.hosts.isEmpty || !package.named(app.settings).isEmpty {
                Text("Custodisce un segreto che hai scritto, e può mandarlo a qualsiasi indirizzo che attivi qui.").font(.footnote).foregroundStyle(Theme.dim)
            }
            if !package.refusedHosts.isEmpty {
                Text("Chiede \(package.refusedHosts.joined(separator: ", ")), che vengono sempre rifiutati.").font(.footnote).foregroundStyle(Theme.dim)
            }
            if !package.notOffered.isEmpty {
                Text("Chiede \(package.notOffered.joined(separator: ", ")), che non viene dato alle app.").font(.footnote).foregroundStyle(Theme.dim)
            }
            if let printed = store.printed[app.id], !printed.isEmpty {
                DisclosureGroup("Cosa ha scritto") {
                    Text(printed.joined(separator: "\n")).font(Theme.readout(.caption)).textSelection(.enabled)
                    Text("Non è nel registro dell'app, perché contiene un segreto.").font(.footnote).foregroundStyle(Theme.dim)
                }
            }
            SavedRow(id: app.id, running: status(app.id))
            Button("Rimuovi \(package.name)", role: .destructive) { store.remove(app.id) }
        }
    }

    private func status(_ id: String) -> String {
        switch store.state {
        case .running(id): "Sugli occhiali"
        case .waiting(id): "In pausa"
        default: ""
        }
    }

    private func look() async {
        asking = true
        desktopSays = nil
        defer { asking = false }
        do {
            desktop = try await store.onDesktop()
            desktopSays = desktop?.isEmpty == true ? "Sul tuo computer non ce ne sono. Vanno messe in build/hosted." : nil
        } catch { (desktop, desktopSays) = (nil, RelayCall.problem(error)) }
    }
}

/// What an app has saved for itself, and a way to clear it.
private struct SavedRow: View {
    let id: String
    /// Looked at again when the app starts or stops.
    let running: String
    @State private var bytes = 0

    var body: some View {
        LabeledContent("Salvato dall'app", value: bytes == 0 ? "Niente" : ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .memory))
            .task(id: running) { bytes = HostedApps.shared.saved(id) }
        if bytes > 0 {
            Button("Cancella i dati salvati", role: .destructive) {
                HostedApps.shared.clearSaved(id)
                bytes = HostedApps.shared.saved(id)
            }
        }
    }
}
