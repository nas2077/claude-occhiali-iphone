//! Claude sopra quello che si sta guardando: un riquadro coi bordi curvi in fondo alla lente, col suo segno in mezzo alla
//! linea di sotto, come quello di RayNeo. Non è un'app: la pagina dietro resta dov'è e va avanti, e il riquadro cresce con
//! le parole e se ne va da solo.

use core::fmt::Write;

use heapless::String;
use io_local_anim::{Spring1D, SpringPreset};
use io_local_app_sdk::{AppId, AppInput, DashboardAction, DashboardActionKind, ShellCmd, ShellCmdQueue, SystemSnapshot};
use io_local_bt::dashboard_wire::{FIELD_DRAFT, FIELD_LAST_ANSWER, FIELD_STATUS};
use io_local_ui::grande::{self, Cifre};
use io_local_ui::motion::{ListeningMark, MotionPolicy};
use io_local_ui::standby;
use io_local_ui::{RectF, RenderBackend, StateHasher, StereoPainter, TextAlign, VIEWPORT_H, VisualProps, luma};

use crate::board;
use crate::board::Voice;

/// Una maiuscola nel riquadro e il passo fra le righe.
const H: f32 = 15.0;
const PASSO: f32 = 25.0;
/// Il riquadro: la linea di sotto, dove sta il segno; il suo mezzo; quanto è largo al massimo e al minimo.
const FONDO: f32 = 204.0;
const MEZZO: f32 = 270.0;
const LARGO: f32 = 508.0;
const STRETTO: f32 = 130.0;
/// Da dove si apre, attorno al segno.
const CHIUSO: f32 = 44.0;
/// Il bianco ai lati delle parole, sopra la prima riga, e quanto è alto con una riga sola.
const LATO: f32 = 16.0;
const SOPRA: f32 = 17.0;
const UNA: f32 = 58.0;
/// Quanto nero gli resta attorno, che lo stacca dalla pagina.
const STACCO: f32 = 7.0;
/// Quante righe si vedono insieme: le altre si scorrono con la rotella. In cammino due: la svolta e i metri restano in vista.
const RIGHE: usize = 4;
const RIGHE_STRADA: usize = 2;
/// Le lettere di una risposta che compaiono in un secondo.
const SCRIVE: f32 = 80.0;
const ATTESA_S: f32 = 4.0;
/// Il telefono manda la domanda da solo appena uno smette di parlare. Se dopo tanto è ancora lì, la si manda da qui.
const PARTE_S: f32 = 0.7;
const PENSA_S: f32 = 60.0;
/// Il telefono può sparire un attimo e tornare: da qui in poi non torna.
const PERSO_S: f32 = 2.0;
const COMPARE_S: f32 = 0.2;
/// Quello che scrive il telefono mentre l'IA pensa.
const PENSO: &str = "Ci penso...";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Fase {
    #[default]
    Chiusa,
    /// Il telefono non ha ancora risposto al doppio clic.
    Chiesto,
    Ascolto,
    /// Ha smesso di ascoltare e cerca le parole.
    Capisco,
    /// Le parole capite tutte: partono da sole.
    Detto,
    Penso,
    Risposta,
    Avviso,
}

#[derive(Debug, Clone)]
pub struct Assistente {
    fase: Fase,
    /// Quella disegnata: mentre se ne va resta l'ultima.
    vista: Fase,
    /// Da quando ci sono queste parole: appena cambiate, compaiono piano.
    parole_s: f32,
    /// Chiamata a voce: la risposta arriva da [`Self::dice`], non dal cruscotto.
    a_voce: bool,
    /// L'avviso che c'era già prima di chiedere: non è la risposta a questa domanda.
    vecchio: String<96>,
    /// Da quanto il telefono non c'è.
    perso_s: f32,
    /// Da quanto dura la fase, e quanto resta prima di andarsene.
    da_s: f32,
    resta_s: f32,
    /// Quanto è aperto il riquadro.
    alta: Spring1D,
    larga: Spring1D,
    /// Il saluto e la domanda capita: restano sopra la risposta.
    saluto: String<64>,
    domanda: String<240>,
    /// Ha sentito parlare: sotto il saluto c'è posto per le parole.
    sentito: bool,
    /// La rotella ha preso in mano lo scorrere.
    a_mano: bool,
    /// Le righe comparse finora.
    quante: u8,
    /// La prima riga che si vede, e dove sta arrivando.
    riga: u8,
    scorre: Spring1D,
    parole: String<240>,
    /// Le risposte arrivate prima di questa domanda.
    risposte: u32,
    /// Il telefono ha detto che ci pensa: quando smette di dirlo, la risposta c'è.
    pensava: bool,
    voce: ListeningMark,
    barre: [u8; 3],
    /// Si sente parlare adesso: le barre si muovono.
    parla: bool,
    /// La domanda è già stata mandata da qui.
    partita: bool,
    /// Quante righe ci sono in tutto, comparse o no.
    tutte: u8,
    /// Quando è stato chiamato non c'era una strada: se parte adesso, è la risposta.
    senza_strada: bool,
}

impl Default for Assistente {
    fn default() -> Self {
        Self::new()
    }
}

impl Assistente {
    pub const fn new() -> Self {
        Self {
            fase: Fase::Chiusa,
            vista: Fase::Chiusa,
            parole_s: 0.0,
            a_voce: false,
            vecchio: String::new(),
            perso_s: 0.0,
            da_s: 0.0,
            resta_s: 0.0,
            alta: Spring1D::new(0.0, SpringPreset::Sheet),
            larga: Spring1D::new(CHIUSO, SpringPreset::Sheet),
            saluto: String::new(),
            domanda: String::new(),
            sentito: false,
            a_mano: false,
            quante: 0,
            riga: 0,
            scorre: Spring1D::new(0.0, SpringPreset::Sheet),
            parole: String::new(),
            risposte: 0,
            pensava: false,
            voce: ListeningMark::new(),
            barre: [ListeningMark::REST; 3],
            parla: false,
            partita: false,
            tutte: 0,
            senza_strada: false,
        }
    }

    pub fn aperta(&self) -> bool {
        self.fase != Fase::Chiusa
    }

    /// Quanti punti di lente copre adesso, dal basso.
    pub fn alta(&self) -> f32 {
        let alta = self.alta.value();
        if alta < 1.0 { 0.0 } else { alta + STACCO + VIEWPORT_H - FONDO }
    }

    /// E quanto è largo, col nero attorno.
    pub fn larga(&self) -> f32 {
        self.larga.value() + 2.0 * STACCO
    }

    pub fn si_muove(&self) -> bool {
        !self.alta.is_settled(Spring1D::DEFAULT_EPS) || !self.larga.is_settled(Spring1D::DEFAULT_EPS) || self.scrive() || !self.scorre.is_settled(Spring1D::DEFAULT_EPS) || self.aperta() && (self.parole_s < COMPARE_S || !matches!(self.fase, Fase::Ascolto | Fase::Risposta | Fase::Avviso) || self.fase == Fase::Ascolto && self.parla)
    }

    fn passa(&mut self, fase: Fase) {
        if self.fase != fase {
            self.fase = fase;
            self.da_s = 0.0;
        }
        if fase != Fase::Chiusa {
            // Fra il doppio clic e l'ascolto le parole sono le stesse.
            if self.vista != fase && !(self.vista == Fase::Chiesto && fase == Fase::Ascolto) {
                self.parole_s = 0.0;
            }
            self.vista = fase;
        }
    }

    fn scrivi(&mut self, parole: &str) {
        copia(&mut self.parole, parole);
        self.a_mano = false;
    }

    /// Una conversazione nuova: niente di quella di prima.
    fn da_capo(&mut self, saluto: &str) {
        copia(&mut self.saluto, saluto);
        self.domanda.clear();
        self.parole.clear();
        self.sentito = false;
        self.a_mano = false;
        self.riga = 0;
        self.scorre.snap(0.0);
        self.parole_s = 0.0;
    }

    /// La risposta sta ancora comparendo.
    fn scrive(&self) -> bool {
        self.fase == Fase::Risposta && !self.a_mano && self.svelate() < self.parole.len()
    }

    fn svelate(&self) -> usize {
        if self.vista == Fase::Risposta && self.fase == Fase::Risposta && !self.a_mano { (self.da_s * SCRIVE) as usize } else { self.parole.len() }
    }

    /// Tutte le righe che ci sono adesso, dall'alto: il numero, le parole, e che cosa sono.
    fn righe(&self, mut a: impl FnMut(usize, &str, Riga)) {
        let max = LARGO - 2.0 * LATO;
        let mut n = 0;
        if self.vista != Fase::Avviso && !self.saluto.is_empty() {
            n += grande::a_capo(&self.saluto, H, max, |i, parole| a(i, parole, Riga::Saluto));
        }
        if matches!(self.vista, Fase::Ascolto | Fase::Capisco | Fase::Detto | Fase::Penso | Fase::Risposta) {
            let da = n;
            n += grande::a_capo(&self.domanda, H, max, |i, parole| a(da + i, parole, Riga::Domanda));
        }
        match self.vista {
            Fase::Risposta | Fase::Avviso => {
                let svelate = self.svelate();
                grande::a_capo(&self.parole, H, max, |i, parole| {
                    // Le parole arrivano intere, una dopo l'altra.
                    let prima = parole.as_ptr() as usize - self.parole.as_ptr() as usize;
                    a(n + i, parole, Riga::Risposta(svelate.saturating_sub(prima)));
                });
            }
            Fase::Detto | Fase::Penso => a(n, "", Riga::Attesa),
            Fase::Ascolto | Fase::Capisco if self.sentito => a(n, "", Riga::Attesa),
            _ => {}
        }
    }

    /// Quante righe sono comparse e quante ce ne saranno, la più larga di quelle comparse, e dove comincia la risposta.
    fn misura(&self) -> (usize, usize, f32, usize) {
        let (mut quante, mut tutte, mut larga, mut risposta) = (0, 0, 0.0f32, 0);
        self.righe(|n, parole, riga| {
            tutte = n + 1;
            match riga {
                Riga::Risposta(0) => return,
                Riga::Risposta(_) => {}
                _ => risposta = n + 1,
            }
            quante = n + 1;
            larga = larga.max(grande::larga(parole, Cifre::Alte, H));
        });
        (quante, tutte, larga, risposta)
    }

    fn posto(&self) -> usize {
        if board().nav().is_empty() { RIGHE } else { RIGHE_STRADA }
    }

    /// Il tempo per leggere: due secondi per accorgersene, poi una quindicina di lettere al secondo.
    fn da_leggere(&self) -> f32 {
        (3.0 + self.parole.len() as f32 / 14.0).clamp(5.0, 22.0)
    }

    fn di(&mut self, kind: DashboardActionKind, cmds: &mut ShellCmdQueue) -> bool {
        cmds.push(ShellCmd::SendDashboardAction(DashboardAction { kind, index: 0, rev: 0, arg: 0 })).is_ok()
    }

    fn avvisa(&mut self, parole: &str) {
        self.scrivi(parole);
        self.riga = 0;
        self.scorre.snap(0.0);
        self.passa(Fase::Avviso);
        self.da_s = 0.0;
        self.resta_s = 4.0;
    }

    /// Due clic: ascolta. Già aperta, comincia una domanda nuova.
    pub fn chiama(&mut self, sys: &SystemSnapshot, cmds: &mut ShellCmdQueue) {
        self.senza_strada = board().nav().is_empty();
        self.risposte = board().risposte();
        self.pensava = false;
        self.a_voce = false;
        self.partita = false;
        // Le parole di una domanda di prima non sono l'inizio di questa.
        crate::update_feed(FIELD_DRAFT, b"");
        self.vecchio.clear();
        let _ = self.vecchio.push_str(board().text(FIELD_STATUS).unwrap_or(""));
        self.voce = ListeningMark::new();
        let mut saluto = String::<64>::new();
        let nome = board().nome();
        let _ = if nome.is_empty() { write!(saluto, "Ciao, parla pure") } else { write!(saluto, "Ciao {nome}, parla pure") };
        self.da_capo(&saluto);
        if !sys.ble_connected {
            return self.avvisa("Telefono non collegato.");
        }
        if !self.di(DashboardActionKind::Listen, cmds) {
            return self.avvisa("Occupato, riprova.");
        }
        self.passa(Fase::Chiesto);
        self.da_s = 0.0;
    }

    /// Chiamato a voce: il telefono dice che ci pensa, e poi la risposta.
    pub fn dice(&mut self, parole: &str) {
        if !self.aperta() {
            self.senza_strada = board().nav().is_empty();
        }
        if parole.ends_with("...") && parole.len() < 24 {
            if parole.starts_with("go on") {
                // Ha sentito il nome e nient'altro.
                self.da_capo("");
                self.scrivi("Dimmi.");
                self.passa(Fase::Avviso);
                self.resta_s = 8.0;
            } else {
                self.da_capo("Ci penso");
                self.a_voce = true;
                self.passa(Fase::Penso);
            }
        } else {
            self.da_capo("");
            self.scrivi(parole);
            self.passa(Fase::Risposta);
            self.resta_s = self.da_leggere();
        }
        self.da_s = 0.0;
    }

    /// Se ne va, e il telefono smette di ascoltare.
    pub fn chiudi(&mut self, cmds: &mut ShellCmdQueue) {
        if matches!(self.fase, Fase::Chiesto | Fase::Ascolto | Fase::Capisco | Fase::Detto) {
            self.di(DashboardActionKind::DiscardDraft, cmds);
        }
        self.passa(Fase::Chiusa);
    }

    pub fn spegni(&mut self) {
        self.fase = Fase::Chiusa;
        self.vista = Fase::Chiusa;
        self.alta.snap(0.0);
        self.larga.snap(CHIUSO);
    }

    /// Un gesto mentre è aperta: è suo, e la pagina sotto non lo vede.
    pub fn gesto(&mut self, input: AppInput, cmds: &mut ShellCmdQueue) {
        match (input, self.fase) {
            (AppInput::CrownPress, Fase::Ascolto) => {
                self.di(DashboardActionKind::StopListening, cmds);
            }
            (AppInput::CrownPress, _) => self.chiudi(cmds),
            (AppInput::CrownRotate(passi), Fase::Risposta) => {
                self.a_mano = true;
                let ultima = (self.tutte as usize).saturating_sub(self.posto()) as i16;
                self.riga = (self.riga as i16 + passi).clamp(0, ultima) as u8;
                self.scorre.set_target(self.riga as f32);
                self.resta_s = self.da_leggere();
            }
            // Girare butta via quello che si stava dicendo.
            (AppInput::CrownRotate(_), _) => self.chiudi(cmds),
            _ => {}
        }
    }

    /// Dà vero finché serve: la lente resta accesa.
    pub fn tick(&mut self, dt_s: f32, sys: &SystemSnapshot, cmds: &mut ShellCmdQueue) {
        self.da_s += dt_s;
        self.parole_s += dt_s;
        let board = board();
        let testo = |campo| board.text(campo).unwrap_or("");
        if self.aperta() {
            crate::board_mut().stato_letto = true;
            if self.senza_strada && !board.nav().is_empty() {
                self.senza_strada = false;
                let _ = cmds.push(ShellCmd::OpenApp { app: AppId::Nav, anchor: (MEZZO, FONDO) });
            }
            let (bozza, stato) = (testo(FIELD_DRAFT), testo(FIELD_STATUS));
            // Le parole compaiono mentre si dicono.
            if !bozza.is_empty() && matches!(self.fase, Fase::Ascolto | Fase::Capisco | Fase::Detto | Fase::Penso) && self.domanda.as_str() != bozza {
                copia(&mut self.domanda, bozza);
                self.sentito = true;
            }
            match board.voice() {
                Voice::Listening if !self.a_voce && matches!(self.fase, Fase::Chiesto | Fase::Capisco | Fase::Ascolto) => self.passa(Fase::Ascolto),
                Voice::Thinking if matches!(self.fase, Fase::Ascolto) => self.passa(Fase::Capisco),
                Voice::Listening | Voice::Thinking => {}
                _ => match self.fase {
                    // Domanda già partita, o già risposta, fra un passo e l'altro.
                    Fase::Ascolto | Fase::Capisco | Fase::Detto if stato == PENSO || bozza.is_empty() && board.risposte() != self.risposte => self.passa(Fase::Penso),
                    Fase::Chiesto | Fase::Ascolto | Fase::Capisco if !bozza.is_empty() => {
                        copia(&mut self.domanda, bozza);
                        self.passa(Fase::Detto);
                    }
                    Fase::Detto if bozza.is_empty() => {
                        self.pensava = false;
                        self.passa(Fase::Penso);
                    }
                    Fase::Detto if self.da_s > PARTE_S && !self.partita => {
                        self.partita = self.di(DashboardActionKind::SendDraft, cmds);
                    }
                    // Un attimo di silenzio fra l'ascolto e le parole è normale; di più vuol dire che non c'è niente.
                    Fase::Ascolto | Fase::Capisco if self.da_s > 0.8 => {
                        if stato.is_empty() {
                            self.avvisa("Non ho sentito niente.");
                        } else {
                            self.avvisa(stato);
                        }
                    }
                    Fase::Chiesto if !stato.is_empty() && stato != PENSO && (stato != self.vecchio.as_str() || self.da_s > ATTESA_S) => self.avvisa(stato),
                    Fase::Chiesto if self.da_s > ATTESA_S => self.avvisa("Il telefono non risponde."),
                    _ => {}
                },
            }
            self.perso_s = if sys.ble_connected { 0.0 } else { self.perso_s + dt_s };
            if self.perso_s > PERSO_S && matches!(self.fase, Fase::Chiesto | Fase::Ascolto | Fase::Capisco | Fase::Detto | Fase::Penso) {
                self.avvisa("Telefono scollegato.");
            }
            match self.fase {
                Fase::Penso if self.a_voce => {
                    if self.da_s > PENSA_S {
                        self.avvisa("Nessuna risposta.");
                    }
                }
                Fase::Penso => {
                    let finito = self.pensava && stato.is_empty();
                    self.pensava |= stato == PENSO;
                    if board.risposte() != self.risposte || finito {
                        self.scrivi(testo(FIELD_LAST_ANSWER));
                        self.passa(Fase::Risposta);
                        self.resta_s = self.da_leggere();
                    } else if !stato.is_empty() && stato != PENSO && (self.pensava || self.da_s > 0.6) {
                        self.avvisa(stato);
                    } else if self.da_s > PENSA_S {
                        self.avvisa("Nessuna risposta.");
                    }
                }
                Fase::Risposta | Fase::Avviso => {
                    self.resta_s -= dt_s;
                    if self.resta_s <= 0.0 {
                        self.chiudi(cmds);
                    }
                }
                _ => {}
            }
            if self.fase == Fase::Ascolto && sys.speech_level > 0 {
                self.voce.heard(sys.now_ms as _, sys.speech_level);
            }
            self.sentito |= self.fase == Fase::Ascolto && self.voce.speaking_at(sys.now_ms as _);
            self.parla = self.voce.speaking_at(sys.now_ms as _);
            self.barre = self.voce.bars(sys.now_ms as _, sys.motion_mano());
        }
        let (quante, tutte, larga, risposta) = self.misura();
        self.quante = quante as u8;
        self.tutte = tutte as u8;
        if self.aperta() {
            let posto = self.posto();
            if !self.a_mano {
                // Le parole nuove salgono da sotto, finché la risposta non comincia dalla prima riga.
                self.riga = quante.saturating_sub(posto).min(if self.vista == Fase::Risposta { risposta } else { quante }) as u8;
                self.scorre.set_target(self.riga as f32);
            }
            self.alta.set_target(UNA + (quante.clamp(1, posto) - 1) as f32 * PASSO);
            self.larga.set_target((larga + 2.0 * LATO).clamp(STRETTO, LARGO));
        } else {
            self.alta.set_target(0.0);
            self.larga.set_target(CHIUSO);
        }
        self.alta.step(dt_s);
        self.larga.step(dt_s);
        self.scorre.step(dt_s);
        for molla in [&mut self.alta, &mut self.larga, &mut self.scorre] {
            if sys.motion_mano() == MotionPolicy::Reduced || molla.is_settled(Spring1D::DEFAULT_EPS) {
                molla.snap(molla.target());
            }
        }
    }

    pub fn state_hash(&self, h: &mut StateHasher) {
        h.write_u8(self.vista as u8);
        h.write_u8(self.riga);
        h.write_u8(self.quante);
        h.write_str(&self.saluto);
        h.write_str(&self.domanda);
        h.write_str(&self.parole);
        h.write_f32_quantized(self.larga.value(), 0.25);
        h.write_bytes(&self.barre);
        h.write_f32_quantized(self.alta.value(), 0.25);
    }

    pub fn render<B: RenderBackend>(&self, painter: &mut StereoPainter<'_, B>) {
        let (alta, larga) = (self.alta.value(), self.larga.value());
        if alta < 1.0 {
            return;
        }
        let apre = (alta / UNA).clamp(0.0, 1.0);
        let (sinistra, destra, cima) = (MEZZO - larga * 0.5, MEZZO + larga * 0.5, FONDO - alta);
        painter.fill_rect(RectF::from_min_max(sinistra - STACCO, cima - STACCO, destra + STACCO, VIEWPORT_H + 40.0), 16.0, luma::BG, 255);
        painter.with_opacity(apre, |p| {
            p.stroke_rect(RectF::from_min_max(sinistra, cima, destra, FONDO), 11.0f32.min(alta * 0.5), 1.6, 125, 255);
            // La linea di sotto si apre attorno al segno.
            p.fill_rect(RectF::from_min_max(MEZZO - 22.0, FONDO - 3.0, MEZZO + 22.0, FONDO + 3.0), 0.0, luma::BG, 255);
            // Mentre aspetta e mentre pensa il segno respira.
            let onda = 0.5 - 0.5 * libm::cosf(self.da_s * core::f32::consts::TAU / 1.2);
            let respiro = if matches!(self.vista, Fase::Chiesto | Fase::Capisco | Fase::Detto | Fase::Penso) { 1.0 - 0.16 * onda } else { 1.0 };
            standby::marchio(p, MEZZO, FONDO, 26.0 * respiro * (0.5 + 0.5 * apre), 255, 255);

            p.push_clip(RectF::from_min_max(sinistra + 3.0, cima + 3.0, destra - 3.0, FONDO - 15.0));
            let (x, su, posto) = (sinistra + LATO, self.scorre.value(), self.posto() as f32);
            let fondo = (f32::from(self.tutte) - posto).max(0.0);
            // Finché si parla le parole sono accese; quando arriva la risposta la domanda si fa da parte.
            let detto = if matches!(self.vista, Fase::Penso | Fase::Risposta) { 165.0 } else { 255.0 };
            self.righe(|n, parole, riga| {
                let n = n as f32 - su;
                // Quella che esce si spegne prima di essere tagliata, e dove ce n'è ancora l'ultima è più tenue.
                let ancora = if self.vista == Fase::Risposta { (fondo - su).clamp(0.0, 1.0) * (n - posto + 2.0).clamp(0.0, 1.0) } else { 0.0 };
                let resta = (1.0 - 0.55 * ancora) * (1.0 - (-n).max(n - (posto - 1.0)).max(0.0) * 1.6).clamp(0.0, 1.0);
                if resta <= 0.0 {
                    return;
                }
                let base = cima + SOPRA + H + n * PASSO;
                let mut scrivi = |parole: &str, luce: f32| {
                    p.draw_big(parole, x, base, H, Cifre::Alte, (luce * resta) as u8, 255, TextAlign::Left);
                };
                match riga {
                    Riga::Saluto => scrivi(parole, 255.0),
                    Riga::Domanda => scrivi(parole, detto),
                    Riga::Risposta(svelate) if svelate >= parole.len() => scrivi(parole, 255.0),
                    Riga::Risposta(svelate) => {
                        let fin_qui = parole.char_indices().take_while(|(i, _)| *i <= svelate).filter(|(_, c)| *c == ' ').last().map_or(0, |(i, _)| i);
                        scrivi(&parole[..fin_qui], 255.0);
                    }
                    Riga::Attesa if self.vista == Fase::Ascolto => {
                        let layer = VisualProps::IDENTITY.with_offset(x + 12.0, base - H * 0.5).with_scale(1.7);
                        p.with_layer(layer, |p| ListeningMark::draw(p, self.barre, 0.0, 0.0, 200));
                    }
                    Riga::Attesa => {
                        for punto in 0..3 {
                            let passa = 0.5 + 0.5 * libm::sinf(self.da_s * 6.0 - punto as f32 * 0.9);
                            p.fill_circle(x + 3.0 + punto as f32 * 10.0, base - 4.0, 2.4, ((70.0 + 150.0 * passa) * resta) as u8, 255);
                        }
                    }
                }
            });
            p.pop_clip();
        });
    }
}

/// Che cosa dice una riga del riquadro. Della risposta, quanti byte sono già comparsi.
#[derive(Clone, Copy)]
enum Riga {
    Saluto,
    Domanda,
    Risposta(usize),
    Attesa,
}

fn copia<const N: usize>(dove: &mut String<N>, parole: &str) {
    dove.clear();
    for c in parole.chars() {
        if dove.push(c).is_err() {
            break;
        }
    }
}
