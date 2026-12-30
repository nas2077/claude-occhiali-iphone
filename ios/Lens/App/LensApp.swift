import SwiftUI
import UIKit

@main
struct LensApp: App {
    @State private var trouble: Bool

    init() {
        Crumbs.begin()
        // Pensa il telefono con Claude, senza chiederlo: le pagine leggono questa scelta appena si aprono.
        if UserDefaults.standard.string(forKey: BrainMode.key) == nil { BrainMode.phone.save() }
        // Il collegamento agli occhiali è acceso da subito: si può sempre spegnere nella pagina Occhiali.
        UserDefaults.standard.register(defaults: ["glassesDirectLink": true])
        // Before anything asks whether to listen: a phone that was listening goes on as it was.
        ListeningConsent.settle()
        _trouble = State(initialValue: Crumbs.endedWhileOpening)
        Theme.install()
        LinkJournal.keep(at: FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("link-journal.txt"))
        LinkJournal.deliver = { text in try? await Relay.current?.savePhoneLog(Data(text.utf8)) }
        LinkJournal.note("Lens started")
        // iOS starts Lens again in the background when the glasses answer after it had to end
        // Lens. No screen comes up then, so what the first screen starts is started from here.
        // Not after an opening that went wrong: nothing is started then until it is asked for.
        if !Crumbs.endedWhileOpening {
            BluetoothCentral.restored = { Task { @MainActor in await LensApp.open() } }
        }
        // The central is made now so that iOS can hand back what it kept; only with the link
        // switched on, since making it is what asks for leave to use Bluetooth.
        if GlassesLink.shared.enabled { BluetoothCentral.shared.wake() }
        Crumbs.mark("set up")
    }

    private static var opened = false

    /// Everything Lens keeps running, started once: by the first screen, or without one when
    /// iOS started Lens for the glasses. Listening follows the same switch and the same pause
    /// as ever: nothing is listened to here that would not be with Lens opened by hand.
    static func open() async {
        guard !opened else { return }
        opened = true
        Crumbs.mark("first screen up; reminders")
        await RemindersBridge.shared.sync()
        Crumbs.mark("dashboard feed")
        DashboardFeed.shared.start()
        Crumbs.mark("glasses link")
        GlassesLink.shared.start()
        // A pause set before Lens was last closed still runs, and ends on time.
        _ = ListeningPause.shared
        // So do timers: the ones still running are counted on, the rest forgotten.
        _ = Timers.shared
        // What wakes it, told to the desktop.
        WakePhrase.shared.start()
        // The morning briefing, the nudge and the card before a meeting.
        Ahead.shared.start()
        Crumbs.mark("microphone")
        await PhoneMicrophone.shared.hold()
        // Listening that was on stays on across a restart or an update of Lens.
        ProactiveCards.shared.follow()
        MeetingRecorder.shared.keepListening()
        Crumbs.mark("opened")
        if UIApplication.shared.applicationState == .background { Crumbs.settled("opened in the background") }
    }

    /// A relay address was saved: what waited for one starts now, not at its next turn.
    static func relaySet() async {
        Task { await WakePhrase.shared.learnName() }
        MeetingRecorder.shared.keepListening()
        await VoiceBook.shared.load()
        await DashboardFeed.shared.send(force: true)
    }

    var body: some Scene {
        WindowGroup {
            if trouble {
                OpeningTroubleView { trouble = false }.preferredColorScheme(.dark)
            } else {
                app
            }
        }
    }

    private var app: some View {
            RootView()
                .tint(Theme.signal)
                .preferredColorScheme(.dark)
                .environment(MeetingRecorder.shared)
                .environment(DashboardFeed.shared)
                .environment(GlassesLink.shared)
                .task { await LensApp.open() }
    }
}

/// The five tabs, and a bar above them while a route is running.
struct RootView: View {
    enum Tab: Hashable { case record, drive, meetings, glasses, settings }

    /// The first tab shown. Launching with `-startTab drive` (or meetings, glasses, settings)
    /// opens there, which is how screenshots of each tab are taken in the simulator.
    @State private var tab: Tab = {
        switch UserDefaults.standard.string(forKey: "startTab") {
        case "drive": .drive
        case "meetings", "memory": .meetings
        case "glasses": .glasses
        case "settings": .settings
        default: .record
        }
    }()
    @State private var navigator = Navigator.shared
    @State private var askRelay = RelayAddress.shouldAsk()
    @State private var consent = ListeningAsk.shared
    @Environment(\.scenePhase) private var scene
    @AppStorage(RelayAddress.key) private var relayAddress = ""
    @AppStorage(BrainMode.key) private var brain = ""
    private var alone: Bool { brain == BrainMode.phone.rawValue }

    var body: some View {
        TabView(selection: $tab) {
            RecordView()
                .tabItem { Label("Registra", systemImage: "record.circle") }
                .tag(Tab.record)
            NavigateView()
                .tabItem { Label("Naviga", systemImage: "car") }
                .tag(Tab.drive)
            // Made afresh when the first relay address is saved, so that they load.
            Group {
                if alone {
                    NeedsRelayView(title: "Memoria", symbol: "calendar", words: "Con il solo telefono non si conserva niente di quello che si dice, quindi non c'è niente da rivedere. Con il tuo computer ogni giorno e ogni riunione vengono scritti qui.")
                } else {
                    MemoryView().id(relayAddress.isEmpty)
                }
            }
                .tabItem { Label("Memoria", systemImage: "calendar") }
                .tag(Tab.meetings)
            GlassesView()
                .id("\(relayAddress.isEmpty) \(alone)")
                .tabItem { Label("Occhiali", systemImage: "eyeglasses") }
                .tag(Tab.glasses)
            SettingsView()
                .tabItem { Label("Impostazioni", systemImage: "gearshape") }
                .tag(Tab.settings)
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            // A route under way is in sight from every tab but its own.
            if navigator.running, tab != .drive { drivingBar }
        }
        .mirrorMark()
        .sheet(isPresented: $askRelay, onDismiss: {
            UserDefaults.standard.set(true, forKey: RelayAddress.askedKey)
            consent.atOpening()
        }) {
            FirstChoiceView().environment(\.foldSide, .whole)
        }
        // Before the first listening: what it does, and a yes to it.
        .sheet(isPresented: $consent.showing, onDismiss: { UserDefaults.standard.set(true, forKey: ListeningConsent.askedKey) }) {
            ListeningConsentView().environment(\.foldSide, .whole)
        }
        .onAppear { Sveglia.suona(); if !askRelay { consent.atOpening() } }
        .firstQuestions(waiting: askRelay || consent.showing)
        // Started by iOS before the phone was first unlocked, Lens could not read its settings.
        .onChange(of: scene) { _, now in if now == .active { ProactiveCards.shared.follow(); Sveglia.suona() } }
        .onOpenURL { link in
            // An app file from Files or the share sheet: taken in, and its page shown.
            if link.isFileURL, link.pathExtension.lowercased() == "iodash" {
                DashboardLibrary.shared.open(link)
                tab = .glasses
                return
            }
            if link.isFileURL {
                HostedApps.shared.open(link)
                HostedApps.shared.showPage = true
                tab = .glasses
                return
            }
            // A compass calibration to put back: only after a yes (`FirstQuestions`).
            if let compass = CompassLink(link) {
                FirstQuestions.shared.askCompass(compass)
                return
            }
            // A place shared to "Drive with Lens": show the Drive tab, where what happens next is said.
            guard let place = SharedPlace(link: link) else { return }
            tab = .drive
            Task { await Navigator.shared.start(place) }
        }
    }

    private var drivingBar: some View {
        HStack(spacing: 12) {
            Button {
                tab = .drive
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: "location.north.line.fill").foregroundStyle(Theme.signal)
                    VStack(alignment: .leading, spacing: 0) {
                        Text("Verso \(navigator.destination)").font(.subheadline.weight(.semibold)).lineLimit(1)
                        if !navigator.toTurn.isEmpty {
                            Text("\(navigator.toTurn), \(navigator.instruction)").font(Theme.readout(.caption)).lineLimit(1)
                        }
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint("Mostra il percorso")
            Button("Fine") { navigator.stop() }
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Theme.alarm)
                .padding(.horizontal, 14)
                .frame(minHeight: 44)
        }
        .foregroundStyle(.white)
        .padding(.leading, 16)
        .padding(.trailing, 6)
        .padding(.vertical, 4)
        .background(Theme.deep.opacity(0.92), in: Capsule())
        .overlay(Capsule().strokeBorder(Theme.signal.opacity(0.35)))
        .padding(.horizontal, 12)
        .padding(.bottom, 6)
    }
}
