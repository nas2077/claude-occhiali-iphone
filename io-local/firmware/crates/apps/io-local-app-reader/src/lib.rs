#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
//! Il teleprompter (`AppId::Reader`): i testi stanno sul telefono, si scelgono dalla lente o dall'app e si leggono qui.
//!
//! - **L'elenco**: quelli del telefono, con quanto durano o quanto se n'è letto. In fondo, chi fa andare avanti il testo.
//! - **La lettura**: la riga da dire sta sempre alla stessa altezza e il testo le scivola sotto. Quello già detto è spento.
//!   In alto da quanto si legge, cosa sta succedendo, a che punto si è.
//! - Va avanti **da solo**, al passo scelto e col respiro della punteggiatura, dopo tre secondi per prepararsi; **a mano**; o
//!   dietro alla **voce**, che sente il telefono ([`ReaderMessage::Segui`]).
//! - Clic: fermo e via (a mano, la riga dopo). Rotella: una riga. La testa non fa niente.
//!
//! La lente si ridisegna solo quando cambia una parola o il testo scorre: fra una parola e l'altra dorme.

mod testo;
pub mod wrap;

#[cfg(test)]
mod tests;

use core::fmt::Write;

use heapless::String;
use io_local_anim::DefaultAnimBank;
use io_local_app_dashboard::{FIELD_TESTI, board};
use io_local_app_sdk::{
    AppCapabilities, AppId, AppInput, DashboardAction, DashboardActionKind, IoLocalApp, ShellCmd, ShellCmdQueue, SystemSnapshot,
};
use io_local_protocol::AppPayload;
use io_local_protocol::reader::{BookMeta, BookTextChunk, Lettura, Modo, ReaderMessage, ReaderProgress};
use io_local_ui::grande::Cifre;
use io_local_ui::rullo::Rullo;
use io_local_ui::standby::{self, LEFT, LIEVE, MEDIA, PIENA, RIGHT, Segno};
use io_local_ui::{HitTable, MenuIcon, RenderBackend, StateHasher, StereoPainter, TextAlign, VIEWPORT_CX, VIEWPORT_CY};

pub use testo::{CAPACITA, Testo};
pub use wrap::{LineSpan, MAX_LINES};

/// Quanti testi si mostrano.
pub const TESTI: usize = 8;
/// I secondi per prepararsi, prima che parta da solo.
pub const CONTO_S: f32 = 3.0;
/// Quanto si aspetta il telefono: dopo aver scelto un testo, e quando manca il seguito.
pub const SENZA_TELEFONO_S: f32 = 10.0;
/// Quanto resta accesa la lente per l'avviso, e a mano dopo l'ultimo gesto.
const AVVISO_S: f32 = 8.0;
const A_MANO_S: f32 = 180.0;
pub const AVVISO: &str = "Il telefono non risponde";

/// Il punto si dice ogni due per cento, ogni dieci secondi, e quando ci si ferma.
const DICE_MILLE: u16 = 20;
const DICE_S: f32 = 10.0;
/// Il seguito si chiede quando sotto restano meno righe di così; quello di prima, quando ne restano meno sopra.
const RIGHE_DOPO: usize = 8;
const RIGHE_PRIMA: usize = 8;
const BYTE_PRIMA: u32 = 300;
const RICHIEDE_S: f32 = 1.5;
/// Quante righe indietro si ricordano mentre arriva il testo di prima.
const DEBITO_MASSIMO: i32 = 40;

/// Una parola media, spazio compreso: il conto di «parole al minuto». Le pause, in lettere.
const LETTERE_A_PAROLA: f32 = 6.0;
const PAUSA_BREVE: f32 = 3.0;
const PAUSA_LUNGA: f32 = 6.0;
const SCORRE_TAU_S: f32 = 0.1;

/// La riga in alto; dove sta il centro della riga da dire; fra dove e dove si vede il testo.
const TESTA_Y: f32 = 25.0;
const TESTA_H: f32 = 14.0;
const RIGA_Y: f32 = 88.0;
const CIMA: f32 = 36.0;
const FONDO: f32 = 216.0;
/// Da una riga alla prossima, in altezze di maiuscola.
const PASSO: f32 = 1.7;

/// Gli argomenti di `Testo` che il telefono riceve.
mod dice {
    pub const ELENCO: u8 = 0;
    pub const APRI: u8 = 1;
    pub const SEGUI: u8 = 2;
    pub const MODO: u8 = 3;
}

/// Le quattro misure delle lettere, dal numero che manda il telefono: da sei righe sulla lente a quattro.
pub const fn alte(carattere: u8) -> f32 {
    match carattere {
        0..=16 => 16.0,
        17..=19 => 18.0,
        20..=23 => 20.0,
        _ => 24.0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pagina {
    Elenco,
    /// Scelto dall'elenco: il telefono lo sta mandando.
    Arriva,
    Lettura,
}

/// Una riga dell'elenco.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Voce {
    /// Quello tenuto qui: si riprende anche senza telefono.
    Riprendi,
    Testo(u8),
    Modo,
}

type Voci = heapless::Vec<Voce, { TESTI + 2 }>;

/// Quello che un clic può cambiare, com'era prima.
#[derive(Debug, Clone, Copy)]
struct Prima {
    pagina: Pagina,
    scelta: u8,
    fermo: bool,
    conto_s: f32,
    parola: u32,
    resta_s: f32,
}

#[derive(Debug, Clone)]
pub struct ReaderApp {
    pagina: Pagina,
    scelta: u8,
    rullo: Rullo,
    /// L'ha appena aperto il telefono: entrando non si passa dall'elenco.
    appena: bool,
    /// L'elenco va chiesto al telefono.
    chiedi_elenco: bool,

    testo: Testo,
    titolo: String<64>,
    passo: Lettura,
    fermo: bool,
    finito: bool,
    conto_s: f32,
    /// Quanto resta alla parola accesa.
    resta_s: f32,
    /// La parola accesa era tagliata qui, in fondo a quello che c'era: quando arriva il resto ha di nuovo il suo tempo.
    taglio: Option<usize>,
    /// Fin dove è arrivata la voce, se il testo di lì non c'è ancora.
    voce_a: Option<u32>,
    letto_s: f32,

    chiesto: Option<u32>,
    richiede_s: f32,
    /// Da quanto si aspetta qualcosa dal telefono senza che arrivi niente.
    muto_s: f32,
    /// Fermo perché manca il telefono, non perché l'ha chiesto chi legge.
    senza_telefono: bool,
    avviso_s: f32,
    /// Quante volte ancora chiedere il testo di prima, e le righe da tornare indietro appena c'è.
    prove_prima: u8,
    debito: i32,

    detto: (u16, u32),
    detto_da_s: f32,
    da_dire: bool,
    toccato_s: f32,
    prima: Option<Prima>,
}

impl Default for ReaderApp {
    fn default() -> Self {
        Self::new_standby()
    }
}

/// «Titolo, 3 min» o «Titolo, 42%»: quanto dura o quanto se n'è letto va a destra.
fn nome_e_quanto(voce: &str) -> (&str, &str) {
    voce.rsplit_once(", ").filter(|(_, fine)| fine.starts_with(|c: char| c.is_ascii_digit()) && (fine.ends_with("min") || fine.ends_with('%'))).unwrap_or((voce, ""))
}

/// Chi fa andare avanti i testi, com'è sul telefono, e i testi.
fn elenco() -> (&'static str, impl Iterator<Item = &'static str>) {
    let mut parti = board().text(FIELD_TESTI).unwrap_or("").split('\u{1f}');
    (parti.next().unwrap_or(""), parti.filter(|testo| !testo.is_empty()).take(TESTI))
}

impl ReaderApp {
    pub const fn new_standby() -> Self {
        Self {
            pagina: Pagina::Elenco,
            scelta: 0,
            rullo: Rullo::at(0.0),
            appena: false,
            chiedi_elenco: false,
            testo: Testo::new(),
            titolo: String::new(),
            passo: Lettura { parole_min: 130, carattere: 22, modo: Modo::DaSolo },
            fermo: true,
            finito: false,
            conto_s: 0.0,
            resta_s: 0.0,
            taglio: None,
            voce_a: None,
            letto_s: 0.0,
            chiesto: None,
            richiede_s: 0.0,
            muto_s: 0.0,
            senza_telefono: false,
            avviso_s: 0.0,
            prove_prima: 0,
            debito: 0,
            detto: (0, 0),
            detto_da_s: 0.0,
            da_dire: false,
            toccato_s: 0.0,
            prima: None,
        }
    }

    // --- Quello che leggono le prove ---------------------------------------------------------------

    /// Il testo tenuto qui.
    pub fn testo(&self) -> &Testo {
        &self.testo
    }

    /// La parola accesa, se si sta leggendo.
    pub fn parola(&self) -> Option<&str> {
        let da = self.testo.parola;
        self.testo.testo().get(da..self.testo.fine_parola(da)).filter(|parola| !parola.is_empty())
    }

    pub fn legge(&self) -> bool {
        self.pagina == Pagina::Lettura
    }

    pub fn fermo(&self) -> bool {
        self.fermo
    }

    pub fn finito(&self) -> bool {
        self.finito
    }

    pub fn senza_telefono(&self) -> bool {
        self.senza_telefono
    }

    // --- L'elenco ----------------------------------------------------------------------------------

    fn voci(&self) -> Voci {
        let mut voci = Voci::new();
        let (modo, testi) = elenco();
        let qui = !self.testo.vuoto() && !self.finito;
        let mut trovato = false;
        for (n, testo) in testi.enumerate() {
            // Quello che è già qui si riprende subito, al suo posto.
            let questo = qui && !trovato && nome_e_quanto(testo).0 == self.titolo;
            trovato |= questo;
            let _ = voci.push(if questo { Voce::Riprendi } else { Voce::Testo(n as u8) });
        }
        if qui && !trovato {
            let _ = voci.insert(0, Voce::Riprendi);
        }
        if !modo.is_empty() && !voci.is_empty() {
            let _ = voci.push(Voce::Modo);
        }
        voci
    }

    fn di(&self, arg: u8, index: u8, cmds: &mut ShellCmdQueue) {
        let _ = cmds.push(ShellCmd::SendDashboardAction(DashboardAction { kind: DashboardActionKind::Testo, index, rev: 0, arg }));
    }

    fn vai_all_elenco(&mut self) {
        self.pagina = Pagina::Elenco;
        (self.scelta, self.chiedi_elenco) = (0, true);
        self.rullo.metti(0.0);
    }

    fn scegli(&mut self, cmds: &mut ShellCmdQueue) {
        match self.voci().get(usize::from(self.scelta)) {
            Some(Voce::Riprendi) => {
                self.pagina = Pagina::Lettura;
                self.via(cmds);
            }
            Some(Voce::Testo(quale)) => {
                self.di(dice::APRI, *quale, cmds);
                (self.pagina, self.muto_s) = (Pagina::Arriva, 0.0);
            }
            // Resta aperto: si vede cambiare.
            Some(Voce::Modo) => self.di(dice::MODO, 0, cmds),
            None => self.chiedi_elenco = true,
        }
    }

    // --- La lettura --------------------------------------------------------------------------------

    /// Si comincia o si riprende.
    fn via(&mut self, cmds: &mut ShellCmdQueue) {
        self.fermo = false;
        self.conto_s = if self.passo.modo == Modo::DaSolo { CONTO_S } else { 0.0 };
        self.resta_s = self.durata();
        self.toccato_s = 0.0;
        if self.passo.modo == Modo::Voce {
            self.di(dice::SEGUI, 1, cmds);
        }
    }

    fn ferma(&mut self, cmds: &mut ShellCmdQueue) {
        if !self.fermo && self.passo.modo == Modo::Voce {
            self.di(dice::SEGUI, 0, cmds);
        }
        (self.fermo, self.da_dire, self.conto_s) = (true, true, 0.0);
    }

    /// Quanto dura la parola accesa: la sua lunghezza e il respiro che la segue.
    fn durata(&self) -> f32 {
        let (testo, da) = (self.testo.testo(), self.testo.parola);
        let a = self.testo.fine_parola(da);
        let parola = testo.get(da..a).unwrap_or("");
        let pausa = match parola.trim_end_matches(['"', '\u{bb}', '\u{201d}', ')']).chars().next_back() {
            Some('.' | '!' | '?' | '\u{2026}') => PAUSA_LUNGA,
            Some(',' | ';' | ':') => PAUSA_BREVE,
            _ if testo.get(a..).is_some_and(|resto| resto.starts_with('\n')) => PAUSA_LUNGA,
            _ => 0.0,
        };
        (parola.chars().count() as f32 + 1.0 + pausa) * 60.0 / (f32::from(self.passo.parole_min) * LETTERE_A_PAROLA)
    }

    /// Va avanti da solo: né fermo, né finito, né in attesa di qualcosa.
    fn corre(&self) -> bool {
        self.legge() && self.passo.modo == Modo::DaSolo && !self.fermo && !self.finito && !self.senza_telefono && !self.testo.vuoto()
    }

    /// Tante righe avanti o indietro: riparte dalla prima parola di quella.
    fn righe(&mut self, passi: i32) {
        if self.testo.vuoto() || passi == 0 {
            return;
        }
        let ultima = self.testo.righe.len() as i32 - 1;
        let voluta = self.testo.riga() as i32 + passi;
        let mut riga = voluta.clamp(0, ultima);
        self.debito = 0;
        if passi < 0 {
            // Tornando indietro c'è di nuovo qualcosa da leggere, anche senza telefono.
            self.senza_telefono = false;
            if self.testo.da > 0 && voluta < RIGHE_PRIMA as i32 {
                self.prove_prima = 3;
                self.debito = (-voluta).clamp(0, DEBITO_MASSIMO);
            }
        } else if voluta > ultima && self.testo.tutto() {
            (self.finito, self.da_dire) = (true, true);
            return;
        }
        while self.testo.parole_di(riga as usize).trim().is_empty() && (0..=ultima).contains(&(riga + passi.signum())) {
            riga += passi.signum();
        }
        self.testo.accendi(self.testo.righe[riga as usize].start as usize);
        (self.finito, self.taglio, self.voce_a) = (false, None, None);
        self.resta_s = self.durata();
        // Chi segue la voce deve sapere da dove si riprende.
        self.da_dire |= self.passo.modo == Modo::Voce;
    }

    fn passa_le_parole(&mut self, dt: f32) -> bool {
        self.resta_s -= dt;
        while self.resta_s <= 0.0 {
            match self.testo.prossima(self.testo.fine_parola(self.testo.parola)) {
                Some(parola) => {
                    self.testo.parola = parola;
                    self.resta_s += self.durata();
                }
                // Il seguito è in viaggio: si aspetta sulla parola, che forse è tagliata a metà.
                None => {
                    self.resta_s = 0.0;
                    self.finito = self.testo.tutto();
                    self.da_dire |= self.finito;
                    // Solo righe vuote fino in fondo: si passano, se no il seguito resta troppo lontano per chiederlo.
                    if !self.finito && self.testo.righe.len() - self.testo.riga() > RIGHE_DOPO {
                        self.testo.parola = self.testo.testo().char_indices().next_back().map_or(0, |(n, _)| n);
                    }
                    return !self.finito;
                }
            }
        }
        false
    }

    /// La voce è arrivata a `offset`.
    fn senti(&mut self, offset: u32) {
        self.voce_a = None;
        if offset >= self.testo.totale.max(self.testo.fine()) {
            (self.finito, self.da_dire) = (true, true);
        } else if offset < self.testo.da || offset >= self.testo.fine() {
            self.voce_a = Some(offset);
        } else {
            self.finito = false;
            self.testo.accendi((offset - self.testo.da) as usize);
        }
    }

    fn passa(&mut self, dt: f32) {
        let mut manca = self.testo.vuoto() && !self.finito;
        if !self.testo.vuoto() {
            if self.taglio.is_some_and(|t| self.testo.fine_parola(self.testo.parola) > t) {
                (self.taglio, self.resta_s) = (None, self.durata());
            }
            if self.conto_s > 0.0 {
                self.conto_s = (self.conto_s - dt).max(0.0);
            } else if self.corre() {
                manca = self.passa_le_parole(dt);
                self.letto_s += dt;
            } else if !self.fermo && !self.finito && self.passo.modo != Modo::DaSolo {
                self.letto_s += dt;
                manca = self.voce_a.is_some();
            }
        }
        let a = self.testo.fine_parola(self.testo.parola);
        self.taglio = (a > self.testo.parola && a as u32 + self.testo.da == self.testo.fine() && !self.testo.tutto()).then_some(a);
        if self.senza_telefono {
            self.avviso_s += dt;
        } else if manca && !self.fermo {
            self.muto_s += dt;
            if self.muto_s >= SENZA_TELEFONO_S {
                (self.senza_telefono, self.avviso_s, self.da_dire) = (true, 0.0, true);
            }
        }
        // Il tempo passato dormendo non è di questo movimento.
        self.testo.segui(dt.min(0.05), SCORRE_TAU_S);
    }

    /// Di nuovo l'avviso, e il telefono si richiama subito.
    fn richiama(&mut self) {
        (self.avviso_s, self.chiesto, self.richiede_s) = (0.0, None, 0.0);
    }

    fn parla_col_telefono(&mut self, dt: f32, cmds: &mut ShellCmdQueue) {
        self.detto_da_s = (self.detto_da_s + dt).min(DICE_S);
        if self.richiede_s > 0.0 {
            self.richiede_s = (self.richiede_s - dt).max(0.0);
            if self.richiede_s == 0.0 {
                // Forse si è perso per strada.
                self.chiesto = None;
            }
        }
        let (mille, qui) = (self.testo.mille(self.finito), if self.finito { self.testo.totale } else { self.testo.qui() });
        // Dietro alla voce il punto lo sa il telefono: gli si dice solo quello che ha fatto la mano.
        let tempo = self.passo.modo != Modo::Voce && (mille.abs_diff(self.detto.0) >= DICE_MILLE || self.detto_da_s >= DICE_S && qui != self.detto.1);
        if (self.da_dire || tempo) && cmds.push(ShellCmd::SendReaderProgress(ReaderProgress { book_id: self.testo.id, offset: qui, progress_permille: mille })).is_ok() {
            (self.detto, self.detto_da_s, self.da_dire) = ((mille, qui), 0.0, false);
        }
        if self.chiesto.is_some() || self.richiede_s > 0.0 {
            return;
        }
        let riga = self.testo.riga();
        if self.prove_prima > 0 && (self.testo.da == 0 || riga >= RIGHE_PRIMA) {
            self.prove_prima = 0;
        }
        let offset = if self.prove_prima > 0 {
            self.testo.da.saturating_sub(BYTE_PRIMA)
        } else if !self.testo.tutto() && self.testo.righe.len() <= riga + RIGHE_DOPO {
            self.testo.fine()
        } else {
            return;
        };
        if cmds.push(ShellCmd::RequestReaderChunk { book_id: self.testo.id, offset }).is_ok() {
            self.prove_prima = self.prove_prima.saturating_sub(1);
            (self.chiesto, self.richiede_s) = (Some(offset), RICHIEDE_S);
        }
    }

    // --- Dal telefono ------------------------------------------------------------------------------

    fn apri(&mut self, meta: &BookMeta, cmds: &mut ShellCmdQueue) {
        let passo = meta.lettura.unwrap_or(Lettura { parole_min: 130, carattere: 22, modo: Modo::AMano });
        self.passo = Lettura { parole_min: passo.parole_min.clamp(40, 400), ..passo };
        self.titolo.clone_from(&meta.title);
        self.testo.apri(meta.book_id, meta.total_bytes, meta.cur_offset.min(meta.total_bytes), alte(passo.carattere), RIGHT - LEFT);
        (self.pagina, self.appena) = (Pagina::Lettura, true);
        // Da leggere non c'è niente: è già finito, e il telefono non ha un seguito da mandare.
        self.finito = self.testo.tutto();
        (self.fermo, self.letto_s, self.toccato_s) = (false, 0.0, 0.0);
        self.conto_s = if passo.modo == Modo::DaSolo { CONTO_S } else { 0.0 };
        (self.taglio, self.voce_a, self.prima) = (None, None, None);
        (self.chiesto, self.richiede_s, self.muto_s, self.senza_telefono) = (None, 0.0, 0.0, false);
        (self.prove_prima, self.debito) = (0, 0);
        (self.detto, self.detto_da_s, self.da_dire) = ((self.testo.mille(false), meta.cur_offset), 0.0, false);
        let _ = cmds.push(ShellCmd::OpenApp { app: AppId::Reader, anchor: (VIEWPORT_CX, VIEWPORT_CY) });
        self.parla_col_telefono(0.0, cmds);
    }

    fn arriva(&mut self, pezzo: &BookTextChunk) {
        // Un pezzo vuoto non risponde a niente: contarlo farebbe richiedere subito lo stesso, senza fine.
        if pezzo.book_id != self.testo.id || pezzo.text.is_empty() {
            return;
        }
        // Uno chiesto a metà di una lettera comincia fino a tre byte dopo.
        if self.chiesto.is_some_and(|chiesto| pezzo.offset.wrapping_sub(chiesto) < 4) {
            (self.chiesto, self.richiede_s) = (None, 0.0);
        }
        (self.muto_s, self.senza_telefono) = (0.0, false);
        let primo = self.testo.vuoto();
        let prima = self.testo.da;
        let messo = self.testo.metti(pezzo.offset, &pezzo.text);
        match messo {
            testo::Messo::Niente => {}
            testo::Messo::Dopo => self.taglio = self.taglio.and_then(|t| t.checked_sub((self.testo.da.saturating_sub(prima)) as usize)),
            testo::Messo::Prima => {
                self.taglio = None;
                if self.prove_prima > 0 {
                    self.prove_prima = 3;
                }
                let debito = core::mem::take(&mut self.debito);
                self.righe(-debito);
            }
        }
        if primo && !self.testo.vuoto() {
            self.testo.accendi(0);
            self.resta_s = self.durata();
        }
        if let Some(voce) = self.voce_a {
            self.senti(voce);
        }
    }

    // --- Quando guardarla --------------------------------------------------------------------------

    /// Mentre si legge la lente resta accesa; se il telefono è sparito, solo per l'avviso.
    pub fn stays_awake(&self) -> bool {
        match self.pagina {
            Pagina::Elenco => false,
            Pagina::Arriva => true,
            Pagina::Lettura if self.fermo || self.finito => false,
            Pagina::Lettura if self.senza_telefono => self.avviso_s < AVVISO_S,
            Pagina::Lettura => self.passo.modo != Modo::AMano || self.toccato_s < A_MANO_S,
        }
    }

    /// Fra quanto cambia qualcosa: la prossima parola, il prossimo numero del conto, il prossimo secondo in alto.
    pub fn look_in_ms(&self) -> Option<u32> {
        let ms = |s: f32| (libm::ceilf(s * 1000.0) as u32).clamp(16, 1000);
        match self.pagina {
            Pagina::Elenco => None,
            Pagina::Arriva => Some(500),
            Pagina::Lettura if self.senza_telefono => Some(300),
            Pagina::Lettura if self.fermo || self.finito => self.chiesto.map(|_| 300),
            Pagina::Lettura if self.testo.vuoto() => Some(300),
            Pagina::Lettura if self.conto_s > 0.0 => {
                let intero = libm::floorf(self.conto_s);
                Some(ms(if intero < self.conto_s { self.conto_s - intero } else { 1.0 }))
            }
            Pagina::Lettura if self.corre() => Some(ms(self.resta_s).min(ms(1.0 - (self.letto_s - libm::floorf(self.letto_s))))),
            Pagina::Lettura => Some(ms(1.0 - (self.letto_s - libm::floorf(self.letto_s)))),
        }
    }

    // --- Il disegno --------------------------------------------------------------------------------

    fn disegna_elenco<B: RenderBackend>(&self, p: &mut StereoPainter<'_, B>, collegato: bool) {
        let voci = self.voci();
        if voci.is_empty() {
            let (parole, sotto) = if collegato { ("Nessun testo", "Aggiungine uno dall'app, in Teleprompter") } else { ("Telefono non collegato", "I testi arrivano da lì") };
            return standby::vuoto(p, Segno::Menu(MenuIcon::Reader), parole, sotto);
        }
        for (n, voce) in voci.into_iter().enumerate() {
            let mut quanto = String::<8>::new();
            let (segno, parola, valore) = match voce {
                Voce::Riprendi => {
                    let _ = write!(quanto, "{}%", (self.testo.mille(false) + 5) / 10);
                    (Segno::Menu(MenuIcon::Reader), self.titolo.as_str(), quanto.as_str())
                }
                Voce::Testo(quale) => {
                    let (nome, quanto) = nome_e_quanto(elenco().1.nth(usize::from(quale)).unwrap_or(""));
                    (Segno::Menu(MenuIcon::Reader), nome, quanto)
                }
                Voce::Modo => (
                    Segno::Menu(MenuIcon::Motion),
                    "Va avanti",
                    match elenco().0 {
                        "mano" => "a mano",
                        "voce" => "con la voce",
                        _ => "da solo",
                    },
                ),
            };
            standby::voce(p, n as f32 - self.rullo.dove(), segno, parola, valore);
        }
    }

    /// Da quanto si legge, cosa succede, a che punto si è.
    fn disegna_testa<B: RenderBackend>(&self, p: &mut StereoPainter<'_, B>) {
        let mut parole = String::<32>::new();
        let s = self.letto_s as u32;
        let _ = if s >= 3600 { write!(parole, "{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { write!(parole, "{:02}:{:02}", s / 60, s % 60) };
        p.draw_big(&parole, LEFT, TESTA_Y, TESTA_H, Cifre::Alte, LIEVE, 255, TextAlign::Left);
        parole.clear();
        let _ = write!(parole, "{}%", (self.testo.mille(self.finito) + 5) / 10);
        p.draw_big(&parole, RIGHT, TESTA_Y, TESTA_H, Cifre::Alte, LIEVE, 255, TextAlign::Right);
        parole.clear();
        let mut luce = PIENA;
        let _ = if self.senza_telefono {
            parole.push_str(AVVISO)
        } else if self.finito {
            parole.push_str("Fine")
        } else if self.fermo {
            parole.push_str("In pausa")
        } else if self.conto_s > 0.0 {
            write!(parole, "Si parte fra {}", libm::ceilf(self.conto_s) as u32).map_err(|_| Default::default())
        } else {
            luce = LIEVE;
            parole.push_str(match self.passo.modo {
                Modo::DaSolo => "Da solo",
                Modo::AMano => "A mano",
                Modo::Voce => "Segue la voce",
            })
        };
        p.draw_big(&parole, VIEWPORT_CX, TESTA_Y, TESTA_H, Cifre::Alte, luce, 255, TextAlign::Center);
    }

    fn disegna_testo<B: RenderBackend>(&self, p: &mut StereoPainter<'_, B>) {
        let testo = &self.testo;
        let (h, passo) = (testo.alte, libm::roundf(testo.alte * PASSO));
        let scrivi = |p: &mut StereoPainter<'_, B>, parole: &str, x: f32, centro: f32, luce: u8| -> f32 {
            if parole.is_empty() {
                0.0
            } else if testo.scrivibile {
                p.draw_big(parole, x, centro + h * 0.5, h, Cifre::Alte, luce, 255, TextAlign::Left)
            } else {
                p.draw_text(parole, x, centro, testo.corpo(), luce, 255, TextAlign::Left);
                p.measure_text(parole, testo.corpo()).0
            }
        };
        let accesa = testo.riga();
        // A pezzi di mezzo punto: più fine non si vede e si ridisegnerebbe per niente.
        let sposta = libm::roundf(testo.dove * passo * 2.0) * 0.5;
        let prima = ((sposta - RIGA_Y) / passo).max(0.0) as usize;
        for n in prima..testo.righe.len() {
            let centro = RIGA_Y + n as f32 * passo - sposta;
            let (cima, fondo) = (centro - h * 0.7, centro + h * 0.8);
            if cima > FONDO {
                break;
            }
            // Le righe che toccano il bordo svaniscono prima di essere tagliate.
            let quanta = (((cima - CIMA).min(FONDO - fondo) + 6.0) / 8.0).clamp(0.0, 1.0);
            let riga = testo.parole_di(n);
            if quanta <= 0.0 || riga.is_empty() {
                continue;
            }
            let (detto, resto) = riga.split_at(testo.parola.saturating_sub(testo.righe[n].start as usize).min(riga.len()));
            let luce = if n == accesa && !self.finito { PIENA } else { MEDIA };
            p.with_opacity(quanta, |p| {
                let x = LEFT + scrivi(p, detto, LEFT, centro, LIEVE);
                scrivi(p, resto, x, centro, luce);
            });
        }
    }
}

impl IoLocalApp for ReaderApp {
    fn id(&self) -> AppId {
        AppId::Reader
    }

    fn capabilities(&self) -> AppCapabilities {
        let muove = match self.pagina {
            Pagina::Elenco => self.rullo.muove(),
            Pagina::Arriva => false,
            Pagina::Lettura => self.testo.scorre(),
        };
        AppCapabilities { continuous_render: muove, ..AppCapabilities::default() }
    }

    /// Fermare e ripartire è subito; quello che fa il telefono aspetta di sapere che non è un doppio clic.
    fn press_waits(&self, _sys: &SystemSnapshot) -> bool {
        self.pagina != Pagina::Lettura || self.passo.modo == Modo::Voce
    }

    fn undo_press(&mut self) {
        let Some(prima) = self.prima.take() else { return };
        (self.pagina, self.scelta, self.fermo, self.conto_s) = (prima.pagina, prima.scelta, prima.fermo, prima.conto_s);
        if prima.parola >= self.testo.da && prima.parola < self.testo.fine() {
            self.testo.parola = (prima.parola - self.testo.da) as usize;
            self.resta_s = prima.resta_s;
        }
        self.rullo.metti(f32::from(prima.scelta));
    }

    fn on_enter(&mut self, _sys: &SystemSnapshot) {
        if !self.appena {
            self.vai_all_elenco();
        }
    }

    fn on_exit(&mut self) {
        // Uscire è fermarsi: rientrando si riprende da qui. Alla voce che ci seguiva pensa il telefono, che vede la pagina chiusa.
        (self.fermo, self.conto_s, self.appena) = (true, 0.0, false);
    }

    fn on_input(&mut self, input: AppInput, _sys: &SystemSnapshot, _anim: &mut DefaultAnimBank, cmds: &mut ShellCmdQueue) {
        match input {
            AppInput::CrownRotate(passi) if passi != 0 => match self.pagina {
                Pagina::Elenco => {
                    let ultima = self.voci().len().saturating_sub(1) as i32;
                    let scelta = (i32::from(self.scelta) + i32::from(passi)).clamp(0, ultima) as u8;
                    if scelta == self.scelta {
                        self.rullo.tira(passi > 0, 0.12);
                    }
                    self.scelta = scelta;
                    self.rullo.vai(f32::from(scelta));
                }
                Pagina::Arriva => {}
                Pagina::Lettura => {
                    self.toccato_s = 0.0;
                    self.righe(i32::from(passi));
                }
            },
            AppInput::CrownPress | AppInput::TempleTap => {
                self.prima = Some(Prima {
                    pagina: self.pagina,
                    scelta: self.scelta,
                    fermo: self.fermo,
                    conto_s: self.conto_s,
                    parola: self.testo.qui(),
                    resta_s: self.resta_s,
                });
                self.toccato_s = 0.0;
                match self.pagina {
                    Pagina::Elenco => self.scegli(cmds),
                    Pagina::Arriva => self.vai_all_elenco(),
                    Pagina::Lettura if self.finito => self.vai_all_elenco(),
                    Pagina::Lettura if self.senza_telefono => self.richiama(),
                    Pagina::Lettura if self.fermo => {
                        self.via(cmds);
                        // Ci si era solo fermati un momento: si riparte subito.
                        self.conto_s = 0.0;
                    }
                    Pagina::Lettura if self.passo.modo == Modo::AMano => self.righe(1),
                    Pagina::Lettura => self.ferma(cmds),
                }
            }
            _ => {}
        }
    }

    fn on_protocol(&mut self, payload: &AppPayload, _sys: &SystemSnapshot, cmds: &mut ShellCmdQueue) {
        let AppPayload::Reader(messaggio) = payload else { return };
        match messaggio {
            ReaderMessage::Meta(meta) => self.apri(meta, cmds),
            ReaderMessage::Chunk(pezzo) => self.arriva(pezzo),
            ReaderMessage::Segui { book_id, offset } if *book_id == self.testo.id && self.passo.modo == Modo::Voce && !self.fermo => self.senti(*offset),
            _ => {}
        }
    }

    fn tick(&mut self, dt_s: f32, sys: &SystemSnapshot, _anim: &mut DefaultAnimBank, cmds: &mut ShellCmdQueue) {
        self.appena = false;
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        // Un respiro lungo dura più di un secondo; di più, la lente era spenta.
        let dt = dt_s.min(2.0);
        match self.pagina {
            Pagina::Elenco => {
                self.rullo.passa(dt_s, sys.motion_mano());
                if !sys.ble_connected {
                    self.chiedi_elenco = true;
                } else if core::mem::take(&mut self.chiedi_elenco) {
                    self.di(dice::ELENCO, 0, cmds);
                }
                let ultima = self.voci().len().saturating_sub(1) as u8;
                if self.scelta > ultima {
                    self.scelta = ultima;
                    self.rullo.vai(f32::from(ultima));
                }
            }
            Pagina::Arriva => {
                self.muto_s += dt;
                if self.muto_s >= SENZA_TELEFONO_S + 4.0 {
                    self.vai_all_elenco();
                }
            }
            Pagina::Lettura => {
                self.toccato_s += dt;
                self.passa(dt);
                self.parla_col_telefono(dt, cmds);
            }
        }
    }

    fn state_hash(&self, hasher: &mut StateHasher) {
        hasher.write_u32(u32::from_le_bytes([
            self.pagina as u8,
            self.scelta,
            u8::from(self.fermo) | u8::from(self.finito) << 1 | u8::from(self.senza_telefono) << 2 | u8::from(self.muto_s >= SENZA_TELEFONO_S) << 3,
            libm::ceilf(self.conto_s) as u8,
        ]));
        match self.pagina {
            Pagina::Elenco => {
                hasher.write_f32_quantized(self.rullo.dove(), 0.004);
                hasher.write_u32(board().revision());
            }
            Pagina::Arriva => {}
            Pagina::Lettura => {
                hasher.write_u32(self.testo.id);
                hasher.write_u32(self.testo.qui());
                hasher.write_u32(self.testo.fine());
                hasher.write_u32(self.letto_s as u32);
                hasher.write_f32_quantized(self.testo.dove - self.testo.riga() as f32, 0.5 / (self.testo.alte * PASSO));
            }
        }
    }

    fn render<B: RenderBackend>(&mut self, painter: &mut StereoPainter<'_, B>, sys: &SystemSnapshot, _anim: &mut DefaultAnimBank, _hits: &mut HitTable<32>) {
        let segno = Segno::Menu(MenuIcon::Reader);
        match self.pagina {
            Pagina::Elenco => self.disegna_elenco(painter, sys.ble_connected),
            Pagina::Arriva if self.muto_s >= SENZA_TELEFONO_S => standby::vuoto(painter, segno, AVVISO, "Apri l'app Occhiali e riprova"),
            Pagina::Arriva => standby::vuoto(painter, segno, "Un attimo", ""),
            Pagina::Lettura if self.testo.vuoto() => {
                let parole = if self.finito { "Fine" } else if self.senza_telefono { AVVISO } else { "Un attimo" };
                standby::vuoto(painter, segno, parole, &self.titolo);
            }
            Pagina::Lettura => {
                self.disegna_testa(painter);
                self.disegna_testo(painter);
            }
        }
    }
}
