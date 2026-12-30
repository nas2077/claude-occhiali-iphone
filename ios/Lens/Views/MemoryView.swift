import SwiftUI

// MARK: - What the relay sends

/// A day, a week or a month written up from what was heard.
struct MemoryDigest: Codable, Sendable, Hashable {
    struct Mine: Codable, Sendable, Hashable { let task: String; let due: String; let from: String }
    struct Theirs: Codable, Sendable, Hashable { let who: String; let task: String; let due: String }
    struct Highlight: Codable, Sendable, Hashable { let kind: String; let text: String }
    struct Person: Codable, Sendable, Hashable { let name: String; let note: String }
    struct Thread: Codable, Sendable, Hashable { let title: String; let state: String }
    struct Moment: Codable, Sendable, Hashable { let time: String; let title: String; let gist: String }
    struct DayLine: Codable, Sendable, Hashable { let day: String; let headline: String }
    struct Work: Codable, Sendable, Hashable { let what: String; let state: String }
    struct Need: Codable, Sendable, Hashable { let what: String; let why: String; let when: String }

    let headline: String
    let brief: String
    /// Write-ups made before these existed do not have them.
    var working: [Work]?
    var necessary: [Need]?
    let mine: [Mine]
    let others: [Theirs]
    let highlights: [Highlight]
    let people: [Person]
    let threads: [Thread]
    var moments: [Moment]?
    var days: [DayLine]?
    var at: String?
    var sessions: Int?
    var heard: Int?
}

/// One day on the calendar: whether anything was recorded and whether it has been written up.
struct MemoryDay: Codable, Sendable, Hashable {
    let day: String
    let sessions: Int
    let heard: Int
    let headline: String
    let tasks: Int
    let written: Bool
}

struct MemoryTodo: Codable, Sendable, Hashable {
    let title: String
    var due: String?
    var from: String?
}

struct MemoryMonth: Codable, Sendable { let days: [MemoryDay]; let todos: [MemoryTodo] }
struct MemoryReply: Codable, Sendable { let memory: MemoryDigest?; var todos: [MemoryTodo]? }

// MARK: - Days

/// Days as the relay names them, `2026-12-24`, and the calendar sums the screen needs.
enum MemoryDates {
    static let calendar = Calendar.current

    static func key(_ date: Date) -> String {
        let parts = calendar.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
    }

    static func date(_ key: String) -> Date? {
        let parts = key.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3 else { return nil }
        return calendar.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2], hour: 12))
    }

    static func week(of date: Date) -> [Date] {
        let start = calendar.dateInterval(of: .weekOfYear, for: date)?.start ?? date
        return (0..<7).compactMap { calendar.date(byAdding: .day, value: $0, to: start) }
    }

    static func month(of date: Date) -> [Date] {
        guard let span = calendar.dateInterval(of: .month, for: date) else { return [] }
        let count = calendar.dateComponents([.day], from: span.start, to: span.end).day ?? 0
        return (0..<count).compactMap { calendar.date(byAdding: .day, value: $0, to: span.start) }
    }

    /// The empty cells before the first of the month, so each day sits under its weekday.
    static func lead(of date: Date) -> Int {
        guard let first = calendar.dateInterval(of: .month, for: date)?.start else { return 0 }
        return (calendar.component(.weekday, from: first) - calendar.firstWeekday + 7) % 7
    }

    static var weekdays: [String] {
        var italiano = calendar
        italiano.locale = Locale(identifier: "it_IT")
        let names = italiano.veryShortStandaloneWeekdaySymbols
        return (0..<7).map { names[($0 + calendar.firstWeekday - 1) % 7] }
    }
}

// MARK: - The tab

/// The memory of what was heard: a day, a week or a month, picked on a calendar.
struct MemoryView: View {
    enum Scope: String, CaseIterable, Identifiable {
        case day = "Day", week = "Week", month = "Month"
        var id: String { rawValue }
        var nome: String {
            switch self {
            case .day: "Giorno"
            case .week: "Settimana"
            case .month: "Mese"
            }
        }
        var questo: String {
            switch self {
            case .day: "questo giorno"
            case .week: "questa settimana"
            case .month: "questo mese"
            }
        }
        var articolo: String {
            switch self {
            case .day: "il giorno"
            case .week: "la settimana"
            case .month: "il mese"
            }
        }
    }

    @State private var scope: Scope = .day
    @State private var picked = Date()
    @State private var marks: [String: MemoryDay] = [:]
    @State private var todos: [MemoryTodo] = []
    @State private var digest: MemoryDigest?
    @State private var shown = ""
    @State private var writing = false
    @State private var problem: String?
    @State private var ahead = Ahead.shared
    @State private var nudgeProblem: String?

    var body: some View {
        FoldSplit {
            // Open: the calendar and the gist of the day, week or month on the near side of the
            // fold, enough by itself; the rest of the write-up is across it.
            NavigationStack {
                Screen {
                    choosing
                    writeUp(.summary)
                }
                .navigationTitle("Memoria")
                .refreshable { await Task { await refresh() }.value }
            }
        } main: { open in
            NavigationStack {
                Screen {
                    if !open { choosing }
                    writeUp(open ? .detail : .all)
                }
                .navigationTitle(open ? short : "Memoria")
                .toolbar {
                    if let digest, shown == wanted {
                        ToolbarItem(placement: .topBarTrailing) {
                            ShareLink(item: digest.report(title: title)) {
                                Label("Condividi questo resoconto", systemImage: "square.and.arrow.up")
                            }
                        }
                    }
                    ToolbarItem(placement: .topBarTrailing) {
                        NavigationLink { MeetingsView() } label: {
                            Label("Registrazioni", systemImage: "waveform")
                        }
                    }
                }
                .refreshable { await Task { await refresh() }.value }
                .task(id: wanted) { await load(marksToo: true) }
                .task { await ahead.refresh() }
            }
        }
    }

    private func refresh() async {
        await ahead.refresh()
        await load(marksToo: true)
    }

    /// What is picked and what is pressing: the span, the calendar, this morning's briefing and
    /// what is still open.
    @ViewBuilder
    private var choosing: some View {
        Picker("Periodo", selection: $scope) {
            ForEach(Scope.allCases) { Text($0.nome).tag($0) }
        }
        .pickerStyle(.segmented)

        calendar

        if let problem { ProblemBanner(text: problem) }

        if scope == .day, MemoryDates.calendar.isDateInToday(picked), let briefing = ahead.todays {
            GroupName("Stamattina")
            Panel {
                ForEach(Array(briefing.lines.enumerated()), id: \.offset) { index, line in
                    if index > 0 { Rule() }
                    Text(line).foregroundStyle(.white).fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }

        if ahead.nudgesOn, !ahead.nudges.isEmpty { stillOpen }
    }

    /// The write-up, whole, or the half of it that belongs on one side of an open phone.
    @ViewBuilder
    private func writeUp(_ part: MemoryDigestView.Part) -> some View {
        if let digest, shown == wanted {
            if part == .detail, !digest.hasDetail {
                aside("Nient’altro", "Tutto quello che è stato scritto per \(scope.questo) è accanto al calendario.")
            } else {
                MemoryDigestView(digest: digest, todos: scope == .day ? [] : todos, part: part) { day in
                    if let date = MemoryDates.date(day) {
                        picked = date
                        scope = .day
                    }
                }
            }
        } else if part == .detail {
            // The calendar's side says what is happening; this side only says what will be here.
            if writing {
                aside("Lo sto scrivendo", "Qui compaiono chi ha detto cosa, cosa ritrovare e com’è andato \(scope.articolo).")
            } else if problem == nil || problem == RelayAddress.missing {
                aside("Niente di registrato", "Scegli un giorno col puntino per leggere cosa è stato detto.")
            }
        } else if writing {
            waiting
        } else if problem == nil || problem == RelayAddress.missing {
            nothing
        }
    }

    private func aside(_ title: String, _ words: String) -> some View {
        Panel {
            VStack(alignment: .leading, spacing: 6) {
                Text(title).font(Theme.label).foregroundStyle(.white)
                Text(words).font(.footnote).foregroundStyle(Theme.dim)
            }
        }
    }

    /// The span in a few characters, for the title across the fold.
    private var short: String {
        switch scope {
        case .day: return picked.formatted(.dateTime.weekday().month().day().locale(Locale(identifier: "it_IT")))
        case .week: return "Settimana"
        case .month: return picked.formatted(.dateTime.month(.wide).locale(Locale(identifier: "it_IT")))
        }
    }

    // MARK: Still open

    /// What the wearer said they would do and has not ticked off, with the three answers to each.
    @ViewBuilder
    private var stillOpen: some View {
        GroupName("Ancora aperto")
        Panel {
            if let nudgeProblem {
                ProblemBanner(text: nudgeProblem)
                Rule()
            }
            ForEach(Array(ahead.nudges.enumerated()), id: \.element.id) { index, nudge in
                if index > 0 { Rule() }
                VStack(alignment: .leading, spacing: 3) {
                    Text(nudge.what).foregroundStyle(.white).fixedSize(horizontal: false, vertical: true)
                    Text(since(nudge)).font(Theme.readout(.caption)).foregroundStyle(Theme.dim)
                    HStack(spacing: 10) {
                        Button("Fatto") { answer(nudge, .done) }
                        Button("Più tardi") { answer(nudge, .later) }
                        Button("Lascia perdere") { answer(nudge, .drop) }
                    }
                    .buttonStyle(QuietButton())
                    .padding(.top, 8)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    private func since(_ nudge: Ahead.Nudge) -> String {
        let day = nudge.sinceDate.map { "da " + $0.formatted(.dateTime.weekday(.wide).month().day().locale(Locale(identifier: "it_IT"))) } ?? ""
        return [day, nudge.who ?? ""].filter { !$0.isEmpty }.joined(separator: " \u{b7} ")
    }

    private func answer(_ nudge: Ahead.Nudge, _ answer: Ahead.Answer) {
        Task { nudgeProblem = await ahead.answer(nudge, answer) }
    }

    // MARK: Calendar

    private var calendar: some View {
        Panel(padding: 14) {
            HStack {
                Button { step(-1) } label: { Image(systemName: "chevron.left").frame(width: 44, height: 44) }
                    .accessibilityLabel("Indietro")
                Spacer()
                Text(title).font(Theme.label).foregroundStyle(.white)
                Spacer()
                Button { step(1) } label: { Image(systemName: "chevron.right").frame(width: 44, height: 44) }
                    .accessibilityLabel("Avanti")
                    .disabled(MemoryDates.key(stepped(1)) > MemoryDates.key(Date()) && scope == .day)
            }
            .foregroundStyle(Theme.signal)

            HStack(spacing: 0) {
                ForEach(Array(MemoryDates.weekdays.enumerated()), id: \.offset) { _, name in
                    Text(name).font(Theme.readout(.caption2)).foregroundStyle(Theme.dim).frame(maxWidth: .infinity)
                }
            }
            .padding(.bottom, 6)
            .accessibilityHidden(true)

            if scope == .month {
                let days = MemoryDates.month(of: picked)
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 0), count: 7), spacing: 4) {
                    ForEach(0..<MemoryDates.lead(of: picked), id: \.self) { _ in Color.clear.frame(height: 44) }
                    ForEach(days, id: \.self) { day in cell(day, selected: false) }
                }
            } else {
                HStack(spacing: 0) {
                    ForEach(MemoryDates.week(of: picked), id: \.self) { day in
                        cell(day, selected: scope == .day && MemoryDates.calendar.isDate(day, inSameDayAs: picked))
                    }
                }
            }
        }
    }

    /// One day: its number, and a dot when something was recorded (filled once it has been written up).
    private func cell(_ day: Date, selected: Bool) -> some View {
        let key = MemoryDates.key(day)
        let mark = marks[key]
        let today = MemoryDates.calendar.isDateInToday(day)
        let ahead = key > MemoryDates.key(Date())
        return Button {
            picked = day
            scope = .day
        } label: {
            VStack(spacing: 4) {
                Text("\(MemoryDates.calendar.component(.day, from: day))")
                    .font(Theme.readout(.callout, weight: selected || today ? .bold : .regular))
                    .foregroundStyle(selected ? .black : ahead ? Theme.dim.opacity(0.5) : today ? Theme.signal : .white)
                    .frame(width: 34, height: 34)
                    .background(selected ? Theme.signal : .clear, in: Circle())
                Circle()
                    .strokeBorder(Theme.signal, lineWidth: 1)
                    .background(Circle().fill(mark?.written == true ? Theme.signal : .clear))
                    .frame(width: 5, height: 5)
                    .opacity(mark == nil ? 0 : 1)
            }
            .frame(maxWidth: .infinity, minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(ahead)
        .accessibilityLabel(day.formatted(Date.FormatStyle(date: .complete, time: .omitted, locale: Locale(identifier: "it_IT"))))
        .accessibilityValue(mark == nil ? "Niente di registrato" : mark?.written == true ? (mark?.headline ?? "Riassunto") : "Registrato")
    }

    private var title: String {
        switch scope {
        case .day: return picked.formatted(.dateTime.weekday(.wide).month().day().locale(Locale(identifier: "it_IT")))
        case .week:
            let week = MemoryDates.week(of: picked)
            return "dal \(week.first?.formatted(.dateTime.month().day().locale(Locale(identifier: "it_IT"))) ?? "") al \(week.last?.formatted(.dateTime.month().day().locale(Locale(identifier: "it_IT"))) ?? "")"
        case .month: return picked.formatted(.dateTime.month(.wide).year().locale(Locale(identifier: "it_IT")))
        }
    }

    private func stepped(_ by: Int) -> Date {
        let unit: Calendar.Component = scope == .day ? .day : scope == .week ? .weekOfYear : .month
        return MemoryDates.calendar.date(byAdding: unit, value: by, to: picked) ?? picked
    }

    private func step(_ by: Int) { picked = stepped(by) }

    // MARK: Loading

    /// What is on screen, as one word: the task that loads it starts again whenever this changes.
    private var wanted: String {
        switch scope {
        case .day: return "day/\(MemoryDates.key(picked))"
        case .week:
            let week = MemoryDates.week(of: picked)
            return "span/\(MemoryDates.key(week.first ?? picked))/\(MemoryDates.key(week.last ?? picked))"
        case .month:
            let month = MemoryDates.month(of: picked)
            return "span/\(MemoryDates.key(month.first ?? picked))/\(MemoryDates.key(month.last ?? picked))"
        }
    }

    private var waiting: some View {
        Panel {
            HStack(spacing: 14) {
                ProgressView().tint(Theme.signal)
                VStack(alignment: .leading, spacing: 3) {
                    Text("Sto riassumendo \(scope.articolo)")
                        .foregroundStyle(.white)
                    Text("La prima volta ci vuole fino a un minuto. Poi si apre subito.")
                        .font(.footnote).foregroundStyle(Theme.dim)
                }
            }
        }
    }

    private var nothing: some View {
        Panel {
            VStack(alignment: .leading, spacing: 6) {
                Text("Niente di registrato").font(Theme.label).foregroundStyle(.white)
                Text("Registra una riunione, o accendi l’ascolto di tutto il giorno nella scheda Registra. Il riassunto del giorno compare qui: di cosa si è parlato, cosa hai detto di fare, cosa hanno detto di fare gli altri e chi c’era. I giorni col puntino hanno qualcosa.")
                    .font(.footnote).foregroundStyle(Theme.dim)
            }
        }
    }

    private func load(marksToo: Bool) async {
        let asked = wanted
        #if DEBUG
        if UserDefaults.standard.string(forKey: "memoryShow") != nil {
            for day in MemoryDigest.sampleDays(around: picked) { marks[day.day] = day }
            digest = .sample
            shown = asked
            return
        }
        #endif
        guard let relay = Relay.current else {
            problem = RelayError.badURL.localizedDescription
            return
        }
        if shown != asked { digest = nil }
        writing = true
        // An old problem is not shown beside "Writing up": it is said again only if this try fails too.
        problem = nil
        // Called off because the page was left: coming back starts another try, which this one must not end.
        defer { if asked == wanted, !Task.isCancelled { writing = false } }
        if marksToo, let month = try? await relay.memoryMonth(String(MemoryDates.key(picked).prefix(7))) {
            for day in month.days { marks[day.day] = day }
            todos = month.todos
        }
        do {
            let reply = try await relay.memory(asked)
            guard asked == wanted else { return }
            digest = reply.memory
            shown = asked
            if let listed = reply.todos { todos = listed }
            problem = nil
        } catch is CancellationError {
        } catch {
            guard asked == wanted else { return }
            problem = RelayCall.problem(error)
        }
    }
}

extension MemoryDigest.Highlight {
    /// Il tipo come lo legge una persona.
    var etichetta: String {
        switch kind {
        case "decision": "DECISIONE"
        case "figure", "number": "NUMERO"
        case "date": "DATA"
        case "quote": "CITAZIONE"
        case "risk": "RISCHIO"
        case "idea": "IDEA"
        default: kind.uppercased()
        }
    }
}

extension MemoryDigest {
    /// Whether there is more than the gist: something for the far side of an open phone.
    var hasDetail: Bool {
        !(working ?? []).isEmpty || !others.isEmpty || !highlights.isEmpty || !people.isEmpty
            || !threads.isEmpty || !(moments ?? []).isEmpty || !(days ?? []).isEmpty
    }

    /// The write-up as plain text, for sending on.
    func report(title: String) -> String {
        var out = [title, "", headline, "", brief]
        func section(_ name: String, _ lines: [String]) {
            guard !lines.isEmpty else { return }
            out += ["", name.uppercased()] + lines
        }
        section("Cosa serve", (necessary ?? []).enumerated().map { index, need in
            "\(index + 1). \(need.what)" + (need.when.isEmpty ? "" : " (\(need.when))") + (need.why.isEmpty ? "" : " - \(need.why)")
        })
        section("In lavorazione", (working ?? []).map { "- \($0.what): \($0.state)" })
        section("Le tue cose", mine.map { "- \($0.task)" + ($0.due.isEmpty ? "" : " (\($0.due))") })
        section("Cosa hanno detto di fare gli altri", others.map { "- \($0.who): \($0.task)" + ($0.due.isEmpty ? "" : " (\($0.due))") })
        section("Da ritrovare", highlights.map { "- \($0.etichetta.lowercased()): \($0.text)" })
        section("Ancora in corso", threads.map { "- \($0.title): \($0.state)" })
        return out.joined(separator: "\n")
    }
}

#if DEBUG
extension MemoryDigest {
    /// A made-up day for looking at the layout in the simulator: launch with `-memoryShow day`.
    /// Never used otherwise.
    static let sample = MemoryDigest(
        headline: "Il progetto pilota passa a marzo e il budget è deciso",
        brief: "Quasi tutta la giornata è andata sul progetto pilota. Sam e Jo hanno deciso di partire a marzo invece che a febbraio, per provare prima il montaggio. Il budget è passato senza modifiche e per il fornitore si aspetta ancora un preventivo.",
        working: [.init(what: "Piano del pilota", state: "Nuove date decise; il piano va riscritto di conseguenza"),
                  .init(what: "Scelta del fornitore", state: "In attesa del secondo preventivo")],
        necessary: [.init(what: "Manda le nuove date del pilota alla squadra", why: "Tre persone contano ancora su febbraio", when: "oggi"),
                    .init(what: "Sollecita il secondo preventivo", why: "Senza non si può scegliere", when: "entro venerdì")],
        mine: [.init(task: "Riscrivere il piano del pilota per marzo", due: "Lunedì", from: "Sam"),
               .init(task: "Prenotare la sala montaggio", due: "", from: "")],
        others: [.init(who: "Sam", task: "Chiedere il budget firmato all’amministrazione", due: "domani"),
                 .init(who: "Jo Bloggs", task: "Mandare la lista di controllo del montaggio", due: "")],
        highlights: [.init(kind: "decision", text: "Il pilota parte il 2 marzo, non a febbraio."),
                     .init(kind: "risk", text: "Se il preventivo ritarda, l’ordine non arriva per la partenza di marzo."),
                     .init(kind: "number", text: "Dodici pezzi per il pilota, quattro di scorta.")],
        people: [.init(name: "Sam", note: "Ha guidato il discorso sul pilota; vuole il piano entro lunedì"),
                 .init(name: "Jo Bloggs", note: "Segue il montaggio; libero dal 10")],
        threads: [.init(title: "Scelta del fornitore", state: "Un preventivo arrivato, uno promesso per giovedì")],
        moments: [.init(time: "09:10", title: "Pianificazione del pilota", gist: "Date spostate a marzo quando è venuto fuori il montaggio."),
                  .init(time: "11:40", title: "Budget", gist: "Approvato così com’era."),
                  .init(time: "15:05", title: "Telefonata col fornitore", gist: "Secondo preventivo promesso per giovedì.")],
        days: nil, at: nil, sessions: 3, heard: 412)

    static func sampleDays(around date: Date) -> [MemoryDay] {
        MemoryDates.week(of: date).prefix(5).enumerated().map { index, day in
            MemoryDay(day: MemoryDates.key(day), sessions: 2, heard: 200, headline: "Una giornata inventata", tasks: 1, written: index != 3)
        }
    }
}
#endif

// MARK: - A write-up

/// A day, week or month laid out: where things stand, what is yours, what others owe, and what to find again.
struct MemoryDigestView: View {
    /// All of it, or one side of an open phone: the gist and what is the wearer's to do, or the rest.
    enum Part { case all, summary, detail }

    let digest: MemoryDigest
    let todos: [MemoryTodo]
    var part = Part.all
    let open: (String) -> Void

    var body: some View {
        // Closed, it reads in this order; open, each side takes its own and keeps the order.
        if part != .detail {
            head
            necessary
        }
        if part != .summary { working }
        if part != .detail { yours }
        if part != .summary {
            others
            more
        }
    }

    @ViewBuilder
    private var head: some View {
        Panel {
            Text(digest.headline)
                .font(Theme.heading)
                .foregroundStyle(.white)
                .fixedSize(horizontal: false, vertical: true)
            Text(digest.brief)
                .foregroundStyle(.white.opacity(0.86))
                .lineSpacing(3)
                .padding(.top, 10)
                .fixedSize(horizontal: false, vertical: true)
            if let footnote {
                Text(footnote).font(Theme.readout(.caption)).foregroundStyle(Theme.dim).padding(.top, 14)
            }
        }
    }

    @ViewBuilder
    private var necessary: some View {
        if let needs = digest.necessary, !needs.isEmpty {
            GroupName("Cosa serve")
            Panel {
                rows(Array(needs.enumerated().map { Numbered(number: $0.offset + 1, need: $0.element) })) { item in
                    HStack(alignment: .top, spacing: 14) {
                        Text("\(item.number)")
                            .font(Theme.readout(.callout, weight: .bold))
                            .foregroundStyle(.black)
                            .frame(width: 28, height: 28)
                            .background(Theme.signal, in: Circle())
                            .accessibilityLabel("Numero \(item.number)")
                        VStack(alignment: .leading, spacing: 3) {
                            Text(item.need.what).font(.body.weight(.semibold)).foregroundStyle(.white)
                                .fixedSize(horizontal: false, vertical: true)
                            if !item.need.why.isEmpty {
                                Text(item.need.why).font(.subheadline).foregroundStyle(Theme.dim)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                            if !item.need.when.isEmpty {
                                Text(item.need.when).font(Theme.readout(.caption)).foregroundStyle(Theme.signal)
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
    }

    @ViewBuilder
    private var working: some View {
        if let work = digest.working, !work.isEmpty {
            GroupName("A cosa stai lavorando")
            Panel {
                rows(work) { item in
                    VStack(alignment: .leading, spacing: 3) {
                        Text(item.what).font(.body.weight(.semibold)).foregroundStyle(.white)
                            .fixedSize(horizontal: false, vertical: true)
                        Text(item.state).font(.subheadline).foregroundStyle(Theme.dim)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
    }

    @ViewBuilder
    private var yours: some View {
        if !digest.mine.isEmpty || !todos.isEmpty {
            GroupName("Le tue cose")
            Panel {
                rows(digest.mine) { item in
                    task(item.task, detail: [item.due, item.from].filter { !$0.isEmpty }.joined(separator: " · "))
                }
                if !digest.mine.isEmpty, !todos.isEmpty { Rule() }
                if !todos.isEmpty {
                    Text("Aperte ora").font(Theme.readout(.caption)).foregroundStyle(Theme.dim).padding(.bottom, 10)
                    rows(todos) { todo in
                        task(todo.title, detail: [due(todo.due), todo.from ?? ""].filter { !$0.isEmpty }.joined(separator: " · "))
                    }
                }
            }
        }
    }

    @ViewBuilder
    private var others: some View {
        if !digest.others.isEmpty {
            GroupName("Cosa hanno detto di fare gli altri")
            Panel {
                rows(digest.others) { item in
                    VStack(alignment: .leading, spacing: 3) {
                        Text(item.who).font(Theme.label).foregroundStyle(Theme.signal)
                        Text(item.task).foregroundStyle(.white).fixedSize(horizontal: false, vertical: true)
                        if !item.due.isEmpty { Text(item.due).font(Theme.readout(.caption)).foregroundStyle(Theme.dim) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
    }

    @ViewBuilder
    private var more: some View {
        if !digest.highlights.isEmpty {
            GroupName("Da ritrovare")
            Panel {
                rows(digest.highlights) { item in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(item.etichetta)
                            .font(Theme.readout(.caption2, weight: .semibold))
                            .foregroundStyle(item.kind == "risk" ? Theme.alarm : Theme.signal)
                        Text(item.text).foregroundStyle(.white).fixedSize(horizontal: false, vertical: true)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }

        if !digest.people.isEmpty {
            GroupName("Persone")
            Panel {
                rows(digest.people) { person in
                    HStack(alignment: .top, spacing: 14) {
                        Text(String(person.name.prefix(1)).uppercased())
                            .font(Theme.readout(.callout, weight: .bold))
                            .foregroundStyle(Theme.signal)
                            .frame(width: 36, height: 36)
                            .background(Theme.deep.opacity(0.55), in: Circle())
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(person.name).font(.body.weight(.semibold)).foregroundStyle(.white)
                            Text(person.note).font(.subheadline).foregroundStyle(Theme.dim)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                Rule()
                NavigationLink { VoicesView() } label: {
                    RowLabel(symbol: "person.wave.2", title: "Voci", detail: "Chi è chi, dalla voce")
                        .frame(minHeight: 44)
                }
                .buttonStyle(.plain)
            }
        }

        if !digest.threads.isEmpty {
            GroupName("Ancora in corso")
            Panel {
                rows(digest.threads) { thread in
                    VStack(alignment: .leading, spacing: 3) {
                        Text(thread.title).font(.body.weight(.semibold)).foregroundStyle(.white)
                        Text(thread.state).font(.subheadline).foregroundStyle(Theme.dim)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }

        if let moments = digest.moments, !moments.isEmpty {
            GroupName("Durante la giornata")
            Panel {
                rows(moments) { moment in
                    HStack(alignment: .top, spacing: 14) {
                        Text(moment.time).font(Theme.readout(.subheadline)).foregroundStyle(Theme.signal)
                            .frame(width: 52, alignment: .leading)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(moment.title).font(.body.weight(.semibold)).foregroundStyle(.white)
                            Text(moment.gist).font(.subheadline).foregroundStyle(Theme.dim)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }

        if let days = digest.days, !days.isEmpty {
            GroupName("Giorno per giorno")
            Panel {
                rows(days) { line in
                    Button { open(line.day) } label: {
                        RowLabel(title: line.headline,
                                 detail: MemoryDates.date(line.day)?.formatted(.dateTime.weekday(.wide).month().day().locale(Locale(identifier: "it_IT"))) ?? line.day)
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    private struct Numbered: Hashable { let number: Int; let need: MemoryDigest.Need }

    /// Rows with a rule between them, never after the last.
    private func rows<Item: Hashable, Row: View>(_ items: [Item], @ViewBuilder row: @escaping (Item) -> Row) -> some View {
        ForEach(Array(items.enumerated()), id: \.offset) { index, item in
            if index > 0 { Rule() }
            row(item)
        }
    }

    private func task(_ title: String, detail: String) -> some View {
        HStack(alignment: .top, spacing: 14) {
            Image(systemName: "circle")
                .font(.body.weight(.medium))
                .foregroundStyle(Theme.signal)
                .padding(.top, 2)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text(title).foregroundStyle(.white).fixedSize(horizontal: false, vertical: true)
                if !detail.isEmpty { Text(detail).font(Theme.readout(.caption)).foregroundStyle(Theme.dim) }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func due(_ stamp: String?) -> String {
        guard let stamp, let date = ISO8601DateFormatter().date(from: stamp)
            ?? ISO8601DateFormatter.relay.date(from: stamp) else { return "" }
        return "entro " + date.formatted(.dateTime.weekday().hour().minute().locale(Locale(identifier: "it_IT")))
    }

    private var footnote: String? {
        var parts: [String] = []
        if let sessions = digest.sessions { parts.append("\(sessions) \(sessions == 1 ? "registrazione" : "registrazioni")") }
        if let heard = digest.heard { parts.append("\(heard) \(heard == 1 ? "riga sentita" : "righe sentite")") }
        if let at = digest.at, let date = ISO8601DateFormatter.relay.date(from: at) ?? ISO8601DateFormatter().date(from: at) {
            parts.append("scritto alle \(date.formatted(Date.FormatStyle(date: .omitted, time: .shortened, locale: Locale(identifier: "it_IT"))))")
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
}
