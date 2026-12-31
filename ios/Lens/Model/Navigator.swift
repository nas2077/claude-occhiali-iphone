import CoreLocation
import Foundation
import MapKit
import Observation

/// Turn-by-turn driving for the glasses. Apple finds the place, plans the route and words the
/// turns; the street lines around the car come from the road data on your own desktop. The
/// phone's position goes to Apple for the route and, rounded to 200 m, to OpenStreetMap for the streets, nowhere else.
@MainActor
@Observable
final class Navigator: NSObject, CLLocationManagerDelegate {
    static let shared = Navigator()

    enum State: Equatable {
        case idle
        case working(String)
        case driving
        case arrived
        case failed(String)
    }

    private(set) var state: State = .idle
    private(set) var destination = ""
    private(set) var instruction = ""
    private(set) var toTurn = ""
    private(set) var totals = ""
    /// Il percorso, dove si è e verso dove si va, per la mappa sul telefono.
    private(set) var percorso: [CLLocationCoordinate2D] = []
    private(set) var qui: CLLocationCoordinate2D?
    private(set) var verso = 0.0
    /// Whether the last request for street lines worked. The route shows either way.
    private(set) var streets = true

    @ObservationIgnored private let locator = CLLocationManager()
    @ObservationIgnored private var waiting: CheckedContinuation<CLLocation?, Never>?
    @ObservationIgnored private var target: MKMapItem?
    @ObservationIgnored private var path: [NavMap.Place] = []
    /// Distance along the route to each point of `path`.
    @ObservationIgnored private var along: [Double] = []
    /// For each step with something to say: where on the route it ends, and its words.
    @ObservationIgnored private var steps: [(end: Double, words: String)] = []
    @ObservationIgnored private var travelTime = 0.0
    @ObservationIgnored private var anchor: NavMap.Place?
    @ObservationIgnored private var roads: [String] = []
    @ObservationIgnored private var roadsFor: NavMap.Place?
    @ObservationIgnored private var fetching = false
    @ObservationIgnored private var strays = 0
    @ObservationIgnored private var rerouting = false
    @ObservationIgnored private var lastSent = Date.distantPast
    /// Whether the wearer is on foot, from the phone's speed.
    @ObservationIgnored private var onFoot = NavMap.OnFoot()
    @ObservationIgnored private(set) var frame = NavFrame.off

    override private init() {
        super.init()
        locator.delegate = self
        locator.desiredAccuracy = kCLLocationAccuracyBestForNavigation
        locator.activityType = .otherNavigation
    }

    /// Con che cosa ci si muove, scelto prima nelle impostazioni.
    enum Mezzo: String, CaseIterable, Sendable {
        case bici, piedi, auto
        static let key = "mezzo"
        static var scelto: Mezzo { UserDefaults.standard.string(forKey: key).flatMap(Mezzo.init) ?? .bici }
        var nome: String { switch self { case .bici: "In bici"; case .piedi: "A piedi"; case .auto: "In auto" } }
        /// I modi da provare, in ordine: dove Apple non ha le strade per la bici si va per quelle a piedi.
        var modi: [MKDirectionsTransportType] {
            switch self {
            case .bici: if #available(iOS 26, *) { [.cycling, .walking] } else { [.walking] }
            case .piedi: [.walking]
            case .auto: [.automobile]
            }
        }
    }

    /// Dove abita: «portami a casa».
    static let casaKey = "indirizzoCasa"
    @ObservationIgnored private var mezzo = Mezzo.scelto

    /// Un viaggio chiesto a voce. Aspetta che la strada sia trovata, per dire com'è andata.
    func viaggia(_ viaggio: PhoneMind.Viaggio) async -> String {
        guard case .vai(let detta, let detto) = viaggio else {
            stop()
            return "Navigazione finita."
        }
        var meta = detta
        if ["casa", "casa mia"].contains(meta.lowercased()) {
            meta = UserDefaults.standard.string(forKey: Self.casaKey) ?? ""
            if meta.isEmpty { return "Scrivi l'indirizzo di casa nell'app, in Naviga." }
        }
        await start(meta, request: nil, con: detto.flatMap(Mezzo.init))
        switch state {
        case .failed(let perche): return perche
        case .driving, .arrived: return "\(mezzo.nome) verso \(destination)."
        default: return "Navigazione finita."
        }
    }

    /// Una via si chiama uguale in tante città: vale la più vicina.
    private static func scegli(_ trovati: [MKMapItem], per cercato: String, da qui: CLLocation) -> MKMapItem? {
        let via = cercato.range(of: "^(?:via|viale|piazza|piazzale|corso|largo|vicolo|strada|lungo\\w*|passaggio|galleria|ripa|alzaia)\\b", options: [.regularExpression, .caseInsensitive]) != nil
        guard via else { return trovati.first }
        return trovati.min { a, b in
            let lontano = { (uno: MKMapItem) in CLLocation(latitude: uno.placemark.coordinate.latitude, longitude: uno.placemark.coordinate.longitude).distance(from: qui) }
            return lontano(a) < lontano(b)
        }
    }

    var running: Bool { state == .driving || state == .arrived }

    /// Where the phone last knew it was, for suggesting places nearby.
    var lastKnown: CLLocation? { locator.location }

    /// Start driving to a place picked from Apple Maps' suggestions.
    func start(_ picked: MKLocalSearchCompletion) async {
        let label = picked.subtitle.isEmpty ? picked.title : "\(picked.title), \(picked.subtitle)"
        await start(label, request: MKLocalSearch.Request(completion: picked))
    }

    /// Find `query` near here and start driving to it.
    func start(_ query: String) async {
        await start(query, request: nil)
    }

    /// Start driving to a place shared from a maps app.
    func start(_ shared: SharedPlace) async {
        var place = shared
        if let follow = place.follow {
            // A short link: ask where it leads, which is the page for the place.
            state = .working("Apro il link condiviso...")
            var request = URLRequest(url: follow)
            request.httpMethod = "HEAD"
            if let landed = try? await URLSession.shared.data(for: request).1.url,
               let found = SharedPlace.read(url: landed, text: nil), found.follow == nil {
                place = found
            } else {
                state = .failed("Non capisco quale posto indica quel link.")
                return
            }
        }
        if let latitude = place.latitude, let longitude = place.longitude {
            let item = MKMapItem(placemark: MKPlacemark(coordinate: CLLocationCoordinate2D(latitude: latitude, longitude: longitude)))
            item.name = place.name.isEmpty ? (place.address.isEmpty ? "Posto condiviso" : place.address) : place.name
            await start(place.query.isEmpty ? "Posto condiviso" : place.query, request: nil, known: item)
        } else {
            await start(place.query)
        }
    }

    /// Ask for the phone's position now, so suggestions favour places nearby.
    func warm() {
        if locator.authorizationStatus == .notDetermined { locator.requestWhenInUseAuthorization() } else if locator.authorizationStatus == .authorizedWhenInUse { locator.requestAlwaysAuthorization() }
        if locator.location == nil || locator.location!.timestamp.timeIntervalSinceNow < -300 { locator.requestLocation() }
    }

    private func start(_ query: String, request: MKLocalSearch.Request?, known: MKMapItem? = nil, con scelto: Mezzo? = nil) async {
        stop()
        mezzo = scelto ?? .scelto
        state = .working("Cerco dove sei...")
        guard let here = await locate() else {
            state = .failed("Non riesco a sapere dove sei. Consenti la posizione in Impostazioni > Privacy e sicurezza > Localizzazione > Occhiali.")
            return
        }
        state = .working("Cerco \(query)...")
        let search = request ?? MKLocalSearch.Request()
        if request == nil { search.naturalLanguageQuery = query }
        search.region = MKCoordinateRegion(center: here.coordinate, latitudinalMeters: 40_000, longitudinalMeters: 40_000)
        var result = known
        if result == nil { result = (try? await MKLocalSearch(request: search).start().mapItems).flatMap { Self.scegli($0, per: query, da: here) } }
        guard let found = result else {
            state = .failed("Mappe di Apple non ha trovato niente per \"\(query)\".")
            return
        }
        target = found
        destination = found.name ?? query
        state = .working("Preparo il percorso...")
        guard await plan(from: here) else {
            state = .failed("Mappe di Apple non è riuscita a fare un percorso fin lì.")
            return
        }
        PlaceSearch.remember(query)
        locator.allowsBackgroundLocationUpdates = true
        locator.pausesLocationUpdatesAutomatically = false
        locator.startUpdatingLocation()
        state = .driving
        update(here)
    }

    func stop() {
        locator.stopUpdatingLocation()
        locator.allowsBackgroundLocationUpdates = false
        target = nil
        path = []
        steps = []
        anchor = nil
        roads = []
        roadsFor = nil
        strays = 0
        onFoot = NavMap.OnFoot()
        (percorso, qui) = ([], nil)
        state = .idle
        instruction = ""
        toTurn = ""
        totals = ""
        send(.off)
    }

    // MARK: Route

    private func plan(from here: CLLocation) async -> Bool {
        guard let target else { return false }
        var strada: MKRoute?
        for modo in mezzo.modi where strada == nil {
            let request = MKDirections.Request()
            request.source = MKMapItem(placemark: MKPlacemark(coordinate: here.coordinate))
            request.destination = target
            request.transportType = modo
            strada = try? await MKDirections(request: request).calculate().routes.first
        }
        guard let route = strada else { return false }
        var points = [CLLocationCoordinate2D](repeating: .init(), count: route.polyline.pointCount)
        route.polyline.getCoordinates(&points, range: NSRange(location: 0, length: points.count))
        percorso = points
        path = points.map { NavMap.Place(lat: $0.latitude, lon: $0.longitude) }
        along = [0]
        for (a, b) in zip(path, path.dropFirst()) { along.append(along[along.count - 1] + NavMap.distance(a, b)) }
        // Apple gives each step its length; they add up along the route in order.
        var end = 0.0
        steps = []
        for step in route.steps {
            end += step.distance
            if !step.instructions.isEmpty { steps.append((end: end, words: step.instructions)) }
        }
        travelTime = route.expectedTravelTime
        strays = 0
        return path.count >= 2
    }

    /// The nearest place on the route to `place`: how far along it is, how far off it, and the
    /// compass bearing of the route there.
    private func nearest(_ place: NavMap.Place) -> (along: Double, off: Double, index: Int, bearing: Double) {
        var best = (along: 0.0, off: Double.infinity, index: 0, bearing: 0.0)
        for index in 0..<(path.count - 1) {
            let a = path[index], b = path[index + 1]
            let ab = NavMap.metres(b, from: a), ap = NavMap.metres(place, from: a)
            let squared = ab.east * ab.east + ab.north * ab.north
            let t = squared == 0 ? 0 : max(0, min(1, (ap.east * ab.east + ap.north * ab.north) / squared))
            let off = ((ap.east - t * ab.east) * (ap.east - t * ab.east) + (ap.north - t * ab.north) * (ap.north - t * ab.north)).squareRoot()
            if off < best.off {
                best = (along[index] + t * squared.squareRoot(), off, index, NavMap.bearing(a, b))
            }
        }
        return best
    }

    private func update(_ location: CLLocation) {
        guard state == .driving, path.count >= 2, !rerouting else { return }
        let here = NavMap.Place(lat: location.coordinate.latitude, lon: location.coordinate.longitude)
        let spot = nearest(here)
        // Off the route for a few fixes in a row: plan again from here.
        strays = spot.off > 60 ? strays + 1 : 0
        if strays >= 4 {
            rerouting = true
            Task {
                if await plan(from: location) { update(location) }
                rerouting = false
            }
            return
        }
        let total = along[along.count - 1]
        let remaining = max(0, total - spot.along)
        if remaining < 30 {
            state = .arrived
            instruction = "Sei arrivato"
            locator.stopUpdatingLocation()
        }
        // A step's words are for what to do at its end ("in 670 ft, turn left"), so the next thing to
        // do is the first step that ends ahead of here.
        let ahead = steps.firstIndex { $0.end > spot.along + 5 }
        let next = ahead.map { steps[$0] }
        let after = ahead.flatMap { $0 + 1 < steps.count ? steps[$0 + 1].words : nil } ?? ""
        let turnIn = next.map { $0.end - spot.along } ?? remaining
        let words = state == .arrived ? "Sei arrivato" : (next?.words ?? "Continua verso \(destination)")
        let seconds = total > 0 ? travelTime * remaining / total : 0
        let imperial = Locale.current.measurementSystem != .metric
        let arrival = Date().addingTimeInterval(seconds).formatted(date: .omitted, time: .shortened)
        instruction = words
        toTurn = NavMap.length(turnIn, imperial: imperial)
        totals = "\(NavMap.length(remaining, imperial: imperial)), circa \(max(1, Int((seconds / 60).rounded()))) min"

        // Keep the wearer well inside the map: move its anchor before they near the edge.
        if anchor.map({ NavMap.distance($0, here) > 300 }) ?? true {
            anchor = here
        }
        guard let anchor else { return }
        let heading = location.course >= 0 && location.speed > 1.5 ? location.course : spot.bearing
        (qui, verso) = (location.coordinate, heading)
        if roadsFor != anchor { fetchRoads(for: anchor, heading: heading) }
        // On foot the glasses turn their arrow to the way to go, against the way the head faces:
        // they are told the bearing to walk. In a car they are not, and draw the turn as ever.
        let walking = onFoot.walking(speed: location.speed, time: location.timestamp.timeIntervalSinceReferenceDate) && state == .driving
        let toWalk = walking
            ? NavMap.walkBearing(from: here, path: path, along: along, at: spot.along, routeBearing: spot.bearing) : nil
        // The same fixes check the compass against the way walked (`CompassKeeper`).
        CompassKeeper.shared.moved(location)
        let now = NavFrame(
            text: NavMap.text(toTurn: turnIn, instruction: words, remaining: remaining, seconds: seconds, arrival: arrival,
                              then: after, destination: destination, imperial: imperial, walking: toWalk),
            pose: NavMap.pose(here, heading: heading, anchor: anchor),
            route: NavMap.route(path, from: spot.index, anchor: anchor),
            roads: roadsFor == anchor ? roads : []
        )
        // Once a second is as fast as the glasses need it.
        if now != frame, Date().timeIntervalSince(lastSent) > 0.9 || now.text.isEmpty != frame.text.isEmpty {
            send(now)
        }
    }

    private func fetchRoads(for wanted: NavMap.Place, heading: Double) {
        guard !fetching else { return }
        // The map shows more of what is ahead than behind, and the desktop sends the nearest
        // streets first, so ask about a spot a little way ahead.
        let radians = heading * .pi / 180
        let centre = Strade.centro(NavMap.Place(
            lat: wanted.lat + 200 * cos(radians) / 111_320,
            lon: wanted.lon + 200 * sin(radians) / (111_320 * cos(wanted.lat * .pi / 180))
        ))
        fetching = true
        Task {
            defer { fetching = false }
            // Further than the map reaches, so turning the map never shows an empty corner.
            guard let lines = try? await Strade.intorno(centre, raggio: 700) else {
                streets = false
                return
            }
            streets = true
            guard anchor == wanted else { return }
            roads = lines.compactMap { NavMap.road(kind: $0.tipo, metres: $0.punti, centre: centre, anchor: wanted) }
            roadsFor = wanted
            if let last = locator.location { update(last) }
        }
    }

    private func send(_ next: NavFrame) {
        frame = next
        lastSent = Date()
        GlassesLink.shared.show(next)
    }

    // MARK: Location

    private func locate() async -> CLLocation? {
        if locator.authorizationStatus == .notDetermined { locator.requestWhenInUseAuthorization() }
        // «Sempre»: con il telefono in tasca è l'unico modo in cui iOS lascia partire un viaggio.
        if locator.authorizationStatus == .authorizedWhenInUse { locator.requestAlwaysAuthorization() }
        if let recent = locator.location, recent.timestamp.timeIntervalSinceNow > -20 { return recent }
        return await withCheckedContinuation { continuation in
            waiting = continuation
            locator.requestLocation()
        }
    }

    private func answer(_ location: CLLocation?) {
        waiting?.resume(returning: location)
        waiting = nil
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let last = locations.last else { return }
        Task { @MainActor in
            answer(last)
            update(last)
        }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        Task { @MainActor in answer(nil) }
    }
}
