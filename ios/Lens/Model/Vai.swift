import Foundation
import Observation

/// Dove si è nell'app: le cinque schede e le pagine aperte sopra. Da qui ci si va anche con un file, un collegamento o un gesto.
@MainActor @Observable
final class Vai {
    static let shared = Vai()

    enum Scheda: String, Hashable { case casa, giornata, claude, app, regola }

    enum Pagina: String, Hashable, CaseIterable, Identifiable {
        case strada, traduci, trascrivi, testi, giornata, avvisi, schermate, specchio, mie, nuova, fila, riunioni
        case schermo, gesti, voce, occhiali, aspetto, dati, avanzate, manutenzione, sistema
        var id: String { rawValue }

        var nome: String {
            switch self {
            case .strada: "Navigatore"
            case .traduci: "Traduci"
            case .trascrivi: "Trascrivi"
            case .testi: "Teleprompter"
            case .giornata: "Life Log"
            case .avvisi: "Notifiche"
            case .schermate: "Schermate"
            case .specchio: "Specchio"
            case .mie: "Le mie app"
            case .nuova: "Nuova app"
            case .fila: "Menu degli occhiali"
            case .riunioni: "Riunioni"
            case .schermo: "Schermo"
            case .gesti: "Gesti"
            case .voce: "Voce"
            case .occhiali: "Occhiali"
            case .aspetto: "Aspetto"
            case .dati: "Cosa si vede"
            case .avanzate: "Avanzate"
            case .manutenzione: "Manutenzione"
            case .sistema: "Sistema"
            }
        }

        var segno: String {
            switch self {
            case .strada: "location.north.fill"
            case .traduci: "bubble.left.and.bubble.right"
            case .trascrivi: "waveform"
            case .testi: "text.alignleft"
            case .giornata: "sun.horizon"
            case .avvisi: "bell"
            case .schermate: "rectangle.3.group"
            case .specchio: "rectangle.on.rectangle"
            case .mie: "shippingbox"
            case .nuova: "plus"
            case .fila: "ellipsis"
            case .riunioni: "person.2"
            case .schermo: "sun.max"
            case .gesti: "hand.tap"
            case .voce: "mic"
            case .occhiali: "eyeglasses"
            case .aspetto: "circle.lefthalf.filled"
            case .dati: "calendar"
            case .avanzate: "gearshape"
            case .manutenzione: "wrench.and.screwdriver"
            case .sistema: "arrow.down.circle"
            }
        }
    }

    var scheda: Scheda
    var casa: [Pagina] = []
    var app: [Pagina] = []
    var regola: [Pagina] = []

    /// Le app nell'ordine scelto da Anas: le prime quattro stanno anche in Casa.
    private(set) var ordine: [Pagina]
    private static let chiave = "ordineApp"
    private static let tutte: [Pagina] = [.strada, .traduci, .trascrivi, .testi, .giornata, .avvisi, .schermate, .mie, .specchio]

    private init() {
        let d = UserDefaults.standard
        let salvate = (d.stringArray(forKey: Self.chiave) ?? []).compactMap(Pagina.init(rawValue:)).filter(Self.tutte.contains)
        ordine = salvate + Self.tutte.filter { !salvate.contains($0) }
        // `-startTab app -apri testi`: così si fanno le foto di ogni pagina nel simulatore.
        scheda = d.string(forKey: "startTab").flatMap(Scheda.init(rawValue:)) ?? .casa
        if let pagina = d.string(forKey: "apri").flatMap(Pagina.init(rawValue:)) { apri(pagina) }
    }

    /// Porta alla scheda giusta e apre la pagina.
    func apri(_ pagina: Pagina) {
        switch pagina {
        case .giornata: scheda = .giornata
        case .schermo, .gesti, .voce, .occhiali, .aspetto, .dati, .avanzate: (scheda, regola) = (.regola, [pagina])
        case .manutenzione, .sistema: (scheda, regola) = (.regola, [.occhiali, pagina])
        case .nuova: (scheda, app) = (.app, [.mie, .nuova])
        default: (scheda, app) = (.app, [pagina])
        }
    }

    func sposta(_ pagina: Pagina, su altra: Pagina) {
        guard pagina != altra, let da = ordine.firstIndex(of: pagina), let a = ordine.firstIndex(of: altra) else { return }
        ordine.remove(at: da)
        ordine.insert(pagina, at: a)
        UserDefaults.standard.set(ordine.map(\.rawValue), forKey: Self.chiave)
    }
}
