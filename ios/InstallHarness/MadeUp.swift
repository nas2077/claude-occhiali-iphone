import CryptoKit
import Foundation

/// Everything one build needs, and a folder of its own to look for leftovers in.
struct Case {
    var stock: URL, mux: URL, payload: URL
    var release: InstallRelease
    var layout = InstallLayout()
    /// The desktop's zip, for the real one.
    var wanted: URL?
}

enum MadeUp {
    static func piece(_ data: Data) -> InstallRelease.Piece { .init(size: data.count, sha256: InstallBytes.sha256(data)) }

    static func members(of url: URL) throws -> [InstallRelease.Member] {
        let zip = try InstallZip(url)
        return try zip.members.map { .init(name: $0.name, size: $0.size, sha256: InstallBytes.sha256(try zip.read($0.name))) }
    }

    /// A stock file with nothing of RayNeo's in it: noise, with the three places the patches look at.
    static func make(in folder: URL) throws -> Case {
        var layout = InstallLayout()
        var seed: UInt32 = 1
        func noise(_ count: Int) -> Data {
            Data((0..<count).map { i in
                if i % 7 < 3 { seed = seed &* 1_664_525 &+ 1_013_904_223 }
                return UInt8(truncatingIfNeeded: seed >> 24)
            })
        }
        func call(_ at: Int, _ to: UInt32) -> Data {
            let far = Int(to) - (Int(layout.base) + at + 4), sign = far < 0 ? 1 : 0
            let j1 = 1 - ((far >> 23 & 1) ^ sign), j2 = 1 - ((far >> 22 & 1) ^ sign)
            return InstallBytes.little(UInt16(0xF000 | sign << 10 | far >> 12 & 0x3FF)) + InstallBytes.little(UInt16(0xD000 | j1 << 13 | j2 << 11 | far >> 1 & 0x7FF))
        }
        func put(_ bytes: Data, _ at: Int, _ image: inout Data) { image.replaceSubrange(at..<(at + bytes.count), with: bytes) }

        var main = noise(9_472_576), patches: [InstallRelease.Patch] = []
        let places = [(layout.entryAt, InstallBytes.little(layout.stockEntry), InstallBytes.little(layout.muxEntry))]
            + layout.hooks.map { ($0.at, call($0.at, $0.before), call($0.at, $0.after)) }
        for (at, was, new) in places {
            put(was, at, &main)
            patches.append(.init(at: at, was: InstallBytes.hex(was), bytes: InstallBytes.hex(new)))
        }
        let radio = noise(50_000), mux = noise(3000)
        layout.radioMember = "radio.bin"
        layout.radioSize = radio.count
        layout.radioSHA256 = InstallBytes.sha256(radio)
        var payload = noise(20_000)
        put(InstallBytes.little(layout.payloadMagic), 0, &payload)
        put(InstallBytes.little(UInt32(payload.count)), 8, &payload)
        put(InstallBytes.little(layout.base + UInt32(layout.payload) + 0x15), 0x64, &payload)
        let sum = payload.prefix(0x20).withUnsafeBytes { InstallBytes.crc32($0) }
        put(InstallBytes.little(payload.dropFirst(0x24).withUnsafeBytes { InstallBytes.crc32($0, from: sum) }), 0x20, &payload)

        var image = main
        for (at, _, new) in places { put(new, at, &image) }
        for (at, part) in [(layout.mux, mux), (layout.payload, payload), (layout.radio, InstallBytes.little(layout.radioMagic) + InstallBytes.little(UInt32(radio.count))
            + InstallBytes.little(radio.withUnsafeBytes { InstallBytes.crc32($0) }) + InstallBytes.little(UInt32(0)) + radio),
            (layout.total - 8, InstallBytes.little(layout.footerWords[0]) + InstallBytes.little(layout.footerWords[1]))] {
            image += Data(repeating: 0xFF, count: at - image.count) + part
        }
        func md5(_ data: Data) -> String { InstallBytes.hex(Insecure.MD5.hash(data: data)) }
        func list(_ main: Data, _ end: String) -> Data {
            let rows = [("nuttx_ap.bin", main), ("radio.bin", radio), ("one.txt", Data([48]))].map {
                "  {\n    \"Name\": \"\($0.0)\",\n    \"Size\": \($0.1.count),\n    \"Md5\": \"\(md5($0.1))\",\n    \"BurnMode\": 1\n  }"
            }
            return Data(("[\n" + rows.joined(separator: ",\n") + "\n]" + end).utf8)
        }
        func zip(_ name: String, _ main: Data, _ list: Data) throws -> URL {
            let url = folder.appendingPathComponent(name), writer = try InstallZipWriter(url)
            for (name, data) in [("OtaFileInfo.json", list), ("one.txt", Data([48])), ("nuttx_ap.bin", main), ("radio.bin", radio)] {
                try writer.add(.init(plain: name), data)
            }
            try writer.finish()
            return url
        }
        let stock = try zip("stock.zip", main, list(main, "\n")), wanted = try zip("wanted.zip", image, list(image, ""))
        layout.stockSHA256 = InstallBytes.sha256(try Data(contentsOf: stock))
        let (muxFile, payloadFile) = (folder.appendingPathComponent("mux.bin"), folder.appendingPathComponent("payload.bin"))
        try mux.write(to: muxFile)
        try payload.write(to: payloadFile)
        let whole = piece(try Data(contentsOf: stock))
        return Case(stock: stock, mux: muxFile, payload: payloadFile, release: InstallRelease(
            version: "io-local test", layout: layout.name, payload: piece(payload), mux: piece(mux),
            stock: .init(version: "Strix OS 1.0.8.22", size: whole.size, sha256: whole.sha256),
            image: .init(patches: patches, size: image.count, sha256: InstallBytes.sha256(image), md5: md5(image), manifestSHA256: InstallBytes.sha256(list(image, ""))),
            result: piece(try Data(contentsOf: wanted)),
            members: try members(of: wanted)
        ), layout: layout, wanted: wanted)
    }
}

extension InstallZip.Member {
    /// One to write: only the name, time and attributes of it are looked at.
    init(plain name: String) {
        var zip = Data(), directory = Data()
        let letters = Data(name.utf8), length = InstallBytes.little(UInt16(letters.count))
        zip += InstallBytes.little(UInt32(0x0403_4B50)) + Data(count: 22) + length + Data(count: 2) + letters
        directory += InstallBytes.little(UInt32(0x0201_4B50)) + Data(count: 24) + length + Data(count: 8) + InstallBytes.little(UInt32(0x81A4_0000)) + Data(count: 4) + letters
        let end = InstallBytes.little(UInt32(0x0605_4B50)) + Data([0, 0, 0, 0, 1, 0, 1, 0])
            + InstallBytes.little(UInt32(directory.count)) + InstallBytes.little(UInt32(zip.count)) + Data(count: 2)
        self = try! InstallZip(zip + directory + end).members[0]
    }
}
