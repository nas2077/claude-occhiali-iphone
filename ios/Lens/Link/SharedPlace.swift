import Foundation

/// A place shared from a maps app, and the `lens://drive` link that carries it into Lens.
struct SharedPlace: Equatable {
    var name = ""
    var address = ""
    var latitude: Double?
    var longitude: Double?
    /// A short link that says nothing by itself and has to be followed to find the place.
    var follow: URL?

    /// What to search Apple Maps for when there are no coordinates.
    var query: String {
        [name, address].filter { !$0.isEmpty }.joined(separator: ", ")
    }

    /// Read what a maps app shares: its link, and any words that came with it.
    static func read(url: URL?, text: String?) -> SharedPlace? {
        var place = SharedPlace()
        if let url, let parts = URLComponents(url: url, resolvingAgainstBaseURL: false) {
            let host = (parts.host ?? "").lowercased()
            func value(_ names: String...) -> String? {
                parts.queryItems?.first { names.contains($0.name) && !($0.value ?? "").isEmpty }?.value
            }
            if host.contains("maps.apple") {
                place.name = value("name", "q") ?? ""
                place.address = value("address") ?? ""
                place.set(value("coordinate", "ll", "sll"))
            } else if host.contains("google") && parts.path.contains("/maps") {
                // .../maps/place/Costco+Wholesale/@45.5,-122.8,17z/...
                let pieces = parts.path.split(separator: "/").map(String.init)
                if let at = pieces.firstIndex(of: "place"), pieces.count > at + 1 {
                    place.name = pieces[at + 1].replacingOccurrences(of: "+", with: " ").removingPercentEncoding ?? ""
                }
                if let spot = pieces.first(where: { $0.hasPrefix("@") }) { place.set(String(spot.dropFirst())) }
                if place.name.isEmpty { place.name = value("q", "query", "destination") ?? "" }
            } else if host.hasSuffix("goo.gl") || host == "maps.app.goo.gl" {
                place.follow = url
            }
        }
        if place.name.isEmpty, place.address.isEmpty, place.latitude == nil {
            // No usable link: the words that were shared, without any links in them.
            let words = (text ?? "").split(whereSeparator: \.isNewline)
                .map { $0.trimmingCharacters(in: .whitespaces) }
                .filter { !$0.isEmpty && !$0.lowercased().hasPrefix("http") }
            place.name = words.prefix(2).joined(separator: ", ")
        }
        return place.name.isEmpty && place.address.isEmpty && place.latitude == nil && place.follow == nil ? nil : place
    }

    private mutating func set(_ pair: String?) {
        let numbers = (pair ?? "").split(separator: ",").prefix(2).compactMap { Double($0) }
        guard numbers.count == 2, abs(numbers[0]) <= 90, abs(numbers[1]) <= 180 else { return }
        latitude = numbers[0]
        longitude = numbers[1]
    }

    /// The link that hands a shared place to Lens.
    static func link(url: URL?, text: String?) -> URL? {
        read(url: url, text: text)?.link
    }

    var link: URL? {
        var parts = URLComponents()
        parts.scheme = "lens"
        parts.host = "drive"
        var items = [URLQueryItem(name: "name", value: String(name.prefix(120))), URLQueryItem(name: "address", value: String(address.prefix(200)))]
        if let latitude, let longitude { items.append(URLQueryItem(name: "ll", value: "\(latitude),\(longitude)")) }
        if let follow { items.append(URLQueryItem(name: "follow", value: follow.absoluteString)) }
        parts.queryItems = items
        return parts.url
    }

    /// The place a `lens://drive` link carries.
    init?(link: URL) {
        guard link.scheme == "lens", link.host == "drive", let parts = URLComponents(url: link, resolvingAgainstBaseURL: false) else { return nil }
        func value(_ name: String) -> String { parts.queryItems?.first { $0.name == name }?.value ?? "" }
        name = value("name")
        address = value("address")
        set(value("ll"))
        follow = URL(string: value("follow")).flatMap { $0.scheme == "https" ? $0 : nil }
        if name.isEmpty, address.isEmpty, latitude == nil, follow == nil { return nil }
    }

    init() {}
}
