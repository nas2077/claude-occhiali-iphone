import SwiftUI

/// Claude: si scrive qui o lo si chiama a voce dagli occhiali. La risposta va anche sulla lente.
struct ClaudeView: View {
    private struct Battuta: Identifiable, Equatable { let id = UUID(); let mia: Bool; var testo: String }

    @State private var battute: [Battuta] = []
    @State private var scritto = ""
    @State private var pensa = false
    @State private var intanto = ""
    @State private var schede = ProactiveCards.shared
    @State private var pausa = ListeningPause.shared
    @State private var frase = WakePhrase.shared
    @FocusState private var scrive: Bool
    private static let spunti = ["Portami a casa", "Cosa ho domani?", "Timer da 10 minuti", "Che tempo fa stasera?"]

    var body: some View {
        NavigationStack {
            ScrollViewReader { scorri in
                Screen {
                    if battute.isEmpty { benvenuto } else {
                        ForEach(battute) { riga($0) }
                        if pensa {
                            HStack(spacing: 10) { ProgressView(); Text(intanto.isEmpty ? "Ci penso" : intanto).foregroundStyle(Theme.dim) }.padding(.horizontal, 6)
                        }
                        Color.clear.frame(height: 1).id("fondo")
                    }
                }
                .onChange(of: battute) { _, _ in withAnimation { scorri.scrollTo("fondo", anchor: .bottom) } }
                .onChange(of: pensa) { _, _ in withAnimation { scorri.scrollTo("fondo", anchor: .bottom) } }
            }
            .navigationTitle("Claude")
            .toolbar {
                if !battute.isEmpty {
                    ToolbarItem(placement: .topBarTrailing) { Button { battute = [] } label: { Image(systemName: "square.and.pencil") }.accessibilityLabel("Ricomincia") }
                }
            }
            .safeAreaInset(edge: .bottom) { campo }
        }
    }

    @ViewBuilder
    private var benvenuto: some View {
        Panel {
            Toggle(isOn: Binding(get: { schede.on }, set: { acceso in if acceso { schede.switchOn() } else { schede.on = false } })) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("«\(frase.phrase)»").font(.title3.weight(.semibold))
                    Text(stato).font(.footnote).foregroundStyle(Theme.dim)
                }
            }
            if let problema = schede.problem {
                Rule()
                ProblemBanner(text: problema)
            }
            if schede.on {
                Rule()
                Button { pausa.isPaused ? pausa.resume() : pausa.pause(minutes: 30) } label: {
                    RowLabel(symbol: pausa.isPaused ? "play.circle" : "pause.circle", title: pausa.isPaused ? "Riprendi ad ascoltare" : "Pausa di 30 minuti", leads: false)
                }
                .buttonStyle(.plain)
            }
        }
        if let scheda = schede.latest {
            GroupName("L’ultima cosa detta sulla lente")
            Lente { Text(scheda.text).font(.title3.weight(.medium)) }
        }
        GroupName("Prova a dirgli")
        Panel {
            ForEach(Array(Self.spunti.enumerated()), id: \.offset) { n, spunto in
                if n > 0 { Rule() }
                Button { manda(spunto) } label: {
                    HStack { Text(spunto).foregroundStyle(Theme.testo).fontWeight(.medium); Spacer(); Image(systemName: "arrow.up.right").font(.footnote.weight(.semibold)).foregroundStyle(Theme.dim) }
                        .frame(minHeight: 32).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
    }

    private var stato: String {
        if !schede.on { return "Spento: puoi chiamarlo con due clic" }
        if pausa.isPaused { return "In pausa" }
        return schede.listening ? "Ti ascolta dagli occhiali" : "Aspetta gli occhiali"
    }

    @ViewBuilder
    private func riga(_ battuta: Battuta) -> some View {
        if battuta.mia {
            Text(battuta.testo).font(.title3).foregroundStyle(Theme.sopra).padding(.horizontal, 20).padding(.vertical, 13)
                .background(Theme.signal, in: RoundedRectangle(cornerRadius: 26, style: .continuous))
                .frame(maxWidth: .infinity, alignment: .trailing).padding(.leading, 50)
        } else {
            Text(battuta.testo).font(.title3).textSelection(.enabled).padding(.horizontal, 6).padding(.bottom, 8).frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var campo: some View {
        HStack(spacing: 8) {
            TextField("Chiedi a Claude", text: $scritto, axis: .vertical).lineLimit(1...4).focused($scrive).submitLabel(.send)
                .onChange(of: scritto) { _, nuovo in if nuovo.hasSuffix("\n") { manda(nuovo) } }
            Button { manda(scritto) } label: { Image(systemName: "arrow.up").font(.headline).foregroundStyle(Theme.sopra).frame(width: 46, height: 46).background(Theme.signal, in: Circle()) }
                .disabled(pensa).accessibilityLabel("Manda")
        }
        .padding(.leading, 22).padding(6)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 29, style: .continuous))
        .shadow(color: .black.opacity(0.1), radius: 18, y: 8)
        .padding(.horizontal, 18).padding(.bottom, 8)
    }

    private func manda(_ testo: String) {
        let testo = testo.trimmingCharacters(in: .whitespacesAndNewlines)
        scritto = ""
        guard !testo.isEmpty, !pensa else { return }
        (scrive, pensa, intanto) = (false, true, "")
        battute.append(Battuta(mia: true, testo: testo))
        Task {
            do {
                guard let mente = Brain.current else { throw RelayError.badURL }
                battute.append(Battuta(mia: false, testo: try await mente.ask(testo)))
            } catch {
                battute.append(Battuta(mia: false, testo: RelayCall.problem(error) ?? "Non è andata. Riprova."))
            }
            pensa = false
        }
    }
}
