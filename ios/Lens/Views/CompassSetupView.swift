import SwiftUI

/// The guided set-up of the glasses' compass (`CompassSetup`): turn the glasses in the hand,
/// then face north, east, south and west with them on, pressing a button each time.
struct CompassSetupView: View {
    @Environment(GlassesLink.self) private var link
    @State private var state: CompassSetup.State?
    /// The step being asked of the glasses right now.
    @State private var busy: CompassSetup.Step?
    @State private var turning = false
    @State private var turned = false
    /// What was said of each pose the last time it was pressed.
    @State private var said: [CompassSetup.Step: String] = [:]
    @State private var problem: String?

    var body: some View {
        List {
            if let problem {
                Section { ProblemBanner(text: problem) }
            }

            Section {
                Text("Togli gli occhiali e girali piano in ogni direzione, più volte, anche sottosopra, per circa mezzo minuto.")
                if turning {
                    Button {
                        run(.tumbleEnd)
                    } label: {
                        Label("Fine", systemImage: "checkmark.circle")
                    }
                    .disabled(busy != nil)
                } else {
                    Button {
                        run(.tumbleStart)
                    } label: {
                        Label(turned ? "Ricomincia" : "Inizia", systemImage: "arrow.triangle.2.circlepath")
                    }
                    .disabled(busy != nil || !link.connected)
                }
                if busy == .tumbleEnd {
                    ProgressView("Sto calcolando")
                } else if turned, !turning, let state {
                    Text(CompassSetup.fitWords(state)).font(.footnote)
                }
            } header: {
                Text("1. In mano")
            } footer: {
                Text("Stai lontano da telefono, computer portatile, tavoli di metallo e auto mentre lo fai.")
            }

            Section {
                Text("Indossa gli occhiali. Apri la Bussola del telefono per vedere dov'è il nord, e tieni il telefono lontano dagli occhiali quando premi.")
                ForEach(CompassSetup.Step.poses, id: \.self) { pose in
                    Button {
                        run(pose)
                    } label: {
                        HStack {
                            Text(pose.instruction).multilineTextAlignment(.leading)
                            Spacer()
                            if busy == pose {
                                ProgressView()
                            } else if let words = said[pose] {
                                Text(words).font(.footnote).foregroundStyle(words == "Salvato" ? Color.green : Color.orange)
                            }
                        }
                    }
                    .disabled(busy != nil || turning || !link.connected)
                }
            } header: {
                Text("2. Sulla testa")
            } footer: {
                Text("Ogni pressione dura due secondi. Le ultime due controllano che guardare in basso o piegarti non cambi la lettura.")
            }

            if let state, let words = CompassSetup.resultWords(state) {
                Section {
                    Text(words).font(.headline)
                    if let map = state.map {
                        Text(String(format: "Scarto: nord %.0f°, est %.0f°, sud %.0f°, ovest %.0f°. Il campo terrestre qui punta %.0f° sotto il piano.",
                                    map.residuals[0], map.residuals[1], map.residuals[2], map.residuals[3], map.dip))
                            .font(.footnote).foregroundStyle(Theme.dim)
                    }
                } header: {
                    Text("Risultato")
                } footer: {
                    Text("Gli occhiali lo salvano e lo tengono anche dopo un riavvio, e l'app ne conserva una copia nel caso lo perdano. I numeri sono nel loro registro.")
                }
            }

            Section {
                Button(role: .destructive) {
                    run(.clear)
                } label: {
                    Label("Dimentica le direzioni e ricomincia", systemImage: "trash")
                }
                .disabled(busy != nil || turning || !link.connected)
            }
        }
        .navigationTitle("Regola la bussola")
        .navigationBarTitleDisplayMode(.inline)
    }

    private func run(_ step: CompassSetup.Step) {
        busy = step
        problem = nil
        UIApplication.shared.isIdleTimerDisabled = true
        Task {
            defer {
                busy = nil
                UIApplication.shared.isIdleTimerDisabled = false
            }
            do {
                let now = try await link.compassStep(step)
                state = now
                // A result: Lens takes its copy, and the check while walking starts afresh.
                if step.isPose, now.allDirections, now.map?.believed == true { await CompassKeeper.shared.setUpDone() }
                if step == .clear { try? await CompassKeeper.shared.forget() }
                switch step {
                case .tumbleStart:
                    turning = true
                case .tumbleEnd:
                    turning = false
                    turned = true
                case .clear:
                    said = [:]
                default:
                    said[step] = CompassSetup.markWords(now)
                    // Directions that look swapped are to be faced again: their "Saved" goes.
                    for pose in now.swap?.poses ?? [] { said[pose] = "Di nuovo" }
                }
            } catch {
                if step == .tumbleEnd { turning = false }
                problem = error.localizedDescription
            }
        }
    }
}
