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
    /// Chi aspetta una posizione: ognuno riceve la sua risposta una volta sola.
    @ObservationIgnored private var waiting: [Int: CheckedContinuation<CLLocation?, Never>] = [:]
    @ObservationIgnored private var asks = 0
    /// Cambia a ogni partenza e a ogni «ferma»: chi stava ancora cercando per un viaggio vecchio se ne accorge e smette.
    @ObservationIgnored private var trip = 0
    @ObservationIgnored private var target: MKMapItem?
    @ObservationIgnored private var path: [NavMap.Place] = []
    /// The same route, for knowing where on it one is (`Rotta`).
    @ObservationIgnored private var rotta = Rotta([])
    /// When a position good enough to use last came.
    @ObservationIgnored private var goodAt = Date.distantPast
    /// For each step with something to say: where on the route it ends, and its words.
    @ObservationIgnored private var steps: [(end: Double, words: String)] = []
    @ObservationIgnored private var travelTime = 0.0
    @ObservationIgnored private var anchor: NavMap.Place?
    @ObservationIgnored private var roads: [String] = []
    @ObservationIgnored private var roadsFor: NavMap.Place?
    @ObservationIgnored private var fetching = false
    @ObservationIgnored private var roadsWait = Attesa(prima: 5, massima: 120)
    @ObservationIgnored private var strays = 0
    @ObservationIgnored private var rerouting = false
    @ObservationIgnored private var rerouteWait = Attesa(prima: 5, massima: 120)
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

    // MARK: Il Navigatore sulla lente

    /// Dove si mandano i posti: il ponte con gli occhiali.
    @ObservationIgnored var ponte: ((GlassesBridge.Event) -> Void)?
    /// Quelli mostrati adesso: gli occhiali scelgono per numero.
    @ObservationIgnored private var mostrati: [(cerca: String, trovato: MKMapItem?)] = []
    @ObservationIgnored private var trovatiAlle = Date.distantPast
    /// La pagina è aperta: gli occhiali lo ridicono ogni quaranta secondi.
    @ObservationIgnored private var apertaFino = Date.distantPast
    @ObservationIgnored private var guardia: Task<Void, Never>?
    private var aperta: Bool { apertaFino > Date() }

    /// Quello che si è scelto sulla lente (`DashboardActionKind::Mappa` nel firmware).
    func chiesto(_ azione: GlassesWire.Action) async {
        switch azione.arg {
        case 0: chiudi()
        case 1:
            apertaFino = Date().addingTimeInterval(90)
            // Mentre si sceglie fra quelli trovati i numeri non devono cambiare.
            if Date().timeIntervalSince(trovatiAlle) > 60 { mandaPosti() }
            libera()
        case 2:
            let tutti = Mezzo.allCases, adesso = tutti.firstIndex(of: running ? mezzo : .scelto) ?? 0
            mezzo = tutti[(adesso + 1) % tutti.count]
            UserDefaults.standard.set(mezzo.rawValue, forKey: Mezzo.key)
            mandaPosti()
            if state == .driving, let dove = locator.location { reroute(from: dove, subito: true) }
        case 3:
            guard mostrati.indices.contains(azione.index) else { return mandaPosti() }
            let posto = mostrati[azione.index]
            trovatiAlle = .distantPast
            await start(posto.cerca, request: nil, known: posto.trovato)
            if case .failed(let perche) = state { ponte?(.note(perche)) }
            mandaPosti()
        case 4: stop()
        default: break
        }
    }

    /// Casa, gli appuntamenti con un indirizzo e gli ultimi posti.
    func mandaPosti() {
        var posti: [(nome: String, cerca: String)] = []
        let casa = (UserDefaults.standard.string(forKey: Self.casaKey) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        if !casa.isEmpty { posti.append(("Casa", casa)) }
        let noti = PlaceSearch()
        noti.refresh()
        posti += noti.upcoming.prefix(2).map { ($0.title, $0.query) } + noti.recent.map { (Posti.corto($0), $0) }
        var visti = Set<String>()
        posti = posti.filter { !$0.nome.isEmpty && visti.insert($0.cerca.lowercased()).inserted }
        mostrati = posti.prefix(Posti.quanti).map { ($0.cerca, nil) }
        ponte?(.posti(Posti.riga(cercato: "", posti.map { ($0.nome, nil) }), mezzo: (running ? mezzo : .scelto).rawValue))
    }

    /// Detto a voce nel Navigatore: i più vicini che ci somigliano.
    func cerca(_ detto: String) async throws -> String {
        let cercato = Posti.cercato(detto)
        if ["casa", "casa mia"].contains(cercato.lowercased()), let casa = UserDefaults.standard.string(forKey: Self.casaKey), !casa.isEmpty {
            (mostrati, trovatiAlle) = ([(casa, nil)], Date())
            return Posti.riga(cercato: cercato, [("Casa", nil)])
        }
        guard let qui = await locate() else { throw RNLink.Failure("Non riesco a sapere dove sei.") }
        let domanda = MKLocalSearch.Request()
        domanda.naturalLanguageQuery = cercato
        domanda.region = MKCoordinateRegion(center: qui.coordinate, latitudinalMeters: 20_000, longitudinalMeters: 20_000)
        var trovati: [MKMapItem] = []
        do { trovati = try await MKLocalSearch(request: domanda).start().mapItems } catch {
            guard (error as? MKError)?.code == .placemarkNotFound else { throw RNLink.Failure("Mappe non risponde.") }
        }
        let vicini = trovati.map { uno in
            (uno, CLLocation(latitude: uno.placemark.coordinate.latitude, longitude: uno.placemark.coordinate.longitude).distance(from: qui))
        }.sorted { $0.1 < $1.1 }.prefix(Posti.quanti)
        mostrati = vicini.map { ($0.0.name ?? cercato, $0.0) }
        trovatiAlle = Date()
        return Posti.riga(cercato: cercato, vicini.map { ($0.0.name ?? cercato, $0.1) })
    }

    func scollegato() {
        ponte = nil
        chiudi()
    }

    private func chiudi() {
        apertaFino = .distantPast
        trovatiAlle = .distantPast
        guardia?.cancel()
        guardia = nil
        guard !running, frame.text.isEmpty, state == .idle || isFailed else { return }
        locator.stopUpdatingLocation()
        locator.allowsBackgroundLocationUpdates = false
        (anchor, roads, roadsFor) = (nil, [], nil)
        frame = .off
    }

    private var isFailed: Bool { if case .failed = state { true } else { false } }

    /// Senza una strada si vede dove si è, finché la pagina è aperta. Il permesso non si chiede da qui.
    private func libera() {
        guard aperta, !running, state == .idle || isFailed, [.authorizedAlways, .authorizedWhenInUse].contains(locator.authorizationStatus) else { return }
        if locator.authorizationStatus == .authorizedAlways { locator.allowsBackgroundLocationUpdates = true }
        locator.startUpdatingLocation()
        if let dove = locator.location { vaga(dove) }
        guard guardia == nil else { return }
        guardia = Task { [weak self] in
            while !Task.isCancelled, self?.aperta == true { try? await Task.sleep(for: .seconds(5)) }
            guard !Task.isCancelled, let self else { return }
            self.guardia = nil
            self.chiudi()
        }
    }

    /// La mappa di dove si è, con le vie intorno.
    private func vaga(_ location: CLLocation) {
        guard aperta, !running, state == .idle || isFailed, location.horizontalAccuracy >= 0, location.horizontalAccuracy < 200 else { return }
        let here = NavMap.Place(lat: location.coordinate.latitude, lon: location.coordinate.longitude)
        if anchor.map({ NavMap.distance($0, here) > 300 }) ?? true { anchor = here }
        guard let anchor else { return }
        if location.course >= 0, location.speed > 1 { verso = (location.course / 5).rounded() * 5 }
        if roadsFor != anchor { fetchRoads(for: anchor, heading: verso) }
        guard roadsFor == anchor else { return }
        let now = NavFrame(pose: NavMap.pose(here, heading: verso, anchor: anchor), roads: roads)
        if now != frame, Date().timeIntervalSince(lastSent) > 1.9 { send(now) }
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
            if meta.isEmpty { return "Scrivi l'indirizzo di casa nell'app, in Navigatore." }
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
            stop()
            let mine = trip
            state = .working("Apro il link condiviso...")
            var request = URLRequest(url: follow)
            request.httpMethod = "HEAD"
            let landed = try? await URLSession.shared.data(for: request).1.url
            guard mine == trip else { return }
            if let landed, let found = SharedPlace.read(url: landed, text: nil), found.follow == nil {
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
        let mine = trip
        mezzo = scelto ?? .scelto
        guardia?.cancel()
        guardia = nil
        state = .working("Cerco dove sei...")
        let dove = await locate()
        // Fermato, o ripartito per un altro posto: di questo viaggio non si tocca più niente.
        guard mine == trip else { return }
        guard let here = dove else {
            state = .failed("Non riesco a sapere dove sei. Consenti la posizione in Impostazioni > Privacy e sicurezza > Localizzazione > Occhiali.")
            return
        }
        state = .working("Cerco \(query)...")
        let search = request ?? MKLocalSearch.Request()
        if request == nil { search.naturalLanguageQuery = query }
        search.region = MKCoordinateRegion(center: here.coordinate, latitudinalMeters: 40_000, longitudinalMeters: 40_000)
        var result = known
        if result == nil { result = (try? await MKLocalSearch(request: search).start().mapItems).flatMap { Self.scegli($0, per: query, da: here) } }
        guard mine == trip else { return }
        guard let found = result else {
            state = .failed("Mappe di Apple non ha trovato niente per \"\(query)\".")
            return
        }
        target = found
        destination = found.name ?? query
        state = .working("Preparo il percorso...")
        let route = await plan(from: here, to: found)
        guard mine == trip else { return }
        guard let route, take(route) else {
            state = .failed("Mappe di Apple non è riuscita a fare un percorso fin lì.")
            return
        }
        PlaceSearch.remember(query)
        locator.allowsBackgroundLocationUpdates = true
        locator.pausesLocationUpdatesAutomatically = false
        locator.startUpdatingLocation()
        state = .driving
        // La prima si disegna comunque, anche se è vecchia o poco precisa.
        goodAt = Date()
        update(here)
    }

    func stop() {
        trip += 1
        answer(nil)
        locator.stopUpdatingLocation()
        locator.allowsBackgroundLocationUpdates = false
        target = nil
        path = []
        rotta = Rotta([])
        steps = []
        anchor = nil
        roads = []
        roadsFor = nil
        (strays, rerouting) = (0, false)
        rerouteWait.riuscito()
        onFoot = NavMap.OnFoot()
        (percorso, qui) = ([], nil)
        state = .idle
        instruction = ""
        toTurn = ""
        totals = ""
        send(.off)
        libera()
    }

    // MARK: Route

    /// Asks for a route. Nothing is changed here: by the time it comes, the drive may be over.
    private func plan(from here: CLLocation, to target: MKMapItem) async -> MKRoute? {
        var strada: MKRoute?
        for modo in mezzo.modi where strada == nil {
            let request = MKDirections.Request()
            request.source = MKMapItem(placemark: MKPlacemark(coordinate: here.coordinate))
            request.destination = target
            request.transportType = modo
            strada = try? await MKDirections(request: request).calculate().routes.first
        }
        return strada
    }

    private func take(_ route: MKRoute) -> Bool {
        guard route.polyline.pointCount >= 2 else { return false }
        var points = [CLLocationCoordinate2D](repeating: .init(), count: route.polyline.pointCount)
        route.polyline.getCoordinates(&points, range: NSRange(location: 0, length: points.count))
        percorso = points
        path = points.map { NavMap.Place(lat: $0.latitude, lon: $0.longitude) }
        rotta = Rotta(points.map { Rotta.Punto(lat: $0.latitude, lon: $0.longitude) })
        // Apple gives each step its length; they add up along the route in order.
        var end = 0.0
        steps = []
        for step in route.steps {
            end += step.distance
            if !step.instructions.isEmpty { steps.append((end: end, words: step.instructions)) }
        }
        travelTime = route.expectedTravelTime
        strays = 0
        return true
    }

    private func update(_ location: CLLocation) {
        guard state == .driving, path.count >= 2 else { return }
        let here = NavMap.Place(lat: location.coordinate.latitude, lon: location.coordinate.longitude)
        let punto = Rotta.Punto(lat: here.lat, lon: here.lon), precisione = location.horizontalAccuracy
        let spot = rotta.segui(punto, alle: location.timestamp.timeIntervalSinceReferenceDate, precisione: precisione)
        // Off the route for a few fixes in a row: plan again from here. The old route stays on the glasses meanwhile.
        strays = Rotta.fuoriStrada(spot, precisione: precisione) ? strays + 1 : 0
        if strays >= 4 { reroute(from: location) }
        let total = rotta.totale
        let remaining = max(0, total - spot.lungo)
        if rotta.arrivato(spot, punto, precisione: precisione) {
            state = .arrived
            instruction = "Sei arrivato"
            locator.stopUpdatingLocation()
        }
        // A step's words are for what to do at its end ("in 670 ft, turn left"), so the next thing to
        // do is the first step that ends ahead of here.
        let ahead = steps.firstIndex { $0.end > spot.lungo + 5 }
        let next = ahead.map { steps[$0] }
        let after = ahead.flatMap { $0 + 1 < steps.count ? steps[$0 + 1].words : nil } ?? ""
        let turnIn = next.map { $0.end - spot.lungo } ?? remaining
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
        let heading = location.course >= 0 && location.speed > 1.5 ? location.course : spot.direzione
        (qui, verso) = (location.coordinate, heading)
        if roadsFor != anchor { fetchRoads(for: anchor, heading: heading) }
        // On foot the glasses turn their arrow to the way to go, against the way the head faces:
        // they are told the bearing to walk. In a car they are not, and draw the turn as ever.
        let walking = onFoot.walking(speed: location.speed, time: location.timestamp.timeIntervalSinceReferenceDate) && state == .driving
        let toWalk = walking
            ? NavMap.walkBearing(from: here, path: path, along: rotta.lungo, at: spot.lungo, routeBearing: spot.direzione) : nil
        // The same fixes check the compass against the way walked (`CompassKeeper`).
        CompassKeeper.shared.moved(location)
        let now = NavFrame(
            text: NavMap.text(toTurn: turnIn, instruction: words, remaining: remaining, seconds: seconds, arrival: arrival,
                              then: after, destination: destination, imperial: imperial, walking: toWalk),
            pose: NavMap.pose(here, heading: heading, anchor: anchor),
            route: NavMap.route(path, from: spot.indice, anchor: anchor),
            roads: roadsFor == anchor ? roads : []
        )
        // Once a second is as fast as the glasses need it.
        if now != frame, Date().timeIntervalSince(lastSent) > 0.9 || now.text.isEmpty != frame.text.isEmpty {
            send(now)
        }
    }

    /// A new route from here, one request at a time, further and further apart while none comes.
    private func reroute(from location: CLLocation, subito: Bool = false) {
        guard !rerouting, subito || rerouteWait.pronta(), let target else { return }
        rerouting = true
        let mine = trip
        Task {
            let route = await plan(from: location, to: target)
            guard mine == trip else { return }
            rerouting = false
            guard state == .driving else { return }
            guard let route, take(route) else { return rerouteWait.fallito() }
            rerouteWait.riuscito(riposo: 10)
            update(locator.location ?? location)
        }
    }

    private func fetchRoads(for wanted: NavMap.Place, heading: Double) {
        guard !fetching, roadsWait.pronta() else { return }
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
                roadsWait.fallito()
                return
            }
            streets = true
            roadsWait.riuscito()
            guard anchor == wanted else { return }
            roads = lines.compactMap { NavMap.road(kind: $0.tipo, metres: $0.punti, centre: centre, anchor: wanted) }
            roadsFor = wanted
            if let last = locator.location { running ? update(last) : vaga(last) }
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
        asks += 1
        let mine = asks
        // iOS a volte non risponde, per esempio finché non si è dato il permesso.
        let limit = Task { [weak self] in
            try? await Task.sleep(for: .seconds(30))
            if !Task.isCancelled { self?.answer(nil, only: mine) }
        }
        defer { limit.cancel() }
        return await withCheckedContinuation { continuation in
            waiting[mine] = continuation
            locator.requestLocation()
        }
    }

    /// Answers whoever waits for a position, or only one of them. Each is taken out first, so none is answered twice.
    private func answer(_ location: CLLocation?, only one: Int? = nil) {
        let these = one.map { [$0] } ?? Array(waiting.keys)
        for id in these { waiting.removeValue(forKey: id)?.resume(returning: location) }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let last = locations.last else { return }
        Task { @MainActor in
            answer(last)
            // Vecchia o troppo imprecisa: meglio aspettare la prossima che spostare la freccia a caso.
            guard Rotta.buona(precisione: last.horizontalAccuracy, vecchia: -last.timestamp.timeIntervalSinceNow, daUltima: Date().timeIntervalSince(goodAt)) else { return }
            goodAt = Date()
            running ? update(last) : vaga(last)
        }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        Task { @MainActor in answer(nil) }
    }
}
