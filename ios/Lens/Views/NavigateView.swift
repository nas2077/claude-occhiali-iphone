import SwiftUI

/// Start and stop driving directions for the glasses.
struct NavigateView: View {
    @State private var navigator = Navigator.shared
    @State private var link = GlassesLink.shared
    @State private var query = ""
    @State private var places = PlaceSearch()
    @FocusState private var typing: Bool
    @AppStorage(Navigator.Mezzo.key) private var mezzo = Navigator.Mezzo.bici.rawValue
    @AppStorage(Navigator.casaKey) private var casa = ""

    var body: some View {
        Screen {
            if navigator.running { status } else {
                field
                status
                choices(open: false)
                scelte
            }
        }
        .navigationTitle("Strada").navigationBarTitleDisplayMode(.inline)
        .onAppear {
            places.refresh()
            navigator.warm()
        }
        .onChange(of: navigator.running) { _, _ in places.refresh() }
    }

    private var field: some View {
        HStack(spacing: 12) {
            Image(systemName: "magnifyingglass").foregroundStyle(typing ? Theme.signal : Theme.dim)
                .accessibilityHidden(true)
            TextField("Dove vai?", text: $query, prompt: Text("Dove vai? Un posto o un indirizzo").foregroundStyle(Theme.dim))
                .textInputAutocapitalization(.words)
                .autocorrectionDisabled()
                .submitLabel(.go)
                .focused($typing)
                .onSubmit(go)
                .onChange(of: query) { _, text in places.type(text, near: navigator.lastKnown) }
            if !query.isEmpty {
                Button {
                    query = ""
                } label: {
                    Image(systemName: "xmark.circle.fill").foregroundStyle(Theme.dim)
                }
                .accessibilityLabel("Cancella")
            }
        }
        .padding(.horizontal, 18)
        .frame(minHeight: 58)
        .background(Theme.surface, in: Capsule())
        .overlay(Capsule().strokeBorder(typing ? Theme.signal.opacity(0.7) : Theme.line))
    }

    /// Con che cosa ci si muove e dove si abita: valgono per ogni viaggio, anche per quelli chiesti a voce.
    private var scelte: some View {
        Panel {
            Text("Come ti muovi").font(Theme.heading)
            Picker("Come ti muovi", selection: $mezzo) {
                ForEach(Navigator.Mezzo.allCases, id: \.rawValue) { Text($0.nome).tag($0.rawValue) }
            }
            .pickerStyle(.segmented)
            .padding(.top, 8)
            TextField("Indirizzo di casa", text: $casa, prompt: Text("Indirizzo di casa, per «portami a casa»").foregroundStyle(Theme.dim))
                .textInputAutocapitalization(.words)
                .autocorrectionDisabled()
                .padding(.top, 14)
        }
    }

    /// Whether the glasses will see it, and the route or what became of asking for one.
    @ViewBuilder
    private var status: some View {
        if !link.connected {
            Label("Gli occhiali non sono collegati. Le indicazioni compaiono qui e arrivano a loro quando si collegano.", systemImage: "eyeglasses.slash")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
        }

        switch navigator.state {
        case .idle:
            EmptyView()
        case .working(let what):
            Panel { HStack(spacing: 12) { ProgressView(); Text(what) } }
        case .failed(let why):
            Panel { ProblemBanner(text: why) }
        case .driving, .arrived:
            route
        }
    }

    /// Where to go: what Maps suggests for what is typed, or the calendar and the recent places.
    @ViewBuilder
    private func choices(open: Bool) -> some View {
        // Apple Maps' suggestions for what is typed so far; a tap starts the drive.
        if !query.trimmingCharacters(in: .whitespaces).isEmpty {
            Panel {
                ForEach(places.matches, id: \.self) { match in
                    Button {
                        typing = false
                        query = ""
                        Task { await navigator.start(match) }
                    } label: {
                        RowLabel(symbol: "mappin.and.ellipse", title: match.title, detail: match.subtitle, leads: false)
                    }
                    .buttonStyle(.plain)
                    .disabled(isWorking)
                    Rule()
                }
                Button(action: go) {
                    RowLabel(symbol: "magnifyingglass", title: "Cerca \u{201C}\(query.trimmingCharacters(in: .whitespaces))\u{201D}", leads: false)
                }
                .buttonStyle(.plain)
                .disabled(isWorking)
            }
        } else if !navigator.running {
            if !places.upcoming.isEmpty {
                GroupName("Dal tuo calendario")
                Panel {
                    ForEach(Array(places.upcoming.enumerated()), id: \.element.id) { at, entry in
                        if at > 0 { Rule() }
                        Button {
                            Task { await navigator.start(entry.query) }
                        } label: {
                            RowLabel(symbol: "calendar", title: entry.title, detail: entry.detail, leads: false)
                        }
                        .buttonStyle(.plain)
                        .disabled(isWorking)
                    }
                }
            }
            if !places.recent.isEmpty {
                GroupName("Recenti")
                Panel {
                    ForEach(Array(places.recent.enumerated()), id: \.element) { at, place in
                        if at > 0 { Rule() }
                        Button {
                            Task { await navigator.start(place) }
                        } label: {
                            RowLabel(symbol: "clock.arrow.circlepath", title: place, leads: false)
                        }
                        .buttonStyle(.plain)
                        .disabled(isWorking)
                        .contextMenu { Button("Togli", role: .destructive) { places.forget(place) } }
                    }
                }
            }
            // Open, this is said beside the route instead.
            if !open, places.upcoming.isEmpty, places.recent.isEmpty, navigator.state == .idle { intro }
        }
    }

    /// The share extension is left out of the build for the public link (project-public.yml).
    private static let sharing = Bundle.main.builtInPlugInsURL
        .map { FileManager.default.fileExists(atPath: $0.appendingPathComponent("LensShare.appex").path) } ?? false

    private var intro: some View {
        Panel {
            Text("Indicazioni svolta per svolta, sugli occhiali").font(Theme.heading)
            Text("Scrivi un posto\(Self.sharing ? ", oppure condividilo da Mappe con \u{201C}Drive with Lens\u{201D}" : ""). Sugli occhiali compaiono la prossima svolta e la mappa delle strade davanti a te.")
                .font(.callout).foregroundStyle(Theme.dim).padding(.top, 6)
        }
    }

    /// La strada in corso, come la fanno vedere gli occhiali.
    @ViewBuilder
    private var route: some View {
        Lente {
            HStack {
                Text(navigator.state == .arrived ? "Sei arrivato" : "Verso \(navigator.destination)").lineLimit(1)
                Spacer()
            }
            .font(.subheadline.weight(.medium)).opacity(0.65)
            Text(navigator.toTurn).font(.system(size: 72, weight: .medium)).kerning(-2).minimumScaleFactor(0.5).lineLimit(1).padding(.top, 12)
            Text(navigator.instruction).font(.title2.weight(.semibold))
            Text(navigator.totals).font(.subheadline.monospacedDigit()).opacity(0.65).padding(.top, 14)
        }
        if !navigator.streets {
            Text("Le vie intorno non arrivano: gli occhiali mostrano solo il percorso.").font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
        }
        Button("Fine del viaggio") { navigator.stop() }.buttonStyle(QuietButton(colour: Theme.alarm))
    }

    private var isWorking: Bool {
        if case .working = navigator.state { return true }
        return false
    }

    private func go() {
        let wanted = query.trimmingCharacters(in: .whitespaces)
        guard !wanted.isEmpty else { return }
        typing = false
        Task { await navigator.start(wanted) }
    }
}
