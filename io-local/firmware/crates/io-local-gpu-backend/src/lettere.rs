//! Le lettere di StandBy già pronte, per quando sono piccole e tante.
//!
//! Una lettera disegnata dal contorno costa una settantina di parole della lista dei disegni: una risposta lunga ne ha
//! più di duecento e non ci starebbe. Sotto [`ATLANTE_H`] ogni lettera si disegna una volta sola qui dentro, e poi si
//! copia. Quando non c'è più posto si continua coi contorni fino alla fine del fotogramma, e il prossimo riparte vuoto.

use io_local_font::{OutlineSink, RasterScratch, Rasterizer};
use io_local_ui::grande::{self, Lettera, Penna};

/// Fino a questa altezza le lettere si copiano, se la misura è di punti interi: quelle che crescono sono contorni. Quando è
/// tutta la pagina a stringersi si copiano le stesse, strette anche loro.
pub const ATLANTE_H: f32 = 42.0;

const QUANTE: usize = 240;
/// Le caselle per trovare subito una lettera pronta: il doppio abbondante delle lettere, così il posto giusto è quasi sempre
/// il primo. Prima si ripassava tutto l'elenco a ogni lettera, due volte a fotogramma: era una delle cause degli scatti.
const CASELLE: usize = 512;
const _: () = assert!(CASELLE.is_power_of_two() && QUANTE < 255 && CASELLE >= QUANTE * 2);

/// Una lettera pronta: dove sta, e dove va rispetto al suo angolo in basso a sinistra.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pronta {
    chiave: u32,
    pub x: u16,
    pub y: u16,
    pub w: u8,
    pub h: u8,
    pub sx: i8,
    pub su: i8,
}

/// Un foglio `A8` largo `W` e alto `H`, riempito a scaffali.
#[repr(C, align(64))]
pub struct Lettere<const W: usize, const H: usize> {
    punti: [[u8; W]; H],
    pronte: [Pronta; QUANTE],
    quante: usize,
    /// Per ogni casella il numero della lettera più uno, o zero.
    caselle: [u8; CASELLE],
    /// Lo scaffale aperto: da che altezza, quanto è alto, e fin dove è pieno.
    alto: usize,
    spesso: usize,
    pieno: usize,
    esaurito: bool,
}

impl<const W: usize, const H: usize> Default for Lettere<W, H> {
    fn default() -> Self {
        Self::new()
    }
}

/// I confini di un contorno.
struct Confini(f32, f32, f32, f32);
impl Confini {
    fn punto(&mut self, x: f32, y: f32) {
        (self.0, self.1, self.2, self.3) = (self.0.min(x), self.1.min(y), self.2.max(x), self.3.max(y));
    }
}
impl Penna for Confini {
    fn vai(&mut self, x: f32, y: f32) {
        self.punto(x, y);
    }
    fn linea(&mut self, x: f32, y: f32) {
        self.punto(x, y);
    }
    fn curva(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.punto(cx, cy);
        self.punto(x, y);
    }
    fn chiudi(&mut self) {}
}

/// Il contorno dentro il foglio: qui l'altezza cresce verso il basso, nel disegnatore verso l'alto.
struct InPunti<'r>(Rasterizer<'r>);
impl Penna for InPunti<'_> {
    fn vai(&mut self, x: f32, y: f32) {
        self.0.move_to(x, -y);
    }
    fn linea(&mut self, x: f32, y: f32) {
        self.0.line_to(x, -y);
    }
    fn curva(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0.quad_to(cx, -cy, x, -y);
    }
    fn chiudi(&mut self) {
        self.0.close();
    }
}

impl<const W: usize, const H: usize> Lettere<W, H> {
    pub const fn new() -> Self {
        const VUOTA: Pronta = Pronta { chiave: 0, x: 0, y: 0, w: 0, h: 0, sx: 0, su: 0 };
        Self { punti: [[0; W]; H], pronte: [VUOTA; QUANTE], quante: 0, caselle: [0; CASELLE], alto: 0, spesso: 0, pieno: 0, esaurito: false }
    }

    pub fn punti(&self) -> &[u8] {
        self.punti.as_flattened()
    }

    /// Quante lettere sono pronte, e se in questo fotogramma il posto è finito.
    pub const fn stato(&self) -> (usize, bool) {
        (self.quante, self.esaurito)
    }

    /// Prima di ogni fotogramma, quando il chip ha finito di leggere quello di prima.
    pub fn nuovo_fotogramma(&mut self) {
        if self.esaurito {
            self.punti.as_flattened_mut().fill(0);
            self.caselle.fill(0);
            (self.quante, self.alto, self.spesso, self.pieno, self.esaurito) = (0, 0, 0, 0, false);
        }
    }

    /// Se una scritta alta `h` si copia da qui.
    pub fn serve(h: f32) -> bool {
        (8.0..=ATLANTE_H).contains(&h) && libm::fabsf(h - libm::roundf(h)) < 0.01
    }

    /// Prepara una lettera prima che serva. `false` se non c'è posto o il carattere non ce l'ha.
    pub fn scalda(&mut self, ch: char, h: f32, scratch: &mut RasterScratch) -> bool {
        let (mut b, mut fatta) = ([0; 4], false);
        // Un foglio pieno si vuota al prossimo fotogramma: per una lettera che forse non serve non ne vale la pena.
        if self.quante < QUANTE && !self.esaurito && self.alto + self.spesso.max(h as usize * 3 / 2) < H {
            grande::componi(ch.encode_utf8(&mut b), grande::Cifre::Alte, h, |lettera| fatta = self.prendi(lettera, h, scratch).is_some());
        }
        fatta
    }

    /// La lettera pronta, disegnandola se è la prima volta. `None` quando non c'è posto.
    pub fn prendi(&mut self, lettera: Lettera, h: f32, scratch: &mut RasterScratch) -> Option<Pronta> {
        let chiave = (lettera.segno() as u32) << 8 | libm::roundf(h) as u32;
        let mut casella = (chiave.wrapping_mul(0x9e37_79b1) >> 23) as usize % CASELLE;
        while let Some(n) = (self.caselle[casella] as usize).checked_sub(1) {
            if self.pronte[n].chiave == chiave {
                return Some(self.pronte[n]);
            }
            casella = (casella + 1) % CASELLE;
        }
        if self.quante == QUANTE || self.esaurito {
            self.esaurito = true;
            return None;
        }
        let mut c = Confini(f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        grande::traccia(lettera, 0.0, 0.0, h, &mut c);
        let mut pronta = Pronta { chiave, ..Pronta::default() };
        if c.0 <= c.2 {
            let (sx, su) = (libm::floorf(c.0), libm::floorf(c.1));
            let (w, alta) = ((libm::ceilf(c.2) - sx) as usize, (libm::ceilf(c.3) - su) as usize);
            if w.max(alta) > io_local_font::MAX_GLYPH_DIM {
                return None;
            }
            // Un punto vuoto tutto intorno: chi copia legge anche quello.
            if self.pieno + w + 2 > W {
                (self.alto, self.spesso, self.pieno) = (self.alto + self.spesso, 0, 0);
            }
            if self.alto + alta + 2 > H {
                self.esaurito = true;
                return None;
            }
            let (x, y) = (self.pieno + 1, self.alto + 1);
            self.pieno += w + 2;
            self.spesso = self.spesso.max(alta + 2);
            let mut penna = InPunti(Rasterizer::new(scratch, w, alta, 1.0, -sx, -su));
            grande::traccia(lettera, 0.0, 0.0, h, &mut penna);
            penna.0.finish(&mut self.punti.as_flattened_mut()[y * W + x..], W);
            (pronta.x, pronta.y, pronta.w, pronta.h, pronta.sx, pronta.su) = (x as u16, y as u16, w as u8, alta as u8, sx as i8, su as i8);
        }
        self.pronte[self.quante] = pronta;
        self.quante += 1;
        self.caselle[casella] = self.quante as u8;
        Some(pronta)
    }
}
