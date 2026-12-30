import SwiftUI

// MARK: Record

struct RecordView: View {
    @Environment(MeetingRecorder.self) private var recorder
    @State private var cards = ProactiveCards.shared
    @State private var pause = ListeningPause.shared
    @State private var timers = Timers.shared
    @AppStorage(RelayAddress.key) private var relayAddress = ""
    @AppStorage(BrainMode.key) private var brain = ""
    /// Lens works on this phone alone: no meetings, and nothing kept.
    private var alone: Bool { brain == BrainMode.phone.rawValue }

    var body: some View {
        FoldSplit {
            // Open: what is going on, the cards and the control, on the near side of the fold.
            NavigationStack {
                Screen {
                    status(open: true)
                    timersPanel
                    cardsPanel
                }
                .safeAreaInset(edge: .bottom, spacing: 0) { if !alone { RecordControl() } }
                .navigationTitle("Registra")
            }
        } main: { open in
            NavigationStack {
                Screen {
                    if open {
                        heardPane
                    } else {
                        status(open: false)
                        timersPanel
                        cardsPanel
                    }
                }
                .task { await VoiceBook.shared.load() }
                .safeAreaInset(edge: .bottom, spacing: 0) { if !open, !alone { RecordControl() } }
                .navigationTitle(open ? "Sentito" : "Registra")
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        NavigationLink { AskView() } label: { Label("Chiedi", systemImage: "sparkles") }
                    }
                }
            }
        }
    }

    /// What Lens is doing now. Open, the write-up that is ready and what was heard are across
    /// the fold, so they are left out here.
    @ViewBuilder
    private func status(open: Bool) -> some View {
        if relayAddress.isEmpty, !alone { Panel { ProblemBanner(text: RelayAddress.missing) } }
        if let problem = recorder.problem, !alone, problem != RelayAddress.missing, problem != BrainMode.needsRelay {
            Panel { ProblemBanner(text: problem) }
        }
        switch recorder.phase {
        case _ where alone:
            Panel {
                way("iphone", "Su questo telefono",
                    "Di\u{2019} \u{201C}\(WakePhrase.shared.phrase)\u{201D} per chiedere qualcosa, mettere un timer o farti ricordare una cosa. La risposta compare sugli occhiali.")
            }
            Text("L’audio diventa testo su questo iPhone. Nessuno dei due viene conservato. Dove va il testo: \(PhoneBrain.shared.setup.goes)")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
        case .idle, .starting:
            if !open { finishedLink }
            Panel {
                way("record.circle", "Riunione",
                    "Registrata, trascritta sul tuo computer e riassunta con decisioni e cose da fare.")
                Rule()
                way("ear", "Tutto il giorno",
                    "Ogni tanto una riga utile sugli occhiali, e quello che prometti di fare finisce in Promemoria. Di’ \u{201C}\(WakePhrase.shared.phrase)\u{201D} per chiedere qualcosa.")
            }
            Text("L’audio non viene conservato. Il testo resta sul tuo computer, che lo manda al tuo fornitore di IA.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
        case .recording, .finishing:
            running(heardToo: !open)
        }
    }

    /// The meeting just written up, one tap away.
    @ViewBuilder
    private var finishedLink: some View {
        if let meeting = recorder.finished {
            NavigationLink {
                MeetingView(id: meeting.id, loaded: meeting)
            } label: {
                Panel { RowLabel(symbol: "doc.text", title: meeting.title, detail: "Il riassunto è pronto") }
            }
            .buttonStyle(.plain)
        }
    }

    /// The far side of an open phone: what has been heard, newest first so the latest is in
    /// sight without scrolling, and the notes made of a meeting so far.
    @ViewBuilder
    private var heardPane: some View {
        let live = recorder.phase == .recording || recorder.phase == .finishing
        if !live { finishedLink }
        if live, !recorder.heard.isEmpty {
            Panel {
                Text("Sentito finora").font(Theme.label).foregroundStyle(Theme.dim)
                ForEach(Array(recorder.heard.enumerated().reversed()), id: \.offset) { index, line in
                    Text(line)
                        .font(.callout)
                        .foregroundStyle(index == recorder.heard.count - 1 ? .white : Theme.dim)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 10)
                }
            }
            if !recorder.ambient, recorder.notes.count > 1 {
                GroupName("Appunti finora")
                Panel {
                    // The latest is beside the clock; these are the ones before it.
                    ForEach(Array(recorder.notes.dropLast().reversed().enumerated()), id: \.offset) { index, note in
                        if index > 0 { Rule() }
                        Text(note.text).fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
        } else {
            Panel {
                Text("Sentito finora").font(Theme.label).foregroundStyle(Theme.dim)
                Text(live ? "Ancora niente. Le parole compaiono qui man mano che vengono riconosciute."
                          : "Quello che viene detto compare qui mentre registri una riunione o l’app ascolta.")
                    .font(.callout).foregroundStyle(Theme.dim).padding(.top, 6)
            }
        }
    }

    private func way(_ symbol: String, _ title: String, _ words: String) -> some View {
        HStack(alignment: .top, spacing: 14) {
            Image(systemName: symbol).font(.title3).foregroundStyle(Theme.signal).frame(width: 28)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                Text(title).font(Theme.heading)
                Text(words).font(.callout).foregroundStyle(Theme.dim)
            }
        }
        .accessibilityElement(children: .combine)
    }

    /// The timers running, each with the time left and a way to cancel it. Not there when none is.
    @ViewBuilder
    private var timersPanel: some View {
        if !timers.items.isEmpty {
            GroupName("Timer")
            Panel {
                ForEach(timers.items) { timer in
                    if timer.id != timers.items.first?.id { Rule() }
                    HStack(spacing: 12) {
                        Image(systemName: "timer").font(.title3).foregroundStyle(Theme.signal).frame(width: 28)
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(timerInterval: Date()...max(Date(), timer.end), countsDown: true)
                                .font(Theme.readout(.title3))
                            Text(timer.name).font(.footnote).foregroundStyle(Theme.dim)
                        }
                        Spacer()
                        Button("Annulla") { timers.cancel(timer.id) }
                            .buttonStyle(.borderless)
                            .accessibilityLabel("Annulla il timer \(timer.name)")
                    }
                }
            }
        }
    }

    /// Cards that come up by themselves: the switch, and the last one, so it can be seen working
    /// without the glasses on.
    @ViewBuilder
    private var cardsPanel: some View {
        GroupName("Schede")
        Panel {
            Toggle(isOn: Binding(get: { cards.on }, set: { on in if on { cards.switchOn() } else { cards.on = false } })) {
                RowLabel(symbol: "ear", title: "Ascolta tutto il giorno",
                         detail: alone ? "Ascolta solo la tua frase per chiamare e lascia andare tutto il resto. Resta acceso finché non lo spegni; la pausa lo ferma per un po’." : "Quello che viene detto resta nella tua memoria, e sugli occhiali compare una risposta, una correzione o una cosa da fare. Resta acceso finché non lo spegni; la pausa lo ferma per un po’.", leads: false)
            }
            Rule()
            if !alone {
                NamedOnlySwitch()
                Rule()
            }
            WithGlassesSwitch()
            Rule()
            pauseRow
            if cards.on {
                if let problem = cards.problem {
                    Rule()
                    ProblemBanner(text: problem)
                }
                Rule()
                if let card = cards.latest {
                    HStack(spacing: 6) {
                        Text(Self.name(card.kind))
                        Text(card.at, format: .dateTime.hour().minute().locale(Locale(identifier: "it_IT")))
                    }
                    .font(Theme.readout(.footnote))
                    .foregroundStyle(Theme.signal)
                    Text(card.text).padding(.top, 4)
                } else {
                    Text(alone && !PhoneBrain.shared.setup.kept.cards ? "Le schede che compaiono da sole sono spente. Le trovi in Impostazioni, Questo telefono." : "Ancora nessuna scheda. La maggior parte di quello che si dice non ne ha bisogno.").font(.callout).foregroundStyle(Theme.dim)
                }
                Group {
                    if pause.until != nil {
                        Text("In pausa. Di quello che si sente non resta niente.")
                    } else if relayAddress.isEmpty, !alone {
                        Text("Non ascolta. Serve il tuo computer.")
                    } else if !cards.listening {
                        Text(cards.problem != nil
                             ? "Non ascolta."
                             : "In attesa del microfono. Lo sta usando una domanda o una traduzione sugli occhiali.")
                    } else if let heard = cards.lastHeard {
                        Text("In ascolto. Ultima cosa sentita alle \(heard, format: .dateTime.hour().minute().second().locale(Locale(identifier: "it_IT"))).")
                    } else {
                        Text("In ascolto. Continua anche col telefono bloccato.")
                    }
                }
                .font(.footnote)
                .foregroundStyle(Theme.dim)
                .padding(.top, 8)
            }
        }
    }

    /// A pause for a private moment: nothing heard is kept until it ends. Also on the glasses'
    /// menu, and as a shortcut for the Action button.
    @ViewBuilder
    private var pauseRow: some View {
        if let until = pause.until {
            RowLabel(symbol: "pause.circle", title: "In pausa fino alle \(until.formatted(Date.FormatStyle(date: .omitted, time: .shortened, locale: Locale(identifier: "it_IT"))))",
                     detail: "Niente di quello che si sente viene conservato o mandato. Una riunione che registri tu continua.", leads: false)
            Button("Riprendi ora") { pause.resume() }
                .buttonStyle(QuietButton())
                .padding(.top, 12)
        } else {
            RowLabel(symbol: "pause.circle", title: "Un momento privato",
                     detail: "Niente di quello che si sente viene conservato o mandato fino alla fine della pausa. Una riunione che registri tu continua.", leads: false)
            Button("Pausa di 30 minuti") { pause.pause(minutes: 30) }
                .buttonStyle(QuietButton())
                .padding(.top, 12)
        }
    }

    private static func name(_ kind: GlassesWire.LiveKind) -> String {
        switch kind {
        case .task: "Da fare"
        case .reminder: "Ricorda"
        case .card, .heard, .more: "Scheda"
        }
    }

    /// While it records: how long for, and what it has made of it so far.
    @ViewBuilder
    private func running(heardToo: Bool) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Label(recorder.ambient ? "In ascolto" : "Registrazione", systemImage: "waveform")
                .font(Theme.label)
                .foregroundStyle(Theme.alarm)
            if let started = recorder.startedAt {
                Text(started, style: .timer)
                    .font(.system(size: 68, weight: .light, design: .monospaced))
                    .minimumScaleFactor(0.5)
                    .lineLimit(1)
            }
            Text(recorder.ambient
                 ? "Continua anche col telefono bloccato. I silenzi non vengono mandati."
                 : "Registra dal microfono degli occhiali. Continua anche col telefono bloccato. Le parole compaiono circa ogni 15 secondi.")
                .font(.footnote)
                .foregroundStyle(Theme.dim)
            if recorder.waitingUploads > 0 {
                Text("Da mandare: \(recorder.waitingUploads)").font(Theme.readout(.footnote)).foregroundStyle(Theme.dim)
            }
        }
        .padding(.horizontal, 6)
        .padding(.bottom, 6)
        if let note = recorder.notes.last {
            Panel {
                Text(recorder.ambient ? "Ultima riga" : "Ultimo appunto").font(Theme.label).foregroundStyle(Theme.signal)
                Text(note.text).padding(.top, 6)
            }
        }
        if heardToo, !recorder.heard.isEmpty {
            Panel {
                Text("Sentito finora").font(Theme.label).foregroundStyle(Theme.dim)
                Text(recorder.heard.suffix(6).joined(separator: "\n"))
                    .font(.callout)
                    .foregroundStyle(Theme.dim)
                    .padding(.top, 6)
            }
        }
    }
}

/// One round control where a thumb reaches, whatever is on the screen above it. It is its own
/// view so that it starts to beat again wherever it is put when the phone is folded or opened.
private struct RecordControl: View {
    @Environment(MeetingRecorder.self) private var recorder
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var beat = false
    @State private var cards = ProactiveCards.shared
    @AppStorage(RelayAddress.key) private var relayAddress = ""

    var body: some View {
        // All-day listening is not a meeting: the round control starts one over it.
        let on = recorder.phase == .recording && !recorder.ambient
        let busy = recorder.phase == .starting || recorder.phase == .finishing
        return VStack(spacing: 14) {
            Button {
                Task { if on { await recorder.stop() } else { await recorder.start() } }
            } label: {
                ZStack {
                    Circle().strokeBorder((on ? Theme.alarm : Theme.signal).opacity(0.35), lineWidth: 2)
                        .frame(width: 124, height: 124)
                        .scaleEffect(on && beat ? 1.12 : 1)
                        .opacity(on && beat ? 0.2 : 1)
                    Circle().fill(on ? Theme.alarm : Theme.signal).frame(width: 96, height: 96)
                        .shadow(color: (on ? Theme.alarm : Theme.signal).opacity(0.45), radius: 22)
                    if busy {
                        ProgressView().tint(.black)
                    } else {
                        Image(systemName: on ? "stop.fill" : "mic.fill").font(.system(size: 34, weight: .semibold)).foregroundStyle(.black)
                    }
                }
            }
            .buttonStyle(.plain)
            .disabled(busy)
            .accessibilityLabel(on ? "Ferma e riassumi" : "Avvia riunione")
            Text(busy ? (recorder.phase == .starting ? "Avvio" : (recorder.ambient ? "Un attimo" : "Riassumo la riunione"))
                      : (on ? "Ferma e riassumi" : "Avvia riunione"))
                .font(Theme.heading)
                .accessibilityHidden(true)
            Text(recorder.listeningID != nil ? "In ascolto tutto il giorno"
                 : (cards.on ? (on ? "L’ascolto riparte dopo la riunione" : (relayAddress.isEmpty ? "Per ascoltare serve il tuo computer" : "L’ascolto sta partendo")) : "Ascolto spento"))
                .font(Theme.readout(.footnote))
                .foregroundStyle(recorder.listeningID != nil ? Theme.signal : Theme.dim)
        }
        .padding(.horizontal, 18)
        .padding(.top, 18)
        .padding(.bottom, 10)
        .frame(maxWidth: .infinity)
        // Docked: nothing shows through behind the control. What scrolls fades out just above it.
        .background(Theme.ink.ignoresSafeArea(edges: .bottom))
        .overlay(alignment: .top) {
            LinearGradient(colors: [Theme.ink.opacity(0), Theme.ink], startPoint: .top, endPoint: .bottom)
                .frame(height: 28)
                .offset(y: -28)
                .allowsHitTesting(false)
                .accessibilityHidden(true)
        }
        .onChange(of: on, initial: true) { _, now in
            guard now, !still else {
                beat = false
                return
            }
            withAnimation(.easeInOut(duration: 1.4).repeatForever(autoreverses: true)) { beat = true }
        }
    }
}

// MARK: Ask

struct AskView: View {
    @State private var question = ""
    @State private var answer = ""
    @State private var problem: String?
    @State private var busy = false
    @FocusState private var focused: Bool

    var body: some View {
        Group {
            Form {
                Section {
                    TextField("Chiedi quello che vuoi", text: $question, axis: .vertical)
                        .lineLimit(1...5)
                        .focused($focused)
                        .submitLabel(.send)
                        .onSubmit(send)
                    Button(action: send) {
                        if busy { ProgressView().accessibilityLabel("Chiedo") } else { Text("Chiedi") }
                    }
                    .disabled(busy || question.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
                if !answer.isEmpty {
                    Section("Risposta") { Text(answer).textSelection(.enabled) }
                }
                if let problem {
                    Section { ProblemBanner(text: problem) }
                }
            }
            .onBackdrop()
            .navigationTitle("Chiedi")
            .navigationBarTitleDisplayMode(.inline)
        }
    }

    private func send() {
        let text = question.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, !busy else { return }
        focused = false
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                guard let brain = Brain.current else { throw RelayError.badURL }
                answer = try await brain.ask(text)
            } catch {
                problem = RelayCall.problem(error)
            }
        }
    }
}

// MARK: Meetings

struct MeetingsView: View {
    @State private var rows: [MeetingRow] = []
    @State private var problem: String?
    @State private var loaded = false

    var body: some View {
        NavigationStack {
            List {
                if let problem {
                    ProblemBanner(text: problem)
                }
                let meetings = rows.filter { !$0.isListening }
                let listening = rows.filter(\.isListening)
                if !meetings.isEmpty {
                    Section { list(meetings) }
                }
                if !listening.isEmpty {
                    // What all-day listening heard is kept apart, so the meetings are not lost among it.
                    Section("Ascolto di tutto il giorno") { list(listening) }
                }
            }
            .overlay {
                if loaded, rows.isEmpty, problem == nil || problem == RelayAddress.missing {
                    ContentUnavailableView("Ancora nessuna riunione", systemImage: "list.bullet.rectangle",
                                           description: Text("Qui compaiono le riunioni che registri, ognuna col riassunto e quello che è stato detto."))
                }
            }
            .onBackdrop()
            .navigationTitle("Riunioni")
            .refreshable { await Task { await load() }.value }
            .task { await load() }
        }
    }

    private func list(_ shown: [MeetingRow]) -> some View {
        ForEach(shown) { row in
            NavigationLink {
                MeetingView(id: row.id, loaded: nil)
            } label: {
                VStack(alignment: .leading, spacing: 3) {
                    Text(row.isListening ? (row.startedDate?.formatted(Date.FormatStyle(date: .complete, time: .omitted, locale: Locale(identifier: "it_IT"))) ?? row.title) : row.title)
                        .font(row.isListening ? .body : .body.weight(.semibold))
                    Text(subtitle(row)).font(Theme.readout(.caption)).foregroundStyle(Theme.dim)
                }
                .padding(.vertical, 4)
            }
            .listRowBackground(Theme.surface)
        }
        .onDelete { offsets in delete(offsets.map { shown[$0] }) }
    }

    private func subtitle(_ row: MeetingRow) -> String {
        if row.isListening {
            let time = row.startedDate?.formatted(Date.FormatStyle(date: .omitted, time: .shortened, locale: Locale(identifier: "it_IT"))) ?? row.started
            return row.ended == nil ? "Dalle \(time), ancora in ascolto" : "Dalle \(time)"
        }
        let when = row.startedDate?.formatted(Date.FormatStyle(date: .abbreviated, time: .shortened, locale: Locale(identifier: "it_IT"))) ?? row.started
        return row.ended == nil ? "\(when), in registrazione" : when
    }

    private func load() async {
        (problem, loaded) = (nil, false)
        do {
            guard let relay = Relay.current else { throw RelayError.badURL }
            rows = try await relay.meetings()
        } catch {
            // Called off: nothing is known, so nothing is said, "Ancora nessuna riunione" neither.
            guard let words = RelayCall.problem(error) else { return }
            problem = words
        }
        loaded = true
    }

    private func delete(_ doomed: [MeetingRow]) {
        rows.removeAll { doomed.contains($0) }
        Task {
            for row in doomed { try? await Relay.current?.delete(row.id) }
            await load()
        }
    }
}

struct MeetingView: View {
    let id: String
    @State var loaded: Meeting?
    @State private var problem: String?
    @State private var showTranscript = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                if let problem {
                    ProblemBanner(text: problem)
                }
                if let meeting = loaded {
                    if meeting.summary.isEmpty {
                        Text(meeting.segments.isEmpty ? "In questa riunione non si è sentito niente." : "Ancora nessun riassunto.")
                            .foregroundStyle(.secondary)
                    } else {
                        SummaryText(markdown: meeting.summary)
                    }
                    if !meeting.segments.isEmpty {
                        DisclosureGroup("Trascrizione", isExpanded: $showTranscript) {
                            TranscriptText(segments: meeting.segments)
                                .padding(.top, 8)
                        }
                    }
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity)
                }
            }
            .padding()
        }
        .background(Backdrop())
        .navigationTitle(loaded?.title ?? "Riunione")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if let meeting = loaded, !meeting.summary.isEmpty {
                ShareLink(item: meeting.summary)
            }
        }
        .task {
            guard loaded == nil else { return }
            problem = nil
            do {
                guard let relay = Relay.current else { throw RelayError.badURL }
                loaded = try await relay.meeting(id)
            } catch {
                problem = RelayCall.problem(error)
            }
        }
    }
}

/// The transcript, with who spoke above their lines where the desktop knew the voice. A name is
/// said once for a run of lines, not on every one.
struct TranscriptText: View {
    struct Turn: Identifiable {
        let id: Int
        let speaker: String
        var text: String
    }

    let turns: [Turn]
    private let named: Bool

    init(segments: [Segment]) {
        var turns: [Turn] = []
        for segment in segments {
            let speaker = segment.speaker ?? ""
            if let last = turns.last, last.speaker == speaker {
                turns[turns.count - 1].text += "\n" + segment.text
            } else {
                turns.append(Turn(id: turns.count, speaker: speaker, text: segment.text))
            }
        }
        self.turns = turns
        named = turns.contains { !$0.speaker.isEmpty }
    }

    var body: some View {
        LazyVStack(alignment: .leading, spacing: named ? 12 : 0) {
            ForEach(turns) { turn in
                VStack(alignment: .leading, spacing: 2) {
                    if !turn.speaker.isEmpty {
                        Text(turn.speaker).font(Theme.label).foregroundStyle(Theme.signal)
                    }
                    Text(turn.text).font(.callout).textSelection(.enabled)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityElement(children: .combine)
            }
        }
    }
}

/// Shows the write-up's headings and bullets without a markdown library.
struct SummaryText: View {
    let markdown: String

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(Array(markdown.split(separator: "\n", omittingEmptySubsequences: true).enumerated()), id: \.offset) { _, raw in
                let line = String(raw)
                if line.hasPrefix("#") {
                    Text(line.drop { $0 == "#" || $0 == " " })
                        .font(.headline)
                        .padding(.top, 8)
                } else {
                    Text(inline(line)).textSelection(.enabled)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func inline(_ line: String) -> AttributedString {
        let text = line.hasPrefix("- ") || line.hasPrefix("* ") ? "• " + line.dropFirst(2) : line
        return (try? AttributedString(markdown: text, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)))
            ?? AttributedString(text)
    }
}

// MARK: Settings

struct SettingsView: View {
    @Environment(MeetingRecorder.self) private var recorder
    @Environment(DashboardFeed.self) private var feed
    @State private var terms = ""
    @State private var termsStatus = ""
    @State private var ahead = Ahead.shared
    @AppStorage(BrainMode.key) private var brain = ""
    private var alone: Bool { brain == BrainMode.phone.rawValue }
    /// Launching with `-openVoices YES` in a debug build opens Voices, for simulator screenshots.
    @State private var showVoices: Bool = {
        #if DEBUG
        UserDefaults.standard.bool(forKey: "openVoices")
        #else
        false
        #endif
    }()

    var body: some View {
        FoldSplit {
            // Open: what Lens is connected to and what it sends, on the near side of the fold.
            NavigationStack {
                Form {
                    desktopSection
                    dashboardSection
                }
                .onBackdrop()
                .navigationTitle("Impostazioni")
            }
        } main: { open in
            NavigationStack {
                Form {
                    if !open { desktopSection }
                    if !alone { meetingsSection }
                    WakePhraseSection()
                    if !open { dashboardSection }
                    if !alone {
                        broughtSection
                        peopleSection
                    }
                    termsSection
                    shortcutsSection
                    privacySection
                }
                .onBackdrop()
                .navigationTitle(open ? "Scelte" : "Impostazioni")
                .navigationDestination(isPresented: $showVoices) { VoicesView() }
                // Again when Lens is set to work with the other: each has its own list.
                .task(id: alone) {
                    if let loaded = try? await Brain.current?.vocabulary() { terms = loaded.joined(separator: "\n") }
                }
            }
        }
    }

    @ViewBuilder
    private var desktopSection: some View {
        Section {
            NavigationLink { BrainModeView() } label: { LabeledContent("Chi pensa per Occhiali", value: alone ? "Questo telefono" : "Il mio computer") }
            if alone { NavigationLink("Questo telefono") { PhoneSetupView() } }
        } footer: {
            if alone { Text("La tua chiave IA, le lingue, le schede e i costi sono in Questo telefono.") }
        }
        if !alone { relaySection }
    }

    @ViewBuilder
    private var relaySection: some View {
        Section {
            RelayAddressFields()
        } header: {
            Text("Il tuo computer")
        } footer: {
            Text("È il programma sul tuo computer con cui parla l’app. Se lo raggiungi con Tailscale, tieni Tailscale acceso.")
        }
    }

    @ViewBuilder
    private var meetingsSection: some View {
        @Bindable var recorder = recorder
        Section {
            Toggle("Appunti in diretta durante le riunioni", isOn: $recorder.liveNotes)
            Toggle("Manda gli appunti come notifiche", isOn: $recorder.notifyNotes)
        } header: {
            Text("Riunioni")
        } footer: {
            Text("Gli occhiali mostrano le notifiche del telefono: gli appunti mandati come notifiche compaiono anche lì se Tutte le altre app è acceso in Occhiali > Notifiche del telefono.")
        }
    }

    @ViewBuilder
    private var dashboardSection: some View {
        Section {
            Toggle("Mostra il calendario sugli occhiali", isOn: Binding(
                get: { feed.calendarEnabled },
                set: { on in Task { await feed.setCalendar(on) } }
            ))
            Toggle("Mostra il meteo sugli occhiali", isOn: Binding(
                get: { feed.weatherEnabled },
                set: { on in Task { await feed.setWeather(on) } }
            ))
            Toggle("Mostra quando partire per il prossimo impegno", isOn: Binding(
                get: { feed.travelEnabled },
                set: { on in Task { await feed.setTravel(on) } }
            ))
            Button(alone ? "Aggiorna" : "Manda ora") { Task { await feed.send(force: true) } }
            Text(feed.status).font(.callout)
            Link("Meteo: Open-Meteo.com", destination: URL(string: "https://open-meteo.com/")!)
                .font(.footnote)
        } header: {
            Text("Schermata")
        } footer: {
            Text(alone ? "Calendario, promemoria e meteo vanno da questo telefono agli occhiali. Il nome della tua città e il meteo accompagnano le domande al tuo fornitore di IA, se ne hai impostato uno. Calendario e promemoria no. La tua posizione va a Open-Meteo, arrotondata al chilometro, e ad Apple Mappe. Si aggiorna mentre l’app è aperta o collegata agli occhiali." : "L’app manda al tuo computer i prossimi impegni, i promemoria, il meteo col nome della tua città e la batteria di questo telefono, così gli occhiali possono mostrarli. Il tuo computer può usarli quando chiede qualcosa per te al tuo fornitore di IA. La tua posizione va a Open-Meteo, arrotondata al chilometro, e ad Apple Mappe, e durante un percorso anche al tuo computer per le strade intorno a te. Si aggiorna mentre l’app è aperta o sta registrando.")
        }
    }

    @ViewBuilder
    private var broughtSection: some View {
        Section {
            Toggle("Riepilogo del mattino", isOn: $ahead.briefingOn)
            Toggle("Un promemoria su quello che è ancora aperto", isOn: $ahead.nudgesOn)
            Toggle("Una scheda prima di una riunione", isOn: $ahead.prepOn)
        } header: {
            Text("Proposto per te")
        } footer: {
            Text("Il riepilogo è quello che serve oggi, mostrato una volta al primo collegamento degli occhiali dopo le 5 di mattina. Il promemoria è una cosa al giorno che hai detto di fare e non hai spuntato. La scheda arriva dieci minuti prima di un impegno di cui il tuo computer ha conservato qualcosa, e richiede il calendario acceso qui sopra.")
        }
    }

    @ViewBuilder
    private var peopleSection: some View {
        Section {
            Button {
                showVoices = true
            } label: {
                HStack {
                    Text("Voci").foregroundStyle(.white)
                    Spacer()
                    Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Theme.dim)
                        .accessibilityHidden(true)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(.isLink)
        } header: {
            Text("Persone")
        } footer: {
            Text("Insegna all’app la tua voce e dai un nome alle persone che sente, così le trascrizioni dicono chi ha parlato. Le impronte vocali restano sul tuo computer.")
        }
    }

    @ViewBuilder
    private var termsSection: some View {
        Section {
            TextEditor(text: $terms)
                .frame(minHeight: 110)
                .autocorrectionDisabled()
            Button("Salva nomi e termini") { Task { await saveTerms() } }
            if !termsStatus.isEmpty { Text(termsStatus).font(.callout) }
        } header: {
            Text("Nomi e termini")
        } footer: {
            Text(alone ? "Uno per riga: persone, prodotti, nomi di progetti. La trascrizione vocale ci fa attenzione. Vengono inviati quando il tuo fornitore di IA traduce qualcosa o prepara una scheda." : "Uno per riga: persone, prodotti, nomi di progetti. La trascrizione e il riassunto usano questa lista per scriverli giusti.")
        }
    }

    @ViewBuilder
    private var shortcutsSection: some View {
        Section("Comandi rapidi") {
            Text("“Avvia appunti riunione”, “Ferma appunti riunione”, “Guida verso” e “Chiedi a Occhiali” sono nell’app Comandi. Assegnane uno al tasto Azione in Impostazioni > Tasto Azione > Comando rapido.")
                .font(.callout)
        }
    }

    @ViewBuilder
    private var privacySection: some View {
        Section("Privacy") {
            NavigationLink("Cosa fa l’ascolto") { ListeningReadView() }
            NavigationLink("Privacy") { PrivacyView() }
        }
    }

    private func saveTerms() async {
        let list = terms.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        do {
            guard let brain = Brain.current else { throw RelayError.badURL }
            let saved = try await brain.saveVocabulary(list)
            terms = saved.joined(separator: "\n")
            termsStatus = "Salvati: \(saved.count)."
        } catch {
            termsStatus = RelayCall.problem(error) ?? ""
        }
    }
}
