import CryptoKit
import Foundation

// La prima installazione fatta per intero, coi file veri e occhiali di carta: dalla 1.0.8.13 alla 1.0.8.22
// originale, poi il nostro firmware accanto. Gira sul Mac di GitHub, che il firmware se lo compila da solo:
// i quattro file stanno nella cartella FIRMWARE, firmati con la chiave usa e getta CHIAVE.
@MainActor final class OcchialiDiCarta: InstallGlasses {
    var firmware = "Strix OS 1.0.8.13", avuti: [InstallHandover] = []
    func look(packageBytes: Int) async throws -> InstallLook { InstallLook(firmware: firmware, battery: 90, problems: []) }
    func send(_ package: InstallHandover, progress: @escaping @Sendable (InstallSending) -> Void) async throws {
        // Ogni file deve avere la misura e l'MD5 scritti nell'elenco: lo controllano anche l'app e gli occhiali.
        struct Riga: Decodable { let Name: String, Size: Int, Md5: String }
        let righe = try JSONDecoder().decode([Riga].self, from: package.list)
        for riga in righe {
            guard let dati = package.members[riga.Name], dati.count == riga.Size, InstallBytes.hex(Insecure.MD5.hash(data: dati)) == riga.Md5.lowercased() else {
                throw InstallFault.damaged("\(riga.Name) non torna.")
            }
        }
        guard righe.count == package.members.count, package.version == "Strix OS 1.0.8.22" else { throw InstallFault.damaged("Elenco sbagliato.") }
        avuti.append(package)
        progress(.installing)
    }
}

@MainActor func deve(_ vero: Bool, _ cosa: String, _ f: FirstInstall) {
    guard vero else { print("NO: \(cosa). Stato: \(f.stage)"); exit(1) }
    print("sì: \(cosa)")
}

let carta = OcchialiDiCarta()
let ambiente = ProcessInfo.processInfo.environment
var nostra = PublishedReleases()
nostra.inside = URL(fileURLWithPath: ambiente["FIRMWARE"]!, isDirectory: true)
do {
    _ = try await nostra.latest()
    print("NO: accettata una firma che non è la nostra"); exit(1)
} catch { print("sì: una firma diversa dalla nostra è rifiutata") }
nostra.keys = [ambiente["CHIAVE"]!]
nostra.lens = 1
let f = FirstInstall(glasses: carta, releases: nostra)
await f.begin()
deve(f.stage == .older("1.0.8.13"), "riconosce la 1.0.8.13", f)
f.raise()
await f.agree(.download(mobileData: true))
deve(f.stage == .ready, "la 1.0.8.22 originale è pronta", f)
await f.install(typed: "altro")
deve(carta.avuti.isEmpty, "senza la parola giusta non parte", f)
await f.install(typed: FirstInstall.raiseWord)
deve(f.stage == .installing && carta.avuti.count == 1, "la 1.0.8.22 originale è mandata", f)
deve(carta.avuti[0].members.count == 23 && carta.avuti[0].members["nuttx_ap.bin"]?.count == 9_472_576, "sono i 23 file di RayNeo", f)
carta.firmware = "Strix OS 1.0.8.22"
await f.beginAgain()
deve(f.stage == .consent && !f.raising, "dopo il riavvio passa al secondo passo", f)
await f.agree(.download(mobileData: true))
deve(f.stage == .ready && f.confirmation.count == 8, "il pacchetto con io-local è pronto", f)
await f.install(typed: f.confirmation)
deve(carta.avuti.count == 2 && carta.avuti[1].members["nuttx_ap.bin"]?.count == 0xA6E000, "il pacchetto con io-local è mandato", f)
carta.firmware = "Strix OS 1.0.4.12"
let g = FirstInstall(glasses: carta, releases: nostra)
await g.begin()
if case .stopped = g.stage { print("sì: una versione più vecchia è rifiutata") } else { print("NO: \(g.stage)"); exit(1) }
