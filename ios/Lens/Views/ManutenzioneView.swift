import SwiftUI

/// Le cose che si fanno di rado, ognuna nella sua pagina.
struct ManutenzioneView: View {
    @State private var compass = CompassKeeper.shared

    var body: some View {
        Screen {
            Panel {
                NavigationLink { BussolaView() } label: { RowLabel(symbol: "location.north.line", title: "Bussola", detail: compass.setUp ? "Pronta" : "Da configurare, due minuti") }
                Rule()
                NavigationLink { AudioLontanoView() } label: { RowLabel(symbol: "waveform", title: "Audio senza telefono", detail: "Cosa tengono gli occhiali da soli") }
                Rule()
                NavigationLink { RisparmioView() } label: { RowLabel(symbol: "battery.75percent", title: "Batteria", detail: "Farla durare di più") }
            }
            .buttonStyle(.plain)
            Panel {
                if Relay.current != nil {
                    NavigationLink { CopiaView() } label: { RowLabel(symbol: "externaldrive", title: "Copia di sicurezza", detail: "Sul tuo computer") }
                    Rule()
                }
                NavigationLink { OnPhoneSpeechTrial() } label: { RowLabel(symbol: "waveform.and.mic", title: "Prova della voce", detail: "Se l’iPhone capisce da solo quello che dici") }
                Rule()
                NavigationLink { MemoriaExtraView() } label: { RowLabel(symbol: "memorychip", title: "Memoria extra", detail: "Una prova, un passo per volta") }
            }
            .buttonStyle(.plain)
        }
        .navigationTitle("Manutenzione").navigationBarTitleDisplayMode(.inline)
    }
}

private struct BussolaView: View {
    @Environment(GlassesLink.self) private var link
    @State private var compass = CompassKeeper.shared
    @State private var configura = false

    var body: some View {
        Screen {
            Panel {
                Text(compass.setUp ? "È pronta" : "Non è ancora configurata").font(.title2.weight(.semibold))
                Text(compass.statusWords).foregroundStyle(Theme.dim).padding(.top, 6)
                if compass.setUp { Text(compass.walkWords).font(.footnote).foregroundStyle(Theme.dim).padding(.top, 10) }
            }
            if let problem = compass.problem { Panel { ProblemBanner(text: problem) } }
            if compass.setUp {
                if !compass.walk.done {
                    Button(compass.checkingUntil == nil ? "Controllala mentre cammino" : "Ferma il controllo") {
                        compass.checkingUntil == nil ? compass.checkWhileWalking() : compass.stopChecking()
                    }
                    .buttonStyle(SignalButton()).disabled(!link.connected)
                }
                TieniPremuto("Tieni premuto per rifarla da capo") { Task { try? await compass.forget(); configura = true } }.disabled(!link.connected)
            } else {
                Button("Configura") { configura = true }.buttonStyle(SignalButton()).disabled(!link.connected)
            }
            Text("Ci vogliono due minuti, con l’app Bussola del telefono accanto. Serve alle frecce della strada. Dove sei non esce mai dal telefono.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
        }
        .navigationTitle("Bussola").navigationBarTitleDisplayMode(.inline)
        .navigationDestination(isPresented: $configura) { CompassSetupView() }
        .task(id: link.connected) { await compass.sync() }
    }
}

/// L'audio che gli occhiali tengono nella loro memoria quando il telefono è lontano.
private struct AudioLontanoView: View {
    @Environment(GlassesLink.self) private var link
    @State private var tiene = false
    @State private var letto = false
    @State private var lavora = false
    @State private var nota: String?
    @State private var problema: String?

    var body: some View {
        Screen {
            Panel {
                Toggle("Tieni l’audio quando il telefono è lontano", isOn: Binding(get: { tiene }, set: { cambia($0) })).fontWeight(.medium).disabled(lavora || !letto)
                if lavora { Rule(); HStack(spacing: 12) { ProgressView(); Text("Ci lavorano gli occhiali").foregroundStyle(Theme.dim) } }
                if let nota { Rule(); Text(nota).foregroundStyle(Theme.dim) }
            }
            if let problema { Panel { ProblemBanner(text: problema) } }
            Text("Resta negli occhiali per ore e arriva sul telefono appena torna vicino. Da spento, dopo pochi minuti si perde. La prima volta che lo accendi gli occhiali usano una parte di memoria che era di RayNeo: i dati salvati lì si cancellano.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
            TieniPremuto("Tieni premuto per cancellarlo", colore: Theme.alarm) { cancella() }.disabled(lavora || !link.connected)
            Text("Se lo spegni, o lo cancelli, quello che il telefono non ha ancora preso va perso.").font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
        }
        .navigationTitle("Audio senza telefono").navigationBarTitleDisplayMode(.inline)
        .task(id: link.connected) {
            letto = false
            guard link.connected, let adesso = try? await link.keepsSound() else { return }
            (tiene, letto) = (adesso, true)
        }
    }

    private func cambia(_ si: Bool) {
        // Accenderlo qui è il sì: sotto l'interruttore c'è scritto cosa si cancella.
        if si { GlassesStorage.answerArea(true) }
        lavoro {
            tiene = si
            do { try await link.keepSound(si) } catch {
                tiene = (try? await link.keepsSound()) ?? !si
                throw error
            }
            nota = nil
        }
    }

    private func cancella() { lavoro { try await link.forgetStoredSound(); nota = "Cancellato: ora non tengono niente." } }

    private func lavoro(_ cosa: @escaping @MainActor () async throws -> Void) {
        (lavora, nota, problema) = (true, nil, nil)
        Task {
            defer { lavora = false }
            do { try await cosa() } catch { problema = error.localizedDescription }
        }
    }
}

/// I tre modi per far durare di più le batterie.
private struct RisparmioView: View {
    @Environment(GlassesLink.self) private var link
    @AppStorage(GlassesEars.slowClockKey) private var slowClock = false
    @AppStorage(GlassesEars.deeperRestKey) private var deeperRest = false
    @AppStorage(GlassesEars.deepSleepKey) private var deepSleep = false
    @State private var ears = GlassesEars.shared

    var body: some View {
        Screen {
            if let note = ears.trialNote { Panel { ProblemBanner(text: note) } }
            voce("Vai piano a lente spenta", $slowClock, "L’ascolto può perdere qualche parola. Se succede, gli occhiali tornano da soli a piena velocità.")
            voce("Riposa di più da chiusi", $deeperRest, "Dopo venti secondi da chiusi rispondono più lenti. Il collegamento può cadere: aprendoli torna.")
            voce("Dormi dopo \(LensDefaults.deepSleepMinutes) minuti da chiusi", $deepSleep, "Si scollegano del tutto finché non li apri o li metti in carica. Intanto non gli arriva niente.")
            if let stato { Text(stato).font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6) }
        }
        .navigationTitle("Batteria").navigationBarTitleDisplayMode(.inline)
    }

    private func voce(_ nome: String, _ acceso: Binding<Bool>, _ cosa: String) -> some View {
        Panel {
            Toggle(nome, isOn: acceso).fontWeight(.medium)
            Text(cosa).font(.footnote).foregroundStyle(Theme.dim).padding(.top, 10).padding(.trailing, 60)
        }
    }

    private var stato: String? {
        guard slowClock || deeperRest || deepSleep, link.connected else { return nil }
        guard let power = ears.status?.power else { return "Si applicano entro dieci secondi, mentre l’app ascolta." }
        if power & 256 != 0 { return "Gli occhiali si sono riavviati mentre riposavano così." }
        if slowClock, power & 4 != 0 { return "Sono tornati a piena velocità: a metà erano troppo lenti per quello che stavano facendo." }
        return power & 97 != 0 ? "Attivo sugli occhiali." : "Si applicano entro dieci secondi, mentre l’app ascolta."
    }
}

/// La copia di quello che hanno solo questi occhiali, sul computer.
private struct CopiaView: View {
    @Environment(GlassesLink.self) private var link
    @State private var backup = BackupRun.shared

    var body: some View {
        Modulo {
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
        }
        .navigationTitle("Copia di sicurezza").navigationBarTitleDisplayMode(.inline)
    }
}

/// La prova della memoria che gli occhiali hanno e non usano ancora.
private struct MemoriaExtraView: View {
    @Environment(GlassesLink.self) private var link
    @State private var memory: ExtraMemory.State?
    @State private var memoryOff = ExtraMemory.OffTime.halfMinute
    @State private var memoryNote: String?
    @State private var memoryBusy = false

    var body: some View {
        Modulo {
            if let own = link.own.values {
                Section {
                    Toggle("Tienila pronta", isOn: Binding(get: { own.extraMemory }, set: { acceso in
                        memoryNote = nil
                        Task { do { try await link.changeOwnSetting(.extraMemory(acceso)) } catch { memoryNote = error.localizedDescription } }
                    })).fontWeight(.medium).disabled(!link.own.usable(connected: link.connected))
                    if let parole = own.memoryWords { Text(parole).font(.footnote).foregroundStyle(Theme.dim) }
                } footer: { Text("Sono 64 MB in più. Consuma circa un decimo della batteria al giorno.") }
            }

            Section {
                ForEach(ExtraMemory.Step.allCases, id: \.self) { step in
                    if step == .retain {
                        RigaScelta(titolo: "Clock fermo per", scelta: $memoryOff, voci: ExtraMemory.OffTime.allCases.map { ($0, $0.title, nil) })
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
                Text("Chiude il passo 2, come fa un riavvio degli occhiali. Tienila pronta, qui sopra, tiene il clock da solo.").font(.footnote).foregroundStyle(Theme.dim)
                if let memoryNote {
                    Text(memoryNote).font(.footnote).foregroundStyle(Theme.alarm)
                }
            } footer: {
                Text("Una prova della memoria che gli occhiali hanno e ancora non usano. Fai i passi in ordine, a mano; ognuno richiede che il precedente sia riuscito dall’ultimo avvio degli occhiali. Al passo 5 basta il passo 3, oppure Tienila pronta acceso.")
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
        }
        .navigationTitle("Memoria extra").navigationBarTitleDisplayMode(.inline)
        .task(id: link.connected) { await link.readOwnSettings() }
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
}
