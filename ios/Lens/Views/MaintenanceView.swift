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
        Modulo {
            Section {
                if link.connected, let version = link.firmware {
                    LabeledContent("Sugli occhiali", value: version)
                }
                if let offer {
                    LabeledContent(published == nil ? "Sul tuo computer" : "Ultima versione", value: offer.version)
                }
                switch update {
                case .unknown, .checking:
                    HStack { ProgressView(); Text(Relay.current == nil ? "Cerco una versione" : "Chiedo al tuo computer") }
                case .current:
                    Label("Gli occhiali sono aggiornati", systemImage: "checkmark.circle.fill").foregroundStyle(Theme.signal)
                case .ready:
                    Button {
                        send()
                    } label: {
                        Label("Aggiorna gli occhiali", systemImage: "arrow.down.circle.fill").font(.headline)
                    }
                    .disabled(!link.connected)
                case .sending(let part):
                    ProgressView(value: part) { Text("Invio, \(Int(part * 100))%") }
                case .restarting:
                    HStack { ProgressView(); Text("Gli occhiali lo stanno scrivendo e si riavvieranno") }
                case .done:
                    Label("Aggiornati", systemImage: "checkmark.circle.fill").foregroundStyle(Theme.signal)
                case .failed(let why):
                    ProblemBanner(text: why) { Task { await check() } }
                }
                if let published {
                    NavigationLink("Altre versioni") { PublishedVersionsView(newest: published) }
                }
            } header: {
                Text("Firmware")
            } footer: {
                switch update {
                case .ready where !link.connected:
                    Text("Collega gli occhiali per aggiornarli.")
                case .ready, .sending:
                    Text("Ci vuole un minuto o due. Tieni l’app aperta e gli occhiali vicini. Gli occhiali controllano ogni byte prima di scrivere, e il firmware originale lì accanto non viene toccato.")
                case .restarting:
                    Text("Il display resta spento fino a un minuto. L’app ritrova gli occhiali da sola.")
                default:
                    Text(Relay.current == nil ? "L’app scarica il nostro sistema dalla pagina del progetto su GitHub e ne controlla la firma. Non serve il Roll Back."
                        : "La versione sul tuo computer va dritta agli occhiali. Non serve il Roll Back.")
                }
            }

            Section {
                switch backup.state {
                case .running(let progress):
                    ProgressView(value: progress.fraction) {
                        Text(progress.waiting ? "Aspetto gli occhiali e il tuo computer" : progress.line)
                    } currentValueLabel: {
                        Text(["\(Int(progress.fraction * 100))%", BackupRun.remaining(progress.eta)].compactMap { $0 }.joined(separator: ", "))
                    }
                    Button("Ferma", role: .cancel) { backup.stop() }
                case .idle, .done, .failed:
                    Button {
                        backup.start(link: link)
                    } label: {
                        Label("Fai il backup degli occhiali", systemImage: "externaldrive.badge.checkmark")
                    }
                    .disabled(!link.connected)
                    if case .done(let complete, _) = backup.state {
                        Label(complete ? "Backup fatto e controllato" : "Finito, con parti mancanti",
                              systemImage: complete ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                            .foregroundStyle(complete ? Theme.signal : Theme.alarm)
                    }
                    if case .failed(let why) = backup.state {
                        ProblemBanner(text: why)
                    }
                }
            } footer: {
                switch backup.state {
                case .running:
                    Text("Tieni l’app aperta e gli occhiali vicini. Se cade il collegamento o lo fermi, la parte copiata resta sul tuo computer e si riparte da lì.")
                case .done(let complete, _):
                    Text(complete
                        ? "La copia è sul tuo computer, in glasses-relay/backup. Contiene le chiavi di abbinamento degli occhiali, quindi resta lì."
                        : "Qualcosa non si è potuto leggere. Sul tuo computer avvia relay/tools/verify-backup.mjs per vedere cosa.")
                default:
                    Text(link.connected
                        ? "Copia sul tuo computer quello che hanno solo questi occhiali (indirizzo Bluetooth, calibrazione e chiavi nei primi due minuti, poi il codice di avvio e il carattere) e controlla il resto. Legge soltanto: sugli occhiali non cambia niente. In tutto da mezz’ora a un’ora; intanto puoi continuare a usarli."
                        : "Collega gli occhiali per fare il backup.")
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
                            Label(compass.checkingUntil == nil ? "Controlla mentre cammino, per 15 minuti" : "Ferma il controllo",
                                  systemImage: "figure.walk")
                        }
                        .disabled(!link.connected)
                    }
                }
                if let problem = compass.problem {
                    Text(problem).font(.footnote).foregroundStyle(Theme.alarm)
                }
                Button(role: .destructive) {
                    confirmCompass = true
                } label: {
                    Label(compass.setUp ? "Configura di nuovo" : "Configura", systemImage: "location.north.line")
                }
                .disabled(!link.connected)
                .confirmationDialog(
                    compass.setUp ? "Configurare di nuovo la bussola?" : "Configurare la bussola?", isPresented: $confirmCompass, titleVisibility: .visible
                ) {
                    Button(compass.setUp ? "Dimentica e configura di nuovo" : "Configura", role: compass.setUp ? .destructive : nil) {
                        Task {
                            if compass.setUp { try? await compass.forget() }
                            settingUpCompass = true
                        }
                    }
                } message: {
                    Text(compass.setUp
                        ? "Gli occhiali e l’app dimenticano dove guarda la tua testa, le camminate controllate finora e la correzione. La configurazione dura circa due minuti, con l’app Bussola del telefono accanto."
                        : "Circa due minuti, con l’app Bussola del telefono accanto.")
                }
            } header: {
                Text("Bussola")
            } footer: {
                Text("Gli occhiali salvano la configurazione della bussola e la tengono anche dopo un riavvio; l’app ne conserva una copia e la ridà se la perdono. L’app dice loro quanto il nord magnetico qui si scosta da quello vero e, mentre fai un percorso a piedi, confronta la loro direzione con quella in cui vai: solo somme di angoli, mai dove sei.")
            }
            .task(id: link.connected) { await compass.sync() }

            Section {
                if storageBusy {
                    HStack { ProgressView(); Text("Lavoro sulla memoria degli occhiali") }
                }
                Toggle(isOn: Binding(
                    get: { keepsSound },
                    set: { on in
                        if !on { confirmStopKeeping = true } else if GlassesStorage.mayTakeArea() { keepSound(true) } else { confirmArea = true }
                    }
                )) {
                    Label("Conserva l’audio sugli occhiali quando il telefono è lontano", systemImage: "waveform.badge.plus")
                }
                .disabled(storageBusy || !link.connected)
                Button(role: .destructive) {
                    confirmForget = true
                } label: {
                    Label("Cancella quello che gli occhiali conservano", systemImage: "trash")
                }
                .disabled(storageBusy || !link.connected)
                if let storageNote {
                    Text(storageNote).font(.footnote).foregroundStyle(.secondary)
                }
            } footer: {
                Text("L’app lo chiede una volta, al primo collegamento di occhiali che non l’hanno mai fatto, e gli occhiali se lo ricordano. L’audio sentito quando il telefono è lontano resta nella memoria degli occhiali, per ore, e viene scaricato quando il telefono torna; lì si salvano anche impostazioni e bussola. Da spento, l’audio sentito lontano dal telefono si perde dopo pochi minuti. Quella memoria era del firmware originale: i suoi dati salvati vengono cancellati la prima volta che accendi questa opzione, dopo che gli occhiali hanno provato un blocco non usato.")
            }
            .alert(AreaQuestion.title, isPresented: $confirmArea) {
                Button("Sì") {
                    GlassesStorage.answerArea(true)
                    keepSound(true)
                }
                Button("Non ora", role: .cancel) {}
            } message: {
                Text(AreaQuestion.words)
            }
            .confirmationDialog("Cancellare l’audio che gli occhiali conservano? Quello che il telefono non ha scaricato va perso.", isPresented: $confirmForget, titleVisibility: .visible) {
                Button("Cancella", role: .destructive) { forgetStored() }
            }
            .confirmationDialog("Smettere di conservare l’audio sugli occhiali? Quello sentito quando il telefono è lontano andrà perso dopo pochi minuti, e quello che gli occhiali hanno ora e il telefono non ha scaricato viene cancellato. L’app non lo riaccende da sola.", isPresented: $confirmStopKeeping, titleVisibility: .visible) {
                Button("Smetti e cancella", role: .destructive) { keepSound(false) }
            }
            .task(id: link.connected) {
                guard link.connected else { return }
                if let keeps = try? await link.keepsSound() { keepsSound = keeps }
            }

            Section {
                Toggle("Processore più lento a display spento", isOn: $slowClock)
                Text("Cosa può succedere: l’ascolto può andare a scatti o perdere un po’ di audio. Gli occhiali se ne accorgono e tornano da soli a piena velocità.")
                    .font(.footnote).foregroundStyle(Theme.dim)
                Toggle("Riposo più profondo da chiusi", isOn: $deeperRest)
                Text("Dopo venti secondi da chiusi, la radio dorme tra un evento e l’altro, il processore va a metà ritmo e al telefono si chiede di aspettare gli occhiali fino a un secondo e mezzo. Cosa può succedere: il collegamento può cadere mentre sono chiusi; aprendoli torna tutto come prima.")
                    .font(.footnote).foregroundStyle(Theme.dim)
                Toggle("Sonno profondo dopo \(LensDefaults.deepSleepMinutes) minuti da chiusi", isOn: $deepSleep)
                Text("Gli occhiali chiudono il collegamento e smettono di farsi trovare, come fa il firmware del produttore, finché non li apri o li metti in carica; l’app li ritrova pochi secondi dopo. Nel frattempo non gli arriva niente.")
                    .font(.footnote).foregroundStyle(Theme.dim)
                if let power = ears.status?.power {
                    if slowClock {
                        Text(power & 4 != 0 ? "Gli occhiali sono tornati a pieno ritmo: a metà erano troppo lenti per quello che stavano facendo."
                            : power & 2 != 0 ? "Ora a metà ritmo." : power & 1 != 0 ? "Permesso; ora a pieno ritmo." : "Non ancora applicato.")
                            .font(.footnote).foregroundStyle(Theme.dim)
                    }
                    if deeperRest || deepSleep {
                        Text(power & 256 != 0 ? "Gli occhiali si sono riavviati mentre riposavano chiusi in uno di questi modi."
                            : power & 96 != 0 ? "Il riposo da chiusi in questi modi è permesso." : "Il riposo da chiusi in questi modi non è ancora applicato.")
                            .font(.footnote).foregroundStyle(Theme.dim)
                    }
                } else if (slowClock || deeperRest || deepSleep) && link.connected {
                    Text("Il firmware di questi occhiali non ha queste opzioni, oppure non ha ancora risposto.")
                        .font(.footnote).foregroundStyle(Theme.dim)
                }
                if let note = ears.trialNote {
                    ProblemBanner(text: note)
                }
            } header: {
                Text("Batteria")
            } footer: {
                Text("Modi per far durare di più le batterie. A ogni avvio degli occhiali sono tutti spenti, e si applicano entro dieci secondi mentre l’app è in ascolto. Se gli occhiali si riavviano, l’app li spegne tutti qui.")
            }

            Section {
                NavigationLink {
                    FirmwareUpdateView()
                } label: {
                    Label("Installa dal firmware originale", systemImage: "arrow.uturn.backward.circle")
                }
            } footer: {
                Text("Solo per la prima installazione o dopo un Roll Back: manda tutto il pacchetto a occhiali che hanno il firmware originale.")
            }

            Section {
                NavigationLink {
                    OnPhoneSpeechTrial()
                } label: {
                    Label("Prova della voce", systemImage: "waveform.and.mic")
                }
            } footer: {
                Text("Prova se questo iPhone riesce da solo a trasformare in testo quello che sentono gli occhiali, anche da bloccato.")
            }

            Section {
                ForEach(ExtraMemory.Step.allCases, id: \.self) { step in
                    if step == .retain {
                        Picker("Clock fermo per", selection: $memoryOff) {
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
                Button("Controlla ora lo schema") { checkMemoryPattern() }
                    .disabled(memoryBusy || !link.connected || memory?.waiting != true)
                Button("Fai ripartire il clock") { releaseMemory() }
                    .disabled(memoryBusy || !link.connected)
                Text("Chiude il passo 2, come fa un riavvio degli occhiali. L’interruttore Memoria extra in Sugli occhiali tiene il clock da solo.").font(.footnote).foregroundStyle(Theme.dim)
                if let memoryNote {
                    Text(memoryNote).font(.footnote).foregroundStyle(Theme.alarm)
                }
            } header: {
                Text("Memoria extra")
            } footer: {
                Text("Una prova della memoria che gli occhiali hanno e ancora non usano. Fai i passi in ordine, a mano; ognuno richiede che il precedente sia riuscito dall’ultimo avvio degli occhiali. Al passo 5 basta il passo 3, oppure l’interruttore Memoria extra acceso e pronto. Dopo ogni passo una copia del registro degli occhiali va al tuo computer.")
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
                    Label("Prova la modalità spedizione (in carica)", systemImage: "powersleep")
                }
                // TODO: enable again, and take the line out, once the firmware that fixes this is on the glasses.
                .disabled(true)
                Text("Non usarla ancora: dopo questa prova i display sono rimasti spenti. La correzione è in lavorazione.")
                    .font(.footnote).foregroundStyle(Theme.alarm)
                if let power = ears.status?.power, power & 7168 != 0 {
                    Text(power & 1024 != 0 ? "Rifiutata: gli occhiali non sono in carica. Non è stato scritto niente."
                        : power & 2048 != 0 ? "La richiesta è arrivata a entrambe le batterie. Togli gli occhiali dalla carica: se si spengono, la modalità spedizione funziona; rimettili in carica per accenderli. Se dopo un minuto sono ancora accesi, gli occhiali annullano l’impostazione."
                        : "Finita: gli occhiali sono rimasti accesi, quindi l’impostazione è stata annullata. Il loro registro dice cosa ha risposto ogni batteria.")
                        .font(.footnote).foregroundStyle(Theme.dim)
                }
            } header: {
                Text("Modalità spedizione")
            } footer: {
                Text("In modalità spedizione ogni batteria si stacca da sola quando gli occhiali sono scarichi, per non consumarsi ancora; li riaccende solo il caricatore, e ripartono come da freddi. Per ora non si attiva con la batteria scarica. Qui la provi una volta col caricatore collegato, dove non può lasciare gli occhiali morti, e si applica entro dieci secondi mentre l’app è in ascolto.")
            }
        }
        .onBackdrop()
        .navigationTitle("Manutenzione")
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
            // A release is offered only when it is newer; an older one is under "Altre versioni".
            switch published.version.standing(on: link.firmware) {
            case .newer: update = .ready
            case .current, .older: update = .current
            case .unknown: update = .checking
            case .notOurs: update = .failed("Gli occhiali hanno il firmware RayNeo. Usa \"Installa dal firmware originale\" qui sotto.")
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
                    update = .failed("Gli occhiali non sono tornati con la nuova versione. Se mostrano il firmware originale, l’aggiornamento non è stato scritto per intero e sono tornati indietro senza danni: installa dal firmware originale qui sotto.")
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
                    ? "Ora gli occhiali conservano nella loro memoria quello che sentono quando il telefono è lontano."
                    : "Ora gli occhiali non conservano audio in memoria. Quello sentito quando il telefono è lontano si perde dopo pochi minuti."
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
                storageNote = "Ora gli occhiali non conservano audio."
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
