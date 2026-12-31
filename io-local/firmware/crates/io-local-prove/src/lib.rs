//! Per le prove delle pagine: un foglio che tiene quello che una pagina disegna, e le regole che valgono per tutte.
//!
//! Una pagina è giusta se niente esce dalla lente, nessuna parola tocca un'altra parola o un segno, le lettere sono fra una misura
//! minima e una massima, si leggono, e il chip le disegna in fretta.

use std::collections::BTreeSet;

use io_local_icons::Icon;
use io_local_ui::grande::{self, Cifre};
use io_local_ui::{RectF, RenderBackend, StereoPainter, TextAlign};

pub const LARGA: f32 = 540.0;
pub const ALTA: f32 = 220.0;
/// Le lettere alte così, a punti interi, il chip le ha già pronte; le altre le ridisegna ogni volta, e costano dieci volte tanto.
const PRONTE: core::ops::RangeInclusive<f32> = 8.0..=42.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Scritta {
    pub testo: String,
    pub x: f32,
    /// Dove poggiano le lettere, e quanto sono alte le maiuscole.
    pub base: f32,
    pub h: f32,
    pub luce: u8,
    pub alpha: u8,
    /// Disegnata dentro un ritaglio: ai bordi di quello può essere tagliata apposta.
    pub ritaglio: Option<RectF>,
    /// Col carattere di riserva, per gli alfabeti che le lettere della lente non hanno.
    pub riserva: bool,
    cifre: Cifre,
    /// Da che altezza a che altezza non è coperta da un riquadro nero disegnato dopo.
    scoperta: (f32, f32),
}

impl Scritta {
    pub fn larga(&self) -> f32 {
        if self.riserva { self.testo.chars().map(|c| if c.is_ascii() { 0.55 } else { 1.0 }).sum::<f32>() * self.h * 1.35 } else { grande::larga(self.testo.trim_end(), self.cifre, self.h) }
    }

    pub fn destra(&self) -> f32 {
        self.x + self.larga()
    }

    /// Sinistra, cima, destra, fondo di quello che si vede: le maiuscole, più le gambe se ce ne sono.
    pub fn riquadro(&self) -> [f32; 4] {
        let gambe = if self.testo.contains(['g', 'j', 'p', 'q', 'y', 'ç', ',', ';', 'Q']) { 0.26 } else { 0.03 };
        let accenti = if self.testo.contains(['À', 'È', 'É', 'Ì', 'Ò', 'Ù']) { 0.22 } else { 0.0 };
        [self.x, self.base - self.h * (1.0 + accenti), self.destra(), self.base + self.h * gambe]
    }

    /// Il riquadro senza quello che il ritaglio nasconde.
    fn visto(&self) -> [f32; 4] {
        let mut r = self.riquadro();
        (r[1], r[3]) = (r[1].max(self.scoperta.0), r[3].min(self.scoperta.1));
        match self.ritaglio {
            Some(c) => [r[0].max(c.x), r[1].max(c.y), r[2].min(c.x + c.w), r[3].min(c.y + c.h)],
            None => r,
        }
    }

    /// Un riquadro nero le sta sopra e ne lascia vedere un pezzo: mezza lettera.
    pub fn tagliata(&self) -> bool {
        self.si_vede() && (self.scoperta.0 > self.base - self.h + 0.5 || self.scoperta.1 < self.base - 0.5)
    }

    fn copri(&mut self, nero: RectF) {
        let r = self.riquadro();
        if nero.x > r[0] || nero.x + nero.w < r[2] {
            return;
        }
        if nero.y <= r[1].max(self.scoperta.0) {
            self.scoperta.0 = self.scoperta.0.max(nero.y + nero.h);
        } else {
            self.scoperta.1 = self.scoperta.1.min(nero.y);
        }
    }

    /// Quanta luce arriva all'occhio.
    pub fn forza(&self) -> u32 {
        u32::from(self.alpha) * u32::from(self.luce) / 255
    }

    fn si_vede(&self) -> bool {
        let r = self.riquadro();
        !self.testo.trim().is_empty() && self.forza() >= 12 && self.scoperta.0 < r[3] && self.scoperta.1 > r[1] && self.scoperta.0 < self.scoperta.1
    }
}

/// Un segno: le sue misure, di quanti punti è fatto, com'è acceso.
#[derive(Debug, Clone, PartialEq)]
pub struct Tratto {
    pub cosa: &'static str,
    pub riquadro: [f32; 4],
    pub punti: usize,
    pub luce: u8,
    pub alpha: u8,
    pub ritaglio: Option<RectF>,
}

#[derive(Debug, Clone, Default)]
pub struct Foglio {
    pub scritte: Vec<Scritta>,
    pub tratti: Vec<Tratto>,
    ritaglio: Option<RectF>,
}

/// Cosa è permesso a una pagina più che alle altre.
#[derive(Debug, Clone, Copy)]
pub struct Regole {
    /// La scritta più alta che può esserci.
    pub alta: f32,
    pub bassa: f32,
    /// Quante lettere ridisegnate ogni volta.
    pub contorni: usize,
    /// I segni possono stare sotto le parole (una barra, un cerchio attorno a un numero).
    pub segni_liberi: bool,
}

impl Default for Regole {
    fn default() -> Self {
        Self { alta: 42.0, bassa: 11.0, contorni: 0, segni_liberi: false }
    }
}

fn tocca(a: [f32; 4], b: [f32; 4], aria: f32) -> bool {
    a[1] < a[3] && b[1] < b[3] && a[0] < b[2] + aria && b[0] < a[2] + aria && a[1] < b[3] && b[1] < a[3]
}

impl Foglio {
    pub fn nuovo() -> Self {
        Self::default()
    }

    /// Disegna una pagina su un foglio pulito.
    pub fn di(disegna: impl FnOnce(&mut StereoPainter<'_, Self>)) -> Self {
        let mut foglio = Self::default();
        disegna(&mut StereoPainter::new(&mut foglio));
        foglio
    }

    pub fn testi(&self) -> Vec<&str> {
        self.scritte.iter().filter(|s| s.si_vede()).map(|s| s.testo.trim()).collect()
    }

    /// Tutto quello che si legge, in fila.
    pub fn tutto(&self) -> String {
        self.testi().join(" ")
    }

    /// Le righe come stanno sulla lente, dall'alto; le scritte sulla stessa riga separate da « | ».
    pub fn righe(&self) -> Vec<String> {
        let mut scritte: Vec<&Scritta> = self.scritte.iter().filter(|s| s.si_vede()).collect();
        scritte.sort_by(|a, b| (a.base.round(), a.x).partial_cmp(&(b.base.round(), b.x)).unwrap());
        let (mut righe, mut base) = (Vec::<String>::new(), f32::MIN);
        for s in scritte {
            match righe.last_mut() {
                Some(riga) if (s.base - base).abs() < 1.5 => {
                    riga.push_str(" | ");
                    riga.push_str(s.testo.trim());
                }
                _ => righe.push(s.testo.trim().into()),
            }
            base = s.base;
        }
        righe
    }

    pub fn ha(&self, parole: &str) -> bool {
        self.tutto().contains(parole)
    }

    pub fn trova(&self, testo: &str) -> Option<&Scritta> {
        self.scritte.iter().find(|s| s.si_vede() && s.testo.trim() == testo)
    }

    /// Le lettere, e quante di loro il chip deve ridisegnare.
    pub fn lettere(&self) -> (usize, usize) {
        let conta = |solo_lente: bool| -> usize {
            self.scritte
                .iter()
                .filter(|s| !solo_lente || !(PRONTE.contains(&s.h) && (s.h - s.h.round()).abs() < 0.01))
                .map(|s| s.testo.chars().filter(|c| !c.is_whitespace()).count())
                .sum()
        };
        (conta(false), conta(true))
    }

    /// Le lettere diverse che servono pronte: nel foglio del chip ne stanno 240.
    pub fn diverse(&self) -> usize {
        self.scritte.iter().flat_map(|s| s.testo.chars().filter(|c| !c.is_whitespace()).map(move |c| (c, s.h as u32))).collect::<BTreeSet<_>>().len()
    }

    /// Quello che non va, in parole. Vuoto: la pagina è giusta.
    pub fn difetti(&self, regole: Regole) -> Vec<String> {
        self.difetti_se(regole, false)
    }

    /// Mentre scorre una voce può essere a metà fra dentro e fuori, sopra e sotto.
    fn difetti_se(&self, regole: Regole, scorre: bool) -> Vec<String> {
        let mut difetti = Vec::new();
        let scritte: Vec<&Scritta> = self.scritte.iter().filter(|s| s.si_vede()).collect();
        for s in &scritte {
            let r = s.riquadro();
            let fuori = r[0] < 4.0 || r[2] > LARGA - 4.0 || (!scorre && (r[1] < 1.0 || r[3] > ALTA - 0.5));
            if s.ritaglio.is_none() && fuori && s.forza() > 70 {
                difetti.push(format!("{:?} esce dalla lente: {r:?}", s.testo));
            }
            if s.h > regole.alta + 0.01 {
                difetti.push(format!("{:?} è troppo grande: {}", s.testo, s.h));
            }
            if s.h < regole.bassa - 0.01 {
                difetti.push(format!("{:?} è troppo piccola: {}", s.testo, s.h));
            }
        }
        for (n, a) in scritte.iter().enumerate() {
            for b in &scritte[n + 1..] {
                if tocca(a.visto(), b.visto(), -0.5) {
                    difetti.push(format!("{:?} {:?} e {:?} {:?} si toccano", a.testo, a.riquadro(), b.testo, b.riquadro()));
                }
            }
            if !regole.segni_liberi {
                for t in self.tratti.iter().filter(|t| t.alpha >= 24 && t.luce > 0 && t.ritaglio.is_none()) {
                    if tocca(a.visto(), t.riquadro, 0.0) {
                        difetti.push(format!("{:?} {:?} sta sopra a {} {:?}", a.testo, a.riquadro(), t.cosa, t.riquadro));
                    }
                }
            }
        }
        for t in &self.tratti {
            let r = t.riquadro;
            if !scorre && t.ritaglio.is_none() && u32::from(t.alpha) * u32::from(t.luce) / 255 > 70 && (r[0] < -0.5 || r[2] > LARGA + 0.5 || r[1] < -0.5 || r[3] > ALTA + 0.5) {
                difetti.push(format!("{} esce dalla lente: {r:?}", t.cosa));
            }
        }
        let (lettere, contorni) = self.lettere();
        if contorni > regole.contorni {
            difetti.push(format!("{contorni} lettere da ridisegnare ogni volta (al massimo {})", regole.contorni));
        }
        if lettere > 420 || self.diverse() > 200 {
            difetti.push(format!("{lettere} lettere, {} diverse: troppe per un fotogramma", self.diverse()));
        }
        difetti
    }

    /// Ferma la prova se la pagina ha un difetto.
    #[track_caller]
    pub fn giusto(&self, pagina: &str, regole: Regole) {
        let difetti = self.difetti(regole);
        assert!(difetti.is_empty(), "{pagina}:\n  {}\n  c'è scritto: {:?}", difetti.join("\n  "), self.testi());
    }

    /// Come [`Self::giusto`], per un fotogramma mentre la pagina scorre.
    #[track_caller]
    pub fn giusto_in_moto(&self, pagina: &str, regole: Regole) {
        let difetti = self.difetti_se(regole, true);
        assert!(difetti.is_empty(), "{pagina}:\n  {}\n  c'è scritto: {:?}", difetti.join("\n  "), self.testi());
    }

    fn segna(&mut self, cosa: &'static str, riquadro: [f32; 4], punti: usize, luce: u8, alpha: u8) {
        let ritaglio = self.ritaglio;
        self.tratti.push(Tratto { cosa, riquadro, punti, luce, alpha, ritaglio });
    }

    fn punti(&mut self, cosa: &'static str, punti: &[(f32, f32)], w: f32, luce: u8, alpha: u8) {
        let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for (x, y) in punti {
            assert!(x.is_finite() && y.is_finite(), "{cosa}: un punto non è un numero");
            r = [r[0].min(x - w), r[1].min(y - w), r[2].max(x + w), r[3].max(y + w)];
        }
        self.segna(cosa, r, punti.len(), luce, alpha);
    }
}

impl RenderBackend for Foglio {
    fn clear(&mut self, _luma: u8) {}
    fn set_eye(&mut self, _eye_sign: f32, _parallax_scale: f32) {}
    fn set_depth(&mut self, _depth_px: f32) {}
    fn set_clip(&mut self, clip: Option<RectF>) {
        self.ritaglio = clip;
    }
    fn fill_rect(&mut self, r: RectF, _radius: f32, luma: u8, alpha: u8) {
        if luma == 0 && alpha == 255 {
            self.scritte.iter_mut().for_each(|s| s.copri(r));
        }
        self.segna("un riquadro", [r.x, r.y, r.x + r.w, r.y + r.h], 4, luma, alpha);
    }
    fn stroke_rect(&mut self, r: RectF, _radius: f32, _w: f32, luma: u8, alpha: u8) {
        self.segna("un bordo", [r.x, r.y, r.x + r.w, r.y + r.h], 4, luma, alpha);
    }
    fn fill_linear_grad_rect(&mut self, r: RectF, _radius: f32, _p0: (f32, f32), _p1: (f32, f32), l0: u8, l1: u8, a0: u8, a1: u8) {
        self.segna("una sfumatura", [r.x, r.y, r.x + r.w, r.y + r.h], 4, l0.max(l1), a0.max(a1));
    }
    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, luma: u8, alpha: u8) {
        self.punti("un punto", &[(cx, cy)], r, luma, alpha);
    }
    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, w: f32, luma: u8, alpha: u8) {
        self.punti("un cerchio", &[(cx, cy)], r + w * 0.5, luma, alpha);
    }
    fn stroke_arc(&mut self, cx: f32, cy: f32, r: f32, start: f32, sweep: f32, w: f32, luma: u8, alpha: u8) {
        let punti: Vec<_> = (0..=12).map(|n| start + sweep * n as f32 / 12.0).map(|a| (cx + r * a.cos(), cy + r * a.sin())).collect();
        self.punti("un arco", &punti, w * 0.5, luma, alpha);
    }
    fn stroke_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, _round: bool, luma: u8, alpha: u8) {
        self.punti("una linea", &[(x0, y0), (x1, y1)], w * 0.5, luma, alpha);
    }
    fn fill_poly(&mut self, pts: &[(f32, f32)], luma: u8, alpha: u8) {
        self.punti("una forma", pts, 0.0, luma, alpha);
    }
    fn stroke_polyline(&mut self, pts: &[(f32, f32)], w: f32, _closed: bool, luma: u8, alpha: u8) {
        self.punti("una linea", pts, w * 0.5, luma, alpha);
    }
    fn draw_icon(&mut self, _icon: Icon, cx: f32, cy: f32, size: f32, _rot: f32, luma: u8, alpha: u8) {
        self.punti("un'icona", &[(cx, cy)], size * 0.5, luma, alpha);
    }
    fn draw_text(&mut self, text: &str, x: f32, y: f32, px: u8, luma: u8, alpha: u8, align: TextAlign) {
        let h = f32::from(px) * 0.72;
        let mut scritta = Scritta { testo: text.into(), x, base: y + h * 0.5, h, luce: luma, alpha, ritaglio: self.ritaglio, riserva: true, cifre: Cifre::Alte, scoperta: (f32::MIN, f32::MAX) };
        scritta.x -= scritta.larga() * match align { TextAlign::Left => 0.0, TextAlign::Center => 0.5, TextAlign::Right => 1.0 };
        self.scritte.push(scritta);
    }
    fn draw_text_sweep(&mut self, t: &str, x: f32, y: f32, px: u8, _p: f32, _f: f32, bright: u8, _d: u8, a: u8, al: TextAlign) {
        self.draw_text(t, x, y, px, bright, a, al);
    }
    fn measure_text(&self, text: &str, px: u8) -> (f32, f32) {
        (text.chars().map(|c| if c.is_ascii() { 0.55 } else { 1.0 }).sum::<f32>() * f32::from(px), f32::from(px))
    }
    fn apply_radial_dim(&mut self, _cx: f32, _cy: f32, _r: f32, _f: f32, _a: u8) {}
    fn apply_edge_fade(&mut self, _l: f32, _r: f32, _t: f32, _b: f32) {}
    fn draw_big(&mut self, text: &str, x: f32, base: f32, h: f32, cifre: Cifre, luma: u8, alpha: u8) {
        assert!(x.is_finite() && base.is_finite() && h.is_finite(), "{text:?} non ha un posto");
        self.scritte.push(Scritta { testo: text.into(), x, base, h, luce: luma, alpha, ritaglio: self.ritaglio, riserva: false, cifre, scoperta: (f32::MIN, f32::MAX) });
    }
}
