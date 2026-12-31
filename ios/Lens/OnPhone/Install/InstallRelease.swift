import Foundation

/// Why no install package was made: the step that stopped it, in plain words.
struct InstallProblem: LocalizedError, Equatable {
    enum Step: String, Sendable, CaseIterable {
        case release = "Leggo la descrizione della versione"
        case space = "Controllo lo spazio libero"
        case pieces = "Controllo i file del nostro sistema"
        case stock = "Controllo il file di RayNeo"
        case image = "Costruisco il firmware"
        case list = "Scrivo l'elenco dei file"
        case packing = "Comprimo"
        case audit = "Verifico il pacchetto"
        case result = "Confronto con il pacchetto pubblicato"
        case saving = "Salvo il pacchetto"
    }

    let step: Step
    let words: String
    var errorDescription: String? { "\(step.rawValue): \(words) Nessun pacchetto creato, e agli occhiali non è stato mandato niente." }
}

/// What the project publishes about one release, beside its own two files: how the parts are joined,
/// and what every input and the result must be. The names are those of `release.json`; keys in it
/// that are not read here (address, notes, signature) are for whoever fetches and checks that file.
/// It holds nothing that says who signed it: check that before it is used here.
struct InstallRelease: Sendable, Equatable, Codable {
    struct Piece: Sendable, Equatable, Codable {
        var size: Int
        var sha256: String
    }

    struct Member: Sendable, Equatable, Codable {
        var name: String
        var size: Int
        var sha256: String
    }

    struct Stock: Sendable, Equatable, Codable {
        /// The firmware name the glasses are told to expect.
        var version: String
        var size: Int
        var sha256: String
    }

    /// Four bytes of the stock image: what must be there, and what goes there instead. In hex.
    struct Patch: Sendable, Equatable, Codable {
        var at: Int
        var was: String
        var bytes: String
    }

    struct Image: Sendable, Equatable, Codable {
        var patches: [Patch]
        var size: Int
        var sha256: String
        var md5: String
        var manifestSHA256: String

        enum CodingKeys: String, CodingKey {
            case patches, size, sha256, md5
            case manifestSHA256 = "manifest_sha256"
        }
    }

    /// The io-local version, such as "io-local 261229.2003".
    var version: String
    /// The stock version the parts are laid out for.
    var layout: String
    var payload: Piece
    /// The boot switcher.
    var mux: Piece
    var stock: Stock
    var image: Image
    /// The finished zip, as the desktop's tool writes it.
    var result: Piece
    /// Every file in the finished zip, unpacked, in the order it has there.
    var members: [Member]
}

/// Where everything is in the finished image. The same numbers as in `io-local/tools/make_candidate.py`
/// and `pack_dual_10822.py`; they are part of Lens so that a release description cannot move them.
struct InstallLayout: Sendable {
    /// A call in the stock image: its place in the file, where it goes in stock, and where after.
    struct Hook: Sendable {
        let at: Int
        let before: UInt32
        let after: UInt32
    }

    var name = "1.0.8.22"
    /// The one stock file there is a layout for. A release description that names another is refused.
    var stockSHA256 = "329f84036737fbb76c21f9837bb9c01fc550f7ad185039ce97271fc02a1468d5"
    var radioMember = "nand_d7d52b8942f46328550b0da95c9b9ce8.bin"
    var radioSHA256 = "180613fd6999479576e11fe30fba8e40b753c07fe14e641b7b643223cfadcf8b"
    var radioSize = 613_996

    let mainMember = "nuttx_ap.bin"
    let listMember = "OtaFileInfo.json"
    let base: UInt32 = 0x1019_0000
    let entryAt = 0x64
    let stockEntry: UInt32 = 0x1019_0015
    let muxEntry: UInt32 = 0x10A9_A001
    let hooks = [
        Hook(at: 0x693CCA, before: 0x104B_060C, after: 0x10A9_A100),
        Hook(at: 0x6868F0, before: 0x106E_CCC0, after: 0x10A9_A200),
    ]
    let mux = 0x90A000
    let muxMost = 0x1000
    let payload = 0x90C000
    let payloadMost = 0xBE000
    let payloadMagic: UInt32 = 0x4F52_4E47
    let radio = 0x9CA000
    let radioMagic: UInt32 = 0x4452_5442
    let latch = 0xA6A000
    let footer = 0xA6C000
    let total = 0xA6E000
    let footerWords: [UInt32] = [0xBE57_341D, 0x3019_0000]

    /// The only places where stock bytes may change.
    var patchPlaces: [Int] { ([entryAt] + hooks.map(\.at)).sorted() }
}
