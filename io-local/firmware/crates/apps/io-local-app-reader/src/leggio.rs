//! Un testo da leggere ad alta voce, mandato dal telefono: scorre da solo e la parola da dire è accesa.
//!
//! Il tempo di ogni parola viene dalla sua lunghezza e dalla punteggiatura che la segue, così il passo resta naturale. La riga
//! che si legge sta sempre alla stessa altezza e il testo le scivola sotto. Clic o tempia: fermo e via. Rotella: una riga
//! indietro o avanti.

use io_local_protocol::reader::Lettura;
use io_local_ui::grande::Cifre;
use io_local_ui::stroke::{self, Glyph};
use io_local_ui::{RenderBackend, StereoPainter, TextAlign, luma, standby};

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
/// Senza il seguito chiesto al telefono da tanto, e finito quello che c'è, si mette in pausa.
pub(crate) const SENZA_TELEFONO_S: f32 = 10.0;
/// Quanto resta acceso lo schermo per l'avviso.
pub(crate) const AVVISO_S: f32 = 8.0;
pub const AVVISO: &str = "Il telefono non risponde. Riprendo da solo.";
/// Tornando indietro, il testo di prima si chiede quando sopra restano meno righe di così.
pub(crate) const RIGHE_PRIMA: usize = 8;
/// Quante righe indietro si ricordano mentre arriva il testo di prima.
const DEBITO_MASSIMO: i32 = 40;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Leggio {
    pub(crate) passo: Lettura,
    /// Dove comincia la parola accesa, in byte del testo tenuto qui.
    pub(crate) parola: usize,
    resta_s: f32,
    pub(crate) finito: bool,
    /// Un pezzo è stato chiesto e non è ancora arrivato; da quanto non arriva niente.
    aspetta: bool,
    muto_s: f32,
    /// In pausa perché manca il telefono, non perché l'ha chiesto chi legge.
    pub(crate) senza_telefono: bool,
    avviso_s: f32,
    /// La parola accesa era tagliata qui, in fondo a quello che c'era: quando arriva il resto ha di nuovo il suo tempo.
    taglio: Option<usize>,
    /// Righe da tornare indietro appena c'è il testo di prima.
    debito: i32,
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

/// Le stesse quattro misure con le lettere alte: da sei righe sulla lente a tre.
pub(crate) const fn alte(carattere: u8) -> f32 {
    match carattere {
        0..=17 => 21.0,
        18..=19 => 27.0,
        20..=23 => 33.0,
        _ => 42.0,
    }
}

impl Leggio {
    pub(crate) fn new(passo: Lettura) -> Self {
        Self {
            passo: Lettura { parole_min: passo.parole_min.clamp(40, 400), carattere: carattere(passo.carattere) },
            parola: 0,
            resta_s: ATTESA_S,
            finito: false,
            aspetta: false,
            muto_s: 0.0,
            senza_telefono: false,
            avviso_s: 0.0,
            taglio: None,
            debito: 0,
        }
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

/// Dove comincia in alto il riquadro che si vede da fermi.
const FERMO_Y: f32 = 172.0;

/// La prima parola da `da` in poi.
fn prossima(testo: &str, da: usize) -> Option<usize> {
    testo.get(da..)?.find(|c: char| !c.is_whitespace()).map(|n| da + n)
}

impl ReaderApp {
    /// La parola accesa adesso, se c'è un testo da leggere.
    pub fn parola(&self) -> Option<&str> {
        let l = self.leggio?;
        self.text().get(l.parola..self.fine(l.parola)).filter(|p| !p.is_empty())
    }

    /// Dove finisce la parola che comincia a `da`. Una più larga della lente si legge una riga per volta: accesa tutta
    /// insieme, il resto starebbe sotto senza mai salire.
    fn fine(&self, da: usize) -> usize {
        let testo = self.text();
        let spazio = testo.get(da..).and_then(|r| r.find(char::is_whitespace)).map_or(testo.len(), |n| da + n);
        match self.lines.get(self.riga_di(da)) {
            Some(riga) if (da + 1..spazio).contains(&(riga.end as usize)) => riga.end as usize,
            _ => spazio,
        }
    }

    /// Mentre si legge lo schermo resta acceso; se il telefono è sparito, solo per l'avviso.
    pub fn stays_awake(&self) -> bool {
        !self.standby && !self.paused && self.leggio.is_some_and(|l| !l.finito && (!l.senza_telefono || l.avviso_s < AVVISO_S))
    }

    /// In pausa perché il telefono non manda il seguito.
    pub fn senza_telefono(&self) -> bool {
        self.leggio.is_some_and(|l| l.senza_telefono)
    }

    /// Mentre manca il telefono lo si richiama spesso, anche a schermo fermo.
    pub fn look_in_ms(&self) -> Option<u32> {
        self.senza_telefono().then_some(300)
    }

    pub(crate) fn leggio_chiesto(&mut self) {
        if let Some(l) = &mut self.leggio {
            l.aspetta = true;
        }
    }

    /// È arrivato un pezzo: se si era fermi per quello, si riparte.
    pub(crate) fn leggio_arrivato(&mut self) {
        if let Some(l) = &mut self.leggio {
            (l.aspetta, l.muto_s, l.senza_telefono) = (false, 0.0, false);
        }
    }

    /// Un clic mentre manca il telefono: di nuovo l'avviso, e lo si richiama subito.
    pub(crate) fn leggio_richiama(&mut self) {
        if let Some(l) = &mut self.leggio {
            l.avviso_s = 0.0;
        }
        self.requested_offset = None;
        self.chunk_req_cooldown_s = 0.0;
    }

    /// Prima del testo tenuto qui sono arrivati altri `byte`.
    pub(crate) fn leggio_allunga(&mut self, byte: usize) {
        if let Some(l) = &mut self.leggio {
            l.parola += byte;
            l.taglio = None;
        }
    }

    /// Le righe indietro rimaste da fare, adesso che c'è il testo di prima.
    pub(crate) fn leggio_salda(&mut self) {
        let righe = self.leggio.as_mut().map_or(0, |l| core::mem::take(&mut l.debito));
        if righe > 0 {
            self.leggio_righe(-righe);
        }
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
            l.taglio = l.taglio.and_then(|t| t.checked_sub(byte));
        }
    }

    /// Una riga avanti o indietro: riparte dalla sua prima parola.
    pub(crate) fn leggio_righe(&mut self, passi: i32) {
        let Some(mut l) = self.leggio else { return };
        if self.lines.is_empty() || passi == 0 {
            return;
        }
        let ultima = self.lines.len() as i32 - 1;
        let voluta = self.riga_di(l.parola) as i32 + passi;
        let mut riga = voluta.clamp(0, ultima);
        l.debito = 0;
        if passi < 0 {
            // Tornando indietro c'è di nuovo qualcosa da leggere, anche senza telefono.
            l.senza_telefono = false;
            if self.buf_start_offset > 0 && voluta < RIGHE_PRIMA as i32 {
                self.prove_prima = 3;
                l.debito = (-voluta).clamp(0, DEBITO_MASSIMO);
            }
        }
        // Le righe vuote si saltano.
        while self.lines[riga as usize].slice(self.text()).trim().is_empty() && (0..=ultima).contains(&(riga + passi.signum())) {
            riga += passi.signum();
        }
        if let Some(parola) = prossima(self.text(), self.lines[riga as usize].start as usize) {
            l.parola = parola;
            l.resta_s = self.durata(&l);
            (l.finito, l.taglio) = (false, None);
        }
        self.leggio = Some(l);
    }

    fn durata(&self, l: &Leggio) -> f32 {
        let testo = self.text();
        let a = self.fine(l.parola);
        l.dura_s(&testo[l.parola.min(a)..a], testo[a..].starts_with('\n'))
    }

    /// `vero_dt`: il tempo passato davvero, che a schermo fermo è più di un passo.
    pub(crate) fn passo_leggio(&mut self, dt: f32, vero_dt: f32) {
        let Some(mut l) = self.leggio else { return };
        let mut manca = self.lines.is_empty() && !l.finito;
        if !self.lines.is_empty() {
            let testo = self.text();
            if testo.get(l.parola..).is_some_and(|r| r.starts_with(char::is_whitespace)) {
                l.parola = prossima(testo, l.parola).unwrap_or(l.parola);
            }
            if l.taglio.is_some_and(|t| self.fine(l.parola) > t) {
                (l.taglio, l.resta_s) = (None, self.durata(&l));
            }
            if !self.paused && !l.finito && !l.senza_telefono {
                l.resta_s -= dt;
                while l.resta_s <= 0.0 {
                    let testo = self.text();
                    let a = self.fine(l.parola);
                    let arriva_altro = self.buf_end_offset() < self.total_bytes;
                    match prossima(testo, a) {
                        Some(parola) => {
                            l.parola = parola;
                            l.resta_s += self.durata(&l);
                        }
                        // Il seguito è in viaggio: si aspetta sulla parola, che forse è tagliata a metà.
                        None => {
                            l.finito = !arriva_altro;
                            manca = arriva_altro;
                            // Solo righe vuote fino in fondo: si passano, se no il seguito resta troppo lontano per chiederlo.
                            if arriva_altro && self.lines.len() - self.riga_di(l.parola) > RIGHE_PRIMA {
                                l.parola = testo.char_indices().next_back().map_or(l.parola, |(n, _)| n);
                            }
                            l.resta_s = 0.0;
                            break;
                        }
                    }
                }
            }
        }
        let a = self.fine(l.parola);
        l.taglio = (a > l.parola && a == self.text().len() && self.buf_end_offset() < self.total_bytes).then_some(a);
        if l.senza_telefono {
            l.avviso_s += vero_dt;
        } else if l.aspetta || manca {
            l.muto_s += vero_dt;
            if manca && !self.paused && l.muto_s >= SENZA_TELEFONO_S {
                (l.senza_telefono, l.avviso_s) = (true, 0.0);
                self.posizione_da_dire = true;
            }
        }
        self.leggio = Some(l);
        let meta = self.riga_di(l.parola) as f32 * self.line_height();
        let manca = meta - self.scroll_y;
        self.scroll_y = if libm::fabsf(manca) < 0.3 { meta } else { self.scroll_y + manca * (1.0 - libm::expf(-dt / SCIVOLA_TAU_S)) };
        self.scroll_y = clamp(self.scroll_y, 0.0, self.max_scroll_y());
    }

    pub(crate) fn leggio_si_muove(&self) -> bool {
        self.leggio.is_some_and(|l| (!self.paused && !l.finito && !l.senza_telefono) || libm::fabsf(self.riga_di(l.parola) as f32 * self.line_height() - self.scroll_y) > 0.3)
    }

    /// Una riga del leggio: il già detto spento, la parola accesa con la riga sotto, il resto pronto.
    pub(crate) fn disegna_riga<B: RenderBackend>(&self, p: &mut StereoPainter<'_, B>, l: &Leggio, da: usize, riga: &str, y: f32) {
        let corpo = self.font_size_px;
        let (inizio, fine) = (l.parola, self.fine(l.parola));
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

    /// Il leggio a tutta lente: la riga che si legge sta in mezzo, piena dalla parola da dire in poi; quello che è già detto si
    /// spegne, quello che viene è pronto. Le righe che toccano il bordo svaniscono prima di essere tagliate.
    pub(crate) fn disegna_leggio<B: RenderBackend>(&self, p: &mut StereoPainter<'_, B>) {
        let (Some(l), Some(h)) = (self.leggio.as_ref(), self.alte()) else { return };
        if self.lines.is_empty() {
            let cosa = match (l.finito, l.senza_telefono) {
                (true, _) => "Fine",
                (_, true) => AVVISO,
                _ => "Arriva",
            };
            return standby::voce(p, 0.0, standby::Segno::Menu(io_local_ui::MenuIcon::Reader), cosa, "");
        }
        let (testo, passo) = (self.text(), self.line_height());
        let accesa = self.riga_di(l.parola);
        let fermo = (self.paused || l.finito || l.senza_telefono).then(|| self.parole_da_fermi(l));
        // Il riquadro di chi è fermo sta in basso a destra: la riga che ci finirebbe sotto non si disegna, invece di
        // restare coperta a metà.
        let posto = fermo.as_ref().map_or(f32::MAX, |parole| standby::RIGHT - p.big_width(parole, standby::PICCOLA, Cifre::Alte) - 44.0);
        let prima = libm::floorf(((self.scroll_y - standby::MID_Y) / passo).max(0.0)) as usize;
        for (n, span) in self.lines.iter().enumerate().skip(prima) {
            let centro = standby::MID_Y + n as f32 * passo - self.scroll_y;
            let (cima, fondo) = (centro - h * 0.6, centro + h * 0.82);
            if cima > 220.0 {
                break;
            }
            let quanta = clamp((cima.min(220.0 - fondo) + 2.0) / 8.0, 0.0, 1.0);
            let riga = span.slice(testo);
            if quanta <= 0.0 || riga.is_empty() {
                continue;
            }
            if n != accesa && fondo > FERMO_Y && standby::LEFT + p.big_width(riga.trim_end(), h, Cifre::Alte) > posto {
                continue;
            }
            let (detto, resto) = riga.split_at(l.parola.saturating_sub(span.start as usize).min(riga.len()));
            let base = centro + h * 0.5;
            p.with_opacity(quanta, |p| {
                let x = standby::LEFT + p.draw_big(detto, standby::LEFT, base, h, Cifre::Alte, standby::LIEVE, 255, TextAlign::Left);
                let luce = if n == accesa { standby::PIENA } else { standby::MEDIA };
                p.draw_big(resto, x, base, h, Cifre::Alte, luce, 255, TextAlign::Left);
            });
        }
        if let Some(parole) = fermo {
            Self::disegna_fermo(p, &parole);
        }
    }

    /// Da fermi: perché, e a che punto si è.
    fn parole_da_fermi(&self, l: &Leggio) -> heapless::String<64> {
        use core::fmt::Write;
        let mut parole = heapless::String::<64>::new();
        if l.senza_telefono {
            let _ = parole.push_str(AVVISO);
        } else if l.finito {
            let _ = parole.push_str("Fine");
        } else {
            let _ = write!(parole, "{}%", (self.progress_permille() + 5) / 10);
        }
        parole
    }

    fn disegna_fermo<B: RenderBackend>(p: &mut StereoPainter<'_, B>, parole: &str) {
        let h = standby::PICCOLA;
        let largo = p.big_width(parole, h, Cifre::Alte);
        p.fill_rect(io_local_ui::RectF::new(standby::RIGHT - largo - 44.0, FERMO_Y, largo + 62.0, 220.0 - FERMO_Y), 0.0, luma::BG, 255);
        p.draw_big(parole, standby::RIGHT, 206.0, h, Cifre::Alte, standby::PIENA, 255, TextAlign::Right);
        stroke::draw_glyph_stroked(p, Glyph::Pause, standby::RIGHT - largo - 20.0, 195.5, 22.0, 2.4, standby::PIENA);
    }
}
