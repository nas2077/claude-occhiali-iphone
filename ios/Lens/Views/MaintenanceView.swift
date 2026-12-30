import SwiftUI

/// The things done rarely and with care: updating the glasses, backing them up, and what they
/// keep and save; last, a first install and the tests still to be run.
struct MaintenanceView: View {
    @Environment(GlassesLink.self) private var link
    @AppStorage(GlassesEars.slowClockKey) private var slowClock = false
    @AppStorage(GlassesEars.deeperRestKey) private var deeperRest = false
    @AppStorage(GlassesEars.deepSleepKey) private var deepSleep = false
    @State private var offer: Relay.IoLocalUpdate?
    /// Set when the offer is the newest release on GitHub, for want of a relay.
    @State private var published: PublishedRelease?
    @State private var update = Update.unknown
    @State private var backup = BackupRun.shared
    @State private var storageBusy = false
    @State private var storageNote: String?
    @State private var confirmForget = false
    @State private var keepsSound = false
    @State private var confirmStopKeeping = false
    @State private var confirmArea = false
    @State private var ears = GlassesEars.shared
    @State private var memory: ExtraMemory.State?
    @State private var memoryOff = ExtraMemory.OffTime.halfMinute
    @State private var memoryNote: String?
    @State private var memoryBusy = false
    @State private var compass = CompassKeeper.shared
    @State private var confirmCompass = false
    @State private var settingUpCompass = false

    /// Where an update from this phone has got to.
    enum Update: Equatable {
        case unknown, checking, current, ready
        case sending(Double)
        case restarting
        case done
        case failed(String)
    }

    var body: some View {
        Form {
            Section {
                if link.connected, let version = link.firmware {
                    LabeledContent("On the glasses", value: version)
                }
                if let offer {
                    LabeledContent(published == nil ? "On your relay" : "Newest release", value: offer.version)
                }
                switch update {
                case .unknown, .checking:
                    HStack { ProgressView(); Text(Relay.current == nil ? "Looking for a release" : "Asking your relay") }
                case .current:
                    Label("The glasses are up to date", systemImage: "checkmark.circle.fill").foregroundStyle(Theme.signal)
                case .ready:
                    Button {
                        send()
                    } label: {
                        Label("Update the glasses", systemImage: "arrow.down.circle.fill").font(.headline)
                    }
                    .disabled(!link.connected)
                case .sending(let part):
                    ProgressView(value: part) { Text("Sending, \(Int(part * 100))%") }
                case .restarting:
                    HStack { ProgressView(); Text("The glasses are writing it and will restart") }
                case .done:
                    Label("Updated", systemImage: "checkmark.circle.fill").foregroundStyle(Theme.signal)
                case .failed(let why):
                    ProblemBanner(text: why) { Task { await check() } }
                }
                if let published {
                    NavigationLink("Other versions") { PublishedVersionsView(newest: published) }
                }
            } header: {
                Text("Firmware")
            } footer: {
                switch update {
                case .ready where !link.connected:
                    Text("Connect the glasses to update them.")
                case .ready, .sending:
                    Text("Takes a minute or two. Keep Lens open and the glasses nearby. The glasses check every byte before writing anything, and the stock firmware beside it is not touched.")
                case .restarting:
                    Text("The display goes dark for up to a minute. Lens finds the glasses again by itself.")
                default:
                    Text(Relay.current == nil ? "Lens gets io-local from the project's page on GitHub and checks its signature. No Roll Back is needed."
                        : "The build on your relay is sent straight to the glasses. No Roll Back is needed.")
                }
            }

            Section {
                switch backup.state {
                case .running(let progress):
                    ProgressView(value: progress.fraction) {
                        Text(progress.waiting ? "Waiting for the glasses and your relay" : progress.line)
                    } currentValueLabel: {
                        Text(["\(Int(progress.fraction * 100))%", BackupRun.remaining(progress.eta)].compactMap { $0 }.joined(separator: ", "))
                    }
                    Button("Stop", role: .cancel) { backup.stop() }
                case .idle, .done, .failed:
                    Button {
                        backup.start(link: link)
                    } label: {
                        Label("Back up the glasses", systemImage: "externaldrive.badge.checkmark")
                    }
                    .disabled(!link.connected)
                    if case .done(let complete, _) = backup.state {
                        Label(complete ? "Backed up and checked" : "Finished, with gaps",
                              systemImage: complete ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                            .foregroundStyle(complete ? Theme.signal : .orange)
                    }
                    if case .failed(let why) = backup.state {
                        ProblemBanner(text: why)
                    }
                }
            } footer: {
                switch backup.state {
                case .running:
                    Text("Keep Lens open and the glasses nearby. If the link drops or you stop, what was copied is kept on your computer and it carries on from there.")
                case .done(let complete, _):
                    Text(complete
                        ? "The copy is on your computer, in glasses-relay/backup. It holds the glasses' pairing keys, so it stays there."
                        : "Something could not be read. On your computer, run relay/tools/verify-backup.mjs to see what.")
                default:
                    Text(link.connected
                        ? "Copies what only these glasses have to your computer (their Bluetooth address, calibration and keys in the first couple of minutes, then the boot code and the font) and checks the rest. It only reads: nothing on the glasses is changed. Half an hour to an hour in all; you can keep using the glasses."
                        : "Connect the glasses to back them up.")
                }
            }

            Section {
                Text(compass.statusWords)
                if compass.setUp {
                    Text(compass.walkWords).font(.footnote).foregroundStyle(Theme.dim)
                    if !compass.walk.done {
                        Button {
                            compass.checkingUntil == nil ? compass.checkWhileWalking() : compass.stopChecking()
                        } label: {
                            Label(compass.checkingUntil == nil ? "Check while I walk, for 15 minutes" : "Stop checking",
                                  systemImage: "figure.walk")
                        }
                        .disabled(!link.connected)
                    }
                }
                if let problem = compass.problem {
                    Text(problem).font(.footnote).foregroundStyle(.orange)
                }
                Button(role: .destructive) {
                    confirmCompass = true
                } label: {
                    Label(compass.setUp ? "Set up again" : "Set up", systemImage: "location.north.line")
                }
                .disabled(!link.connected)
                .confirmationDialog(
                    compass.setUp ? "Set up the compass again?" : "Set up the compass?", isPresented: $confirmCompass, titleVisibility: .visible
                ) {
                    Button(compass.setUp ? "Forget it and set up again" : "Set up", role: compass.setUp ? .destructive : nil) {
                        Task {
                            if compass.setUp { try? await compass.forget() }
                            settingUpCompass = true
                        }
                    }
                } message: {
                    Text(compass.setUp
                        ? "The glasses and Lens forget which way your head faces, the walks checked so far and the correction. The set-up takes about two minutes, with the phone's Compass app beside you."
                        : "About two minutes, with the phone's Compass app beside you.")
                }
            } header: {
                Text("Compass")
            } footer: {
                Text("The glasses save their compass set-up and keep it through a restart; Lens holds a copy and gives it back if they lose it. Lens tells them how far magnetic north is from true north here, and while you walk a route it checks their heading against the way you are going: sums of angles only, never where you are.")
            }
            .task(id: link.connected) { await compass.sync() }

            Section {
                if storageBusy {
                    HStack { ProgressView(); Text("Working on the glasses' storage") }
                }
                Toggle(isOn: Binding(
                    get: { keepsSound },
                    set: { on in
                        if !on { confirmStopKeeping = true } else if GlassesStorage.mayTakeArea() { keepSound(true) } else { confirmArea = true }
                    }
                )) {
                    Label("Keep sound on the glasses while the phone is away", systemImage: "waveform.badge.plus")
                }
                .disabled(storageBusy || !link.connected)
                Button(role: .destructive) {
                    confirmForget = true
                } label: {
                    Label("Forget what the glasses are holding", systemImage: "trash")
                }
                .disabled(storageBusy || !link.connected)
                if let storageNote {
                    Text(storageNote).font(.footnote).foregroundStyle(.secondary)
                }
            } footer: {
                Text("Lens asks once, when glasses that never did this first connect, and the glasses remember it. Sound heard while the phone is away is kept on the glasses' own storage, for hours, and fetched when the phone is back; their settings and compass are saved there too. Off means sound heard away from the phone is lost after a few minutes. The storage was the stock firmware's: its saved data is erased the first time this is on, after the glasses have tested one unused block.")
            }
            .alert(AreaQuestion.title, isPresented: $confirmArea) {
                Button("Yes") {
                    GlassesStorage.answerArea(true)
                    keepSound(true)
                }
                Button("Not now", role: .cancel) {}
            } message: {
                Text(AreaQuestion.words)
            }
            .confirmationDialog("Erase the sound the glasses are holding? What the phone has not fetched is lost.", isPresented: $confirmForget, titleVisibility: .visible) {
                Button("Forget it", role: .destructive) { forgetStored() }
            }
            .confirmationDialog("Stop keeping sound on the glasses? Sound heard while the phone is away will then be lost after a few minutes, and what the glasses hold now and the phone has not fetched is erased. Lens will not switch this back on by itself.", isPresented: $confirmStopKeeping, titleVisibility: .visible) {
                Button("Stop and erase", role: .destructive) { keepSound(false) }
            }
            .task(id: link.connected) {
                guard link.connected else { return }
                if let keeps = try? await link.keepsSound() { keepsSound = keeps }
            }

            Section {
                Toggle("Slower processor while the display is off", isOn: $slowClock)
                Text("What can go wrong: listening may stutter or lose a little sound. The glasses notice and go back to full speed by themselves.")
                    .font(.footnote).foregroundStyle(Theme.dim)
                Toggle("Deeper rest while folded", isOn: $deeperRest)
                Text("Folded for twenty seconds, the radio sleeps between its events, the processor goes at half pace and the phone is asked to wait up to a second and a half for the glasses. What can go wrong: the link may drop while they are folded; opening them puts everything back.")
                    .font(.footnote).foregroundStyle(Theme.dim)
                Toggle("Deep sleep after \(LensDefaults.deepSleepMinutes) minutes folded", isOn: $deepSleep)
                Text("The glasses end the link and stop advertising, as the maker's firmware does, until they are opened or put on a charger; Lens finds them again a few seconds after. Nothing reaches them meanwhile.")
                    .font(.footnote).foregroundStyle(Theme.dim)
                if let power = ears.status?.power {
                    if slowClock {
                        Text(power & 4 != 0 ? "The glasses went back to full pace: half was too slow for what they were doing."
                            : power & 2 != 0 ? "At half pace now." : power & 1 != 0 ? "Allowed; at full pace now." : "Not taken up yet.")
                            .font(.footnote).foregroundStyle(Theme.dim)
                    }
                    if deeperRest || deepSleep {
                        Text(power & 256 != 0 ? "The glasses restarted while resting folded in one of these ways."
                            : power & 96 != 0 ? "Resting folded in these ways is allowed." : "Resting folded in these ways is not taken up yet.")
                            .font(.footnote).foregroundStyle(Theme.dim)
                    }
                } else if (slowClock || deeperRest || deepSleep) && link.connected {
                    Text("These glasses' firmware does not have these, or has not answered yet.")
                        .font(.footnote).foregroundStyle(Theme.dim)
                }
                if let note = ears.trialNote {
                    ProblemBanner(text: note)
                }
            } header: {
                Text("Battery")
            } footer: {
                Text("Ways to make the batteries last longer. All are off whenever the glasses start, and are taken up within ten seconds while Lens is listening. If the glasses restart, Lens switches all of them off here.")
            }

            Section {
                NavigationLink {
                    FirmwareUpdateView()
                } label: {
                    Label("Install from the stock firmware", systemImage: "arrow.uturn.backward.circle")
                }
            } footer: {
                Text("Only for a first install, or after a Roll Back: sends the whole package to glasses that are on the stock firmware.")
            }

            Section {
                NavigationLink {
                    OnPhoneSpeechTrial()
                } label: {
                    Label("Speech trial", systemImage: "waveform.and.mic")
                }
            } footer: {
                Text("Tests whether this iPhone can turn what the glasses hear into text by itself, also while it is locked.")
            }

            Section {
                ForEach(ExtraMemory.Step.allCases, id: \.self) { step in
                    if step == .retain {
                        Picker("Clock off for", selection: $memoryOff) {
                            ForEach(ExtraMemory.OffTime.allCases, id: \.self) { Text($0.title).tag($0) }
                        }
                        .disabled(memoryBusy)
                    }
                    Button(step.title) { memoryStep(step) }
                        .disabled(memoryBusy || !link.connected)
                    Text(step.explained).font(.footnote).foregroundStyle(Theme.dim)
                    if let memory, let words = ExtraMemory.words(memory, step) {
                        Text(words).font(.footnote).foregroundStyle(.secondary)
                    }
                }
                Button("Check the pattern now") { checkMemoryPattern() }
                    .disabled(memoryBusy || !link.connected || memory?.waiting != true)
                Button("Let the clock go again") { releaseMemory() }
                    .disabled(memoryBusy || !link.connected)
                Text("Ends step 2, as a restart of the glasses does. The Extra memory switch under On the glasses holds the clock by itself.").font(.footnote).foregroundStyle(Theme.dim)
                if let memoryNote {
                    Text(memoryNote).font(.footnote).foregroundStyle(.orange)
                }
            } header: {
                Text("Extra memory")
            } footer: {
                Text("A test of memory the glasses have and do not use yet. Do the steps in order, by hand; each needs the one before it to have passed since the glasses last started. Step 5 needs only step 3, or the Extra memory switch on and ready. After each step a copy of the glasses' log goes to your relay.")
            }
            .task(id: link.connected) {
                if !memoryBusy { memory = link.connected ? try? await link.memoryState() : nil }
                // Step 5 goes on by itself in the glasses: how far it is.
                while link.connected, !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(10))
                    guard !Task.isCancelled, !memoryBusy, memory?.waiting == true else { continue }
                    if let now = try? await link.memoryState(), !memoryBusy {
                        memory = now
                        if !now.waiting, now.running == nil { try? await link.sendLog() }
                    }
                }
            }

            Section {
                Button {
                    ears.askShipTest()
                } label: {
                    Label("Test ship mode (on the charger)", systemImage: "powersleep")
                }
                // TODO: enable again, and take the line out, once the firmware that fixes this is on the glasses.
                .disabled(true)
                Text("Do not use yet: after this test the displays stayed off. A fix is being made.")
                    .font(.footnote).foregroundStyle(.orange)
                if let power = ears.status?.power, power & 7168 != 0 {
                    Text(power & 1024 != 0 ? "Refused: the glasses are not on a charger. Nothing was written."
                        : power & 2048 != 0 ? "Both batteries were asked. Take the glasses off the charger: if they go off, ship mode works; put them back on it to start them. If they are still running a minute later the glasses take the setting back out."
                        : "Over: the glasses kept running, so the setting was taken back out. Their log says what each battery answered.")
                        .font(.footnote).foregroundStyle(Theme.dim)
                }
            } header: {
                Text("Ship mode")
            } footer: {
                Text("Ship mode is each battery cutting itself off, for when the glasses are empty, so that it is not drained further; only a charger brings them back, and they then start as from cold. It is not switched on for an empty battery yet. This tries it once with the charger connected, where it cannot leave the glasses dead, and is taken up within ten seconds while Lens is listening.")
            }
        }
        .onBackdrop()
        .navigationTitle("Maintenance")
        .navigationDestination(isPresented: $settingUpCompass) { CompassSetupView() }
        .navigationBarTitleDisplayMode(.inline)
        .task { await check() }
        .onChange(of: link.firmware) { _, _ in settle() }
    }

    /// Ask the desktop what it has, and compare it with what the glasses say they run.
    private func check() async {
        update = .checking
        do {
            if let relay = Relay.current {
                offer = try await relay.ioLocalUpdate()
                published = nil
            } else {
                let release = try await PublishedReleases().latest()
                (offer, published) = (.init(release), release)
            }
            settle()
        } catch where RelayCall.calledOff(error) {
            // The page was left; coming back asks again.
        } catch {
            (offer, published) = (nil, nil)
            update = .failed(message(error))
        }
    }

    /// Up to date or not, once both sides are known. An update under way is left alone until
    /// the glasses come back calling themselves by the new name.
    private func settle() {
        guard let offer else { return }
        let same = link.firmware == offer.version
        switch update {
        case .sending: return
        case .restarting: if same { update = .done }
        case .done: return
        default:
            guard let published, link.connected else { update = same ? .current : .ready; break }
            // A release is offered only when it is newer; an older one is under "Other versions".
            switch published.version.standing(on: link.firmware) {
            case .newer: update = .ready
            case .current, .older: update = .current
            case .unknown: update = .checking
            case .notOurs: update = .failed("The glasses run RayNeo's firmware. Use \"Install from the stock firmware\" below.")
            }
        }
    }

    private func send() {
        guard let offer else { return }
        update = .sending(0)
        UIApplication.shared.isIdleTimerDisabled = true
        Task {
            defer { UIApplication.shared.isIdleTimerDisabled = false }
            do {
                try await link.install(offer, published: published) { part in
                    Task { @MainActor in
                        if case .sending = update { update = .sending(part) }
                    }
                }
                update = .restarting
                // If they have not come back as the new build in three minutes, say so.
                try? await Task.sleep(for: .seconds(180))
                if update == .restarting {
                    update = .failed("The glasses have not come back on the new build. If they show the stock firmware, the update was not written whole and they fell back safely: install from the stock firmware below.")
                }
            } catch {
                update = .failed(message(error))
            }
        }
    }

    private func keepSound(_ on: Bool) {
        storageBusy = true
        storageNote = nil
        Task {
            defer { storageBusy = false }
            do {
                try await link.keepSound(on)
                keepsSound = on
                storageNote = on
                    ? "The glasses now keep what they hear on their own storage while the phone is away."
                    : "The glasses keep no sound on their storage now. Sound heard while the phone is away is lost after a few minutes."
            } catch {
                storageNote = error.localizedDescription
                if let keeps = try? await link.keepsSound() { keepsSound = keeps }
            }
        }
    }

    private func forgetStored() {
        storageBusy = true
        storageNote = nil
        Task {
            defer { storageBusy = false }
            do {
                try await link.forgetStoredSound()
                storageNote = "The glasses hold no sound now."
            } catch {
                storageNote = error.localizedDescription
            }
        }
    }

    private func memoryStep(_ step: ExtraMemory.Step) {
        memoryBusy = true
        memoryNote = nil
        UIApplication.shared.isIdleTimerDisabled = true
        Task {
            defer {
                memoryBusy = false
                UIApplication.shared.isIdleTimerDisabled = false
            }
            do {
                memory = try await link.memoryStep(step, off: memoryOff) { state in
                    Task { @MainActor in
                        if memoryBusy { memory = state }
                    }
                }
                try? await link.sendLog()
            } catch {
                memoryNote = error.localizedDescription
            }
        }
    }

    private func checkMemoryPattern() {
        memoryBusy = true
        memoryNote = nil
        Task {
            defer { memoryBusy = false }
            do {
                memory = try await link.checkMemoryPattern()
                try? await link.sendLog()
            } catch {
                memoryNote = error.localizedDescription
            }
        }
    }

    private func releaseMemory() {
        memoryBusy = true
        memoryNote = nil
        Task {
            defer { memoryBusy = false }
            do { memory = try await link.releaseMemory() } catch { memoryNote = error.localizedDescription }
        }
    }

    private func message(_ error: Error) -> String {
        RelayCall.words(error)
    }
}
