import SwiftUI

/// Traduce chi si ha davanti. La frase esce qui grande e sulla lente; nei due sensi, quello che dice Anas torna nella sua lingua.
struct TraduciView: View {
    @State private var detto = TranslateSaid.shared
    @State private var link = GlassesLink.shared
    @State private var codice = "en"
    @State private var dueSensi = true
    @AppStorage(BrainMode.key) private var brain = ""
    private static let lingue = ["en", "es", "fr", "de", "pt", "ar", "zh", "ja", "hi", "mr"]

    var body: some View {
        ScrollViewReader { scorri in
            Screen {
                Panel {
                    RigaScelta(titolo: "Lingua", scelta: $codice, voci: Self.lingue.map { ($0, PhoneMind.name($0), nil) })
                    Rule()
                    Linguette(scelta: $dueSensi, voci: [(true, "Nei due sensi"), (false, "Solo ascolto")])
                }
                if detto.frasi.isEmpty {
                    Text(detto.attiva ? "Ti ascolto" : dueSensi ? "Parla chi hai davanti: leggi in italiano.\nParli tu: leggi come si dice nella sua lingua." : "Chi hai davanti parla e tu leggi in italiano.")
                        .multilineTextAlignment(.center).foregroundStyle(Theme.dim).frame(maxWidth: .infinity).padding(.vertical, 56)
                } else {
                    ForEach(detto.frasi) { frase in
                        VStack(alignment: .leading, spacing: 5) {
                            if !frase.sentita.isEmpty { Text(frase.sentita).foregroundStyle(Theme.dim) }
                            Text(frase.tradotta).font(frase.id == detto.frasi.last?.id ? .title.weight(.semibold) : .title3.weight(.medium)).textSelection(.enabled)
                        }
                        .opacity(frase.id == detto.frasi.last?.id ? 1 : 0.55).padding(.horizontal, 6).padding(.top, 10).id(frase.id)
                    }
                    if !detto.say.isEmpty { Panel { Text("Si legge").font(.footnote).foregroundStyle(Theme.dim); Text(detto.say).font(.title3.weight(.medium)).padding(.top, 2) } }
                }
                NavigationLink { PhoneSetupView() } label: { Panel { RowLabel(symbol: "arrow.down.circle", title: "Lingue senza rete", detail: "Scaricate, traducono sul telefono e più in fretta") } }
                    .buttonStyle(.plain).padding(.top, 12)
            }
            .onChange(of: detto.frasi) { _, frasi in if let ultima = frasi.last { withAnimation { scorri.scrollTo(ultima.id, anchor: .center) } } }
        }
        .navigationTitle("Traduci").navigationBarTitleDisplayMode(.inline)
        .safeAreaInset(edge: .bottom) {
            BarraVoce(parole: detto.attiva ? "Ascolto e traduco: \(PhoneMind.name(codice).lowercased())" : link.connected ? "Pronto" : "Collega gli occhiali: ascoltano loro", acceso: detto.attiva, spento: !link.connected, nome: detto.attiva ? "Ferma" : "Traduci") {
                link.post(.traduci(!detto.attiva))
            }
        }
        .onAppear(perform: leggi)
        .onChange(of: codice) { _, _ in scrivi() }
        .onChange(of: dueSensi) { _, _ in scrivi() }
    }

    private func leggi() {
        let parti = PhoneMicrophone.spokenLanguage.split(separator: "-").map(String.init)
        if let lingua = parti.first, Self.lingue.contains(lingua) { codice = lingua }
        dueSensi = parti.count != 1 || parti.first == "auto"
        scrivi()
    }

    /// Vale dalla prossima volta che si parte, anche dagli occhiali.
    private func scrivi() {
        guard brain == BrainMode.phone.rawValue else { return PhoneMicrophone.spokenLanguage = dueSensi && ["de", "es", "hi", "mr"].contains(codice) ? codice + "-en" : codice }
        PhoneMicrophone.spokenLanguage = codice + (dueSensi ? "-it" : "")
    }
}
