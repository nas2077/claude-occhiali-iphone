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
                Button("Stop") { mirror.stop() }.buttonStyle(QuietButton(colour: Theme.alarm))
            } else {
                GroupName("Start for")
                HStack(spacing: 10) {
                    ForEach(MirrorWire.minutes, id: \.self) { minutes in
                        Button("\(minutes) min") { mirror.start(minutes: minutes) }
                            .buttonStyle(QuietButton())
                            .accessibilityLabel("Start for \(minutes) minutes")
                    }
                }
                .disabled(!link.connected || mirror.starting)
                if !link.connected {
                    Text("The glasses are not connected.").font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
                }
            }

            Panel {
                Picker("Colour", selection: $mirror.grey) {
                    Text("Green").tag(false)
                    Text("Grey").tag(true)
                }
                .pickerStyle(.segmented)
                Rule()
                desktop
            }

            Text("The picture is what you see on the glasses, your messages and calendar too. While it is on, the glasses show a ring with a dot in the top right corner. Lens keeps nothing of it. To record it here, use the screen recording of the iPhone.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
            Text("It uses more battery on the glasses. It ends by itself when the time is up, when you fold the glasses, when the phone is gone, under 15 percent battery, and when the glasses get too warm or too cold.")
                .font(.footnote).foregroundStyle(Theme.dim).padding(.horizontal, 6)
        }
        .navigationTitle("Mirror")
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
                    Text(mirror.starting ? "Asking the glasses" : mirror.on ? "Waiting for a picture" : "The mirror is off")
                        .font(.callout).foregroundStyle(Theme.dim)
                }
            }
            .aspectRatio(CGFloat(MirrorWire.width) / CGFloat(MirrorWire.height), contentMode: .fit)
            .overlay(Rectangle().strokeBorder(mirror.on ? Theme.signal.opacity(0.45) : Theme.line).padding(-1))
            .accessibilityElement()
            .accessibilityLabel(mirror.on ? "What the glasses show" : "The mirror is off")
            if mirror.on {
                HStack {
                    if mirror.dark { Text("The display is off") } else if let until = mirror.until { Text("Ends in \(Text(until, style: .timer))") }
                    Spacer()
                    Text("\(mirror.framesASecond, format: .number.precision(.fractionLength(1))) frames/s, \(mirror.passed) passed over, \(mirror.lost) lost")
                }
                .font(Theme.readout(.caption)).foregroundStyle(Theme.dim)
            }
        }
    }

    @ViewBuilder
    private var desktop: some View {
        if let page = mirror.page {
            VStack(alignment: .leading, spacing: 6) {
                Text("On your computer")
                Text(page).font(Theme.readout(.footnote)).foregroundStyle(Theme.signal).textSelection(.enabled)
                Text(mirror.relayProblem ?? (mirror.watching > 0
                    ? "\(mirror.watching == 1 ? "One page is" : "\(mirror.watching) pages are") open and gets the picture through your relay."
                    : "Open this page there to watch and to record. The picture goes to your relay only while the page is open."))
                    .font(.footnote).foregroundStyle(mirror.relayProblem == nil ? Theme.dim : Theme.alarm)
            }
        } else {
            Text("With a relay set in Settings, a page on your computer shows the picture too and can record it.")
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
                    Text(mirror.watching > 0 ? "Mirror on, watched on your computer" : "Mirror on").font(.subheadline.weight(.semibold))
                    Spacer(minLength: 0)
                    Button("Stop") { mirror.stop() }
                        .font(.subheadline.weight(.semibold)).foregroundStyle(Theme.alarm)
                        .padding(.horizontal, 14).frame(minHeight: 44)
                        .accessibilityLabel("Stop the mirror")
                }
                .foregroundStyle(.white)
                .padding(.leading, 16)
                .background(.bar)
            }
        }
    }
}

extension View {
    func mirrorMark() -> some View { modifier(MirrorMark()) }
}
