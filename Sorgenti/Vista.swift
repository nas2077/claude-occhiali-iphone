import SwiftUI

private let carta = Color(red: 0.96, green: 0.957, blue: 0.937)
private let inchiostro = Color(red: 0.12, green: 0.118, blue: 0.114)
private let argilla = Color(red: 0.788, green: 0.392, blue: 0.259)
private let grigio = Color(red: 0.37, green: 0.365, blue: 0.35)

struct Vista: View {
    @EnvironmentObject var c: Cervello
    @State private var scritto = ""
    @FocusState private var tastiera: Bool

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 14) {
                Text("Claude").font(.system(size: 22, weight: .semibold)).foregroundStyle(inchiostro)
                Spacer()
                Puntino(acceso: c.occhiali, nome: "Occhiali")
                Puntino(acceso: c.inLinea, nome: "Claude")
            }
            .padding(.horizontal, 22).padding(.top, 8).padding(.bottom, 14)

            ScrollViewReader { scorri in
                ScrollView {
                    VStack(alignment: .leading, spacing: 18) {
                        if !c.tu.isEmpty {
                            Text(c.tu).font(.system(size: 17)).foregroundStyle(inchiostro)
                                .padding(.horizontal, 16).padding(.vertical, 12)
                                .background(Color(red: 0.91, green: 0.9, blue: 0.87), in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                                .frame(maxWidth: .infinity, alignment: .trailing)
                        }
                        if !c.risposta.isEmpty {
                            Text(c.risposta).font(.system(size: 17)).foregroundStyle(inchiostro).lineSpacing(3)
                                .textSelection(.enabled)
                        }
                        if c.fase == "pensa" {
                            Text((c.cosa.isEmpty ? "Ci penso" : c.cosa.prefix(1).uppercased() + c.cosa.dropFirst()) + "…")
                                .font(.system(size: 15)).foregroundStyle(grigio)
                        }
                        Color.clear.frame(height: 1).id("fondo")
                    }
                    .padding(.horizontal, 22)
                }
                .onChange(of: c.risposta) { _, _ in scorri.scrollTo("fondo", anchor: .bottom) }
            }

            if c.fase == "conferma" {
                HStack(spacing: 12) {
                    Bottone(testo: "No", pieno: false) { c.conferma(false) }
                    Bottone(testo: "Sì, fallo", pieno: true) { c.conferma(true) }
                }.padding(.horizontal, 22).padding(.bottom, 12)
            }

            HStack(spacing: 12) {
                TextField("Scrivi a Claude", text: $scritto)
                    .focused($tastiera).submitLabel(.send)
                    .onSubmit { c.scrivi(scritto); scritto = "" }
                    .padding(.horizontal, 16).frame(height: 52)
                    .background(.white, in: Capsule())
                    .overlay(Capsule().stroke(Color(red: 0.84, green: 0.83, blue: 0.78), lineWidth: 1))
                Microfono(fase: c.fase) { tastiera = false; c.tocco() }
            }
            .padding(.horizontal, 22).padding(.bottom, 14).padding(.top, 6)
        }
        .background(carta.ignoresSafeArea())
    }
}

private struct Puntino: View {
    let acceso: Bool; let nome: String
    var body: some View {
        HStack(spacing: 6) {
            Circle().fill(acceso ? Color(red: 0.18, green: 0.6, blue: 0.33) : Color(red: 0.75, green: 0.74, blue: 0.7)).frame(width: 8, height: 8)
            Text(nome).font(.system(size: 13)).foregroundStyle(grigio)
        }
        .animation(.easeOut(duration: 0.2), value: acceso)
    }
}

private struct Bottone: View {
    let testo: String; let pieno: Bool; let azione: () -> Void
    var body: some View {
        Button(action: azione) {
            Text(testo).font(.system(size: 17, weight: .semibold)).frame(maxWidth: .infinity).frame(height: 50)
                .foregroundStyle(pieno ? .white : inchiostro)
                .background(pieno ? argilla : .white, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        }
        .buttonStyle(Premuto())
    }
}

private struct Microfono: View {
    let fase: String; let azione: () -> Void
    var body: some View {
        Button(action: azione) {
            Image(systemName: fase == "ascolto" ? "stop.fill" : fase == "pensa" ? "xmark" : "mic.fill")
                .font(.system(size: 20, weight: .semibold)).foregroundStyle(.white)
                .frame(width: 52, height: 52).background(argilla, in: Circle())
                .contentTransition(.symbolEffect(.replace))
        }
        .buttonStyle(Premuto())
        .sensoryFeedback(.impact(weight: .light), trigger: fase)
    }
}

private struct Premuto: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.scaleEffect(configuration.isPressed ? 0.96 : 1).animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}
