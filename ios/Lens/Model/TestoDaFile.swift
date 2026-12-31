import Foundation
import PDFKit
import UIKit
import UniformTypeIdentifiers

/// Un file che diventa un testo da leggere: PDF, pagine di Word salvate in RTF, testo semplice.
enum TestoDaFile {
    static let tipi: [UTType] = [.pdf, .plainText, .rtf]

    struct Problema: LocalizedError {
        let errorDescription: String?
    }

    @MainActor static func leggi(_ url: URL) throws -> Testi.Testo {
        let concesso = url.startAccessingSecurityScopedResource()
        defer { if concesso { url.stopAccessingSecurityScopedResource() } }
        let tipo = UTType(filenameExtension: url.pathExtension) ?? .plainText
        let testo: String
        if tipo.conforms(to: .pdf) {
            guard let pdf = PDFDocument(url: url) else { throw Problema(errorDescription: "Questo PDF non si apre.") }
            if pdf.isLocked { throw Problema(errorDescription: "Questo PDF è chiuso con una password.") }
            testo = (0..<pdf.pageCount).compactMap { pdf.page(at: $0)?.string }.map(righeUnite).joined(separator: "\n\n")
        } else if tipo.conforms(to: .rtf) {
            testo = try NSAttributedString(url: url, options: [.documentType: NSAttributedString.DocumentType.rtf], documentAttributes: nil).string
        } else {
            let dati = try Data(contentsOf: url)
            testo = String(data: dati, encoding: .utf8) ?? String(data: dati, encoding: .windowsCP1252) ?? ""
        }
        let pulito = Testi.pulito(testo)
        guard !pulito.isEmpty else { throw Problema(errorDescription: "Dentro non c’è testo: forse sono fotografie di pagine.") }
        return Testi.Testo(titolo: url.deletingPathExtension().lastPathComponent, testo: pulito)
    }

    /// In un PDF ogni riga stampata finisce con un a capo: qui la frase torna intera e resta l'a capo dopo un punto.
    static func righeUnite(_ pagina: String) -> String {
        var fuori = ""
        for riga in pagina.split(separator: "\n", omittingEmptySubsequences: false) {
            let riga = riga.trimmingCharacters(in: .whitespaces)
            if riga.isEmpty { fuori += "\n"; continue }
            if fuori.isEmpty || fuori.hasSuffix("\n") { fuori += riga } else if fuori.hasSuffix("-"), riga.first?.isLowercase == true { fuori.removeLast(); fuori += riga } else { fuori += " " + riga }
            if let ultima = riga.last, ".!?:;»”".contains(ultima) { fuori += "\n" }
        }
        return fuori
    }
}
