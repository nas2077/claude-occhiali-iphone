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
                Text("Take the glasses off and turn them slowly through every direction: over and over, upside down too, for about half a minute.")
                if turning {
                    Button {
                        run(.tumbleEnd)
                    } label: {
                        Label("Done", systemImage: "checkmark.circle")
                    }
                    .disabled(busy != nil)
                } else {
                    Button {
                        run(.tumbleStart)
                    } label: {
                        Label(turned ? "Start again" : "Start", systemImage: "arrow.triangle.2.circlepath")
                    }
                    .disabled(busy != nil || !link.connected)
                }
                if busy == .tumbleEnd {
                    ProgressView("Working it out")
                } else if turned, !turning, let state {
                    Text(CompassSetup.fitWords(state)).font(.footnote)
                }
            } header: {
                Text("1. In your hand")
            } footer: {
                Text("Stay away from the phone, a laptop, a metal table or a car while you do this.")
            }

            Section {
                Text("Wear the glasses. Open the phone's Compass app to see where north is, and hold the phone away from the glasses when you press.")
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
                                Text(words).font(.footnote).foregroundStyle(words == "Saved" ? Color.green : Color.orange)
                            }
                        }
                    }
                    .disabled(busy != nil || turning || !link.connected)
                }
            } header: {
                Text("2. On your head")
            } footer: {
                Text("Each press takes two seconds. The last two are checks that looking down or leaning does not change the reading.")
            }

            if let state, let words = CompassSetup.resultWords(state) {
                Section {
                    Text(words).font(.headline)
                    if let map = state.map {
                        Text(String(format: "North %.0f°, east %.0f°, south %.0f°, west %.0f° off. The earth's field points %.0f° below level here.",
                                    map.residuals[0], map.residuals[1], map.residuals[2], map.residuals[3], map.dip))
                            .font(.footnote).foregroundStyle(Theme.dim)
                    }
                } header: {
                    Text("Result")
                } footer: {
                    Text("The glasses save this and keep it through a restart, and Lens holds a copy in case they lose it. Their log holds the numbers.")
                }
            }

            Section {
                Button(role: .destructive) {
                    run(.clear)
                } label: {
                    Label("Forget the directions and start over", systemImage: "trash")
                }
                .disabled(busy != nil || turning || !link.connected)
            }
        }
        .navigationTitle("Set up the compass")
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
                    for pose in now.swap?.poses ?? [] { said[pose] = "Again" }
                }
            } catch {
                if step == .tumbleEnd { turning = false }
                problem = error.localizedDescription
            }
        }
    }
}
