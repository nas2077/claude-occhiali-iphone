import SwiftUI
import UniformTypeIdentifiers

/// The first install of io-local from this phone alone. What happens in which order is in `FirstInstall`;
/// here are only its pages.
struct FirstInstallView: View {
    @State private var flow = FirstInstall(glasses: FirstInstallGlasses())
    @State private var work: Task<Void, Never>?
    @State private var mobileData = false
    @State private var choosing = false
    @Environment(GlassesLink.self) private var link
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Screen { page }
            .navigationTitle("Sistema")
            .navigationBarTitleDisplayMode(.inline)
            .navigationBarBackButtonHidden(flow.busy)
            .interactiveDismissDisabled(flow.busy)
            .fileImporter(isPresented: $choosing, allowedContentTypes: [.zip, .data]) { result in
                if case .success(let url) = result { run { await flow.agree(.chosen(url)) } }
            }
            .onChange(of: flow.busy) { _, busy in UIApplication.shared.isIdleTimerDisabled = busy }
            .onAppear {
                flow.opened()
                #if targetEnvironment(simulator)
                flow.fingi(UserDefaults.standard.string(forKey: "tappa"))
                #endif
            }
            .onDisappear {
                // Not for the file chooser, which only covers the page.
                if !choosing { flow.close() }
            }
    }

    @ViewBuilder private var page: some View {
        switch flow.stage {
        case .start:
            Passaggio(titolo: "Metti il nostro sistema", parole: "Apri gli occhiali, mettili in carica e chiudi l’app di RayNeo. Prima di scrivere qualsiasi cosa l’app te lo chiede.")
            Button("Comincia") { run { await flow.begin() } }.buttonStyle(SignalButton())
            nota(FirstInstall.firstWarning)
        case .working(let what, let part):
            Passaggio(titolo: what.trimmingCharacters(in: CharacterSet(charactersIn: "….")), parole: "Tieni aperta l’app. Sugli occhiali non cambia ancora niente.", parte: part, gira: part == nil)
            Button("Ferma") { work?.cancel() }.buttonStyle(QuietButton())
        case .stopped(let why):
            Passaggio(titolo: "Con questi non si può", parole: why, guaio: true)
            Button("Controlla di nuovo") { run { await flow.begin() } }.buttonStyle(QuietButton())
        case .custom:
            Passaggio(titolo: "C’è già", parole: "Gli occhiali hanno già il nostro sistema.")
            Button("Fatto") { dismiss() }.buttonStyle(SignalButton())
        case .notReady(let problems):
            Passaggio(titolo: "Manca qualcosa", parole: problems.joined(separator: "\n"), guaio: true)
            Button("Controlla di nuovo") { run { await flow.begin() } }.buttonStyle(SignalButton())
        case .older(let version):
            Passaggio(titolo: "Primo passo di due", parole: "Gli occhiali hanno la \(version) di RayNeo. Il nostro sistema sta accanto alla 1.0.8.22: prima si mette quella, anche lei originale.")
            Button("Passa alla 1.0.8.22") { flow.raise() }.buttonStyle(SignalButton())
            nonOra
            nota("Se durante l’installazione qualcosa va storto gli occhiali potrebbero non accendersi più.")
        case .trial(let version):
            Passaggio(titolo: "Questa sarebbe una prova", parole: FirstInstall.trialWarning(version), guaio: true)
            TieniPremuto("Tieni premuto per provare", colore: Theme.alarm) { flow.accept(FirstInstall.trialWord) }
            nonOra
        case .consent:
            consent
        case .paused(let why):
            Passaggio(titolo: "Si è fermato", parole: why, guaio: true)
            Panel { Toggle("Usa anche i dati mobili", isOn: $mobileData).fontWeight(.medium) }
            Button("Continua") { run { await flow.carryOn(mobileData: mobileData) } }.buttonStyle(SignalButton())
            nonOra
        case .ready:
            Passaggio(titolo: "Tutto pronto", parole: "Il pacchetto ha superato tutti i controlli. Lascia gli occhiali aperti, in carica e vicini, e l’app aperta su questa pagina finché non si riavviano.")
            if let look = flow.look {
                Panel {
                    dato("Adesso hanno", look.firmware)
                    if let release = flow.release { Rule(); dato("Metto", nomeSistema(release.version.name) ?? "") }
                    Rule()
                    dato("Carica", "\(look.battery)%")
                }
            }
            TieniPremuto("Tieni premuto per installare") { run { await flow.install(typed: flow.confirmation) } }
            nonOra
        case .sending(let part):
            Passaggio(titolo: "Lo mando", parole: flow.note.isEmpty ? "Tieni aperta l’app e gli occhiali vicini. Finché non hanno tutto, dentro non cambia niente." : flow.note, parte: part)
        case .installing:
            if let version = link.firmware, link.connected, StockVersion(version) == .custom {
                Passaggio(titolo: "Fatto", parole: "Gli occhiali hanno \(nomeSistema(version) ?? "il nostro sistema").")
            } else {
                Passaggio(titolo: "Si installa da solo", parole: flow.raising ? "Lasciali in carica finché non si riaccendono con la 1.0.8.22 di RayNeo. Poi c’è il secondo passo: il nostro sistema." : "Lasciali in carica. Si riavviano prima con RayNeo e poi con il nostro. Per un minuto non riavviarli tu.", gira: true)
            }
            if flow.raising { Button("Si sono riaccesi: secondo passo") { run { await flow.beginAgain() } }.buttonStyle(SignalButton()) }
        case .failed(let why):
            Passaggio(titolo: "Non è andata", parole: why, guaio: true)
            Button("Riprova") { run { await flow.again() } }.buttonStyle(SignalButton())
        }
    }

    @ViewBuilder private var consent: some View {
        if let host = flow.stock.host {
            Passaggio(titolo: "Serve il file di RayNeo", parole: "È il loro aggiornamento originale, la 1.0.8.22: 11,5 MB, una volta sola. L’iPhone lo prende da \(host), che vede il tuo indirizzo internet e nient’altro.")
            Panel { Toggle("Usa anche i dati mobili", isOn: $mobileData).fontWeight(.medium) }
            Button("Scaricalo") { run { await flow.agree(.download(mobileData: mobileData)) } }.buttonStyle(SignalButton())
            Button("Ce l’ho già") { choosing = true }.buttonStyle(QuietButton())
        } else {
            Passaggio(titolo: "Serve il file di RayNeo", parole: "È il loro aggiornamento originale, la 1.0.8.22: uno zip di circa 11,5 MB. Questa versione dell’app non sa da dove prenderlo.")
            Button("Scegli il file") { choosing = true }.buttonStyle(SignalButton())
        }
        nonOra
        nota("L’app accetta solo il file originale, e lo cancella dal telefono quando ha finito.")
    }

    private var nonOra: some View {
        Button("Non ora") { flow.decline() }.font(.headline).foregroundStyle(Theme.dim).frame(maxWidth: .infinity, minHeight: 48).buttonStyle(Premuto())
    }

    private func nota(_ parole: String) -> some View {
        Text(parole).font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
    }

    private func run(_ body: @escaping @MainActor () async -> Void) {
        work = Task { await body() }
    }
}

/// Un nome e il suo valore, in una scheda.
@MainActor func dato(_ nome: String, _ valore: String) -> some View {
    HStack { Text(nome).fontWeight(.medium); Spacer(minLength: 12); Text(valore).foregroundStyle(Theme.dim).multilineTextAlignment(.trailing) }.frame(minHeight: 32).accessibilityElement(children: .combine)
}

/// On the first page of the way to install through the desktop.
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
