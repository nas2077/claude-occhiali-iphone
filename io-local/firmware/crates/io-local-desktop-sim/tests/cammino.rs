//! Una persona distratta: gira, preme, tiene premuto a metà, tocca la tempia, chiude gli occhiali, mentre il telefono manda
//! quello che vuole quando vuole. Milioni di passi a caso sull'interfaccia vera, sempre gli stessi per ogni seme.
//!
//! Cosa deve restare vero: niente si rompe; tenere premuto torna alla Home in un colpo solo, e dalla Home spegne; ogni
//! movimento finisce e nessuno salta; dopo un gesto l'immagine cambia; niente testo fuori dalla lente, coperto a metà o
//! sopra altro testo; nessuna pagina vuota.
//!
//! La bacheca è una per tutto il programma: ogni camminata è un processo suo, e vanno tutte insieme.

use io_local_app_dashboard as dashboard;
use io_local_app_sdk::{AppId, AppRegistry, OWN_TOAST_ID};
use io_local_desktop_sim::IoLocalAppSet;
use io_local_icons::Icon;
use io_local_protocol::AppPayload;
use io_local_protocol::hosted::{HostedApp, HostedMessage};
use io_local_protocol::notify::{NotificationDismiss, NotificationToast, NotifyAppKind, NotifyMessage};
use io_local_protocol::reader::{BookMeta, BookTextChunk, Lettura, Modo, ReaderMessage};
use io_local_protocol::system::{Azione, Gesti, HandoffCmd, OrdineMenu, OwnSettings, SystemMessage, WakeMode};
use io_local_shell::{IoLocalShell, PowerState, ShellInput};
use io_local_ui::grande::{self, Cifre};
use io_local_ui::{RectF, RenderBackend, StereoPainter, TextAlign, Tilt25D};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------------------
// Quello che si vede
// ---------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
struct Scritta {
    testo: String,
    x: f32,
    y: f32,
    fine: f32,
    base: f32,
    luce: u32,
}

#[derive(Default, Clone)]
struct Occhio {
    scritte: Vec<Scritta>,
    segni: usize,
    clip: Option<RectF>,
    impronta: u64,
    /// Una scritta a metà sotto un riquadro nero.
    a_meta: Option<String>,
}

impl Occhio {
    fn conta(&mut self, numeri: &[f32]) {
        for n in numeri {
            self.impronta = (self.impronta ^ ((n * 16.0).round() as i64 as u64)).wrapping_mul(0x100_0000_01b3).rotate_left(7);
        }
    }
    fn segno(&mut self, luma: u8, alpha: u8, numeri: &[f32]) {
        if luma as u32 * alpha as u32 > 16 * 255 {
            self.segni += 1;
        }
        self.conta(&[luma as f32, alpha as f32]);
        self.conta(numeri);
    }
    fn scritta(&mut self, testo: &str, x: f32, y: f32, fine: f32, base: f32, luma: u8, alpha: u8) {
        self.conta(&[x, y, base, luma as f32, alpha as f32]);
        testo.bytes().for_each(|b| self.conta(&[b as f32]));
        let luce = luma as u32 * alpha as u32 / 255;
        if luce > 16 && fine > 0.0 && x < 540.0 && base > 0.0 && y < 220.0 && self.clip.is_none_or(|c| base > c.y && y < c.y + c.h) {
            let (y, base) = self.clip.map_or((y, base), |c| (y.max(c.y), base.min(c.y + c.h)));
            self.scritte.push(Scritta { testo: testo.into(), x, y, fine, base, luce });
        }
    }
}

impl RenderBackend for Occhio {
    fn clear(&mut self, _luma: u8) {
        *self = Self { clip: self.clip, ..Self::default() };
    }
    fn set_eye(&mut self, _eye_sign: f32, _parallax_scale: f32) {}
    fn set_depth(&mut self, _depth_px: f32) {}
    fn set_clip(&mut self, clip: Option<RectF>) {
        self.clip = clip;
    }
    fn set_tilt(&mut self, _tilt: Tilt25D) {}
    fn fill_rect(&mut self, r: RectF, _radius: f32, luma: u8, alpha: u8) {
        if luma == 0 && alpha == 255 {
            // Un riquadro nero copre: o tutta la scritta, o niente.
            let mut a_meta = None;
            self.scritte.retain(|s| {
                let (w, h) = (s.fine.min(r.right()) - s.x.max(r.x), s.base.min(r.bottom()) - s.y.max(r.y));
                if w <= 2.0 || h <= 2.0 {
                    return true;
                }
                if w < s.fine.min(540.0) - s.x - 3.0 || h < s.base - s.y - 3.0 {
                    a_meta = Some(s.testo.clone());
                }
                false
            });
            self.a_meta = self.a_meta.take().or(a_meta);
        }
        self.segno(luma, alpha, &[r.x, r.y, r.w, r.h]);
    }
    fn stroke_rect(&mut self, r: RectF, _radius: f32, _w: f32, luma: u8, alpha: u8) {
        self.segno(luma, alpha, &[r.x, r.y, r.w, r.h]);
    }
    fn fill_linear_grad_rect(&mut self, r: RectF, _radius: f32, _p0: (f32, f32), _p1: (f32, f32), l0: u8, l1: u8, a0: u8, a1: u8) {
        self.segno(l0.max(l1), a0.max(a1), &[r.x, r.y, r.w, r.h]);
    }
    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, luma: u8, alpha: u8) {
        self.segno(luma, alpha, &[cx, cy, r]);
    }
    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, _w: f32, luma: u8, alpha: u8) {
        self.segno(luma, alpha, &[cx, cy, r]);
    }
    fn stroke_arc(&mut self, cx: f32, cy: f32, r: f32, start: f32, sweep: f32, _w: f32, luma: u8, alpha: u8) {
        self.segno(luma, alpha, &[cx, cy, r, start * 40.0, sweep * 40.0]);
    }
    fn stroke_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, _w: f32, _round: bool, luma: u8, alpha: u8) {
        self.segno(luma, alpha, &[x0, y0, x1, y1]);
    }
    fn fill_poly(&mut self, pts: &[(f32, f32)], luma: u8, alpha: u8) {
        self.segno(luma, alpha, &[pts[0].0, pts[0].1]);
    }
    fn stroke_polyline(&mut self, pts: &[(f32, f32)], _w: f32, _closed: bool, luma: u8, alpha: u8) {
        self.segno(luma, alpha, &[pts[0].0, pts[0].1]);
    }
    fn draw_icon(&mut self, _icon: Icon, cx: f32, cy: f32, size: f32, _rot: f32, luma: u8, alpha: u8) {
        self.segno(luma, alpha, &[cx, cy, size]);
    }
    fn draw_text(&mut self, text: &str, x: f32, y: f32, px: u8, luma: u8, alpha: u8, align: TextAlign) {
        let w = self.measure_text(text, px).0;
        let x = match align {
            TextAlign::Left => x,
            TextAlign::Center => x - w * 0.5,
            TextAlign::Right => x - w,
        };
        self.scritta(text, x, y - px as f32 * 0.36, x + w, y + px as f32 * 0.36, luma, alpha);
    }
    fn draw_text_sweep(&mut self, text: &str, x: f32, y: f32, px: u8, _p: f32, _f: f32, luma: u8, _dim: u8, alpha: u8, align: TextAlign) {
        self.draw_text(text, x, y, px, luma, alpha, align);
    }
    fn measure_text(&self, text: &str, px: u8) -> (f32, f32) {
        (text.chars().count() as f32 * px as f32 * 0.5, px as f32)
    }
    fn apply_radial_dim(&mut self, _cx: f32, _cy: f32, _r: f32, _f: f32, _a: u8) {}
    fn apply_edge_fade(&mut self, _l: f32, _r: f32, _t: f32, _b: f32) {}
    fn draw_big(&mut self, text: &str, x: f32, base: f32, h: f32, cifre: Cifre, luma: u8, alpha: u8) {
        self.scritta(text, x, base - h, x + grande::larga(text, cifre, h), base, luma, alpha);
    }
}

// ---------------------------------------------------------------------------------------
// Il caso
// ---------------------------------------------------------------------------------------

struct Caso(u64);

impl Caso {
    fn numero(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn fino(&mut self, n: usize) -> usize {
        (self.numero() >> 11) as usize % n
    }
    fn una<T: Copy>(&mut self, tra: &[T]) -> T {
        tra[self.fino(tra.len())]
    }
    fn forse(&mut self, su: usize) -> bool {
        self.fino(su) == 0
    }
}

const PAROLE: [&str; 28] = [
    "la", "riunione", "è", "spostata", "alle", "17:30,", "perché", "Giulia", "arriva", "più", "tardi", "col", "treno", "da", "Bologna.", "Ricordati",
    "di", "portare", "i", "documenti", "firmati", "e", "l'assicurazione", "dell'automobile", "nell'appartamento", "in", "via", "Sant'Ambrogio",
];

/// Una frase vera, lunga al massimo `byte`, che finisce con una parola intera.
fn frase(caso: &mut Caso, byte: usize) -> String {
    let mut out = String::new();
    let quanto = 1 + caso.fino(byte);
    loop {
        let parola = PAROLE[caso.fino(PAROLE.len())];
        if out.len() + parola.len() + 1 > quanto {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(parola);
    }
    if out.is_empty() { "Sì".into() } else { out }
}

fn corta<const N: usize>(testo: &str) -> heapless::String<N> {
    let mut out = heapless::String::new();
    for c in testo.chars() {
        if out.push(c).is_err() {
            break;
        }
    }
    out
}

// ---------------------------------------------------------------------------------------
// La persona
// ---------------------------------------------------------------------------------------

struct Gita {
    shell: IoLocalShell,
    apps: IoLocalAppSet,
    caso: Caso,
    ms: u32,
    occhio: Occhio,
    guai: BTreeMap<String, (u32, String)>,
    /// I gesti a cui non è cambiato niente, per posto: quante volte, su quante.
    sordi: BTreeMap<String, (u32, u32, String)>,
    /// Le scritte tagliate coi puntini, a riposo.
    tagliate: BTreeMap<String, String>,
    ultime: std::collections::VecDeque<String>,
    fotogrammi: u64,
    /// Le schermate fatte da altri, che non seguono le stesse regole.
    fatte: bool,
    seme: u64,
    passo: u64,
    /// Gli ultimi fotogrammi dello stesso posto, senza niente dal telefono in mezzo.
    scia: Vec<Occhio>,
    scia_dove: String,
    dopo_un_clic: bool,
}

impl Gita {
    fn new(seme: u64, fatte: bool) -> Self {
        dashboard::reset();
        let mut apps = IoLocalAppSet::new();
        let mut shell = IoLocalShell::new_active(&mut apps);
        shell.set_now_ms(10_000);
        dashboard::uptime(10_000);
        let sys = shell.system_mut();
        (sys.ble_connected, sys.hour, sys.minute) = (true, 9, 41);
        (sys.month, sys.day, sys.weekday) = (10, 14, 2);
        shell.set_home(AppId::Dashboard, &mut apps);
        Self {
            shell,
            apps,
            caso: Caso(seme.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            ms: 10_000,
            occhio: Occhio::default(),
            guai: BTreeMap::new(),
            sordi: BTreeMap::new(),
            tagliate: BTreeMap::new(),
            ultime: Default::default(),
            fotogrammi: 0,
            fatte,
            seme,
            passo: 0,
            scia: Vec::new(),
            scia_dove: String::new(),
            dopo_un_clic: false,
        }
    }

    fn dove(&self) -> String {
        if self.shell.power_state() != PowerState::Active {
            return format!("{:?}", self.shell.power_state());
        }
        let pannello = if self.shell.quick_panel().is_open() { " col pannello" } else { "" };
        let avviso = if self.shell.assistente().aperto { " con Claude" } else if self.shell.toast().is_visible() { " con un avviso" } else { "" };
        match self.shell.active_app() {
            AppId::Dashboard => {
                let voce = if self.apps.dashboard().view() == dashboard::View::Translate { dashboard::board().text(dashboard::FIELD_VOICE).unwrap_or("") } else { "" };
                format!("Home {:?} {voce}{pannello}{avviso}", self.apps.dashboard().view())
            }
            app => format!("{app:?}{pannello}{avviso}"),
        }
    }

    fn guaio(&mut self, cosa: &str, esempio: String) {
        let dove = self.dove();
        let ultime: Vec<_> = self.ultime.iter().cloned().collect();
        let (seme, passo) = (self.seme, self.passo);
        let uno = self.guai.entry(format!("{cosa} [{dove}]")).or_insert_with(|| (0, format!("{esempio}\n      seme {seme}, passo {passo}; prima: {}", ultime.join(" | "))));
        uno.0 += 1;
    }

    fn nota(&mut self, cosa: impl Into<String>) {
        if self.ultime.len() == 9 {
            self.ultime.pop_front();
        }
        self.ultime.push_back(cosa.into());
    }

    fn input(&mut self, input: ShellInput) {
        self.shell.set_now_ms(self.ms);
        self.shell.handle_input(input, &mut self.apps);
        let _ = self.shell.drain_outbound();
    }

    fn guarda(&mut self) {
        let mut painter = StereoPainter::new(&mut self.occhio);
        self.shell.render(&mut painter, &mut self.apps);
        self.fotogrammi += 1;
    }

    fn tempo(&mut self, ms: u32) {
        self.ms = self.ms.wrapping_add(ms);
        self.shell.set_now_ms(self.ms);
        dashboard::uptime(self.ms);
        while let Some(nome) = dashboard::timer_rings() {
            self.avviso(OWN_TOAST_ID, 10_000, "Timer finito", nome.as_str());
        }
        let vero = ms as f32 / 1000.0;
        let dt = vero.min(0.3);
        if vero > dt {
            self.shell.advance_clock(vero - dt);
        }
        self.shell.tick(dt, &mut self.apps);
        let _ = self.shell.drain_outbound();
    }

    fn fermo(&self) -> bool {
        !self.shell.has_active_animations() && !self.apps.capabilities(self.shell.active_app()).continuous_render
    }

    /// Passano `ms` e si guarda. `solo`: dal fotogramma di prima non è arrivato niente dal telefono.
    fn fotogramma(&mut self, ms: u32, solo: bool) {
        self.tempo(ms);
        self.guarda();
        let dove = self.dove();
        if !solo || ms > 50 || dove != self.scia_dove || self.fatte {
            self.scia.clear();
        }
        self.scia_dove = dove;
        if self.scia.len() == 4 {
            self.scia.remove(0);
        }
        self.scia.push(self.occhio.clone());
        self.salti();
    }

    /// Niente fa un salto: uno spostamento grande in un fotogramma solo, con la scritta ferma prima e ferma dopo. Una corsa
    /// veloce non è un salto, perché anche i fotogrammi vicini si muovono.
    fn salti(&mut self) {
        // Con le animazioni tolte arriva tutto subito, apposta.
        // Sull'ora, passato un impegno quelli accanto prendono il suo posto: è un'altra cosa che si legge lì.
        let ferma = matches!(self.apps.dashboard().view(), dashboard::View::Translate | dashboard::View::Glance) && self.shell.active_app() == AppId::Dashboard;
        if ferma || self.scia.len() < 4 || !self.shell.system().motion_full || matches!(self.shell.active_app(), AppId::Reader | AppId::Hosted) {
            return;
        }
        let dove = |occhio: &Occhio, testo: &str| {
            let mut trovate = occhio.scritte.iter().filter(|s| s.testo == testo);
            // Una riga quasi spenta sta entrando o uscendo dal bordo, e un'altra può dire lo stesso («No»).
            let una = trovate.next().filter(|s| s.luce > 100).map(|s| ((s.y + s.base) * 0.5, s.base - s.y));
            if trovate.next().is_some() { None } else { una }
        };
        let mut salti = Vec::new();
        // Se quasi tutto il resto è cambiato è un'altra pagina, e una parola sola può esserci in tutte e due.
        let (prima, dopo) = (&self.scia[1].scritte, &self.scia[2].scritte);
        let rimaste = prima.iter().filter(|s| dopo.iter().any(|d| d.testo == s.testo)).count();
        if rimaste * 2 <= prima.len() {
            return;
        }
        for s in &self.occhio.scritte {
            // «18h 48m» lo possono dire tre notifiche di fila, girando in fretta.
            if s.testo.len() < 6 || s.testo.ends_with('m') && s.testo.starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            let y: Vec<(f32, f32)> = self.scia.iter().filter_map(|occhio| dove(occhio, &s.testo)).collect();
            // Con un'altra misura è un'altra riga che dice lo stesso, non la stessa che si è spostata.
            if let [(a, _), (b, prima), (c, dopo), (d, _)] = y[..]
                && (prima - dopo).abs() < 0.1 * prima
                && (c - b).abs() > 30.0
                && (b - a).abs() < 4.0
                && (d - c).abs() < 4.0
            {
                salti.push(format!("«{}»: {a:.0} {b:.0} {c:.0} {d:.0}", s.testo));
            }
        }
        if !salti.is_empty() && std::env::var("SCIA").is_ok() {
            for occhio in &self.scia {
                println!("SCIA {:?}", occhio.scritte.iter().map(|s| (s.testo.as_str(), s.y as i32, s.luce)).collect::<Vec<_>>());
            }
        }
        for salto in salti {
            self.guaio("un salto", salto);
        }
    }

    /// Niente gesti e niente telefono: tutto si deve fermare, e quello che resta deve essere in ordine.
    fn riposa(&mut self) {
        for n in 0..170 {
            self.fotogramma(16, true);
            if n > 30 && !self.shell.has_active_animations() && n % 8 == 0 && self.fermo() {
                break;
            }
        }
        // «Apri quando mi fermo», o il menu lasciato lì, possono aver aperto qualcosa proprio adesso.
        for _ in 0..if self.shell.has_active_animations() { 60 } else { 0 } {
            self.fotogramma(16, true);
        }
        // Mentre l'assistente aspetta o pensa il suo segno respira.
        if self.shell.has_active_animations() && !self.shell.assistente().aperto {
            let s = &self.shell;
            let chi = format!("passaggio {} pannello {} avviso {} anello {}", s.transitions().is_active(), s.quick_panel().is_animating(), s.toast().is_animating(), s.charge_ring().is_animating());
            self.guaio("un movimento che non finisce", chi);
        }
        // Dopo un po' la Home torna da sola alla sua ora: se è proprio adesso, si guarda un'altra volta.
        if self.fermo() {
            self.in_ordine();
        }
    }

    fn in_ordine(&mut self) {
        if !self.shell.should_power_display() || self.shell.active_app() == AppId::Hosted && self.apps.hosted.open_session().is_some() {
            return;
        }
        self.guarda();
        // Nei Testi le righe scorrono apposta sotto i bordi: lì conta solo che niente stia sopra altro.
        let testi = self.shell.active_app() == AppId::Reader;
        // Il riquadro di Claude copre un pezzo della pagina, apposta.
        if let Some(testo) = self.occhio.a_meta.clone().filter(|_| !testi) && !self.shell.assistente().aperto && self.shell.assistente().alto <= 0.0 {
            self.guaio("una scritta coperta a metà", format!("«{testo}»"));
        }
        if self.occhio.scritte.is_empty() && self.occhio.segni == 0 {
            self.guaio("una pagina vuota", String::new());
        }
        if self.occhio.scritte.is_empty() && !self.fatte {
            {
                if std::env::var("SCIA").is_ok() {
                    println!("SCIA cose {:?} | coperta {} | spegne {:?}", dashboard::board().todos().iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), self.shell.system().covered_px, self.shell.power_state());
                    println!("SCIA scritte {:?}", self.occhio.scritte);
                }
            }
            self.guaio("una pagina senza parole", format!("{} segni", self.occhio.segni));
        }
        let scritte = self.occhio.scritte.clone();
        for (n, s) in scritte.iter().enumerate() {
            // Una voce che sta uscendo dal rullo si è già spenta: solo una scritta accesa non deve essere tagliata.
            let fuori = !testi && s.luce > 100 && (s.x < -1.0 || s.fine > 541.0 || s.y < -1.0 || s.base > 221.0);
            if fuori {
                self.guaio("una scritta fuori dalla lente", format!("«{}» {:.0},{:.0} {:.0},{:.0} luce {}; {:?}", s.testo, s.x, s.y, s.fine, s.base, s.luce, scritte.iter().map(|s| (s.testo.as_str(), s.y as i32)).collect::<Vec<_>>()));
            }
            if s.testo.ends_with('\u{2026}') || s.testo.ends_with("...") {
                let dove = self.dove();
                self.tagliate.entry(format!("{dove}, alta {:.0}", s.base - s.y)).or_insert_with(|| s.testo.clone());
            }
            for t in &scritte[n + 1..] {
                let (w, h) = (s.fine.min(t.fine) - s.x.max(t.x), s.base.min(t.base) - s.y.max(t.y));
                if w > 2.0 && h > 2.0 {
                    self.guaio("una scritta sopra un'altra", format!("«{}» e «{}» per {w:.0}x{h:.0}", s.testo, t.testo));
                }
            }
        }
    }

    /// Una pressione come la danno gli occhiali: la pagina cede subito, e dopo un quarto di secondo è decisa.
    fn clic(&mut self) {
        self.input(ShellInput::CrownFirstPress);
        for _ in 0..16 {
            self.fotogramma(16, true);
        }
        self.input(ShellInput::CrownPressSettled);
        self.fotogramma(16, true);
    }

    fn due_clic(&mut self) {
        let prima = (self.shell.power_state() == PowerState::Active).then_some(self.shell.active_app());
        self.input(ShellInput::CrownFirstPress);
        for _ in 0..self.caso.fino(18) {
            self.fotogramma(16, true);
        }
        self.input(ShellInput::CrownDoubleClick);
        // Il primo dei due si disfa di colpo, e da lì si riparte.
        self.fotogramma(16, false);
        let solito = self.shell.system().gesti[2] == Azione::Solito;
        if solito && self.shell.system().temple_open && (!self.shell.assistente().aperto || prima.is_some_and(|app| app != self.shell.active_app() && app != AppId::Hosted && self.shell.active_app() != AppId::Nav)) {
            self.guaio("due clic non sono Claude", format!("{prima:?} {:?}", self.shell.active_app()));
        }
    }

    fn tieni(&mut self, ms: u32) {
        for _ in 0..ms / 16 {
            self.input(ShellInput::CrownHoldProgress { holding: true, dt_s: 0.016 });
            let disfa = core::mem::take(&mut self.dopo_un_clic);
            self.fotogramma(16, !disfa);
        }
        self.input(ShellInput::CrownHoldProgress { holding: false, dt_s: 0.0 });
        self.fotogramma(16, true);
    }

    fn a_casa(&self) -> bool {
        self.shell.active_app() == AppId::Dashboard && self.apps.sull_ora(AppId::Dashboard) && !self.shell.quick_panel().is_open()
    }

    /// Il gesto che non deve mai mancare: tenere premuto una volta sola.
    fn tieni_premuto(&mut self) {
        // Con un gesto scelto dalla persona per l'ora, da lì fa quello.
        self.shell.system_mut().gesti[3] = Azione::Solito;
        let (da, acceso, casa) = (self.dove(), self.shell.power_state() == PowerState::Active, self.a_casa());
        self.tieni(1_300);
        self.nota(format!("tieni premuto da {da}"));
        if !self.shell.system().temple_open {
            return;
        }
        let adesso = self.shell.power_state();
        if !acceso {
            // Al buio non c'è niente da cui uscire.
        } else if casa && adesso != PowerState::Off {
            self.guaio("dalla Home non spegne", da);
        } else if !casa && (adesso != PowerState::Active || !self.a_casa()) {
            self.guaio("tenere premuto non torna alla Home", da);
        } else if !casa && self.caso.forse(3) {
            // E da lì, un'altra volta, spegne: da ovunque due gesti bastano.
            self.tieni(1_300);
            if self.shell.power_state() == PowerState::Active {
                self.guaio("due volte tenuto premuto non spengono", da);
            }
        }
    }

    /// Un gesto da fermi: entro due fotogrammi l'immagine è cambiata.
    fn risponde(&mut self, nome: &str, input: ShellInput) {
        self.riposa();
        if self.shell.power_state() != PowerState::Active || !self.fermo() {
            return;
        }
        let (dove, prima) = (self.dove(), self.occhio.impronta);
        let prima_scritte = self.occhio.scritte.clone();
        self.input(input);
        // Gli occhiali fermi dormono anche mezzo secondo: quel tempo può arrivare tutto col primo fotogramma.
        let sonno = self.caso.una(&[16, 16, 120, 300]);
        self.scia.clear();
        self.fotogramma(sonno, true);
        let mut cambiata = self.occhio.impronta != prima;
        self.fotogramma(16, true);
        cambiata |= self.occhio.impronta != prima;
        // Con un gesto cambiato dalla persona può non esserci niente da vedere.
        if self.shell.system().gesti != [Azione::Solito; 5] || !self.shell.system().motion_full || self.fatte {
            return;
        }
        // Dove si gira, ogni scatto si vede: o c'è un'altra voce, o la pagina cede.
        let si_gira = match self.scia_dove.as_str() {
            "Hub" | "Settings" => true,
            dove => ["Home Todos", "Home Notices", "Home Day", "Home Live"].contains(&dove.trim()),
        };
        if !cambiata && si_gira && nome.contains("scatto") && dove == self.scia_dove {
            self.guaio("uno scatto che non si vede", nome.into());
        }
        // Sull'ora girare non fa niente: né un'altra pagina, né un movimento.
        if cambiata && dove.trim() == "Home Glance" && nome.contains("scatto") && !self.minuto_nuovo(sonno) {
            let ora: Vec<_> = self.occhio.scritte.iter().filter(|s| !prima_scritte.contains(s)).map(|s| s.testo.clone()).collect();
            let via: Vec<_> = prima_scritte.iter().filter(|s| !self.occhio.scritte.contains(s)).map(|s| s.testo.clone()).collect();
            if ora != via {
                self.guaio("la Home cambia girando", format!("{nome}: {via:?} -> {ora:?}"));
            }
        }
        let conto = self.sordi.entry(format!("{nome} in {dove}")).or_default();
        conto.1 += 1;
        if !cambiata {
            conto.0 += 1;
            conto.2 = format!("passo {}: {:?}", self.passo, self.occhio.scritte.iter().map(|s| s.testo.as_str()).collect::<Vec<_>>());
        }
    }

    /// Negli ultimi `ms` è scattato il minuto, o un timer: la pagina cambia da sé.
    fn minuto_nuovo(&self, ms: u32) -> bool {
        self.shell.system().second < 1 + (ms / 1000) as u8 + 1 || dashboard::board().timer(self.ms).is_some()
    }

    /// La testa si muove quanto vuole: quello che c'è sulla lente resta dov'è.
    fn testa(&mut self) {
        self.shell.system_mut().speech_level = 0;
        self.riposa();
        let conta = self.shell.power_state() == PowerState::Active && self.fermo() && !self.shell.assistente().aperto && !self.shell.toast().is_visible();
        let (dove, prima) = (self.dove(), self.occhio.clone());
        let (giu, lato, passi) = (self.caso.una(&[-1.0, 1.0]), self.caso.una(&[-0.6, 0.0, 0.0, 0.6]), self.caso.fino(60));
        for n in 0..passi {
            self.input(ShellInput::ImuMotion { yaw_deg: lato * n as f32, pitch_deg: giu * n as f32 * 0.4, roll_deg: 0.0, yaw_rate_dps: lato * 60.0, pitch_rate_dps: giu * 24.0, dt_s: 0.016 });
            self.fotogramma(16, true);
        }
        // Un testo che si legge va avanti da sé, e la traduzione dopo un po' dice che il telefono non risponde.
        let da_se = self.apps.reader.legge() || dove.contains("Translate") || dove.contains("Live");
        if conta && !da_se && !self.fatte && self.dove() == dove && !self.minuto_nuovo(1_000) {
            // Un avviso può andarsene proprio adesso: conta quello che c'era e si è spostato.
            for s in &prima.scritte {
                let stesse = |o: &Occhio| o.scritte.iter().filter(|t| t.testo == s.testo).count();
                let ora = self.occhio.scritte.iter().find(|t| t.testo == s.testo).map(|t| (t.x, t.y));
                if stesse(&prima) == 1 && stesse(&self.occhio) == 1 && ora.is_some_and(|(x, y)| (x - s.x).abs() + (y - s.y).abs() > 0.5) {
                    self.guaio("la testa muove la pagina", format!("{passi} passi: «{}» {:?} {ora:?}", s.testo, (s.x, s.y)));
                    break;
                }
            }
        }
    }

    // -----------------------------------------------------------------------------------
    // Il telefono
    // -----------------------------------------------------------------------------------

    fn avviso(&mut self, id: u32, ttl_ms: u16, chi: &str, parole: &str) {
        let toast = NotificationToast { id, app: NotifyAppKind::Calendar, ttl_ms, sender: corta(chi), preview: corta(parole), icon_16x16: None };
        self.shell.on_notify_message(NotifyMessage::Toast(toast));
    }

    fn lista(&mut self, campo: u8, quante: usize, riga: impl Fn(&mut Caso) -> String) {
        let rev = self.caso.fino(256) as u8;
        if quante == 0 {
            dashboard::update(campo, 0, 0, rev, b"");
        }
        // Ogni tanto arriva solo metà della lista.
        let fino = if self.caso.forse(6) { self.caso.fino(quante + 1) } else { quante };
        for n in 0..fino {
            let riga = riga(&mut self.caso);
            dashboard::update(campo, n as u8, quante as u8, rev, riga.as_bytes());
        }
    }

    fn telefono(&mut self) {
        use dashboard::*;
        self.scia.clear();
        let quale = self.caso.fino(33);
        let davanti = |gita: &Self| (gita.shell.active_app(), gita.apps.dashboard().view(), gita.shell.assistente().aperto);
        let prima = davanti(self);
        self.nota(format!("telefono {quale}"));
        let ora = self.shell.system().hour as u32 * 3600 + self.shell.system().minute as u32 * 60;
        match quale {
            0 | 1 => {
                let quante = self.caso.fino(9);
                self.lista(FIELD_TODO, quante, |caso| format!("{}\x1f{}", frase(caso, 78), caso.una(&["", "Wed", "today", "tmrw", "overdue 2h", "Fri 9:00 AM"])));
            }
            2 => {
                let quante = self.caso.fino(5);
                self.lista(FIELD_MEETING, quante, |caso| format!("Tue 3:00 PM\x1f{}\x1f{}", frase(caso, 60), frase(caso, 200)));
                let azioni = frase(&mut self.caso, 200);
                update(FIELD_MEETING_ACTIONS, 0, quante as u8, 3, azioni.as_bytes());
            }
            3 => update_feed(FIELD_LAST_QUESTION, frase(&mut self.caso, 200).as_bytes()),
            4 | 5 => update_feed(FIELD_LAST_ANSWER, frase(&mut self.caso, 238).as_bytes()),
            6 | 7 => update_feed(FIELD_VOICE, self.caso.una(&["idle", "listening", "thinking", "translating", "idle", "idle"]).as_bytes()),
            8 => {
                let testo = if self.caso.forse(2) { String::new() } else { frase(&mut self.caso, 238) };
                update_feed(self.caso.una(&[FIELD_DRAFT, FIELD_TRANSLATION, FIELD_HEARD, FIELD_STATUS, FIELD_HIGHLIGHT]), testo.as_bytes());
            }
            9 | 10 => {
                let (n, testo) = (self.caso.fino(256), frase(&mut self.caso, 180));
                let genere = self.caso.una(&["h", "h", "c", "t", "r"]);
                update_feed(FIELD_LIVE, format!("{n}\x1f{genere}\x1f{ora}\x1f{testo}").as_bytes());
            }
            11 | 12 => {
                let (chi, cosa) = (frase(&mut self.caso, 40), frase(&mut self.caso, 160));
                notified_now("Messaggi", &chi, &cosa);
            }
            13 | 14 => {
                let (chi, cosa) = (frase(&mut self.caso, 38), frase(&mut self.caso, 126));
                let ttl = self.caso.una(&[800, 2_000, 5_000, 12_000]);
                let id = self.caso.una(&[1, 2, 3, OWN_TOAST_ID]);
                self.avviso(id, ttl, &chi, &cosa);
            }
            15 => {
                let id = self.caso.una(&[1, 2, 3]);
                self.shell.on_notify_message(NotifyMessage::Dismiss(NotificationDismiss { id }));
            }
            16 => {
                let agenda: Vec<String> = (0..self.caso.fino(5)).map(|n| format!("{} {} - {}", 560 + n * 130, 600 + n * 130, frase(&mut self.caso, 50))).collect();
                update_feed(FIELD_AGENDA, agenda.join("\n").as_bytes());
            }
            17 => {
                let tempo = self.caso.una(&["", "18\u{b0}C Sereno", "9\u{b0}C Pioggia forte", "-12\u{b0}C Neve"]);
                update_feed(FIELD_WEATHER, tempo.as_bytes());
                let pioggia = if self.caso.forse(2) { format!("{} 001355420000", ora / 60) } else { String::new() };
                update_feed(FIELD_RAIN, pioggia.as_bytes());
            }
            18 | 19 => {
                let via = if self.caso.forse(3) {
                    String::new()
                } else {
                    let (metri, via) = (self.caso.una(&["12 m", "450 m", "1,2 km", "18 km", "ora"]), frase(&mut self.caso, 40));
                    let svolta = self.caso.una(&["left", "right", "straight", "uturn", "arrive", "roundabout"]);
                    let gradi = self.caso.una(&["", "\x1f90", "\x1f271"]);
                    format!("{metri}\x1f{via}\x1f2,1 km - 8 min - arrivo 10:53\x1f\x1fCasa\x1f{svolta}{gradi}")
                };
                update_feed(FIELD_NAV, via.as_bytes());
                let strada: String = (0..self.caso.fino(30)).map(|n| format!("{:02x}{:02x}", 110 + n * 2, 100 + self.caso.fino(40))).collect();
                update_feed(FIELD_NAV_ROUTE, strada.as_bytes());
                update_feed(FIELD_NAV_POSE, b"8090007f");
                let quante = self.caso.fino(9);
                self.lista(FIELD_NAV_ROAD, quante, |caso| format!("{}{}", caso.fino(4), (0..2 + caso.fino(12)).map(|n| format!("{:02x}{:02x}", 100 + n * 5, 90 + caso.fino(60))).collect::<String>()));
            }
            30 => {
                let (cercato, posti) = (if self.caso.forse(2) { String::new() } else { frase(&mut self.caso, 30) }, self.caso.fino(6));
                let posti: String = (0..posti).map(|_| format!("\x1f{}{}", frase(&mut self.caso, 34), self.caso.una(&["", ", 120 m", ", 14,2 km"]))).collect();
                update_feed(FIELD_NAV_PLACES, format!("{cercato}{posti}").as_bytes());
                update_feed(FIELD_NAV_MEZZO, self.caso.una(&["", "piedi", "bici", "auto"]).as_bytes());
            }
            31 => {
                let quanti = self.caso.fino(7);
                let testi: String = (0..quanti).map(|_| format!("\x1f{}, {}", frase(&mut self.caso, 24), self.caso.una(&["3 min", "42%"]))).collect();
                update_feed(FIELD_TESTI, format!("{}{testi}", self.caso.una(&["auto", "mano", "voce"])).as_bytes());
            }
            32 => {
                let offset = self.caso.fino(400) as u32;
                let book_id = self.caso.fino(3) as u32 + 1;
                self.shell.on_app_payload(&AppPayload::Reader(ReaderMessage::Segui { book_id, offset }), &mut self.apps);
            }
            20 => {
                let timer = if self.caso.forse(3) { String::new() } else { format!("{ora}\x1f{} pasta\x1f{} 10 min", ora + 1 + self.caso.fino(200) as u32, ora + 4000) };
                update_feed(FIELD_TIMERS, timer.as_bytes());
                let pausa = if self.caso.forse(2) { String::new() } else { (ora / 60 + self.caso.fino(40) as u32).to_string() };
                update_feed(FIELD_PAUSE, pausa.as_bytes());
            }
            21 => {
                let collegato = !self.caso.forse(3);
                self.shell.system_mut().ble_connected = collegato;
            }
            22 => {
                let chiesto = OwnSettings {
                    look_around: Some(self.caso.forse(2)),
                    motion_full: Some(!self.caso.forse(5)),
                    hold_to_open: Some(self.caso.forse(4)),
                    cifre: Some(self.caso.fino(3) as u8),
                    verso: Some(self.caso.fino(2) as u8),
                    luce_auto: Some(self.caso.fino(2) as u8),
                    accanto: Some(self.caso.fino(3) as u8),
                    crown_level: Some(self.caso.fino(3) as u8),
                    ..OwnSettings::default()
                };
                self.shell.on_system_message(SystemMessage::OwnSettings(chiesto), &mut self.apps);
            }
            23 => {
                let mut tutto = self.shell.settings_sync();
                tutto.brightness = self.caso.fino(256) as u8;
                tutto.wake_mode = self.caso.una(&[WakeMode::HeadUp, WakeMode::HeadDown, WakeMode::Off]);
                tutto.distance_preset = self.caso.fino(4) as u8;
                self.shell.on_system_message(SystemMessage::SettingsSync(tutto), &mut self.apps);
            }
            24 => {
                let voci: Vec<u8> = (0..self.caso.fino(9)).map(|_| self.caso.fino(13) as u8).collect();
                self.shell.on_system_message(SystemMessage::Menu(Some(OrdineMenu::new(&voci))), &mut self.apps);
            }
            25 => {
                // I gesti tornano spesso quelli di serie: sono quelli di quasi tutti.
                let azioni = [Azione::Solito, Azione::Claude, Azione::App, Azione::Testi, Azione::Pannello, Azione::Spegni, Azione::DaFare, Azione::Ora, Azione::Niente, Azione::Strada];
                let di_serie = !self.caso.forse(4);
                let mut uno = || Some(if di_serie { Azione::Solito } else { azioni[self.caso.fino(azioni.len())] });
                let gesti = Gesti { gira: Some(if di_serie { Azione::Solito } else { Azione::Luce }), clic: uno(), doppio: uno(), lungo: uno(), tempia: uno() };
                self.shell.on_system_message(SystemMessage::Gesti(gesti), &mut self.apps);
            }
            26 => {
                let comando = self.caso.una(&[HandoffCmd::WakeHome, HandoffCmd::PauseByPhoneWake, HandoffCmd::StopProjection, HandoffCmd::StartReader]);
                self.shell.on_system_message(SystemMessage::HandoffCmd(comando), &mut self.apps);
            }
            27 => {
                let apps = (0..self.caso.fino(6)).map(|n| HostedApp { id: n as u16 + 1, icon: n as u8, name: corta(&frase(&mut self.caso, 24)) }).collect();
                self.shell.on_app_payload(&AppPayload::Hosted(HostedMessage::Catalog(apps)), &mut self.apps);
            }
            28 => {
                let id = self.caso.fino(3) as u32 + 1;
                let testo = frase(&mut self.caso, 350);
                let lettura = self.caso.forse(3).then_some(Lettura { parole_min: 120, carattere: self.caso.una(&[16, 19, 23, 40]), modo: self.caso.una(&[Modo::DaSolo, Modo::AMano, Modo::Voce]) });
                let meta = BookMeta { book_id: id, total_bytes: testo.len() as u32, cur_offset: 0, title: corta(&frase(&mut self.caso, 60)), chapter: corta("Capitolo uno"), lettura };
                self.shell.on_app_payload(&AppPayload::Reader(ReaderMessage::Meta(meta)), &mut self.apps);
                self.shell.on_app_payload(&AppPayload::Reader(ReaderMessage::Chunk(BookTextChunk { book_id: id, offset: 0, text: corta(&testo) })), &mut self.apps);
            }
            _ => {
                let sys = self.shell.system_mut();
                sys.battery_left_pct = self.caso.una(&[86, 40, 14, 3]);
                sys.battery_right_pct = sys.battery_left_pct;
                sys.speech_level = self.caso.una(&[0, 0, 90, 255]);
            }
        }
        let _ = self.shell.drain_outbound();
        // Quello che arriva dal telefono non cambia mai pagina da solo. Fanno eccezione un testo o un comando mandati
        // apposta, la voce che chiama Claude, e la strada chiesta a lui.
        if self.shell.power_state() == PowerState::Active && ![13, 14, 26, 28].contains(&quale) && !prima.2 && prima.0 != AppId::Hosted {
            for _ in 0..3 {
                self.fotogramma(16, false);
            }
            if self.shell.power_state() == PowerState::Active && davanti(self) != prima {
                self.guaio("una pagina apparsa da sola", format!("telefono {quale}: {prima:?} {:?}", davanti(self)));
            }
        }
    }

    // -----------------------------------------------------------------------------------
    // Un passo
    // -----------------------------------------------------------------------------------

    fn passo(&mut self) {
        self.passo += 1;
        if self.caso.forse(5) {
            self.telefono();
        }
        let quale = self.caso.fino(100);
        let dt = self.caso.una(&[16, 16, 16, 16, 16, 16, 40, 40, 120, 300, 900]);
        match quale {
            0..=39 => {
                // Una girata: qualche scatto, a distanze irregolari.
                let verso = if self.caso.forse(3) { -1 } else { 1 };
                let quanti = 1 + self.caso.fino(6);
                self.nota(format!("gira {}", verso * quanti as i16));
                for _ in 0..quanti {
                    self.input(ShellInput::CrownRotate(verso));
                    let ogni = self.caso.una(&[16, 16, 40, 40, 120, 300]);
                    self.fotogramma(ogni, true);
                }
            }
            40..=61 => {
                self.nota("clic");
                self.clic();
            }
            62..=65 => {
                self.nota("due clic");
                self.due_clic();
            }
            66..=70 => {
                self.nota("tieni a metà");
                let quanto = 80 + self.caso.fino(720) as u32;
                // A volte subito dopo un clic: i due clic non ci sono, e il primo non deve restare in attesa.
                if self.caso.forse(2) {
                    self.input(ShellInput::CrownFirstPress);
                    for _ in 0..self.caso.fino(20) {
                        self.fotogramma(16, true);
                    }
                    // Il primo dei due si disfa: si torna di colpo a quello che c'era.
                    self.fotogramma(16, false);
                    self.dopo_un_clic = true;
                }
                self.tieni(quanto);
            }
            71..=74 => {
                self.nota("tempia");
                self.input(ShellInput::TempleTap);
                self.fotogramma(16, true);
            }
            75 => {
                self.nota("chiusi e riaperti");
                self.input(ShellInput::TempleFolded(true));
                self.fotogramma(300, true);
                self.input(ShellInput::CrownFirstPress);
                self.input(ShellInput::TempleFolded(false));
            }
            76 => {
                self.nota("scossa");
                self.input(ShellInput::ShakeSleep);
            }
            77..=78 => {
                self.nota("occhiata");
                self.input(ShellInput::WakeGesture);
            }
            79..=84 => {
                self.nota("testa");
                self.testa();
            }
            85..=88 => self.tieni_premuto(),
            89..=90 => {
                self.nota("cammina");
                for n in 0..180 {
                    let bob = 40.0 * (n as f32 * 0.2).sin();
                    self.input(ShellInput::ImuMotion { yaw_deg: 0.0, pitch_deg: bob * 0.05, roll_deg: 0.0, yaw_rate_dps: 0.0, pitch_rate_dps: bob, dt_s: 0.016 });
                    self.fotogramma(16, true);
                }
            }
            91..=94 => {
                self.nota("riposo");
                self.riposa();
            }
            95..=98 => {
                let (nome, input) = self.caso.una(&[("uno scatto avanti", ShellInput::CrownRotate(1)), ("uno scatto indietro", ShellInput::CrownRotate(-1)), ("un clic", ShellInput::CrownShortPress), ("un tocco", ShellInput::TempleTap)]);
                self.nota(nome);
                self.risponde(nome, input);
            }
            _ => {
                self.nota("aspetta");
                let quanto = self.caso.una(&[2_000u32, 9_000, 70_000]);
                for _ in 0..quanto / 500 {
                    self.fotogramma(500, true);
                }
            }
        }
        self.fotogramma(dt, true);
    }

    fn racconta(&self) {
        println!("seme {}: {} passi, {} fotogrammi", self.seme, self.passo, self.fotogrammi);
        for (cosa, (quante, esempio)) in &self.guai {
            println!("  GUAIO {cosa}: {quante} volte. {esempio}");
        }
        for (cosa, (niente, volte, esempio)) in &self.sordi {
            if *niente > 0 {
                println!("  sordo {cosa}: {niente} su {volte}, {esempio}");
            }
        }
        for (dove, testo) in &self.tagliate {
            println!("  tagliata {dove}: {testo}");
        }
    }
}

const CAMMINATE: u64 = 8;

/// Una camminata: la fa partire la prova qui sotto, ognuna in un processo suo. A mano:
/// `CAMMINO=3 cargo test -p io-local-desktop-sim --test cammino una_camminata -- --nocapture`.
#[test]
fn una_camminata() {
    let Some(seme) = std::env::var("CAMMINO").ok().and_then(|s| s.parse::<u64>().ok()) else {
        return;
    };
    let passi = std::env::var("PASSI").ok().and_then(|s| s.parse().ok()).unwrap_or(40_000);
    // Le ultime due con una schermata fatta da altri come Home.
    let fatte = seme % CAMMINATE >= CAMMINATE - 2;
    let mut gita = Gita::new(seme, fatte);
    let golden = include_str!("../../../../../creator/test/golden.json");
    let schermate: Vec<Vec<u8>> = golden
        .lines()
        .filter(|line| line.contains("\"hex\""))
        .map(|line| {
            let hex = line.split('"').nth(3).unwrap();
            (0..hex.len()).step_by(2).map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap()).collect()
        })
        .collect();
    for n in 0..passi {
        if fatte && n % 500 == 0 {
            let quale = gita.caso.fino(schermate.len());
            dashboard::made::choose(Some(&schermate[quale])).unwrap();
        }
        gita.passo();
        if gita.guai.values().map(|guaio| guaio.0).sum::<u32>() > 5_000 {
            break;
        }
    }
    gita.racconta();
    assert!(gita.guai.is_empty(), "{} guai diversi", gita.guai.len());
}

#[test]
fn camminando_a_caso_non_si_rompe_niente() {
    if std::env::var("CAMMINO").is_ok() {
        return;
    }
    let io = std::env::current_exe().unwrap();
    let figli: Vec<_> = (0..CAMMINATE)
        .map(|seme| {
            std::process::Command::new(&io)
                .args(["--exact", "una_camminata", "--nocapture"])
                .env("CAMMINO", seme.to_string())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let mut rotte = 0;
    for figlio in figli {
        let fine = figlio.wait_with_output().unwrap();
        println!("{}", String::from_utf8_lossy(&fine.stdout));
        if !fine.status.success() {
            println!("{}", String::from_utf8_lossy(&fine.stderr));
            rotte += 1;
        }
    }
    assert_eq!(rotte, 0, "camminate con dei guai");
}
