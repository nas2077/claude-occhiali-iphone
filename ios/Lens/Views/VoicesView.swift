import SwiftUI

// MARK: - Voices

/// Who is who, by voice: the wearer's own, the people who have names, and the voices that keep
/// turning up without one. The matching is done on the desktop.
struct VoicesView: View {
    @State private var book = VoiceBook.shared
    @State private var opened: Voice?
    @State private var teaching: VoiceSampleSheet.Target?

    var body: some View {
        Screen {
            if let problem = book.problem {
                Panel { ProblemBanner(text: problem) { Task { await book.load() } } }
            }

            if let list = book.list {
                if !list.ready {
                    Panel {
                        VStack(alignment: .leading, spacing: 6) {
                            Text("Non configurato").font(Theme.label).foregroundStyle(Theme.testo)
                            Text("Il riconoscimento delle voci non è configurato sul tuo computer. Installa lì i modelli vocali e questa schermata si riempie.")
                                .font(.footnote).foregroundStyle(Theme.dim)
                        }
                    }
                }
                if list.ready || !list.voices.isEmpty {
                    if !bottomOnly {
                        mine(ready: list.ready)
                        people
                    }
                    unnamed
                    GroupName("Ascolto")
                    Panel { NamedOnlySwitch() }
                }
            } else if book.problem == nil {
                Panel {
                    HStack(spacing: 14) {
                        ProgressView().tint(Theme.signal)
                        Text("Chiedo al tuo computer").foregroundStyle(Theme.testo)
                    }
                }
            }

            Label("Le impronte vocali restano sul tuo computer.", systemImage: "lock")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6).padding(.top, 4)
        }
        .navigationTitle("Voci")
        .navigationDestination(item: $opened) { VoiceDetailView(id: $0.id, first: $0) }
        .sheet(item: $teaching) { VoiceSampleSheet(target: $0).environment(\.foldSide, .whole) }
        .refreshable { await Task { await book.load() }.value }
        .task {
            await book.load()
            #if DEBUG
            switch UserDefaults.standard.string(forKey: "voicesShow") {
            case "person": opened = book.people.first
            case "unknown": opened = book.unnamed.first
            case "sheet": teaching = .init(id: nil, name: "", me: true)
            default: break
            }
            #endif
        }
    }

    /// `-voicesShow bottom` in a debug build leaves out the top of the screen, so a simulator
    /// screenshot, which cannot scroll, shows the rest.
    private var bottomOnly: Bool {
        #if DEBUG
        UserDefaults.standard.string(forKey: "voicesShow") == "bottom"
        #else
        false
        #endif
    }

    // MARK: Yours

    @ViewBuilder
    private func mine(ready: Bool) -> some View {
        GroupName("La tua voce")
        Panel {
            if let voice = book.mine {
                Button { opened = voice } label: { VoiceRow(voice: voice) }
                    .buttonStyle(.plain)
                Rule()
                Button {
                    teaching = .init(id: voice.id, name: voice.name, me: true)
                } label: {
                    Label("Aggiungi ancora", systemImage: "mic")
                }
                .buttonStyle(QuietButton())
                .disabled(!ready)
                Text("Un campione in un’altra stanza, o con altri rumori intorno, migliora il riconoscimento.")
                    .font(.footnote).foregroundStyle(Theme.dim).padding(.top, 10)
            } else {
                Text("Occhiali non conosce la tua voce").font(Theme.heading).foregroundStyle(Theme.testo)
                    .fixedSize(horizontal: false, vertical: true)
                Text("Leggi ad alta voce un breve testo per mezzo minuto. Da lì in poi le tue frasi portano il tuo nome e le altre si distinguono dalle tue.")
                    .font(.callout).foregroundStyle(Theme.dim).padding(.top, 6)
                    .fixedSize(horizontal: false, vertical: true)
                Button {
                    teaching = .init(id: nil, name: "", me: true)
                } label: {
                    Label("Insegna la mia voce", systemImage: "mic.fill")
                }
                .buttonStyle(SignalButton())
                .disabled(!ready)
                .padding(.top, 16)
            }
        }
    }

    // MARK: People

    @ViewBuilder
    private var people: some View {
        GroupName("Persone")
        Panel {
            if book.people.isEmpty {
                Text("Nessuno ha ancora un nome. Dai un nome a una voce qui sotto e da allora le sue frasi lo portano.")
                    .font(.callout).foregroundStyle(Theme.dim)
            } else {
                rows(book.people)
            }
        }
    }

    @ViewBuilder
    private var unnamed: some View {
        GroupName("Ancora senza nome")
        Panel {
            if book.unnamed.isEmpty {
                Text("Ora nessuna. Una voce sentita più volte e senza nome compare qui, pronta da nominare.")
                    .font(.callout).foregroundStyle(Theme.dim)
            } else {
                Text("Voci sentite più volte e senza nome. Toccane una per dire chi è.")
                    .font(.footnote).foregroundStyle(Theme.dim)
                Rule()
                rows(book.unnamed)
            }
        }
    }

    private func rows(_ voices: [Voice]) -> some View {
        ForEach(Array(voices.enumerated()), id: \.element.id) { index, voice in
            if index > 0 { Rule() }
            Button { opened = voice } label: { VoiceRow(voice: voice) }
                .buttonStyle(.plain)
        }
    }
}

/// One voice in a list: its initial, its name, and how much of it has been heard and when.
struct VoiceRow: View {
    let voice: Voice
    var leads = true

    var body: some View {
        HStack(spacing: 14) {
            Group {
                if voice.known {
                    Text(String(voice.name.prefix(1)).uppercased()).font(Theme.readout(.callout, weight: .bold))
                } else {
                    Image(systemName: "waveform").font(.footnote.weight(.semibold))
                }
            }
            .foregroundStyle(voice.known ? Theme.signal : Theme.dim)
            .frame(width: 36, height: 36)
            .background(voice.known ? Theme.deep.opacity(0.55) : Theme.surface, in: Circle())
            .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text(voice.name).font(.body.weight(.semibold)).foregroundStyle(Theme.testo)
                Text(VoiceWords.heard(voice)).font(Theme.readout(.caption)).foregroundStyle(Theme.dim)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .multilineTextAlignment(.leading)
            Spacer(minLength: 8)
            if leads {
                Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Theme.dim)
                    .accessibilityHidden(true)
            }
        }
        .frame(minHeight: 44)
        .contentShape(Rectangle())
    }
}

/// How the numbers about a voice are put into words.
enum VoiceWords {
    static func heard(_ voice: Voice) -> String {
        var parts: [String] = []
        if let date = voice.lastHeardDate {
            parts.append(date.formatted(.relative(presentation: .named, unitsStyle: .abbreviated).locale(Locale(identifier: "it_IT"))))
        }
        if voice.known {
            parts.append("\(length(voice.seconds)) sentiti")
        } else {
            parts.append("\(voice.clips) \(voice.clips == 1 ? "frammento" : "frammenti")")
        }
        return parts.joined(separator: " · ")
    }

    static func length(_ seconds: Double) -> String {
        if seconds < 60 { return "\(Int(seconds.rounded())) s" }
        if seconds < 3600 { return "\(Int((seconds / 60).rounded())) min" }
        return String(format: "%.1f h", seconds / 3600)
    }
}

/// The switch that keeps only what named voices say. On the Record tab and under Voices.
struct NamedOnlySwitch: View {
    @State private var cards = ProactiveCards.shared
    @State private var book = VoiceBook.shared

    var body: some View {
        let cannot = book.cannotFilter
        Toggle(isOn: $cards.namedOnly) {
            RowLabel(symbol: "person.crop.circle.badge.checkmark", title: "Solo le persone con un nome",
                     detail: "Ignora la TV e gli estranei. Prima devi insegnare la tua voce.", leads: false)
        }
        .disabled(cannot != nil && !cards.namedOnly)
        if let cannot {
            Text(cards.namedOnly ? "\(cannot) Finché è acceso non si conserva niente." : cannot)
                .font(.footnote).foregroundStyle(cards.namedOnly ? Theme.alarm : Theme.dim).padding(.top, 8)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

// MARK: - One voice

/// A voice opened: name it or rename it, say it is yours, add to it, fold it into another
/// person, or have the desktop forget it.
struct VoiceDetailView: View {
    let id: String
    let first: Voice

    @Environment(\.dismiss) private var dismiss
    @State private var book = VoiceBook.shared
    @State private var name = ""
    @State private var busy = false
    @State private var problem: String?
    @State private var teaching: VoiceSampleSheet.Target?
    @State private var merging: Voice?
    @State private var deleting = false
    @FocusState private var typing: Bool

    private var voice: Voice { book.voices.first { $0.id == id } ?? first }
    /// Named people this voice could be folded into.
    private var others: [Voice] { book.voices.filter { $0.known && $0.id != id } }
    private var typed: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        Screen {
            if let problem { Panel { ProblemBanner(text: problem) } }

            Panel { VoiceRow(voice: voice, leads: false) }

            GroupName(voice.known ? "Nome" : "Chi è?")
            HStack(spacing: 12) {
                TextField("Nome", text: $name, prompt: Text("Nome").foregroundStyle(Theme.dim))
                    .textInputAutocapitalization(.words)
                    .autocorrectionDisabled()
                    .submitLabel(.done)
                    .focused($typing)
                    .onSubmit(save)
            }
            .padding(.horizontal, 18)
            .frame(minHeight: 58)
            .background(Theme.surface, in: Capsule())
            .overlay(Capsule().strokeBorder(typing ? Theme.signal.opacity(0.7) : Theme.line))
            if !voice.known || (typed != voice.name && !typed.isEmpty) {
                Button(voice.known ? "Salva nome" : "Dai un nome a questa voce", action: save)
                    .buttonStyle(SignalButton())
                    .disabled(busy || typed.isEmpty)
            }

            if !voice.known, !others.isEmpty {
                GroupName("Oppure qualcuno che hai già nominato")
                Panel {
                    ForEach(Array(others.enumerated()), id: \.element.id) { index, other in
                        if index > 0 { Rule() }
                        Button { merging = other } label: {
                            RowLabel(symbol: "person", title: "È \(other.name)", leads: false)
                                .frame(minHeight: 44)
                        }
                        .buttonStyle(.plain)
                    }
                }
            }

            if voice.known {
                Panel {
                    Toggle(isOn: Binding(get: { voice.me }, set: { on in change { try await $0.updateVoice(id, me: on) } })) {
                        RowLabel(symbol: "person.crop.circle", title: "Sono io",
                                 detail: "Le tue frasi vengono segnate come tue.", leads: false)
                    }
                    Rule()
                    Button {
                        teaching = .init(id: id, name: voice.name, me: voice.me)
                    } label: {
                        RowLabel(symbol: "mic", title: "Aggiungi un campione",
                                 detail: "Mezzo minuto di questa voce, dal microfono degli occhiali.")
                            .frame(minHeight: 44)
                    }
                    .buttonStyle(.plain)
                    if !others.isEmpty {
                        Rule()
                        Menu {
                            ForEach(others) { other in Button(other.name) { merging = other } }
                        } label: {
                            RowLabel(symbol: "arrow.triangle.merge", title: "Unisci a un’altra persona",
                                     detail: "Per chi compare due volte.")
                                .frame(minHeight: 44)
                        }
                    }
                }
            }

            Button(voice.known ? "Elimina impronta vocale" : "Dimentica questa voce") { deleting = true }
                .buttonStyle(QuietButton(colour: Theme.alarm))
                .padding(.top, 8)
        }
        .disabled(busy)
        .navigationTitle(voice.name)
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { if name.isEmpty, voice.known { name = voice.name } }
        .sheet(item: $teaching) { VoiceSampleSheet(target: $0).environment(\.foldSide, .whole) }
        .confirmationDialog(
            "Unire \(voice.name) a \(merging?.name ?? "")?", isPresented: Binding(get: { merging != nil }, set: { if !$0 { merging = nil } }),
            titleVisibility: .visible, presenting: merging
        ) { other in
            Button(voice.known ? "Unisci" : "È \(other.name)") {
                change(leave: true) { try await $0.updateVoice(id, mergeInto: other.id) }
            }
            Button("Annulla", role: .cancel) {}
        } message: { other in
            Text("Quello che si è sentito di \(voice.name) passa a \(other.name), e \(voice.name) viene tolto dalla lista.")
        }
        .confirmationDialog(voice.known ? "Eliminare l’impronta vocale di \(voice.name)?" : "Dimenticare \(voice.name)?",
                            isPresented: $deleting, titleVisibility: .visible) {
            Button(voice.known ? "Elimina impronta vocale" : "Dimentica", role: .destructive) {
                change(leave: true) { relay in
                    try await relay.deleteVoice(id)
                    return nil
                }
            }
            Button("Annulla", role: .cancel) {}
        } message: {
            Text(voice.known
                 ? "L’impronta vocale viene dimenticata: le nuove frasi non vengono più attribuite a \(voice.name). Le vecchie trascrizioni tengono il nome."
                 : "L’impronta vocale viene dimenticata. Se la voce si fa risentire, torna in lista.")
        }
    }

    private func save() {
        let new = typed
        guard !new.isEmpty, new != voice.name || !voice.known else { return }
        typing = false
        // Naming a voice that had none is the whole errand; a rename leaves more to do here.
        change(leave: !voice.known) { try await $0.updateVoice(id, name: new) }
    }

    /// Ask the desktop for a change, then read the list again so every screen agrees.
    private func change(leave: Bool = false, _ work: @escaping @Sendable (Relay) async throws -> Voice?) {
        guard !busy else { return }
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                guard let relay = Relay.current else { throw RelayError.badURL }
                _ = try await work(relay)
                await book.load()
                if leave { dismiss() }
            } catch {
                problem = RelayCall.problem(error)
            }
        }
    }
}

// MARK: - A sample

/// Records about half a minute of a voice through the glasses' microphone and sends it to the
/// desktop to learn. Cards stop for the length of the sample and start again after it, however
/// the sheet is closed.
struct VoiceSampleSheet: View {
    struct Target: Identifiable, Hashable {
        /// The voice to add to, or nil for a new one.
        let id: String?
        let name: String
        let me: Bool
    }

    enum Phase: Equatable {
        case ready, starting, recording, sending
        case done(Double)
        case failed(String)
    }

    /// Seconds: how long a sample runs, and the least worth sending.
    static let full = 30.0
    static let least = 10.0

    static let passage = "Il traghetto lascia il porto ogni mattina alle nove e ci mette una quarantina di minuti ad attraversare. Nelle giornate limpide si vedono le colline sull’altra sponda prima ancora che la nave si stacchi dal molo. All’inizio quasi tutti stanno fuori, poi entrano quando si alza il vento. Il caffè si prende a un piccolo banco vicino alle scale, e i giornali sono del giorno prima."

    let target: Target

    @Environment(\.dismiss) private var dismiss
    @State private var phase = Phase.ready
    @State private var name = ""
    @State private var seconds = 0.0
    @State private var level = 0.0
    @State private var stopAsked = false
    @State private var work: Task<Void, Never>?
    /// The voice a first sample made, so that another one adds to it.
    @State private var made: String?
    @FocusState private var typing: Bool

    private var typed: String { (target.id == nil ? name : target.name).trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        NavigationStack {
            Screen {
                switch phase {
                case .ready, .starting:
                    words
                    if target.id == nil, made == nil {
                        TextField("Nome", text: $name, prompt: Text(target.me ? "Il tuo nome" : "Il suo nome").foregroundStyle(Theme.dim))
                            .textInputAutocapitalization(.words)
                            .autocorrectionDisabled()
                            .submitLabel(.done)
                            .focused($typing)
                            .padding(.horizontal, 18)
                            .frame(minHeight: 58)
                            .background(Theme.surface, in: Capsule())
                            .overlay(Capsule().strokeBorder(typing ? Theme.signal.opacity(0.7) : Theme.line))
                    }
                    Button(action: record) {
                        if phase == .starting {
                            ProgressView().tint(Theme.sopra).accessibilityLabel("Avvio")
                        } else {
                            Label("Inizia a registrare", systemImage: "mic.fill")
                        }
                    }
                    .buttonStyle(SignalButton())
                    .disabled(phase == .starting || typed.isEmpty)
                    Text("Mezzo minuto, con la voce di tutti i giorni e il telefono dove sta di solito. L’audio va al tuo computer e non viene conservato.")
                        .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
                case .recording:
                    // The stop is above the passage, so it stays in reach however long the words run.
                    meter
                    Button("Ferma") { stopAsked = true }
                        .buttonStyle(QuietButton(colour: Theme.alarm))
                        .disabled(seconds < Self.least)
                    Text(seconds < Self.least ? "Puoi fermare dopo 10 secondi. Più dura, meglio è." : "Si ferma da sola a 30 secondi.")
                        .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
                    words
                case .sending:
                    Panel {
                        HStack(spacing: 14) {
                            ProgressView().tint(Theme.signal)
                            Text("Il tuo computer sta imparando la voce").foregroundStyle(Theme.testo)
                        }
                    }
                case .done(let used):
                    Panel {
                        Label("Imparata", systemImage: "checkmark.circle.fill").font(Theme.heading).foregroundStyle(Theme.signal)
                        Text("Usati \(Int(used.rounded())) secondi di parlato.")
                            .foregroundStyle(Theme.testo).padding(.top, 8)
                        Text("Un altro campione in un altro posto e in un altro giorno migliora il riconoscimento.")
                            .font(.footnote).foregroundStyle(Theme.dim).padding(.top, 6)
                    }
                    Button("Fine") { dismiss() }.buttonStyle(SignalButton())
                    Button("Registrane un altro") { phase = .ready }.buttonStyle(QuietButton())
                case .failed(let why):
                    Panel { ProblemBanner(text: why) }
                    Button("Riprova") { phase = .ready }.buttonStyle(SignalButton())
                }
            }
            .navigationTitle(target.me ? "La tua voce" : (target.name.isEmpty ? "Una voce" : target.name))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(phase == .ready || phase == .starting || phase == .recording ? "Annulla" : "Chiudi") { dismiss() }
                }
            }
        }
        .conAspetto()
        .tint(Theme.signal)
        .interactiveDismissDisabled(phase == .recording || phase == .sending)
        .onDisappear {
            // However the sheet goes, the microphone goes back and cards start again.
            work?.cancel()
            PhoneMicrophone.shared.endSample()
        }
    }

    /// What to say: a passage for the wearer, and for anyone else just a few sentences.
    @ViewBuilder
    private var words: some View {
        if target.me {
            Panel {
                Text("Leggi ad alta voce").font(Theme.label).foregroundStyle(Theme.signal)
                Text(Self.passage)
                    .font(.title3)
                    .foregroundStyle(Theme.testo)
                    .lineSpacing(5)
                    .padding(.top, 10)
                    .fixedSize(horizontal: false, vertical: true)
                Text("Se finisci prima, ricomincia da capo.")
                    .font(.footnote).foregroundStyle(Theme.dim).padding(.top, 12)
            }
        } else {
            Panel {
                Text("Fagli dire qualche frase").font(Theme.label).foregroundStyle(Theme.signal)
                Text("Va bene tutto: cosa ha fatto oggi, o il brano di un libro. Tieni il telefono vicino a chi parla e lascia fuori le altre voci.")
                    .foregroundStyle(Theme.testo).padding(.top, 8)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    /// How far along the sample is, and whether the microphone hears anything.
    private var meter: some View {
        Panel {
            HStack(alignment: .firstTextBaseline) {
                Label("Registrazione", systemImage: "waveform").font(Theme.label).foregroundStyle(Theme.alarm)
                Spacer(minLength: 8)
                Text("\(Self.clock(seconds)) / \(Self.clock(Self.full))")
                    .font(Theme.readout(.title3, weight: .semibold)).foregroundStyle(Theme.testo)
            }
            bar(seconds / Self.full, colour: Theme.signal, height: 8).padding(.top, 14)
            HStack(spacing: 10) {
                Image(systemName: "mic.fill").font(.footnote).foregroundStyle(Theme.dim)
                bar(level, colour: Theme.signal.opacity(0.6), height: 4)
            }
            .padding(.top, 12)
            .accessibilityHidden(true)
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Registrazione")
        .accessibilityValue("\(Int(seconds)) secondi su \(Int(Self.full))")
    }

    private func bar(_ part: Double, colour: Color, height: CGFloat) -> some View {
        GeometryReader { space in
            ZStack(alignment: .leading) {
                Capsule().fill(Theme.line)
                Capsule().fill(colour).frame(width: space.size.width * min(max(part, 0), 1))
            }
        }
        .frame(height: height)
        .animation(.linear(duration: 0.1), value: part)
    }

    private static func clock(_ seconds: Double) -> String {
        String(format: "%d:%02d", Int(seconds) / 60, Int(seconds) % 60)
    }

    private func record() {
        let who = typed
        guard !who.isEmpty, phase == .ready else { return }
        typing = false
        phase = .starting
        seconds = 0
        level = 0
        stopAsked = false
        work = Task {
            let microphone = PhoneMicrophone.shared
            do {
                try await microphone.beginSample()
            } catch {
                if !Task.isCancelled { phase = .failed(error.localizedDescription) }
                return
            }
            // The sheet was closed while the microphone was being taken up.
            guard !Task.isCancelled else {
                microphone.endSample()
                return
            }
            phase = .recording
            var lost = false
            while !Task.isCancelled, !stopAsked {
                try? await Task.sleep(for: .milliseconds(100))
                guard let now = microphone.sample else { break }
                seconds = now.seconds
                level = now.level
                if !now.running {
                    lost = true
                    break
                }
                if now.seconds >= Self.full { break }
            }
            let audio = microphone.endSample()
            guard !Task.isCancelled, let audio else { return }
            guard seconds >= Self.least else {
                phase = .failed(lost ? "Gli occhiali non sono più collegati. Riprova quando tornano."
                                     : "Troppo corto per imparare una voce.")
                return
            }
            phase = .sending
            do {
                guard let relay = Relay.current else { throw RelayError.badURL }
                let result = try await relay.enrolVoice(audio, name: who, me: target.me, id: target.id ?? made)
                made = result.voice.id
                await VoiceBook.shared.load()
                guard !Task.isCancelled else { return }
                phase = .done(result.seconds)
            } catch {
                guard !Task.isCancelled else { return }
                phase = RelayCall.problem(error).map(Phase.failed) ?? .ready
            }
        }
    }
}

/// Listening only counts while the glasses are connected.
struct WithGlassesSwitch: View {
    @State private var cards = ProactiveCards.shared
    @Environment(GlassesLink.self) private var link

    var body: some View {
        Toggle(isOn: $cards.withGlassesOnly) {
            RowLabel(symbol: "eyeglasses", title: "Solo con gli occhiali",
                     detail: "Se gli occhiali non sono collegati, niente di quello che si sente viene conservato o mandato.", leads: false)
        }
        .tint(Theme.signal)
        if cards.withGlassesOnly, !link.withWearer {
            Text("Gli occhiali non sono collegati, quindi non si conserva niente.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.top, 8)
        }
    }
}
