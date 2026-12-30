import SwiftUI

/// Asked before the glasses take the storage area that the maker's firmware used.
enum AreaQuestion {
    static let title = "Tenere l'audio sugli occhiali quando il telefono è lontano?"
    static let words = "Gli occhiali tengono per ore quello che sentono e lo consegnano quando il telefono torna. Nello stesso posto salvano impostazioni e schermate. Per farlo sovrascrivono la zona dove il firmware del produttore teneva i suoi dati. Quello che aveva salvato lì va perso, e non si può annullare. Il firmware del produttore non viene toccato. Puoi cambiare idea più avanti in Manutenzione."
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
                Button("Sì") {
                    GlassesStorage.answerArea(true)
                    GlassesLink.shared.areaAgreed()
                }
                Button("Non ora", role: .cancel) { GlassesStorage.answerArea(false) }
            } message: {
                Text(AreaQuestion.words)
            }
            .alert(questions.link == .nonsense ? "Link bussola" : "Sostituire la regolazione della bussola?",
                   isPresented: Binding(get: { questions.compass && !waiting }, set: { questions.compass = $0 })) {
                if case let .calibration(new, error) = questions.link {
                    Button("Sostituisci", role: .destructive) { CompassKeeper.shared.restore(new, error: error) }
                    Button("Annulla", role: .cancel) {}
                } else {
                    Button("OK", role: .cancel) {}
                }
            } message: {
                Text(questions.compassWords)
            }
    }
}
