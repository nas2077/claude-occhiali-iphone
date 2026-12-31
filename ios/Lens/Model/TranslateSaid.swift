import Foundation
import Observation

/// What the wearer last said in English, in the other language of a conversation both ways: as
/// it is written, how to say it aloud, and what it means. The desktop makes all three (see
/// `relay/translate.mjs`). The glasses are sent what their font can draw; the phone shows it all.
@MainActor
@Observable
final class TranslateSaid {
    static let shared = TranslateSaid()

    /// "Show how to say it": on until it is switched off.
    static var wanted: Bool {
        get { UserDefaults.standard.object(forKey: "translateSayIt") as? Bool ?? true }
        set { UserDefaults.standard.set(newValue, forKey: "translateSayIt") }
    }

    /// Whether the desktop is asked how to say it. Hindi and Marathi are always asked for: the
    /// glasses cannot draw their script, so how to say it is all there is to show.
    static func asked(for from: String) -> Bool {
        if from == "auto" { return wanted }
        guard from.hasSuffix("-en") || from.hasSuffix("-it") else { return false }
        return wanted || ["hi", "mr", "ar", "zh", "ja"].contains { from.hasPrefix($0) }
    }

    /// The pair as the glasses can draw it, and what they show before there is one.
    static func lens(_ pair: String) -> String { pair.isEmpty ? "In ascolto di una lingua" : "\(pair) <> italiano" }
    static let nameIt = "O di': in tedesco"

    /// How long one screen of it stays on the glasses before the next, or before a sentence
    /// still being said may take its place: long enough to read aloud.
    static func hold(_ card: Relay.Translation.Card) -> Double {
        min(9, max(4, Double(card.top.utf8.count + card.under.utf8.count) / 14))
    }

    /// The conversation's other language when the desktop works out the pair, "" until it is
    /// known, and nil when a language was chosen on the phone.
    private(set) var pair: String?
    private(set) var native = ""
    private(set) var say = ""
    private(set) var gloss = ""

    /// Se si sta traducendo adesso, e le frasi già dette: la più nuova in fondo.
    private(set) var attiva = false
    private(set) var frasi: [Frase] = []
    struct Frase: Identifiable, Equatable { let id: Int; var sentita: String; var tradotta: String }

    func comincia() { (attiva, frasi) = (true, []) }
    func finisci() { attiva = false }
    /// `nuova` falsa: la frase di prima, detta un po' di più.
    func riga(_ sentita: String, _ tradotta: String, numero: Int) {
        guard !tradotta.isEmpty else { return }
        if let i = frasi.firstIndex(where: { $0.id == numero }) { frasi[i] = Frase(id: numero, sentita: sentita, tradotta: tradotta) } else { frasi = (frasi + [Frase(id: numero, sentita: sentita, tradotta: tradotta)]).suffix(60) }
    }

    private init() {}

    func show(native: String, say: String, gloss: String) {
        self.native = native
        self.say = say
        self.gloss = gloss
    }

    func clear() { show(native: "", say: "", gloss: "") }

    func pair(_ name: String?) { if pair != name { pair = name } }
}
