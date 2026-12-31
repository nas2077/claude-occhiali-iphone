import SwiftUI
import UIKit

// Misura i movimenti di iOS mentre iOS li fa: apre pagine, fogli e interruttori veri e legge le molle che il sistema
// mette sui livelli (solo proprietà pubbliche di Core Animation), più la posizione vista a ogni fotogramma.

@main final class Avvio: UIResponder, UIApplicationDelegate {
    func application(_ app: UIApplication, configurationForConnecting una: UISceneSession, options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let c = UISceneConfiguration(name: nil, sessionRole: una.role); c.delegateClass = Misura.self; return c
    }
}

@MainActor final class Misura: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    private var righe: [[String: Any]] = []
    private var viste = Set<String>()
    private var orologio: CADisplayLink?
    private var prova = ""
    private var inizio = 0.0
    private weak var seguita: UIView?
    private var strada: [[Double]] = []

    func scene(_ scena: UIScene, willConnectTo una: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scena = scena as? UIWindowScene else { return }
        let w = UIWindow(windowScene: scena)
        w.rootViewController = UIViewController()
        w.makeKeyAndVisible()
        window = w
        Task { @MainActor in await tutto() }
    }

    /// Si salva dopo ogni prova; i numeri senza fine non stanno in un JSON.
    private func salva(_ fine: Bool = false) {
        func pulita(_ v: Any) -> Any {
            if let d = v as? Double { return d.isFinite ? d : -1.0 }
            if let g = v as? CGFloat { return g.isFinite ? Double(g) : -1.0 }
            return v
        }
        let dove = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        let tutte = righe.map { $0.mapValues(pulita) }
        if let dati = try? JSONSerialization.data(withJSONObject: tutte, options: [.prettyPrinted, .sortedKeys]) { try? dati.write(to: dove.appendingPathComponent("misure.json")) }
        if fine { try? Data().write(to: dove.appendingPathComponent("fine")) }
    }

    @objc private func passo(_ link: CADisplayLink) {
        guard let window else { return }
        for w in window.windowScene?.windows ?? [window] { guarda(w.layer) }
        if let v = seguita, let p = v.layer.presentation() {
            let q = v.superview?.layer.presentation()?.convert(p.frame, to: window.layer.presentation() ?? window.layer) ?? p.frame
            strada.append([((CACurrentMediaTime() - inizio) * 10000).rounded() / 10, q.minX, q.minY, q.width, q.height, Double(p.opacity)].map { ($0 * 100).rounded() / 100 })
        }
    }

    private func guarda(_ l: CALayer) {
        for k in l.animationKeys() ?? [] {
            guard let a = l.animation(forKey: k) else { continue }
            leggi(a, k)
        }
        for s in l.sublayers ?? [] { guarda(s) }
    }

    private func leggi(_ a: CAAnimation, _ chiave: String) {
        if let g = a as? CAAnimationGroup { for x in g.animations ?? [] { leggi(x, chiave) }; return }
        var r: [String: Any] = ["prova": prova, "tipo": String(describing: type(of: a)), "durata": a.duration]
        if let p = a as? CAPropertyAnimation { r["proprieta"] = p.keyPath ?? "" }
        if let m = a as? CASpringAnimation {
            r["massa"] = m.mass; r["rigidita"] = m.stiffness; r["freno"] = m.damping; r["velocita"] = m.initialVelocity; r["assesta"] = m.settlingDuration
            let w = (m.stiffness / m.mass).squareRoot()
            r["risposta"] = 2 * Double.pi / w; r["smorza"] = m.damping / (2 * (m.stiffness * m.mass).squareRoot())
        } else if let c = a.timingFunction {
            var p: [Float] = [0, 0]; var tutti: [Float] = []
            for i in 1...2 { c.getControlPoint(at: i, values: &p); tutti += p }
            r["curva"] = tutti.map { Double($0) }
        }
        let firma = "\(r.filter { $0.key != "velocita" }.sorted { $0.key < $1.key })"
        if viste.insert(firma).inserted { righe.append(r) }
    }

    private func misura(_ nome: String, segui: UIView? = nil, per secondi: Double = 1.4, _ fai: () -> Void) async {
        (prova, seguita, strada) = (nome, segui, [])
        inizio = CACurrentMediaTime()
        fai()
        try? await Task.sleep(for: .seconds(secondi))
        if !strada.isEmpty { righe.append(["prova": nome, "strada": strada.map { $0.map { $0.isFinite ? $0 : -1 } }]) }
        salva()
    }

    private func pagina(_ c: UIColor, _ t: String) -> UIViewController {
        let v = UIViewController(); v.view.backgroundColor = c; v.title = t; return v
    }

    private func tutto() async {
        let link = CADisplayLink(target: self, selector: #selector(passo)); link.preferredFrameRateRange = .init(minimum: 60, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common); orologio = link
        try? await Task.sleep(for: .seconds(2))

        let nav = UINavigationController(rootViewController: pagina(.systemBackground, "Uno"))
        window?.rootViewController = nav
        try? await Task.sleep(for: .seconds(1))
        let due = pagina(.systemGray6, "Due")
        await misura("pagina avanti", segui: due.view) { nav.pushViewController(due, animated: true) }
        await misura("pagina indietro", segui: due.view) { nav.popViewController(animated: true) }

        let tessera = UIView(frame: CGRect(x: 40, y: 400, width: 78, height: 78)); tessera.backgroundColor = .systemGray3; tessera.layer.cornerRadius = 24
        nav.topViewController?.view.addSubview(tessera)
        let zoom = pagina(.systemGray5, "Zoom")
        zoom.preferredTransition = .zoom { _ in tessera }
        await misura("zoom apre", segui: zoom.view, per: 2) { nav.pushViewController(zoom, animated: true) }
        await misura("zoom chiude", segui: zoom.view, per: 2) { nav.popViewController(animated: true) }

        let foglio = pagina(.systemGray6, "Foglio"); foglio.sheetPresentationController?.detents = [.medium(), .large()]
        await misura("foglio apre", segui: foglio.view) { nav.present(foglio, animated: true) }
        await misura("foglio cresce", segui: foglio.view) { foglio.sheetPresentationController?.animateChanges { foglio.sheetPresentationController?.selectedDetentIdentifier = .large } }
        await misura("foglio chiude", segui: foglio.view) { nav.dismiss(animated: true) }

        let avviso = UIAlertController(title: "Prova", message: "Prova", preferredStyle: .alert); avviso.addAction(.init(title: "OK", style: .default))
        await misura("avviso apre", segui: avviso.view) { nav.present(avviso, animated: true) }
        await misura("avviso chiude", segui: avviso.view) { nav.dismiss(animated: true) }

        let leva = UISwitch(frame: CGRect(x: 200, y: 300, width: 60, height: 32)); nav.topViewController?.view.addSubview(leva)
        await misura("interruttore") { leva.setOn(true, animated: true) }
        let scelte = UISegmentedControl(items: ["Uno", "Due", "Tre"]); scelte.frame = CGRect(x: 20, y: 200, width: 300, height: 36); scelte.selectedSegmentIndex = 0
        nav.topViewController?.view.addSubview(scelte)
        try? await Task.sleep(for: .seconds(0.5))
        await misura("linguette") { scelte.selectedSegmentIndex = 2 }

        let campo = UITextField(frame: CGRect(x: 20, y: 240, width: 200, height: 40)); nav.topViewController?.view.addSubview(campo)
        await misura("tastiera apre") { campo.becomeFirstResponder() }
        await misura("tastiera chiude") { campo.resignFirstResponder() }

        let scorri = UIScrollView(frame: CGRect(x: 0, y: 500, width: 390, height: 200)); scorri.contentSize = CGSize(width: 390, height: 2000)
        let dentro = UIView(frame: CGRect(x: 0, y: 0, width: 50, height: 50)); scorri.addSubview(dentro); nav.topViewController?.view.addSubview(scorri)
        await misura("scorri fino a", segui: dentro) { scorri.setContentOffset(CGPoint(x: 0, y: 600), animated: true) }

        let schede = UITabBarController(); schede.viewControllers = [("Uno", "house"), ("Due", "star"), ("Tre", "gear")].map { n, s in let v = pagina(.systemBackground, n); v.tabBarItem = .init(title: n, image: UIImage(systemName: s), tag: 0); return v }
        window?.rootViewController = schede
        try? await Task.sleep(for: .seconds(1))
        await misura("schede") { schede.selectedIndex = 1 }

        // Le molle di SwiftUI coi nomi che gli dà Apple.
        for (n, m) in [("smooth", Spring.smooth), ("snappy", .snappy), ("bouncy", .bouncy), ("default", Spring())] {
            righe.append(["prova": "SwiftUI \(n)", "durata": m.duration, "rimbalzo": m.bounce, "massa": m.mass, "rigidita": m.stiffness, "freno": m.damping, "risposta": m.response, "smorza": m.dampingRatio, "assesta": m.settlingDuration])
        }
        for (n, d, b) in [("interactiveSpring", 0.15, 0.14), ("spring()", 0.5, 0.0)] { righe.append(["prova": "SwiftUI \(n)", "durata": d, "rimbalzo": b]) }

        salva(true)
    }
}
