import SwiftUI

/// The glasses, day to day: whether they are connected, what reaches them, and how the picture
/// sits. Installing firmware and backing them up are under Maintenance.
struct GlassesView: View {
    @Environment(GlassesLink.self) private var link
    @State private var settings = GlassesSettings()
    @State private var picture: GlassesLink.Picture?
    @State private var settingsState: GlassesSettingsState?
    @State private var problem: String?
    @State private var saving = false
    /// Something changed while the last change was still being sent.
    @State private var again = false

    @Environment(DashboardFeed.self) private var feed
    @State private var spoken = PhoneMicrophone.spokenLanguage
    @State private var sayIt = TranslateSaid.wanted

    /// The pages reached from here. They are named so the one that is open stays open, with
    /// whatever it is in the middle of, when the phone is folded or unfolded.
    enum Page: Hashable { case notifications, apps, dashboards, mirror, maintenance }
    @State private var path: [Page] = []
    @State private var hosted = HostedApps.shared
    @State private var dashboards = DashboardLibrary.shared

    var body: some View {
        FoldSplit {
            // Open: how the glasses are, and the pages to choose from, on the near side of the fold.
            NavigationStack {
                Screen {
                    glance
                    Panel {
                        pick(nil, symbol: "slider.horizontal.3", title: "Comandi", detail: "Immagine, traduzione e microfono")
                        Rule()
                        pick(.notifications, symbol: "bell.badge", title: "Notifiche del telefono", detail: link.notifications.on ? "Attive" : "Non attive")
                        Rule()
                        pick(.apps, symbol: "square.grid.2x2", title: "App", detail: appsLine)
                        Rule()
                        pick(.dashboards, symbol: "rectangle.3.group", title: "Schermate", detail: dashboards.line)
                        Rule()
                        pick(.mirror, symbol: "rectangle.on.rectangle", title: "Specchio", detail: GlassesMirror.shared.on ? "Acceso" : "Spento")
                        Rule()
                        pick(.maintenance, symbol: "wrench.and.screwdriver", title: "Manutenzione", detail: "Firmware, backup e batteria")
                    }
                }
                .navigationTitle("Occhiali")
                .refreshable { await Task { await load() }.value }
            }
        } main: { open in
            NavigationStack(path: $path) {
                Screen {
                    if !open { glance }

                    // Finché non si parla col nostro firmware, la prima cosa da fare è metterlo.
                    if StockVersion(link.firmware ?? "") != .custom {
                        NavigationLink { FirmwareUpdateView() } label: {
                            Panel { RowLabel(symbol: "arrow.down.circle", title: "Metti il nostro sistema", detail: "Da fare una volta sola, con gli occhiali in carica") }
                        }
                        .buttonStyle(.plain)
                        .padding(.bottom, 10)
                    }

                    Panel {
                        if !open {
                            NavigationLink(value: Page.notifications) {
                                RowLabel(symbol: "bell.badge", title: "Notifiche del telefono",
                                         detail: link.notifications.on ? "Attive" : "Non attive")
                            }
                            .buttonStyle(.plain)
                            Rule()
                            NavigationLink(value: Page.apps) {
                                RowLabel(symbol: "square.grid.2x2", title: "App", detail: appsLine)
                            }
                            .buttonStyle(.plain)
                            Rule()
                            NavigationLink(value: Page.dashboards) {
                                RowLabel(symbol: "rectangle.3.group", title: "Schermate", detail: dashboards.line)
                            }
                            .buttonStyle(.plain)
                            Rule()
                            NavigationLink(value: Page.mirror) {
                                RowLabel(symbol: "rectangle.on.rectangle", title: "Specchio", detail: GlassesMirror.shared.on ? "Acceso" : "Spento")
                            }
                            .buttonStyle(.plain)
                            Rule()
                        }
                        Toggle(isOn: Binding(get: { link.confirmBeforeSending }, set: { link.confirmBeforeSending = $0 })) {
                            RowLabel(symbol: "hand.tap", title: "Premi per mandare quello che dico",
                                     detail: link.confirmBeforeSending ? "Aspetta sugli occhiali finché non premi" : "Parte dopo tre secondi; gira la rotella per annullare",
                                     leads: false)
                        }
                    }

                    controls

                    if !open {
                        NavigationLink(value: Page.maintenance) {
                            Panel { RowLabel(symbol: "wrench.and.screwdriver", title: "Manutenzione", detail: "Firmware, backup e batteria") }
                        }
                        .buttonStyle(.plain)
                        .padding(.top, 10)
                    }
                }
                .navigationTitle(open ? "Comandi" : "Occhiali")
                .navigationDestination(for: Page.self) { page in
                    Group {
                        switch page {
                        case .notifications: NotificationsView()
                        case .apps: HostedAppsView()
                        case .dashboards: DashboardCreatorView()
                        case .mirror: MirrorView()
                        case .maintenance: MaintenanceView()
                        }
                    }
                    // Open, the page is chosen across the fold, so there is nothing to go back to.
                    .navigationBarBackButtonHidden(open)
                }
                .task { await load() }
                // A file opened from outside Lens leads here.
                .onChange(of: hosted.showPage, initial: true) { _, show in
                    guard show else { return }
                    hosted.showPage = false
                    path = [.apps]
                }
                .onChange(of: dashboards.showPage, initial: true) { _, show in
                    guard show else { return }
                    dashboards.showPage = false
                    path = [.dashboards]
                }
                .onChange(of: link.connected) { _, _ in Task { await load() } }
                .refreshable { await Task { await load() }.value }
            }
        }
    }

    private var appsLine: String {
        hosted.apps.isEmpty ? "Metti le tue sugli occhiali" : hosted.apps.map(\.package.name).joined(separator: ", ")
    }

    /// One of the pages, picked from the near side of an open phone.
    private func pick(_ page: Page?, symbol: String, title: String, detail: String) -> some View {
        let chosen = path.first == page
        return Button {
            path = page.map { [$0] } ?? []
        } label: {
            RowLabel(symbol: symbol, title: title, detail: detail, leads: !chosen)
                .overlay(alignment: .trailing) {
                    if chosen {
                        Image(systemName: "checkmark").font(.footnote.weight(.bold)).foregroundStyle(Theme.signal)
                            .accessibilityHidden(true)
                    }
                }
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    /// The glasses at a glance: what they show now, whether they are connected and their battery.
    @ViewBuilder
    private var glance: some View {
        if let problem {
            Panel { ProblemBanner(text: problem) { Task { await load() } } }
        }

        LensDisplay(live: link.connected, weather: weather, next: next, foot: foot)
        if !weather.isEmpty { WeatherCredit() }

        Panel {
            HStack(spacing: 12) {
                Circle().fill(link.connected ? Theme.signal : Theme.dim).frame(width: 9, height: 9)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(state.0).font(Theme.heading)
                    if !state.1.isEmpty { Text(state.1).font(.footnote).foregroundStyle(Theme.dim) }
                }
                Spacer(minLength: 8)
                if link.connected, let battery = link.battery {
                    Label("\(battery)%", systemImage: battery <= 20 ? "battery.25" : "battery.75")
                        .font(Theme.readout(.subheadline))
                        .foregroundStyle(battery <= 20 ? Theme.alarm : Theme.signal)
                        .accessibilityLabel("Batteria \(battery) per cento")
                }
            }
            .accessibilityElement(children: .combine)
            Rule()
            Toggle("Collega da questo telefono", isOn: Binding(get: { link.enabled }, set: { link.enabled = $0 }))
            if !link.enabled {
                Text("Spento: il collegamento lo tiene il tuo computer, e l’app cambia le impostazioni passando da lì.")
                    .font(.footnote).foregroundStyle(Theme.dim).padding(.top, 8)
            }
        }
    }

    /// What the glasses do with speech and how the picture sits.
    @ViewBuilder
    private var controls: some View {
        Panel {
            // Beside its name where there is room; under it in a narrow pane or at a large text size.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 14) {
                    translateName
                    Spacer(minLength: 8)
                    translatePicker
                }
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 14) { translateName }
                    translatePicker.padding(.leading, 28)
                }
            }
            .onChange(of: spoken) { _, now in PhoneMicrophone.spokenLanguage = now }
            Text(BrainMode.isPhone ? "Scegli la lingua dell’altra persona. Con \u{201C}nei due sensi\u{201D}, quello che poi dici in inglese torna nella sua lingua. Cosa serve per ogni lingua è in Impostazioni, Questo telefono. Vale dal prossimo avvio di Traduci sugli occhiali." : "Con \"Qualsiasi lingua\" la coppia si trova da sola: la lingua dell’altra persona si capisce da come parla, oppure di’ \"in German\" per indicarla, e quello che poi dici in inglese torna in quella lingua. Scegline una solo per tradurre sempre quella. Vale dal prossimo avvio di Traduci sugli occhiali.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.top, 8)
            Toggle("Mostra come si dice", isOn: $sayIt)
                .onChange(of: sayIt) { _, now in TranslateSaid.wanted = now }
                .padding(.top, 8)
            Text("Quello che dici in inglese torna nell’altra lingua con una riga da leggere ad alta voce, per esempio \"GOO-ten MOR-gen\". Le lingue che gli occhiali non sanno disegnare, come hindi, marathi o russo, arrivano sempre così; qui le vedi nella loro scrittura.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.top, 4)
            TranslateSaidView()
        }

        GroupName("Display")
        Panel {
            if link.enabled && !link.connected {
                Text("Collega gli occhiali per regolare l’immagine.").foregroundStyle(Theme.dim)
            } else {
                display
            }
        }
        if link.connected {
            Text("Le modifiche arrivano agli occhiali mentre le fai. Se regoli la luminosità, quella automatica si spegne.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
        }

        OwnSettingsSection { problem = $0 }
    }

    @ViewBuilder
    private var translateName: some View {
        Image(systemName: "translate").font(.body.weight(.medium)).foregroundStyle(Theme.signal).frame(width: 26)
            .accessibilityHidden(true)
        Text("Traduci sempre").fixedSize()
    }

    private var translatePicker: some View {
        Picker("Traduci sempre", selection: $spoken) {
            Text(BrainMode.isPhone ? "Scegli una lingua" : "Qualsiasi lingua, nei due sensi").tag("auto")
            Text("Inglese (sottotitoli)").tag("en")
            Text("Tedesco").tag("de")
            Text("Tedesco e inglese, nei due sensi").tag("de-en")
            Text("Hindi").tag("hi")
            Text("Hindi e inglese, nei due sensi").tag("hi-en")
            Text("Marathi").tag("mr")
            Text("Marathi e inglese, nei due sensi").tag("mr-en")
            Text("Francese").tag("fr")
            Text("Spagnolo").tag("es")
            Text("Spagnolo e inglese, nei due sensi").tag("es-en")
            Text("Italiano").tag("it")
        }
        .labelsHidden()
        .fixedSize()
    }

    /// Connected or not, in a few words, and why not.
    private var state: (String, String) {
        switch link.state {
        case .connected: ("Collegati", link.firmware.map { "Firmware \($0)" } ?? "")
        case .searching: ("Cerco gli occhiali", "Tienili vicini e accesi.")
        case .waiting(let reason): ("Non collegati", reason)
        case .off: ("Non collegati", "A questo telefono non è chiesto di collegarsi.")
        }
    }

    private var weather: String {
        guard let now = feed.shown?.weather else { return "" }
        return "\(now.temperature)\u{b0} \(now.condition)"
    }

    private var next: String {
        let coming = (feed.shown?.events ?? []).first { !$0.allDay && (ISO8601DateFormatter.relay.date(from: $0.start) ?? .distantPast) > Date() }
        guard let coming, let at = ISO8601DateFormatter.relay.date(from: coming.start) else { return "Niente in programma sul calendario" }
        return "\(at.formatted(Date.FormatStyle(date: .omitted, time: .shortened, locale: Locale(identifier: "it_IT"))))  \(coming.title)"
    }

    private var foot: String {
        link.connected ? "Ora sugli occhiali" : "Compare quando gli occhiali si collegano"
    }

    @ViewBuilder
    private var display: some View {
        if let current = picture {
            NamedSlider(
                title: "Luminosità",
                value: Binding(get: { Double(current.brightness) }, set: { picture?.brightness = Int($0.rounded()) }),
                range: 10...255, shown: "\(Int((Double(current.brightness) / 255 * 100).rounded()))%",
                low: "sun.min", high: "sun.max", done: apply
            )
            Rule()
            if let row = current.row {
                NamedSlider(
                    title: "Altezza dello schermo",
                    value: Binding(get: { Double(60 - row) }, set: { picture?.row = 60 - Int($0.rounded()) }),
                    range: 0...60, step: 2, shown: row > 40 ? "Bassa" : (row < 20 ? "Alta" : "Media"),
                    low: "arrow.down.to.line", high: "arrow.up.to.line", done: apply
                )
                Rule()
            }
            VStack(alignment: .leading, spacing: 10) {
                Text("Distanza dell’immagine")
                Picker("Distanza dell’immagine", selection: Binding(
                    get: { current.distance },
                    set: { picture?.distance = $0; apply() }
                )) {
                    Text("Vicina").tag(0)
                    Text("Media").tag(1)
                    Text("Lontana").tag(2)
                }
                .pickerStyle(.segmented)
            }
            Rule()
        }
        NamedSlider(
            title: "Alza la testa per accendere",
            value: Binding(get: { Double(settings.headUpAngle) }, set: { settings.headUpAngle = Int($0.rounded()) }),
            range: 0...60, shown: "\(settings.headUpAngle)\u{b0}",
            low: "arrow.down.right", high: "arrow.up.right", done: apply
        )
        if !link.enabled {
            // Through the desktop nothing is sent until asked.
            Button {
                Task { await save() }
            } label: {
                if saving { ProgressView().tint(.black).accessibilityLabel("Salvo") } else { Text("Salva") }
            }
            .buttonStyle(SignalButton())
            .disabled(saving || settingsState == nil)
            .padding(.top, 18)
            Text("Il tuo computer le passa agli occhiali la prossima volta che li raggiunge.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.top, 10)
        }
    }

    /// With the phone connected a change is sent as soon as it is made.
    private func apply() {
        guard link.connected else { return }
        Task { await save() }
    }

    private func load() async {
        problem = nil
        if link.enabled {
            // The phone has the glasses' one Bluetooth connection, so the desktop is not asked to use it.
            if link.connected, let current = try? await link.readSettings() { settings = current }
            picture = link.connected ? try? await link.readPicture() : nil
            await link.readOwnSettings()
            return
        }
        guard let relay = Relay.current else {
            problem = RelayError.badURL.localizedDescription
            return
        }
        do {
            let state = try await relay.glassesSettings()
            settings = state.settings
            settingsState = state
        } catch {
            problem = RelayCall.problem(error)
        }
    }

    private func save() async {
        guard !saving else {
            again = true
            return
        }
        saving = true
        defer {
            saving = false
            if again {
                again = false
                Task { await save() }
            }
        }
        problem = nil
        do {
            if link.enabled {
                let saved = try await link.write(settings, picture: picture)
                settings = saved.0
                picture = saved.1
                return
            }
            guard let relay = Relay.current else { throw RelayError.badURL }
            let state = try await relay.updateGlassesSettings(settings)
            settings = state.settings
            settingsState = state
        } catch {
            problem = RelayCall.problem(error)
        }
    }
}

/// Da dove viene il meteo: la licenza di Open-Meteo chiede di dirlo.
private struct WeatherCredit: View {
    var body: some View {
        HStack(spacing: 14) {
            Link("Meteo: Open-Meteo.com", destination: URL(string: "https://open-meteo.com/")!)
                .font(.footnote).underline()
                .frame(minHeight: 44)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 6)
    }
}
