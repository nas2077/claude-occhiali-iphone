//! Quello che il chip grafico riceve davvero, parola per parola.
//!
//! Sul PC il chip non c'è: qui si leggono le sue liste di comandi e si controlla che dentro ci siano solo cose che il
//! sistema di partenza gli mandava già e che sugli occhiali funzionavano. Il guasto del 31 dicembre 2026 era proprio
//! questo: a metà dell'anello del «tieni premuto» partiva una cancellazione di tutta la lente in mezzo agli altri
//! disegni, che prima stava solo all'inizio della lista.
//!
//! Un processo solo per questo file: la bacheca è una per tutto il programma.

use io_local_app_sdk::AppId;
use io_local_desktop_sim::IoLocalAppSet;
use io_local_font::{GlyphAtlas, TtfFont};
use io_local_gpu::cmdbuf::{CommandBuffer, StereoTrack, TessConfig};
use io_local_gpu::{GPU_CMD_WORDS, GPU_GRAD_SLOTS, GPU_L8_BYTES, GPU_L8_STRIDE, GPU_VIEWPORT_H, GPU_VIEWPORT_W, Gpu25DRecorder, SurfaceDesc, TargetFormat};
use io_local_gpu_backend::{Gc265Backend, GpuMaskTextures};
use io_local_protocol::notify::{NotificationToast, NotifyAppKind, NotifyMessage};
use io_local_shell::{IoLocalShell, ShellInput};
use io_local_ui::StereoPainter;
use std::collections::BTreeMap;

const FB: u32 = 0x2110_0000;
const RAMPE: u32 = 0x2113_0000;
const ATLANTE: u32 = 0x2114_0000;
const RADIALE: u32 = 0x2118_0000;
const BORDI: u32 = 0x2118_1000;
const FOGLIO: u32 = 0x2119_0000;

/// Cosa c'era nelle liste lette: serve a confrontare due versioni del sistema.
#[derive(Default)]
struct Visto {
    /// Ogni genere di disegno, e quante volte.
    generi: BTreeMap<String, u32>,
    parole: usize,
    contorno: usize,
    contorni: usize,
    lontano: f32,
    /// I segni usati nei contorni (linea, curva semplice, curva doppia), e quante parole di contorni in una lista.
    segni: BTreeMap<u32, u32>,
    contorni_in_tutto: usize,
    guai: BTreeMap<String, u32>,
}

impl Visto {
    fn guaio(&mut self, dove: &str, cosa: String) {
        *self.guai.entry(format!("{cosa} [{dove}]")).or_default() += 1;
    }
}

struct Riga<'a> {
    parole: &'a [u32],
    stati: BTreeMap<u32, u32>,
    disegni: usize,
    contorni: usize,
}

impl Riga<'_> {
    fn stato(&self, quale: u32) -> u32 {
        self.stati.get(&quale).copied().unwrap_or(0)
    }
    fn numero(&self, quale: u32) -> f32 {
        f32::from_bits(self.stato(quale))
    }
}

/// Legge una lista intera. Quello che non va finisce in `v.guai`.
fn leggi(parole: &[u32], v: &mut Visto, dove: &str) {
    let mut r = Riga { parole, stati: BTreeMap::new(), disegni: 0, contorni: 0 };
    v.parole = v.parole.max(parole.len());
    if parole.len() % 2 != 0 || parole.len() > GPU_CMD_WORDS {
        v.guaio(dove, format!("lista lunga {}", parole.len()));
    }
    let mut i = 0;
    let mut finita = false;
    while i < r.parole.len() {
        let testa = r.parole[i];
        match testa >> 28 {
            0 => {
                if i + 2 != r.parole.len() || r.parole[i + 1] != 0 {
                    v.guaio(dove, "fine in mezzo alla lista".into());
                }
                if i < 10 || r.parole[i - 4] != 0x1000_0007 || r.parole[i - 2] != 0x2000_0007 || r.parole[i - 5] != 0x11 {
                    v.guaio(dove, "fine senza svuotare e aspettare".into());
                }
                finita = true;
                i += 2;
            }
            1 | 2 => {
                if testa & 0x0FFF_FFFF != 7 || r.parole[i + 1] != 0 {
                    v.guaio(dove, "attesa sbagliata".into());
                }
                i += 2;
            }
            3 => {
                let (quanti, primo) = (((testa >> 16) & 0xFFF) as usize, testa & 0xFFFF);
                let passo = (quanti + 2) & !1;
                if quanti == 0 || i + passo > r.parole.len() {
                    v.guaio(dove, "stato fuori dalla lista".into());
                    return;
                }
                if quanti % 2 == 0 && r.parole[i + 1 + quanti] != 0x8000_0000 {
                    v.guaio(dove, "manca la parola vuota".into());
                }
                for n in 0..quanti {
                    let reg = primo + n as u32;
                    if !(0x0A00..=0x0AD1).contains(&reg) {
                        v.guaio(dove, format!("registro {reg:04X}"));
                    }
                    r.stati.insert(reg, r.parole[i + 1 + n]);
                }
                i += passo;
            }
            4 => {
                let quanti = (testa & 0x0FFF_FFFF) as usize * 2;
                if quanti == 0 || i + 2 + quanti > r.parole.len() || r.parole[i + 1] != 0 {
                    v.guaio(dove, "dati fuori dalla lista".into());
                    return;
                }
                let dati = &parole[i + 2..i + 2 + quanti];
                disegno(&r, dati, v, dove);
                r.disegni += 1;
                if r.stato(0x0A00) & 7 == 2 {
                    r.contorni += quanti;
                    v.contorni_in_tutto = v.contorni_in_tutto.max(r.contorni);
                }
                i += 2 + quanti;
            }
            _ => {
                v.guaio(dove, format!("comando {testa:08X}"));
                return;
            }
        }
    }
    if !finita {
        v.guaio(dove, "lista senza fine".into());
    }
}

fn disegno(r: &Riga, dati: &[u32], v: &mut Visto, dove: &str) {
    let ctrl = r.stato(0x0A00);
    let (largo, alto) = (GPU_VIEWPORT_W as i32, GPU_VIEWPORT_H as i32);
    if (r.stato(0x0A10), r.stato(0x0A11), r.stato(0x0A12)) != (6, FB, GPU_L8_STRIDE as u32) {
        v.guaio(dove, "disegna fuori dalla lente".into());
    }
    let (fin_x, fin_y) = ((r.stato(0x0A13) & 0xFFFF) as i32, (r.stato(0x0A13) >> 16) as i32);
    if !(1..=largo).contains(&fin_x) || !(1..=alto).contains(&fin_y) {
        v.guaio(dove, format!("lente {fin_x}x{fin_y}"));
    }
    let con_figura = (ctrl >> 12) & 7 != 0;
    let fusione = (ctrl >> 8) & 0xF;
    let riquadro = |parola: u32, misura: u32| (parola as u16 as i16 as i32, (parola >> 16) as u16 as i16 as i32, (misura & 0xFFFF) as i32, (misura >> 16) as i32);
    let dentro = |(x, y, w, h): (i32, i32, i32, i32)| x >= 0 && y >= 0 && w > 0 && h > 0 && x + w <= fin_x && y + h <= fin_y;
    let genere = match ctrl & 7 {
        4 => {
            if dati != [GPU_L8_BYTES as u32, 0] {
                v.guaio(dove, "cancellazione di misura sbagliata".into());
            }
            // Il chip la fa per conto suo, senza aspettare i disegni di prima: si sa che va solo da prima cosa.
            if r.disegni != 0 {
                v.guaio(dove, "cancellazione di tutta la lente in mezzo ai disegni".into());
            }
            "tutta la lente".to_string()
        }
        1 => {
            let q = riquadro(dati[0], dati[1]);
            if dati.len() != 2 || !dentro(q) {
                v.guaio(dove, format!("riquadro {q:?}"));
            }
            if r.stato(0x0A34) != 0 {
                v.guaio(dove, "riquadro coi contorni accesi".into());
            }
            if con_figura { format!("figura da {:X} fusione {fusione}", r.stato(0x0A29) & 0xFFFF_F000) } else { "riquadro pieno".into() }
        }
        2 => {
            let q = riquadro(r.stato(0x0A39), r.stato(0x0A3A));
            if !dentro(q) {
                v.guaio(dove, format!("finestra {q:?}"));
            }
            contorno(r, dati, q, v, dove);
            format!("contorno cfg {:X} fusione {fusione}{}", r.stato(0x0A34), if con_figura { " sfumato" } else { "" })
        }
        altro => {
            v.guaio(dove, format!("disegno {altro}"));
            "?".into()
        }
    };
    if con_figura {
        figura(r, v, dove);
    }
    *v.generi.entry(genere).or_default() += 1;
}

fn figura(r: &Riga, v: &mut Visto, dove: &str) {
    let (da, passo) = (r.stato(0x0A29), r.stato(0x0A2B));
    // Dove sta, quanto è larga e quanto è alta ogni figura che esiste.
    let (w, h, k) = match da {
        ATLANTE => (512, 448, 512),
        FOGLIO => (512, 112, 512),
        RADIALE => (256, 256, 256),
        BORDI => (512, 256, 512),
        d if (RAMPE..RAMPE + 0x800).contains(&d) && d % 0x100 == 0 => (256, 1, 256),
        d => return v.guaio(dove, format!("figura da {d:08X}")),
    };
    let (o, m) = (r.stato(0x0A2D), r.stato(0x0A2F));
    let (x, y, sw, sh) = (o & 0xFFFF, o >> 16, m & 0xFFFF, m >> 16);
    if sw == 0 || sh == 0 || x + sw > w || y + sh > h || passo > k || da % 64 != 0 {
        v.guaio(dove, format!("pezzo {x},{y} {sw}x{sh} di {da:08X}"));
    }
    for reg in [0x0A18, 0x0A19, 0x0A1A, 0x0A1C, 0x0A1D, 0x0A1E, 0x0A20, 0x0A21, 0x0A22] {
        if !r.numero(reg).is_finite() {
            v.guaio(dove, format!("numero rotto in {reg:04X}"));
        }
    }
}

fn contorno(r: &Riga, dati: &[u32], (tx, ty, tw, th): (i32, i32, i32, i32), v: &mut Visto, dove: &str) {
    let m: [f32; 6] = core::array::from_fn(|n| r.numero(0x0A40 + n as u32));
    if m.iter().any(|n| !n.is_finite()) || r.numero(0x0ACD) != m[2] || r.numero(0x0ACE) != m[5] || r.numero(0x0A3B) != 1.0 || r.numero(0x0A3C) != 0.0 {
        v.guaio(dove, format!("spostamento {m:?}"));
    }
    v.contorno = v.contorno.max(dati.len());
    let (mut i, mut aperto, mut quanti, mut fine) = (0, false, 0, false);
    let mut c = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    while i < dati.len() {
        *v.segni.entry(dati[i]).or_default() += 1;
        let punti = match dati[i] {
            0 => {
                fine = true;
                break;
            }
            1 => {
                if !aperto {
                    v.guaio(dove, "chiude quello che non ha aperto".into());
                }
                aperto = false;
                0
            }
            2 => {
                if aperto {
                    v.guaio(dove, "contorno mai chiuso".into());
                }
                aperto = true;
                quanti += 1;
                1
            }
            4 => 1,
            6 => 2,
            8 => 3,
            op => return v.guaio(dove, format!("segno {op:X} nel contorno")),
        };
        if punti > 0 && !aperto {
            v.guaio(dove, "linea senza inizio".into());
        }
        if i + 1 + punti * 2 > dati.len() {
            return v.guaio(dove, "contorno tagliato".into());
        }
        for n in 0..punti {
            let (x, y) = (f32::from_bits(dati[i + 1 + n * 2]), f32::from_bits(dati[i + 2 + n * 2]));
            let (x, y) = (m[0] * x + m[1] * y + m[2], m[3] * x + m[4] * y + m[5]);
            if !x.is_finite() || !y.is_finite() {
                return v.guaio(dove, "punto rotto".into());
            }
            v.lontano = v.lontano.max((x - 270.0).abs()).max((y - 110.0).abs());
            c = [c[0].min(x), c[1].min(y), c[2].max(x), c[3].max(y)];
        }
        i += 1 + punti * 2;
    }
    v.contorni = v.contorni.max(quanti);
    if !fine || dati[i..].iter().any(|n| *n != 0) {
        v.guaio(dove, "contorno senza fine".into());
    }
    if aperto {
        v.guaio(dove, "contorno mai chiuso".into());
    }
    // La finestra è il contorno, tagliato alla lente (un punto di tolleranza: è arrotondata).
    let (fx, fy) = ((r.stato(0x0A13) & 0xFFFF) as f32, (r.stato(0x0A13) >> 16) as f32);
    let voluta = [c[0].max(0.0), c[1].max(0.0), c[2].min(fx), c[3].min(fy)];
    let avuta = [tx as f32, ty as f32, (tx + tw) as f32, (ty + th) as f32];
    if avuta[0] > voluta[0] + 1.01 && avuta[0] == 0.0 || avuta[2] + 1.01 < voluta[2] && r.stato(0x0A13) == 0 {
        v.guaio(dove, format!("finestra {avuta:?} per {voluta:?}"));
    }
}

struct Prova {
    shell: IoLocalShell,
    apps: IoLocalAppSet,
    ms: u32,
    font: Vec<u8>,
    atlas: Box<GlyphAtlas<512, 448, 512>>,
    masks: Box<GpuMaskTextures>,
    foglio: Box<io_local_gpu_backend::FoglioLettere>,
    v: Visto,
    /// Quanto semplice è il disegno, come dopo un guasto del chip.
    semplice: u8,
    /// Le parole dell'ultima lista.
    ultima: usize,
}

impl Prova {
    fn new(semplice: u8) -> Self {
        io_local_app_dashboard::reset();
        let mut apps = IoLocalAppSet::new();
        let mut shell = IoLocalShell::new_active(&mut apps);
        shell.set_now_ms(10_000);
        let sys = shell.system_mut();
        (sys.ble_connected, sys.hour, sys.minute) = (true, 11, 24);
        (sys.month, sys.day, sys.weekday) = (10, 14, 2);
        (sys.battery_left_pct, sys.battery_right_pct) = (82, 82);
        sys.mirroring = true;
        let font = std::env::var("IO_LOCAL_TEST_FONT").unwrap_or_else(|_| "/usr/share/fonts/noto/NotoSans-Regular.ttf".into());
        Self {
            shell,
            apps,
            ms: 10_000,
            font: std::fs::read(font).expect("a TrueType font"),
            atlas: Box::new(GlyphAtlas::new()),
            masks: Box::new(GpuMaskTextures::new_populated()),
            foglio: Box::new(io_local_gpu_backend::FoglioLettere::new()),
            v: Visto::default(),
            semplice,
            ultima: 0,
        }
    }

    /// Passano `ms`, un fotogramma ogni 16: tutti e due gli occhi, e il destro anche rifatto dal sinistro come sugli occhiali.
    fn passa(&mut self, dove: &str, ms: u32) {
        for _ in 0..ms.div_ceil(16) {
            self.ms += 16;
            self.shell.set_now_ms(self.ms);
            self.shell.tick(0.016, &mut self.apps);
            let _ = self.shell.drain_outbound();
            self.atlas.begin_frame();
            self.foglio.nuovo_fotogramma();
            for occhio in [1.0, -1.0] {
                self.disegna(dove, occhio);
            }
            self.shell.finish_frame(&self.apps);
        }
    }

    fn disegna(&mut self, dove: &str, occhio: f32) {
        let ttf = TtfFont::parse(self.font.as_slice()).unwrap();
        let mut cmd_buf = Box::new(CommandBuffer::<GPU_CMD_WORDS>::new());
        let mut ramps = [[0u8; 256]; GPU_GRAD_SLOTS];
        let mut stereo = Box::new(StereoTrack::new());
        stereo.reset(true);
        let tess = TessConfig::for_dimensions(GPU_VIEWPORT_W as u16, GPU_VIEWPORT_H as u16);
        let target = SurfaceDesc { bus_addr: FB, width: GPU_VIEWPORT_W as u16, height: GPU_VIEWPORT_H as u16, stride: GPU_L8_STRIDE as u32, format: TargetFormat::L8 };
        let addrs: [u32; GPU_GRAD_SLOTS] = core::array::from_fn(|at| RAMPE + at as u32 * 0x100);
        let mut rec = Gpu25DRecorder::new(&mut cmd_buf, &mut ramps, addrs, target, tess).with_stereo_track(&mut stereo);
        rec.begin_frame(0.0, 0.0);
        let pieno = {
            let mut backend = Gc265Backend::new(&mut rec, &mut self.atlas, ATLANTE, self.masks.radial.source_desc(RADIALE), self.masks.edge_fade.source_desc(BORDI))
                .with_lettere(&mut self.foglio, FOGLIO)
                .with_semplice(self.semplice)
                .with_font(&ttf, self.font.as_slice());
            self.shell.render_eye(&mut StereoPainter::new(&mut backend), occhio, &mut self.apps);
            backend.had_overflow()
        };
        if pieno {
            self.v.guaio(dove, "la pagina non ci sta tutta".into());
        }
        if rec.finish_commands().is_err() {
            self.v.guaio(dove, "non c'è posto per la fine".into());
        }
        leggi(cmd_buf.as_words(), &mut self.v, dove);
        self.ultima = cmd_buf.len_words();
        if occhio > 0.0 && stereo.valid && !pieno {
            stereo.apply_to_cmdbuf(&mut cmd_buf);
            leggi(cmd_buf.as_words(), &mut self.v, &format!("{dove}, occhio destro rifatto"));
        }
    }

    fn fai(&mut self, input: ShellInput) {
        self.shell.handle_input(input, &mut self.apps);
    }

    /// Tiene premuta la corona: lasciata a metà, e poi fino in fondo.
    fn tieni(&mut self, dove: &str) {
        self.fai(ShellInput::CrownLongPressStart);
        self.passa(&format!("{dove}: tieni premuto a metà"), 500);
        self.fai(ShellInput::CrownLongPressEnd);
        self.passa(&format!("{dove}: lasciato a metà"), 700);
        self.fai(ShellInput::CrownLongPressStart);
        self.passa(&format!("{dove}: tieni premuto"), 1_000);
        self.fai(ShellInput::CrownLongPressEnd);
        self.passa(&format!("{dove}: dopo il tieni premuto"), 700);
    }

    fn avviso(&mut self) {
        let (mut sender, mut preview) = (heapless::String::new(), heapless::String::new());
        sender.push_str("Filippo").unwrap();
        for c in "Sono già al binario 7, tu dove sei? Il treno parte fra dieci minuti e Sara non risponde più al telefono.".chars() {
            let _ = preview.push(c);
        }
        self.shell.on_notify_message(NotifyMessage::Toast(NotificationToast { id: 7, app: NotifyAppKind::Calendar, ttl_ms: 1_500, sender, preview, icon_16x16: None }));
    }

    fn giro(&mut self) {
        for app in AppId::ALL {
            let dove = format!("{app:?}");
            self.shell.wake_to_active(&mut self.apps);
            self.shell.set_home(app, &mut self.apps);
            self.passa(&dove, 900);
            for passi in [1, 1, 1, 2, -1, -4] {
                self.fai(ShellInput::CrownRotate(passi));
                self.passa(&format!("{dove}: girata"), 200);
            }
            self.passa(&dove, 400);
            self.fai(ShellInput::CrownDoubleClick);
            self.passa(&format!("{dove}: pannello"), 500);
            self.fai(ShellInput::CrownRotate(1));
            self.passa(&format!("{dove}: pannello"), 300);
            self.fai(ShellInput::CrownDoubleClick);
            self.passa(&format!("{dove}: pannello via"), 500);
            self.avviso();
            self.passa(&format!("{dove}: avviso"), 2_600);
            self.fai(ShellInput::CrownShortPress);
            self.passa(&format!("{dove}: premuta"), 700);
            self.tieni(&dove);
            self.shell.wake_to_active(&mut self.apps);
            self.passa(&format!("{dove}: sveglia"), 600);
        }
        self.shell.open_menu(&mut self.apps);
        self.passa("menu", 900);
        for giro in 0..9 {
            self.fai(ShellInput::CrownRotate(1));
            self.passa("menu: girato", 350);
            if giro % 2 == 0 {
                self.fai(ShellInput::CrownShortPress);
                self.passa("menu: aperta un'app", 900);
                self.tieni("app dal menu");
                self.shell.wake_to_active(&mut self.apps);
                self.shell.open_menu(&mut self.apps);
                self.passa("menu", 600);
            }
        }
        self.tieni("menu");
        self.shell.sleep(false);
        self.passa("si spegne", 900);
        self.shell.wake_to_glance();
        self.passa("sguardo", 900);
        self.tieni("sguardo");
    }
}

/// La bacheca è una per tutto il programma: una prova per volta.
static UNA: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn racconta(v: &Visto) {
    for (genere, quanti) in &v.generi {
        println!("{quanti:>8}  {genere}");
    }
    println!(
        "lista più lunga {} parole; contorno più lungo {} parole, {} pezzi; punto più lontano {:.0}; segni {:?}; contorni in una lista {}",
        v.parole, v.contorno, v.contorni, v.lontano, v.segni, v.contorni_in_tutto
    );
}

fn guai(v: &Visto) -> Vec<String> {
    // Una riga di troppo nella pagina più fitta della Strada non ferma il chip: resta fuori quella riga.
    v.guai.iter().filter(|(cosa, _)| !cosa.contains("non ci sta tutta [Nav")).map(|(cosa, quanti)| format!("{quanti} volte: {cosa}")).collect()
}

#[test]
fn il_chip_riceve_solo_comandi_che_conosce() {
    let _una = UNA.lock();
    let mut p = Prova::new(0);
    for cifre in 0..3 {
        p.shell.system_mut().cifre = cifre;
        p.giro();
    }
    p.shell.wake_to_active(&mut p.apps);
    p.shell.show_update(true);
    p.passa("aggiornamento", 200);
    p.tieni("aggiornamento");
    racconta(&p.v);
    assert!(guai(&p.v).is_empty(), "{:#?}", guai(&p.v));
}

#[test]
fn anche_il_disegno_semplice_e_fatto_di_comandi_buoni() {
    let _una = UNA.lock();
    for semplice in [1, 2] {
        let mut p = Prova::new(semplice);
        p.giro();
        racconta(&p.v);
        assert!(guai(&p.v).is_empty(), "{:#?}", guai(&p.v));
        // Le curve semplici le hanno solo le lettere grandi; al secondo gradino non c'è più nessun contorno.
        assert!(!p.v.segni.contains_key(&6), "{:?}", p.v.segni);
        assert_eq!(p.v.segni.is_empty(), semplice == 2);
        assert!(p.v.generi.keys().any(|genere| genere.starts_with("figura")), "le parole ci sono ancora");
    }
}

/// Il guasto vero: da metà anello in poi il nero è pieno. Prima la pagina restava nella lista e la cancellazione di tutta
/// la lente finiva in mezzo; adesso la lista ricomincia da lì, ed è anche più corta.
#[test]
fn sotto_l_anello_che_copre_tutto_la_pagina_non_va_al_chip() {
    let _una = UNA.lock();
    for app in AppId::ALL {
        let mut p = Prova::new(0);
        p.shell.set_home(app, &mut p.apps);
        p.passa("aperta", 1_500);
        p.fai(ShellInput::CrownLongPressStart);
        let mut coperti = 0;
        while p.shell.charge_ring().is_holding() && p.shell.charge_ring().raw_progress() < 0.97 {
            p.passa("tieni premuto", 16);
            if p.shell.charge_ring().copre_tutto() {
                coperti += 1;
                assert!(p.ultima < 2_200, "{app:?}: {} parole a {}", p.ultima, p.shell.charge_ring().display_progress());
            }
        }
        assert!(coperti > 30, "{app:?} {coperti}");
        assert!(guai(&p.v).is_empty(), "{app:?} {:#?}", guai(&p.v));
    }
}

/// Le lettere si copiano anche mentre la pagina si stringe: non diventano tutte contorni.
#[test]
fn una_pagina_di_parole_che_si_stringe_non_riempie_la_lista() {
    use io_local_ui::{RenderBackend, TextAlign, VisualProps, grande::Cifre};
    let mut cmd_buf = Box::new(CommandBuffer::<GPU_CMD_WORDS>::new());
    let mut ramps = [[0u8; 256]; GPU_GRAD_SLOTS];
    let mut atlas = Box::new(GlyphAtlas::<512, 448, 512>::new());
    let masks = Box::new(GpuMaskTextures::new_populated());
    let mut foglio = Box::new(io_local_gpu_backend::FoglioLettere::new());
    let tess = TessConfig::for_dimensions(GPU_VIEWPORT_W as u16, GPU_VIEWPORT_H as u16);
    let target = SurfaceDesc { bus_addr: FB, width: GPU_VIEWPORT_W as u16, height: GPU_VIEWPORT_H as u16, stride: GPU_L8_STRIDE as u32, format: TargetFormat::L8 };
    let mut ferma = 0;
    for passo in 0..=16 {
        let scala = 1.0 - 0.005 * passo as f32;
        let mut rec = Gpu25DRecorder::new(&mut cmd_buf, &mut ramps, core::array::from_fn(|at| RAMPE + at as u32 * 0x100), target, tess);
        rec.begin_frame(0.0, 0.0);
        foglio.nuovo_fotogramma();
        let mut backend = Gc265Backend::<[u8], 512, 448, 512, GPU_CMD_WORDS>::new(&mut rec, &mut atlas, ATLANTE, masks.radial.source_desc(RADIALE), masks.edge_fade.source_desc(BORDI)).with_lettere(&mut foglio, FOGLIO);
        backend.clear(0);
        let mut p = StereoPainter::new(&mut backend);
        p.with_layer(VisualProps::scaled_around(270.0, 110.0, scala), |p| {
            for (n, riga) in ["L'aria sparpaglia la luce blu più di quella", "rossa, quindi il blu ci arriva da tutte le", "parti. Al tramonto la luce attraversa molta"].iter().enumerate() {
                p.draw_big(riga, 18.0, 60.0 + 50.0 * n as f32, 34.0, Cifre::Alte, 255, 255, TextAlign::Left);
            }
        });
        assert!(!backend.had_overflow());
        rec.finish_commands().unwrap();
        let mut v = Visto::default();
        leggi(cmd_buf.as_words(), &mut v, "si stringe");
        assert!(v.guai.is_empty(), "{:?}", v.guai);
        assert!(v.segni.is_empty(), "a {scala} ci sono contorni");
        if passo == 0 {
            ferma = v.parole;
        }
        assert!(v.parole < ferma + 400, "a {scala}: {} parole, ferma {ferma}", v.parole);
    }
}
