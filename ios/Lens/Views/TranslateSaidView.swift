import SwiftUI

/// The last thing to say in the other language, on the phone: as it is written (in its own
/// script, which the phone can draw and the glasses often cannot), how to say it, and what it
/// means. Nothing at all until there is one.
struct TranslateSaidView: View {
    private var said: TranslateSaid { TranslateSaid.shared }

    var body: some View {
        if let pair = said.pair {
            Text(pair.isEmpty ? "In ascolto di una lingua" : "\(pair) \u{21C4} italiano")
                .font(.footnote.weight(.semibold)).foregroundStyle(Theme.signal)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, 10)
        }
        if !said.native.isEmpty {
            VStack(alignment: .leading, spacing: 4) {
                Text(said.native).font(.title3.weight(.semibold)).textSelection(.enabled)
                if !said.say.isEmpty {
                    Text("di': " + said.say).font(.body.monospaced()).foregroundStyle(Theme.signal)
                }
                if !said.gloss.isEmpty {
                    Text(said.gloss).font(.footnote).foregroundStyle(Theme.dim)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.top, 10)
            .accessibilityElement(children: .combine)
        }
    }
}
