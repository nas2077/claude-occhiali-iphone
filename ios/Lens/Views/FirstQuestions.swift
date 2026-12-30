import SwiftUI

/// Asked before the glasses take the storage area that the maker's firmware used.
enum AreaQuestion {
    static let title = "Keep sound on the glasses while the phone is away?"
    static let words = "The glasses then keep what they hear for hours and hand it over when the phone is back. They save their settings and dashboards in the same place. For this they overwrite the area where the maker's firmware kept its data. What it saved there is lost, and this cannot be undone. The maker's firmware itself is not touched. You can change this later in Maintenance."
}

/// Questions that can come up over any screen: the storage area at a connection, and the compass
/// when a link is opened.
@MainActor
@Observable
final class FirstQuestions {
    static let shared = FirstQuestions()

    var area = false
    var compass = false
    private(set) var link = CompassLink.nonsense

    /// Up again at the next connection if it was not answered. Taken down first, so that one which
    /// could not be shown is shown now.
    func askArea() {
        area = false
        Task {
            // The question about listening may be on its way off the screen.
            try? await Task.sleep(for: .seconds(1))
            area = true
        }
    }

    func askCompass(_ link: CompassLink) {
        compass = false
        Task {
            try? await Task.sleep(for: .milliseconds(300))
            self.link = link
            compass = true
        }
    }

    var compassWords: String {
        guard case let .calibration(new, error) = link else { return CompassLink.refused }
        let keeper = CompassKeeper.shared
        return CompassLink.question(new: new, error: error, held: keeper.setUp, heldError: keeper.error)
    }
}

extension View {
    /// `waiting`: another question has the screen, and these come after it.
    func firstQuestions(waiting: Bool) -> some View { modifier(FirstQuestionsShown(waiting: waiting)) }
}

private struct FirstQuestionsShown: ViewModifier {
    let waiting: Bool
    @State private var questions = FirstQuestions.shared

    func body(content: Content) -> some View {
        content
            .alert(AreaQuestion.title, isPresented: Binding(get: { questions.area && !waiting }, set: { questions.area = $0 })) {
                Button("Yes") {
                    GlassesStorage.answerArea(true)
                    GlassesLink.shared.areaAgreed()
                }
                Button("Not now", role: .cancel) { GlassesStorage.answerArea(false) }
            } message: {
                Text(AreaQuestion.words)
            }
            .alert(questions.link == .nonsense ? "Compass link" : "Replace the compass set-up?",
                   isPresented: Binding(get: { questions.compass && !waiting }, set: { questions.compass = $0 })) {
                if case let .calibration(new, error) = questions.link {
                    Button("Replace", role: .destructive) { CompassKeeper.shared.restore(new, error: error) }
                    Button("Cancel", role: .cancel) {}
                } else {
                    Button("OK", role: .cancel) {}
                }
            } message: {
                Text(questions.compassWords)
            }
    }
}
