import CoreLocation
import Foundation
import Observation

/// Lens's side of the glasses' compass, once it has been set up.
///
/// - It keeps a copy of the calibration (in this phone's settings), takes a newer one from the
///   glasses whenever they report one, and sends its copy back to glasses that have lost theirs.
/// - It tells the glasses how far magnetic north is from true north here (the declination, as
///   the phone itself works it out; no outside service), so their headings count from true north.
/// - It checks the compass against the way the wearer walks (`WalkCheck`), and sends one small
///   correction if twenty walks agree.
///
/// Where the phone is never leaves this file: only the declination goes to the glasses, and
/// only sums of angles go to the journal.
@MainActor
@Observable
final class CompassKeeper: NSObject, CLLocationManagerDelegate {
    static let shared = CompassKeeper()

    private static let keptKey = "compassKept"
    private static let errorKey = "compassError"
    private static let walkKey = "compassWalk"
    private static let trimKey = "compassTrim"
    private static let declinationKey = "compassDeclination"
    private static let declinationAtKey = "compassDeclinationAt"
    /// Set while a calibration put in by the restore link has not reached the glasses yet.
    private static let forceKey = "compassRestorePending"

    /// The calibration Lens holds a copy of.
    private(set) var kept: CompassKept?
    /// The set-up's own error (the worst of its four directions), degrees.
    private(set) var error: Double?
    private(set) var walk = WalkCheck()
    /// The correction Lens has sent; `nil` if it has none of its own.
    private(set) var trim: Double?
    /// How the glasses last said the compass stands.
    private(set) var seen: CompassSetup.State?
    /// Until when the walking check has been asked for from Maintenance.
    private(set) var checkingUntil: Date?
    private(set) var problem: String?

    @ObservationIgnored private var declination: Double?
    @ObservationIgnored private let locator = CLLocationManager()
    @ObservationIgnored private var headingStop: Task<Void, Never>?
    @ObservationIgnored private var asking = false
    @ObservationIgnored private var lastAsked = Date.distantPast
    @ObservationIgnored private var syncing = false

    override private init() {
        super.init()
        let defaults = UserDefaults.standard
        kept = defaults.data(forKey: Self.keptKey).flatMap { try? JSONDecoder().decode(CompassKept.self, from: $0) }
        walk = defaults.data(forKey: Self.walkKey).flatMap { try? JSONDecoder().decode(WalkCheck.self, from: $0) } ?? WalkCheck()
        error = defaults.object(forKey: Self.errorKey) as? Double
        trim = defaults.object(forKey: Self.trimKey) as? Double
        declination = defaults.object(forKey: Self.declinationKey) as? Double
        locator.delegate = self
        locator.desiredAccuracy = kCLLocationAccuracyBest
        locator.activityType = .fitness
    }

    private func save() {
        let defaults = UserDefaults.standard
        defaults.set(kept.flatMap { try? JSONEncoder().encode($0) }, forKey: Self.keptKey)
        defaults.set(try? JSONEncoder().encode(walk), forKey: Self.walkKey)
        defaults.set(error, forKey: Self.errorKey)
        defaults.set(trim, forKey: Self.trimKey)
    }

    var setUp: Bool { seen?.kept?.forward != nil || (seen == nil && kept?.forward != nil) }

    /// "Compass: set up · error about 7°", for Maintenance.
    var statusWords: String {
        guard setUp else { return seen == nil && !GlassesLink.shared.connected ? "Bussola: si saprà quando gli occhiali si collegano" : "Bussola: non regolata" }
        var words = "Bussola: regolata"
        if let error { words += String(format: " · errore circa %.0f°", max(1, error.rounded(.up))) }
        if let heading = seen?.heading { words += " · direzione \(heading)°" + (seen?.trueNorth == true ? " vero" : " magnetico") }
        return words
    }

    var walkWords: String {
        var words = walk.words
        if walk.done {
            if let trim, abs(trim) >= 0.05 {
                words += String(format: ". Corretto di %.0f°.", abs(trim).rounded())
            } else if walk.correction == nil, let spread = walk.spread, spread > WalkCheck.agree {
                words += ". Le camminate non concordavano, quindi non ho corretto niente."
            } else {
                words += ". Nessuna correzione necessaria."
            }
        } else if walk.walks > 0 {
            words += ", ancora \(WalkCheck.wanted - walk.walks)."
        }
        return words
    }

    // MARK: Keeping in step

    /// Each time the glasses connect: a moment later, see how their compass stands.
    func glassesConnected() {
        Task {
            try? await Task.sleep(for: .seconds(3))
            await sync()
        }
    }

    /// Ask the glasses how the compass stands and put right whatever differs: keep a
    /// calibration of theirs that Lens does not hold, send Lens's back to glasses that have
    /// none, and send the declination and the trim if theirs differ.
    func sync() async {
        guard !syncing, GlassesLink.shared.connected else { return }
        syncing = true
        defer { syncing = false }
        refreshDeclination()
        do {
            var state = try await GlassesLink.shared.compassSend("{}")
            let force = UserDefaults.standard.bool(forKey: Self.forceKey)
            let plan = CompassSync.plan(state, held: .init(kept: kept, declination: declination, trim: trim, force: force))
            if let theirs = plan.keep {
                kept = theirs
                LinkJournal.note("compass: Lens now holds the glasses' calibration")
            }
            if let theirs = plan.trim, trim == nil, abs(theirs) >= 0.05 { trim = theirs }
            // The set-up's own error, while the glasses still have its marks to say it from.
            if state.allDirections, let map = state.map, map.believed { error = map.worst }
            if let send = plan.send {
                state = try await GlassesLink.shared.compassSend(send)
                if plan.restoring {
                    LinkJournal.note(state.kept?.forward != nil
                        ? "compass: Lens's copy of the set-up was sent to the glasses and taken"
                        : "compass: Lens's copy of the set-up was sent to the glasses and not taken")
                }
            }
            // The copy from the link has arrived (or was there already): from now on the
            // glasses' own is the newer truth again.
            if force, let kept, state.kept.map({ $0.same(as: kept) }) ?? false {
                UserDefaults.standard.set(false, forKey: Self.forceKey)
            }
            seen = state
            problem = nil
            save()
        } catch {
            problem = error.localizedDescription
        }
    }

    /// A calibration from a `lens://compass-restore` link: kept, and sent to the glasses at
    /// once if they are connected, else the next time they are, in place of whatever they hold.
    func restore(_ calibration: CompassKept, error: Double? = nil) {
        kept = calibration
        if let error { self.error = error }
        UserDefaults.standard.set(true, forKey: Self.forceKey)
        save()
        LinkJournal.note("compass: a calibration was put into Lens from a link")
        Task { await sync() }
    }

    /// Before the set-up is done again: Lens forgets its copy, the walks and the correction,
    /// and tells the glasses to forget the directions, so that nothing old is sent back.
    func forget() async throws {
        kept = nil
        error = nil
        UserDefaults.standard.set(false, forKey: Self.forceKey)
        walk = WalkCheck()
        trim = 0
        save()
        seen = try await GlassesLink.shared.compassSend("{\"mark\":\(CompassSetup.Step.clear.rawValue),\"trim\":0}")
    }

    /// The set-up has just given a result on the glasses: take it, and start the walks afresh.
    func setUpDone() async {
        walk = WalkCheck()
        trim = 0
        save()
        await sync()
    }

    // MARK: True north

    /// The declination is asked of the phone's own compass at most once a day: its true
    /// heading minus its magnetic heading, which is the same wherever the phone points.
    private func refreshDeclination() {
        let status = locator.authorizationStatus
        guard status == .authorizedWhenInUse || status == .authorizedAlways, CLLocationManager.headingAvailable() else { return }
        let last = UserDefaults.standard.double(forKey: Self.declinationAtKey)
        guard declination == nil || Date().timeIntervalSince1970 - last > 86_400, headingStop == nil else { return }
        // A true heading needs the phone to know roughly where it is.
        if locator.location == nil { locator.requestLocation() }
        locator.startUpdatingHeading()
        headingStop = Task { [weak self] in
            try? await Task.sleep(for: .seconds(20))
            self?.locator.stopUpdatingHeading()
            self?.headingStop = nil
        }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didUpdateHeading heading: CLHeading) {
        guard heading.trueHeading >= 0, heading.headingAccuracy >= 0 else { return }
        let found = WalkCheck.wrap(heading.trueHeading - heading.magneticHeading)
        Task { @MainActor in
            locator.stopUpdatingHeading()
            headingStop?.cancel()
            headingStop = nil
            UserDefaults.standard.set(Date().timeIntervalSince1970, forKey: Self.declinationAtKey)
            let changed = declination.map { abs($0 - found) > 1 } ?? true
            guard changed else { return }
            declination = found
            UserDefaults.standard.set(found, forKey: Self.declinationKey)
            await sync()
        }
    }

    nonisolated func locationManagerShouldDisplayHeadingCalibration(_ manager: CLLocationManager) -> Bool { false }

    // MARK: The walking check

    /// Whether the check still wants walks: set up, not yet twenty, the glasses here.
    private var wantsWalks: Bool { !walk.done && kept?.forward != nil && GlassesLink.shared.connected }

    /// From Maintenance: watch the phone's course for a quarter of an hour of walking.
    func checkWhileWalking() {
        if locator.authorizationStatus == .notDetermined { locator.requestWhenInUseAuthorization() }
        checkingUntil = Date().addingTimeInterval(900)
        locator.allowsBackgroundLocationUpdates = true
        locator.pausesLocationUpdatesAutomatically = false
        locator.startUpdatingLocation()
    }

    func stopChecking() {
        guard checkingUntil != nil else { return }
        checkingUntil = nil
        locator.stopUpdatingLocation()
        locator.allowsBackgroundLocationUpdates = false
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let last = locations.last else { return }
        Task { @MainActor in
            guard let until = checkingUntil else { return }
            if Date() > until || walk.done { stopChecking() } else { moved(last) }
        }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {}

    /// A fix from the phone, from here or from a route under way (`Navigator`). While it looks
    /// like walking, the glasses are asked for their heading, once a second at most, and the
    /// pair goes to the check. Nothing is asked of the glasses otherwise.
    func moved(_ location: CLLocation) {
        guard wantsWalks, !asking, WalkCheck.speeds.contains(location.speed), location.course >= 0,
              Date().timeIntervalSince(lastAsked) >= 0.9 else { return }
        asking = true
        lastAsked = Date()
        let sample = (time: location.timestamp.timeIntervalSinceReferenceDate, speed: location.speed,
                      course: location.course, accuracy: location.courseAccuracy)
        Task {
            defer { asking = false }
            guard let state = try? await GlassesLink.shared.compassSend("{\"live\":1}") else { return }
            seen = state
            // Only a heading from true north can be set against the phone's course.
            guard let heading = state.heading, state.trueNorth else { return }
            let walked = walk.feed(.init(time: sample.time, speed: sample.speed, course: sample.course,
                                         courseAccuracy: sample.accuracy, heading: Double(heading)))
            guard walked != nil else { return }
            save()
            guard walk.done else { return }
            LinkJournal.note("compass, checked while walking: \(walk.summary)")
            if let correction = walk.correction {
                let next = max(-WalkCheck.trimAtMost, min(WalkCheck.trimAtMost, (trim ?? state.trim) + correction))
                trim = next
                save()
                LinkJournal.note(String(format: "compass: the walks agree; the heading is corrected by %.1f degrees", next))
                await sync()
            }
            stopChecking()
        }
    }
}
