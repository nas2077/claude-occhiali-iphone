//! Un testo da leggere ad alta voce, mandato dal telefono: scorre da solo e la parola da dire è accesa.
//!
//! Il tempo di ogni parola viene dalla sua lunghezza e dalla punteggiatura che la segue, così il passo resta naturale. La riga
//! che si legge sta sempre alla stessa altezza e il testo le scivola sotto. Clic o tempia: fermo e via. Rotella: una riga
//! indietro o avanti.

use io_local_protocol::reader::Lettura;
use io_local_ui::{RenderBackend, StereoPainter, TextAlign, luma};

use crate::{BODY_FONT_PX, CONTENT_X, FONT_SIZE_LARGE_PX, ReaderApp, ReaderMode, clamp};

/// Quanto ci mette il testo a scivolare alla riga nuova.
const SCIVOLA_TAU_S: f32 = 0.18;
/// Una parola media, spazio compreso: il conto di «parole al minuto».
const LETTERE_A_PAROLA: f32 = 6.0;
/// Le pause, in lettere.
const PAUSA_BREVE: f32 = 3.0;
const PAUSA_LUNGA: f32 = 6.0;
/// Il primo respiro, prima che parta.
const ATTESA_S: f32 = 1.2;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Leggio {
    pub(crate) passo: Lettura,
    /// Dove comincia la parola accesa, in byte del testo tenuto qui.
    pub(crate) parola: usize,
    resta_s: f32,
    pub(crate) finito: bool,
}

/// I caratteri che il leggio usa, dal più piccolo.
pub(crate) const fn carattere(chiesto: u8) -> u8 {
    match chiesto {
        0..=16 => BODY_FONT_PX,
        17..=19 => FONT_SIZE_LARGE_PX,
        20..=23 => 22,
        _ => 26,
    }
}

impl Leggio {
    pub(crate) fn new(passo: Lettura) -> Self {
        Self { passo: Lettura { parole_min: passo.parole_min.clamp(40, 400), carattere: carattere(passo.carattere) }, parola: 0, resta_s: ATTESA_S, finito: false }
    }

    fn lettera_s(&self) -> f32 {
        60.0 / (f32::from(self.passo.parole_min) * LETTERE_A_PAROLA)
    }

    fn dura_s(&self, parola: &str, a_capo: bool) -> f32 {
        let pausa = match parola.trim_end_matches(['"', '\u{bb}', '\u{201d}', ')']).chars().next_back() {
            Some('.' | '!' | '?' | '\u{2026}') => PAUSA_LUNGA,
            Some(',' | ';' | ':') => PAUSA_BREVE,
            _ if a_capo => PAUSA_LUNGA,
            _ => 0.0,
        };
        (parola.chars().count() as f32 + 1.0 + pausa) * self.lettera_s()
    }
}

/// Dove finisce la parola che comincia a `da`.
fn fine(testo: &str, da: usize) -> usize {
    testo.get(da..).and_then(|r| r.find(char::is_whitespace)).map_or(testo.len(), |n| da + n)
}

/// La prima parola da `da` in poi.
fn prossima(testo: &str, da: usize) -> Option<usize> {
    testo.get(da..)?.find(|c: char| !c.is_whitespace()).map(|n| da + n)
}

impl ReaderApp {
    /// La parola accesa adesso, se c'è un testo da leggere.
    pub fn parola(&self) -> Option<&str> {
        let l = self.leggio?;
        let testo = self.text();
        testo.get(l.parola..fine(testo, l.parola)).filter(|p| !p.is_empty())
    }

    /// Mentre si legge lo schermo resta acceso.
    pub fn stays_awake(&self) -> bool {
        !self.standby && !self.paused && self.leggio.is_some_and(|l| !l.finito)
    }

    pub(crate) fn apri_leggio(&mut self, passo: Option<Lettura>) {
        self.leggio = passo.map(Leggio::new);
        self.paused = false;
        let vuole = match self.leggio {
            Some(l) => {
                self.mode = ReaderMode::AutoRollSpeed;
                l.passo.carattere
            }
            None if self.font_size_px > FONT_SIZE_LARGE_PX => BODY_FONT_PX,
            None => self.font_size_px,
        };
        if vuole != self.font_size_px {
            self.font_size_px = vuole;
            self.layout_dirty = true;
        }
    }

    pub(crate) fn riga_di(&self, byte: usize) -> usize {
        self.lines.iter().rposition(|riga| riga.start as usize <= byte).unwrap_or(0)
    }

    /// Il testo tenuto qui ha perso i primi `byte`.
    pub(crate) fn leggio_accorcia(&mut self, byte: usize) {
        if let Some(l) = &mut self.leggio {
            l.parola = l.parola.saturating_sub(byte);
        }
    }

    /// Una riga avanti o indietro: riparte dalla sua prima parola.
    pub(crate) fn leggio_righe(&mut self, passi: i32) {
        let Some(mut l) = self.leggio else { return };
        if self.lines.is_empty() {
            return;
        }
        let ultima = self.lines.len() as i32 - 1;
        let mut riga = (self.riga_di(l.parola) as i32 + passi).clamp(0, ultima);
        // Le righe vuote si saltano.
        while self.lines[riga as usize].slice(self.text()).trim().is_empty() && (0..=ultima).contains(&(riga + passi.signum())) {
            riga += passi.signum();
        }
        if let Some(parola) = prossima(self.text(), self.lines[riga as usize].start as usize) {
            l.parola = parola;
            l.resta_s = self.durata(&l);
            l.finito = false;
        }
        self.leggio = Some(l);
    }

    fn durata(&self, l: &Leggio) -> f32 {
        let testo = self.text();
        let a = fine(testo, l.parola);
        l.dura_s(&testo[l.parola.min(a)..a], testo[a..].starts_with('\n'))
    }

    pub(crate) fn passo_leggio(&mut self, dt: f32) {
        let Some(mut l) = self.leggio else { return };
        if !self.lines.is_empty() {
            let testo = self.text();
            if testo.get(l.parola..).is_some_and(|r| r.starts_with(char::is_whitespace)) {
                l.parola = prossima(testo, l.parola).unwrap_or(l.parola);
            }
            if !self.paused && !l.finito {
                l.resta_s -= dt;
                while l.resta_s <= 0.0 {
                    let testo = self.text();
                    let a = fine(testo, l.parola);
                    let arriva_altro = self.buf_end_offset() < self.total_bytes;
                    match prossima(testo, a) {
                        Some(parola) => {
                            l.parola = parola;
                            l.resta_s += self.durata(&l);
                        }
                        // Il seguito è in viaggio: si aspetta sulla parola, che forse è tagliata a metà.
                        None => {
                            l.finito = !arriva_altro;
                            l.resta_s = 0.0;
                            break;
                        }
                    }
                }
            }
        }
        self.leggio = Some(l);
        let meta = self.riga_di(l.parola) as f32 * self.line_height();
        let manca = meta - self.scroll_y;
        self.scroll_y = if libm::fabsf(manca) < 0.3 { meta } else { self.scroll_y + manca * (1.0 - libm::expf(-dt / SCIVOLA_TAU_S)) };
        self.scroll_y = clamp(self.scroll_y, 0.0, self.max_scroll_y());
    }

    pub(crate) fn leggio_si_muove(&self) -> bool {
        self.leggio.is_some_and(|l| (!self.paused && !l.finito) || libm::fabsf(self.riga_di(l.parola) as f32 * self.line_height() - self.scroll_y) > 0.3)
    }

    /// Una riga del leggio: il già detto spento, la parola accesa con la riga sotto, il resto pronto.
    pub(crate) fn disegna_riga<B: RenderBackend>(&self, p: &mut StereoPainter<'_, B>, l: &Leggio, da: usize, riga: &str, y: f32) {
        let corpo = self.font_size_px;
        let (inizio, fine) = (l.parola, fine(self.text(), l.parola));
        let (prima, resto) = riga.split_at(inizio.saturating_sub(da).min(riga.len()));
        let (accesa, dopo) = resto.split_at(fine.saturating_sub(da + prima.len()).min(resto.len()));
        // Prima della riga accesa è tutto detto, dopo è tutto da dire.
        let mut x = CONTENT_X;
        for (pezzo, tono) in [(prima, luma::DIM), (accesa, luma::BRIGHT), (dopo, luma::TEXT)] {
            if pezzo.is_empty() {
                continue;
            }
            p.draw_text(pezzo, x, y, corpo, tono, 255, TextAlign::Left);
            let largo = p.measure_text(pezzo, corpo).0;
            if tono == luma::BRIGHT {
                let sotto = y + f32::from(corpo) * 0.62;
                p.stroke_line(x, sotto, x + p.measure_text(pezzo.trim_end(), corpo).0, sotto, 2.0, true, luma::BRIGHT, 255);
            }
            x += largo;
        }
    }
}
