import CryptoKit
import Foundation

/// A firmware package as the glasses pull it: a list of files and the files themselves.
struct FirmwarePackage: Sendable {
    /// The firmware name the glasses are told to expect, such as "Strix OS 1.0.8.22".
    let version: String
    /// `OtaFileInfo.json` exactly as it is in the package.
    let manifest: Data
    let members: [String: Data]

    struct Row: Decodable {
        let Name: String
        let Size: Int
        let Md5: String
    }

    /// Fails unless every file the list names is present with the size and MD5 the list gives,
    /// and nothing else came along.
    init(version: String, manifest: Data, members: [String: Data]) throws {
        guard !version.isEmpty, let rows = try? JSONDecoder().decode([Row].self, from: manifest), !rows.isEmpty else {
            throw RNLink.Failure("Il pacchetto firmware non ha un elenco dei file utilizzabile.")
        }
        guard Set(rows.map(\.Name)).count == rows.count, Set(rows.map(\.Name)) == Set(members.keys) else {
            throw RNLink.Failure("I file del pacchetto firmware non corrispondono al suo elenco.")
        }
        for row in rows {
            guard let data = members[row.Name], data.count == row.Size,
                  Insecure.MD5.hash(data: data).map({ String(format: "%02x", $0) }).joined() == row.Md5.lowercased() else {
                throw RNLink.Failure("\(row.Name) nel pacchetto firmware è danneggiato.")
            }
        }
        self.version = version
        self.manifest = manifest
        self.members = members
    }

    var totalBytes: Int { members.values.reduce(0) { $0 + $1.count } }
}

/// The phone's side of a stock firmware update. The glasses drive it: once started they ask for
/// the version, the file list and then ranges of each file, and install by themselves at the end.
enum FirmwareInstall {
    struct Readiness: Sendable, Equatable {
        var firmware: String
        var battery: Int
        var idle: Bool
        var confirmed: Bool
        var room: Bool

        /// They already run the custom firmware, which this package is not for. "iOrange" is what
        /// builds before the firmware was renamed call themselves.
        var custom: Bool { ["io-local", "iOrange"].contains { firmware.contains($0) } }

        /// Why an install must not start, in words for the wearer. Empty when it may. `trialFrom` is the one
        /// other version it may start from: what the glasses run, when the wearer agreed to try that.
        func problems(for package: FirmwarePackage, trialFrom: String? = nil) -> [String] {
            var problems: [String] = []
            if firmware != package.version, firmware != trialFrom { problems.append("Gli occhiali hanno \(firmware); questo pacchetto è per \(package.version).") }
            return problems + notNow
        }

        /// The part of it that has nothing to do with versions.
        var notNow: [String] {
            var problems: [String] = []
            if battery < 50 { problems.append("Gli occhiali sono al \(battery)%. Caricali almeno al 50%.") }
            if !idle { problems.append("Gli occhiali sono occupati con un altro aggiornamento.") }
            if !confirmed { problems.append("Gli occhiali non hanno confermato il firmware attuale.") }
            if !room { problems.append("Gli occhiali non hanno spazio per il pacchetto.") }
            return problems
        }
    }

    enum Step: Sendable, Equatable {
        /// Bytes of `file` handed over so far, and bytes handed over in all.
        case sending(file: String, sent: Int)
        /// What the glasses say about their own progress.
        case glasses(String)
        /// The glasses have everything and are restarting to install it.
        case installing
    }

    /// What to send back for one request from the glasses, or nil for a message that needs no answer.
    static func answer(to message: RNLink.Envelope, with package: FirmwarePackage) throws -> (json: Data, data: Data)? {
        switch message.kind {
        case 5:
            return (Data("{\"OtaVersion\":\(RNLink.quoted(package.version))}".utf8), Data())
        case 6:
            return (package.manifest, Data())
        case 7:
            guard let name = message.json["Name"]?.string, let start = message.json["Start"]?.int,
                  let size = message.json["Size"]?.int, let member = package.members[name] else {
                throw RNLink.Failure("Gli occhiali hanno chiesto un file che non è nel pacchetto.")
            }
            guard start >= 0, size >= 0, size <= 1 << 20, start <= member.count, size <= member.count - start else {
                throw RNLink.Failure("Gli occhiali hanno chiesto una parte di \(name) che non esiste.")
            }
            let json = "{\"Name\":\(RNLink.quoted(name)),\"Start\":\(start),\"Size\":\(size)}"
            return (Data(json.utf8), member.subdata(in: (member.startIndex + start)..<(member.startIndex + start + size)))
        default:
            return nil
        }
    }

    /// Read-only: what the glasses run and whether they would take an update now.
    static func check(_ session: GlassesSession, packageBytes: Int) async throws -> Readiness {
        let version = try await session.update(kind: 1)
        let battery = try await session.update(kind: 2)
        let room = try await session.update(kind: 3, json: "{\"OtaSize\":\(packageBytes)}")
        let idle = try await session.update(kind: 11)
        guard let firmware = version.json["OsVersion"]?.string, let level = battery.json["BatteryLevel"]?.int,
              let hasRoom = room.json["Result"]?.bool, let isIdle = idle.json["Result"]?.bool else {
            throw RNLink.Failure("Gli occhiali non hanno detto se si possono aggiornare.")
        }
        return Readiness(
            firmware: firmware, battery: level,
            idle: isIdle && version.json["OtaValidationState"]?.string == "idle",
            confirmed: version.json["OtaValidationConfirmed"]?.bool == true, room: hasRoom
        )
    }

    /// Start the update and serve the glasses until they restart to install. This writes firmware.
    /// `zipBytes` is the size of the package as one archive, which is what the glasses make room for.
    static func run(
        _ session: GlassesSession, package: FirmwarePackage, zipBytes: Int, trialFrom: String? = nil,
        progress: @Sendable (Step) -> Void
    ) async throws {
        let ready = try await check(session, packageBytes: zipBytes)
        if let problem = ready.problems(for: package, trialFrom: trialFrom).first { throw RNLink.Failure(problem) }
        let started = try await session.update(kind: 4, json: "{\"Mode\":2}")
        guard started.json["Result"]?.bool == true else { throw RNLink.Failure("Gli occhiali non hanno voluto iniziare l'aggiornamento.") }
        var sent: [String: Int] = [:]
        for await message in session.updateMessages {
            switch message.kind {
            case 8:
                progress(.glasses(message.json.keys.sorted().map { "\($0) \(describe(message.json[$0]))" }.joined(separator: ", ")))
            case 9:
                return progress(.installing)
            case 10:
                throw RNLink.Failure("Gli occhiali hanno rinunciato all'aggiornamento (codice \(message.json["errcode"]?.int ?? -1)). Il loro firmware è invariato.")
            default:
                guard let answer = try answer(to: message, with: package) else { continue }
                try await session.answerUpdate(kind: message.kind, json: answer.json, data: answer.data)
                if message.kind == 7, let name = message.json["Name"]?.string, let start = message.json["Start"]?.int {
                    sent[name] = max(sent[name] ?? 0, start + answer.data.count)
                    progress(.sending(file: name, sent: sent.values.reduce(0, +)))
                }
            }
        }
        throw RNLink.Failure("Gli occhiali si sono scollegati durante l'aggiornamento.")
    }

    private static func describe(_ value: RNLink.JSONValue?) -> String {
        switch value {
        case .string(let text): text
        case .number(let number): number == number.rounded() ? String(Int(number)) : String(number)
        case .bool(let flag): flag ? "yes" : "no"
        default: "?"
        }
    }
}
