import Foundation
import JavaScriptCore

/// Un'app per gli occhiali scritta da Claude: la richiesta, la prova sul telefono e il file `.rpk`.
/// Gira poi come tutte le altre, chiusa in `HostedSandbox`: niente rete, niente microfono, niente contatti.
struct AppFatta: Codable, Equatable, Sendable {
    var nome: String
    var codice: String

    static let regole = """
        Scrivi una piccola app per occhiali con uno schermo di 540 per 220 punti, un colore solo, e una rotella. Testi in italiano, brevi. È JavaScript semplice, con l'oggetto globale iolocal:
        - iolocal.draw((c) => ...) ridisegna tutto. Comandi: c.text(testo, x, y, {size: 16|19|22, align: 'left'|'center'|'right', tone}) con y al centro della riga; c.number(testo, x, y, {height: 16..120, align, tone}) solo cifre : . - con y in alto, ogni cifra è larga 0,85 volte height e i due punti 0,4 volte; c.line(x0,y0,x1,y1,{width:2..6,tone}); c.rect(x,y,w,h,{radius,width,tone}); c.circle(cx,cy,r,{width,tone}); c.arc(cx,cy,r,inizio,ampiezza,{width,tone}) in gradi orari da destra; c.dot(cx,cy,r,{tone}) r 1..12; c.brackets(x,y,w,h,{tone}). tone: 'trace','quiet','text','peak'.
        - iolocal.on('turn', (passi) => ...) rotella, passi negativi verso l'alto; iolocal.on('press', () => ...) clic; iolocal.on('resume', () => ...).
        - iolocal.measure(testo, size), iolocal.wrap(testo, larghezza, {size, lines}).
        - iolocal.storage.get(chiave) e set(chiave, valore), con promesse. setTimeout e setInterval da 100 ms in su.
        Limiti: 96 comandi e 2048 byte a schermata, 160 byte a testo, 10 schermate al secondo. Niente rete, document, window, import, eval. Tieni 14 punti dai bordi, un'informazione grande al centro, niente scritte che si toccano o attraversano cerchi e linee: fai i conti delle larghezze. La riga di aiuto sta in basso con size 19 e tone 'quiet'. Disegna subito all'avvio. Doppio clic e pressione lunga non ti arrivano.
        Rispondi solo con JSON: {"nome": "massimo 14 lettere", "codice": "tutto il programma"}.
        """

    /// Quello che ha scritto Claude, se è il JSON chiesto.
    init?(_ risposta: String) {
        guard let da = risposta.firstIndex(of: "{"), let a = risposta.lastIndex(of: "}"), da < a,
              let letta = try? JSONDecoder().decode(AppFatta.self, from: Data(risposta[da...a].utf8)), !letta.codice.isEmpty else { return nil }
        nome = String(letta.nome.trimmingCharacters(in: .whitespacesAndNewlines).prefix(14))
        if nome.isEmpty { nome = "App" }
        codice = letta.codice
    }

    init(nome: String, codice: String) { (self.nome, self.codice) = (nome, codice) }

    /// Chiede a Claude, prova quello che torna e, se si rompe, glielo ridà con l'errore. `chiedi` prende il testo e le regole.
    static func scrivi(_ idea: String, da vecchia: AppFatta? = nil, chiedi: @Sendable (String, String) async throws -> String) async throws -> AppFatta {
        var testo = vecchia.map { "Questa è l'app di adesso, «\($0.nome)»:\n\($0.codice)\n\nCambiala così: \(idea)" } ?? "L'app che voglio: \(idea)"
        var errore = ""
        for _ in 0..<3 {
            let risposta = try await chiedi(testo, regole)
            if let app = AppFatta(risposta) {
                guard let guaio = app.prova() else { return app }
                errore = guaio
                testo = "L'app che voglio: \(idea)\n\nHai scritto questo:\n\(app.codice)\n\nProvandolo esce questo errore: \(guaio)\nCorreggilo e ridammi il JSON intero."
            } else {
                errore = "la risposta non era un'app"
            }
        }
        throw AIError(kind: .garbled, message: "Non è venuta: \(errore). Prova a dirla in un altro modo.")
    }

    /// La fa partire qui, preme e gira la rotella. Nil se va tutto bene, altrimenti l'errore da ridare a Claude.
    func prova() -> String? {
        guard let js = JSContext() else { return nil }
        var guaio: String?
        js.exceptionHandler = { _, errore in if guaio == nil { guaio = errore?.toString() ?? "errore" } }
        js.evaluateScript(Self.finta)
        js.evaluateScript(codice)
        if guaio == nil { js.evaluateScript("__prova()") }
        if let guaio { return String(guaio.prefix(300)) }
        return js.evaluateScript("__schermate")?.toInt32() ?? 0 > 0 ? nil : "non ha disegnato niente all'avvio"
    }

    /// Un `iolocal` finto coi limiti di quello vero.
    private static let finta = """
        var __schermate=0,__ev={},__tempi=[];
        var iolocal=(function(){var nomi=['text','number','line','rect','circle','arc','dot','icon','bitmap','clip','unclip','brackets'];
        function byte(t){return unescape(encodeURIComponent(String(t))).length}
        return {version:1,width:540,height:220,app:{id:'x',name:'x',version:'1'},
        measure:function(t,z){return String(t).length*(z||19)*0.52},wrap:function(t,l,o){var z=(o&&o.size)||19,n=(o&&o.lines)||9,r=[],q='';String(t).split(/\\s+/).forEach(function(p){var s=q?q+' '+p:p;if(s.length*z*0.52>l&&q){r.push(q);q=p}else q=s});if(q)r.push(q);return r.slice(0,n)},
        draw:function(f){var c=[],p={};nomi.forEach(function(m){p[m]=function(){c.push([m].concat([].slice.call(arguments)))}});f(p);if(c.length>96)throw Error('troppi comandi in una schermata: '+c.length+' su 96');if(byte(JSON.stringify(c))>6000)throw Error('schermata troppo pesante');
        c.forEach(function(x){if(x[0]==='text'&&byte(x[1])>160)throw Error('testo oltre 160 byte');var fine=x[0]==='text'||x[0]==='number'?4:x.length;for(var i=x[0]==='text'||x[0]==='number'?2:1;i<Math.min(fine,x.length);i++)if(typeof x[i]==='number'&&!isFinite(x[i]))throw Error('numero non valido in '+x[0])});__schermate++},
        on:function(e,f){(__ev[e]=__ev[e]||[]).push(f)},close:function(){},storage:{get:function(){return Promise.resolve(null)},set:function(){return Promise.resolve()},remove:function(){return Promise.resolve()},clear:function(){return Promise.resolve()},keys:function(){return Promise.resolve([])}},
        calendar:{next:function(){return Promise.resolve([])}},settings:{get:function(){return null},all:function(){return {}},missing:[]}}})();
        function setTimeout(f){__tempi.push(f);return __tempi.length}function setInterval(f){__tempi.push(f);return __tempi.length}function clearTimeout(){}function clearInterval(){}function requestAnimationFrame(f){return setTimeout(f)}var console={log:function(){},warn:function(){},error:function(){}};
        function __manda(e,v){(__ev[e]||[]).forEach(function(f){f(v)})}
        function __prova(){__manda('turn',1);__manda('press');__tempi.splice(0,8).forEach(function(f){f()});__manda('turn',-2);__manda('press');__manda('resume')}
        """

    // MARK: Il file

    /// `local.anas.` e il nome senza accenti: rifatta, prende il posto di quella di prima.
    var pacchetto: String {
        let pulito = nome.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: Locale(identifier: "it_IT")).lowercased().filter { $0.isASCII && ($0.isLetter || $0.isNumber) }
        return "local.anas." + (pulito.isEmpty ? "app" : pulito)
    }

    /// Lo stesso file `.rpk` che si può salvare e dare ad altri: uno ZIP con `manifest.json` e `main.js`.
    func rpk() -> Data {
        let manifesto: [String: Any] = ["package": pacchetto, "version": "1.0.0", "name": nome, "iolocalIcon": "apps", "permissions": [String](), "networkHosts": [String]()]
        let scritto = (try? JSONSerialization.data(withJSONObject: manifesto, options: [.sortedKeys])) ?? Data()
        return Self.zip([("main.js", Data(codice.utf8)), ("manifest.json", scritto)])
    }

    /// Uno ZIP senza compressione.
    static func zip(_ file: [(String, Data)]) -> Data {
        var tutto = Data(), indice = Data()
        func due(_ n: Int) -> Data { Data([UInt8(n & 255), UInt8(n >> 8 & 255)]) }
        func quattro(_ n: UInt32) -> Data { Data([UInt8(n & 255), UInt8(n >> 8 & 255), UInt8(n >> 16 & 255), UInt8(n >> 24)]) }
        for (nome, dati) in file {
            let titolo = Data(nome.utf8), dove = UInt32(tutto.count)
            let comune = due(20) + due(0x0800) + due(0) + due(0) + due(0x21) + quattro(crc(dati)) + quattro(UInt32(dati.count)) + quattro(UInt32(dati.count)) + due(titolo.count) + due(0)
            tutto += Data([0x50, 0x4B, 3, 4]) + comune + titolo + dati
            indice += Data([0x50, 0x4B, 1, 2]) + due(20) + comune + due(0) + due(0) + due(0) + quattro(0) + quattro(dove) + titolo
        }
        let inizio = UInt32(tutto.count)
        return tutto + indice + Data([0x50, 0x4B, 5, 6]) + due(0) + due(0) + due(file.count) + due(file.count) + quattro(UInt32(indice.count)) + quattro(inizio) + due(0)
    }

    static func crc(_ dati: Data) -> UInt32 {
        ~dati.reduce(~UInt32(0)) { somma, byte in
            var c = somma ^ UInt32(byte)
            for _ in 0..<8 { c = c >> 1 ^ (0xEDB8_8320 & (0 &- (c & 1))) }
            return c
        }
    }
}
