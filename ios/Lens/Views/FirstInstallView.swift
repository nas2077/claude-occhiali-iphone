import SwiftUI
import UniformTypeIdentifiers

/// The first install of io-local from this phone alone. What happens in which order is in `FirstInstall`;
/// here are only its pages.
struct FirstInstallView: View {
    @State private var flow = FirstInstall(glasses: FirstInstallGlasses())
    @State private var work: Task<Void, Never>?
    @State private var typed = ""
    @State private var mobileData = false
    @State private var choosing = false
    @Environment(GlassesLink.self) private var link
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Modulo {
            InstallWarningSection()
            if let look = flow.look {
                Section {
                    LabeledContent("Sugli occhiali", value: look.firmware)
                    LabeledContent("Batteria", value: "\(look.battery)%")
                    if let release = flow.release { LabeledContent("Da installare", value: release.version.name) }
                }
            }
            page
        }
        .onBackdrop()
        .navigationTitle("Il nostro sistema")
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(flow.busy)
        .interactiveDismissDisabled(flow.busy)
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.zip, .data]) { result in
            if case .success(let url) = result { run { await flow.agree(.chosen(url)) } }
        }
        .onChange(of: flow.busy) { _, busy in UIApplication.shared.isIdleTimerDisabled = busy }
        .onAppear { flow.opened() }
        .onDisappear {
            // Not for the file chooser, which only covers the page.
            if !choosing { flow.close() }
        }
    }

    @ViewBuilder private var page: some View {
        switch flow.stage {
        case .start:
            Section {
                Button("Controlla gli occhiali") { run { await flow.begin() } }
            } footer: {
                Text("Apri gli occhiali, mettili in carica e chiudi l'app di RayNeo. L'app chiede che versione hanno e quanto sono carichi. Non scarica e non scrive niente.")
            }
        case .working(let what, let part):
            Section {
                if let part { ProgressView(value: part) { Text("\(what) \(Int(part * 100))%") } } else { HStack { ProgressView(); Text(what) } }
                Button("Ferma", role: .cancel) { work?.cancel() }
            } footer: {
                Text("Tieni l'app aperta. Sugli occhiali non si scrive ancora niente.")
            }
        case .stopped(let why):
            Section {
                Label(why, systemImage: "xmark.octagon").foregroundStyle(Theme.alarm)
                Button("Controlla di nuovo") { run { await flow.begin() } }
            }
        case .custom:
            Section {
                Text("Gli occhiali hanno già il nostro sistema. Torna indietro e usa \"Aggiorna gli occhiali\".")
                Button("Torna indietro") { dismiss() }
            }
        case .notReady(let problems):
            Section {
                ForEach(problems, id: \.self) { Label($0, systemImage: "xmark.circle").foregroundStyle(Theme.alarm) }
                Button("Controlla di nuovo") { run { await flow.begin() } }
            } footer: {
                Text("Non è cambiato niente.")
            }
        case .older(let version):
            Section {
                Text("Gli occhiali hanno la \(version) originale di RayNeo. Il nostro sistema sta accanto alla 1.0.8.22: prima si mette quella, anche lei originale di RayNeo.")
                Button("Passa alla 1.0.8.22 originale") { flow.raise() }
                Button("Non ora") { decline() }
            } header: {
                Text("Primo passo di due")
            } footer: {
                Text("Se durante l'installazione qualcosa va storto gli occhiali potrebbero non accendersi più.")
            }
        case .trial(let version):
            Section {
                Label(FirstInstall.trialWarning(version), systemImage: "exclamationmark.triangle.fill").foregroundStyle(Theme.alarm)
                field("Scrivi \(FirstInstall.trialWord) per andare avanti")
                Button("Vai avanti con la prova", role: .destructive) {
                    let word = typed
                    typed = ""
                    flow.accept(word)
                }
                .disabled(!FirstInstall.isTrialWord(typed))
                Button("Non ora") { decline() }
            } header: {
                Text("Questa sarebbe una prova")
            }
        case .consent:
            consent
        case .paused(let why):
            Section {
                ProblemBanner(text: why)
                Toggle("Consenti i dati mobili", isOn: $mobileData)
                Button("Continua") { run { await flow.carryOn(mobileData: mobileData) } }
                Button("Non ora") { decline() }
            }
        case .ready:
            Section {
                Label("Il pacchetto è pronto e ha superato tutti i controlli.", systemImage: "checkmark.circle").foregroundStyle(Theme.ok)
                field("Scrivi \(flow.confirmation) per confermare")
                Button("Installa sugli occhiali", role: .destructive) {
                    let text = typed
                    typed = ""
                    run { await flow.install(typed: text) }
                }
                .disabled(typed.trimmingCharacters(in: .whitespaces).lowercased() != flow.confirmation)
                Button("Non ora") { decline() }
            } footer: {
                Text("Questo scrive il firmware degli occhiali. Lasciali aperti, in carica e vicino a questo telefono, e tieni l'app aperta su questa pagina finché non si riavviano. Ci vuole un po'.")
            }
        case .sending(let part):
            Section {
                ProgressView(value: part) { Text("Invio: \(Int(part * 100))%") }
                if !flow.note.isEmpty { Text(flow.note).font(.footnote).foregroundStyle(.secondary) }
            } footer: {
                Text("Tieni l'app aperta e gli occhiali vicino a questo telefono. Finché non hanno tutto, il loro firmware non cambia.")
            }
        case .installing:
            Section {
                if let version = link.firmware, link.connected, StockVersion(version) == .custom {
                    Label("Installato: gli occhiali hanno \(version).", systemImage: "checkmark.circle.fill").foregroundStyle(Theme.signal)
                } else {
                    Label("Gli occhiali hanno tutto il pacchetto e lo installano da soli.", systemImage: "arrow.triangle.2.circlepath")
                }
                if flow.raising { Button("Si sono riaccesi: vai al secondo passo") { run { await flow.beginAgain() } } }
            } footer: {
                Text(flow.raising ? "Lasciali in carica finché non si riaccendono con la 1.0.8.22 di RayNeo, poi controlla: il passo dopo è il nostro sistema." : "Lasciali in carica. Si riavviano prima nel firmware di RayNeo e poi fanno partire il nostro sistema. Non riavviarli tu nel primo minuto dopo. Se restano nel firmware di RayNeo, puoi installare di nuovo da qui.")
            }
        case .failed(let why):
            Section {
                ProblemBanner(text: why) { run { await flow.again() } }
            }
        }
    }

    private var consent: some View {
        Section {
            if let host = flow.stock.host {
                Text("Il nostro sistema si installa accanto al firmware 1.0.8.22 di RayNeo. Questo progetto non ti dà quel file. Questo iPhone lo scarica dal server di RayNeo (\(host)), una volta sola, circa 11,5 MB. RayNeo vede il tuo indirizzo internet e che il file è stato scaricato. L'app non manda nient'altro.")
                Toggle("Consenti i dati mobili", isOn: $mobileData)
                Button("Scarica da RayNeo") { run { await flow.agree(.download(mobileData: mobileData)) } }
            } else {
                Text("Il nostro sistema si installa accanto al firmware 1.0.8.22 di RayNeo. Questo progetto non ti dà quel file, e questa versione dell'app non sa dove RayNeo lo tiene. Se hai il file di aggiornamento originale della 1.0.8.22, uno zip di circa 11,5 MB, sceglilo.")
            }
            Button("Scegli il file") { choosing = true }
            Button("Non ora") { decline() }
        } header: {
            Text("File del firmware di RayNeo")
        } footer: {
            Text("L'app accetta solo il file originale di RayNeo. Il nostro firmware è già dentro l'app. Il file viene cancellato da questo telefono quando il pacchetto è pronto.")
        }
    }

    private func field(_ prompt: String) -> some View {
        TextField(prompt, text: $typed)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .font(.body.monospaced())
    }

    private func decline() {
        typed = ""
        flow.decline()
    }

    private func run(_ body: @escaping @MainActor () async -> Void) {
        work = Task { await body() }
    }
}

/// On the first page of both ways to install.
struct InstallWarningSection: View {
    var body: some View {
        Section {
            HStack(alignment: .firstTextBaseline, spacing: 14) {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Theme.alarm).frame(width: 26).accessibilityHidden(true)
                Text(FirstInstall.firstWarning)
            }
        }
    }
}
