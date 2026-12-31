import SwiftUI

/// What the glasses show, live on the phone, and how to see it on a desktop.
struct MirrorView: View {
    @Environment(GlassesLink.self) private var link
    @State private var mirror = GlassesMirror.shared

    var body: some View {
        Screen {
            picture
            if let said = mirror.said { Panel { ProblemBanner(text: said) } }

            if mirror.on {
                Button("Ferma") { mirror.stop() }.buttonStyle(QuietButton(colour: Theme.alarm))
            } else {
                GroupName("Avvia per")
                HStack(spacing: 10) {
                    ForEach(MirrorWire.minutes, id: \.self) { minutes in
                        Button("\(minutes) min") { mirror.start(minutes: minutes) }
                            .buttonStyle(QuietButton())
                            .accessibilityLabel("Avvia per \(minutes) minuti")
                    }
                }
                .disabled(!link.connected || mirror.starting)
                if !link.connected {
                    Text("Gli occhiali non sono collegati.").font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
                }
            }

            Panel {
                Picker("Colore", selection: $mirror.grey) {
                    Text("Verde").tag(false)
                    Text("Grigio").tag(true)
                }
                .pickerStyle(.segmented)
                Rule()
                desktop
            }

            Text("L'immagine è quello che vedi sugli occhiali, anche messaggi e calendario. Mentre è attiva, gli occhiali mostrano un anello con un punto in alto a destra. L'app non conserva niente. Per registrarla qui, usa la registrazione schermo dell'iPhone.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
            Text("Consuma più batteria sugli occhiali. Si spegne da sola quando il tempo scade, quando chiudi gli occhiali, quando il telefono non c'è più, sotto il 15 per cento di batteria e quando gli occhiali si scaldano o si raffreddano troppo.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
        }
        .navigationTitle("Specchio")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { mirror.shown = true }
        .onDisappear { mirror.shown = false }
        .task(id: mirror.on) {
            while mirror.on, !Task.isCancelled {
                mirror.count()
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }

    private var picture: some View {
        VStack(alignment: .leading, spacing: 8) {
            ZStack {
                Color.black
                if let image = mirror.image {
                    Image(decorative: image, scale: 1).resizable().interpolation(.none)
                } else {
                    Text(mirror.starting ? "Chiedo agli occhiali" : mirror.on ? "Aspetto un'immagine" : "Lo specchio è spento")
                        .font(.callout).foregroundStyle(Theme.dim)
                }
            }
            .aspectRatio(CGFloat(MirrorWire.width) / CGFloat(MirrorWire.height), contentMode: .fit)
            .overlay(Rectangle().strokeBorder(mirror.on ? Theme.signal.opacity(0.45) : Theme.line).padding(-1))
            .accessibilityElement()
            .accessibilityLabel(mirror.on ? "Quello che mostrano gli occhiali" : "Lo specchio è spento")
            if mirror.on {
                HStack {
                    if mirror.dark { Text("Lo schermo è spento") } else if let until = mirror.until { Text("Finisce tra \(Text(until, style: .timer))") }
                    Spacer()
                    Text("\(mirror.framesASecond, format: .number.precision(.fractionLength(1))) immagini/s, \(mirror.passed) saltate, \(mirror.lost) perse")
                }
                .font(Theme.readout(.caption)).foregroundStyle(Theme.dim)
            }
        }
    }

    @ViewBuilder
    private var desktop: some View {
        if let page = mirror.page {
            VStack(alignment: .leading, spacing: 6) {
                Text("Sul tuo computer")
                Text(page).font(Theme.readout(.footnote)).foregroundStyle(Theme.signal).textSelection(.enabled)
                Text(mirror.relayProblem ?? (mirror.watching > 0
                    ? "\(mirror.watching == 1 ? "Una pagina è aperta e riceve" : "\(mirror.watching) pagine sono aperte e ricevono") l'immagine dal tuo computer."
                    : "Apri lì questa pagina per guardare e registrare. L'immagine va al tuo computer solo mentre la pagina è aperta."))
                    .font(.footnote).foregroundStyle(mirror.relayProblem == nil ? Theme.dim : Theme.alarm)
            }
        } else {
            Text("Se hai impostato il tuo computer nelle Impostazioni, anche una pagina lì mostra l'immagine e può registrarla.")
                .font(.footnote).foregroundStyle(Theme.dim)
        }
    }
}

/// The mirror is on: said above every tab, with a way to end it.
private struct MirrorMark: ViewModifier {
    @State private var mirror = GlassesMirror.shared

    func body(content: Content) -> some View {
        content.safeAreaInset(edge: .top, spacing: 0) {
            if mirror.on, !mirror.shown {
                HStack(spacing: 8) {
                    Image(systemName: "record.circle").foregroundStyle(Theme.signal).accessibilityHidden(true)
                    Text(mirror.watching > 0 ? "Specchio attivo, visto sul tuo computer" : "Specchio attivo").font(.subheadline.weight(.semibold))
                    Spacer(minLength: 0)
                    Button("Ferma") { mirror.stop() }
                        .font(.subheadline.weight(.semibold)).foregroundStyle(Theme.alarm)
                        .padding(.horizontal, 14).frame(minHeight: 44)
                        .accessibilityLabel("Ferma lo specchio")
                }
                .foregroundStyle(Theme.testo)
                .padding(.leading, 16)
                .background(.bar)
            }
        }
    }
}

extension View {
    func mirrorMark() -> some View { modifier(MirrorMark()) }
}
