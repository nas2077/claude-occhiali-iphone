#![cfg_attr(not(test), no_std)]
//! Il navigatore (`AppId::Nav`): a sinistra le vie attorno con la strada da fare, a destra la prossima svolta, quanto manca e
//! quando si arriva. Senza una strada resta la mappa di dove si è.
//!
//! - La rotella avvicina e allontana la mappa.
//! - Un clic apre l'elenco: finire il percorso, cercare un posto a voce, i posti di sempre, e con che cosa ci si muove.
//! - La mappa gira con la strada, mai con la testa.
//!
//! Tutto arriva dal telefono con le parole del cruscotto (`FIELD_NAV*`); a lui si dice cosa si è scelto con
//! [`DashboardActionKind::Mappa`].

mod disegno;

#[cfg(test)]
mod tests;

use heapless::Vec;
use io_local_anim::DefaultAnimBank;
use io_local_app_dashboard::{FIELD_DRAFT, FIELD_NAV_PLACES, FIELD_STATUS, Voice, board, update_feed};
use io_local_app_sdk::{
    AppCapabilities, AppId, AppInput, DashboardAction, DashboardActionKind, IoLocalApp, ShellCmd, ShellCmdQueue, SystemSnapshot,
};
use io_local_ui::rullo::Rullo;
use io_local_ui::{HitTable, RenderBackend, StateHasher, StereoPainter};

/// Quanti livelli di vicinanza ha la mappa, dal più vicino, e da quale si parte.
pub const VICINANZE: u8 = 4;
const DI_SERIE: u8 = 1;
/// Quanti posti si mostrano.
pub const POSTI: usize = 6;
/// Ogni quanto si ripete al telefono che la pagina è aperta: se smette di sentirlo smette di mandare la mappa.
const RIDICE_S: f32 = 40.0;
/// Quanto si aspettano i posti cercati.
const CERCA_S: f32 = 20.0;

/// Gli argomenti di `Mappa`.
mod dice {
    pub const APERTA: u8 = 1;
    pub const MEZZO: u8 = 2;
    pub const VAI: u8 = 3;
    pub const FINE: u8 = 4;
    pub const CERCA: u8 = 5;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Pagina {
    #[default]
    Mappa,
    Elenco,
    /// Si sta cercando un posto a voce, e poi si sceglie fra quelli trovati.
    Cerca,
}

/// Una riga dell'elenco.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Voce {
    Fine,
    Cerca,
    Posto(u8),
    Mezzo,
}

type Voci = Vec<Voce, { POSTI + 3 }>;

#[derive(Debug, Clone)]
pub struct NavApp {
    pagina: Pagina,
    scelta: u8,
    rullo: Rullo,
    /// 0 è la più vicina.
    vicino: u8,
    ridice_s: f32,
    /// Da quanto si cerca, e se il telefono ha cominciato ad ascoltare.
    cerca_s: f32,
    ascoltato: bool,
    prima: (Pagina, u8),
}

impl Default for NavApp {
    fn default() -> Self {
        Self::new_standby()
    }
}

/// I posti fra cui scegliere, e quello che si era cercato per averli.
fn posti() -> (&'static str, impl Iterator<Item = &'static str>) {
    let mut parti = board().text(FIELD_NAV_PLACES).unwrap_or("").split('\u{1f}');
    let cercato = parti.next().unwrap_or("");
    (cercato, parti.filter(|posto| !posto.is_empty()).take(POSTI))
}

fn in_viaggio() -> bool {
    !board().nav().is_empty()
}

impl NavApp {
    pub fn new_standby() -> Self {
        Self {
            pagina: Pagina::Mappa,
            scelta: 0,
            rullo: Rullo::at(0.0),
            vicino: DI_SERIE,
            ridice_s: 0.0,
            cerca_s: 0.0,
            ascoltato: false,
            prima: (Pagina::Mappa, 0),
        }
    }

    fn voci(&self) -> Voci {
        let mut voci = Voci::new();
        let quanti = posti().1.count() as u8;
        if self.pagina == Pagina::Cerca {
            voci.extend((0..quanti).map(Voce::Posto));
            return voci;
        }
        if in_viaggio() {
            let _ = voci.push(Voce::Fine);
        }
        let _ = voci.push(Voce::Cerca);
        // Quelli trovati cercando restano di quella ricerca.
        if posti().0.is_empty() {
            voci.extend((0..quanti).map(Voce::Posto));
        }
        let _ = voci.push(Voce::Mezzo);
        voci
    }

    /// Cosa sta succedendo mentre si cerca un posto.
    fn cercando(&self) -> bool {
        self.pagina == Pagina::Cerca && posti().0.is_empty()
    }

    fn di(&self, arg: u8, index: u8, cmds: &mut ShellCmdQueue) {
        let _ = cmds.push(ShellCmd::SendDashboardAction(DashboardAction { kind: DashboardActionKind::Mappa, index, rev: 0, arg }));
    }

    fn smetti(&self, cmds: &mut ShellCmdQueue) {
        if self.cercando() {
            let _ = cmds.push(ShellCmd::SendDashboardAction(DashboardAction { kind: DashboardActionKind::DiscardDraft, index: 0, rev: 0, arg: 0 }));
        }
    }

    fn apri(&mut self, pagina: Pagina) {
        self.pagina = pagina;
        self.scelta = 0;
        self.rullo.metti(0.0);
    }

    fn premi(&mut self, cmds: &mut ShellCmdQueue) {
        self.prima = (self.pagina, self.scelta);
        if self.cercando() {
            // Basta così: quello che ha sentito finora.
            if board().voice() == Voice::Listening {
                let _ = cmds.push(ShellCmd::SendDashboardAction(DashboardAction { kind: DashboardActionKind::StopListening, index: 0, rev: 0, arg: 0 }));
            } else {
                self.smetti(cmds);
                self.apri(Pagina::Mappa);
            }
            return;
        }
        if self.pagina == Pagina::Mappa {
            return self.apri(Pagina::Elenco);
        }
        match self.voci().get(usize::from(self.scelta)) {
            Some(Voce::Fine) => self.di(dice::FINE, 0, cmds),
            Some(Voce::Cerca) => {
                self.di(dice::CERCA, 0, cmds);
                // Né i posti né le parole di prima c'entrano con questa ricerca.
                update_feed(FIELD_NAV_PLACES, b"");
                update_feed(FIELD_DRAFT, b"");
                self.apri(Pagina::Cerca);
                (self.cerca_s, self.ascoltato) = (0.0, false);
                return;
            }
            Some(Voce::Posto(quale)) => self.di(dice::VAI, *quale, cmds),
            // Resta aperto: si vede cambiare.
            Some(Voce::Mezzo) => return self.di(dice::MEZZO, 0, cmds),
            None => {}
        }
        self.apri(Pagina::Mappa);
    }

    /// Con una strada da seguire, o mentre si parla, la lente resta accesa.
    pub fn stays_awake(&self) -> bool {
        in_viaggio() || self.cercando()
    }
}

impl IoLocalApp for NavApp {
    fn id(&self) -> AppId {
        AppId::Nav
    }

    fn capabilities(&self) -> AppCapabilities {
        AppCapabilities { continuous_render: self.pagina != Pagina::Mappa && self.rullo.muove(), ..AppCapabilities::default() }
    }

    /// Aprire e chiudere l'elenco è subito; quello che fa il telefono aspetta di sapere che non è un doppio clic.
    fn press_waits(&self, _sys: &SystemSnapshot) -> bool {
        self.pagina != Pagina::Mappa
    }

    fn undo_press(&mut self) {
        let (pagina, scelta) = self.prima;
        self.apri(pagina);
        self.scelta = scelta;
        self.rullo.metti(f32::from(scelta));
    }

    fn on_enter(&mut self, _sys: &SystemSnapshot) {
        self.apri(Pagina::Mappa);
        self.ridice_s = 0.0;
    }

    fn on_input(&mut self, input: AppInput, _sys: &SystemSnapshot, _anim: &mut DefaultAnimBank, cmds: &mut ShellCmdQueue) {
        match input {
            AppInput::CrownRotate(passi) if passi != 0 => {
                if self.pagina == Pagina::Mappa {
                    self.vicino = (i32::from(self.vicino) + i32::from(passi)).clamp(0, i32::from(VICINANZE) - 1) as u8;
                    return;
                }
                let ultima = self.voci().len().saturating_sub(1) as i32;
                let scelta = (i32::from(self.scelta) + i32::from(passi)).clamp(0, ultima) as u8;
                if scelta == self.scelta {
                    self.rullo.tira(passi > 0, 0.12);
                }
                self.scelta = scelta;
                self.rullo.vai(f32::from(scelta));
            }
            AppInput::CrownPress | AppInput::TempleTap => self.premi(cmds),
            _ => {}
        }
    }

    fn tick(&mut self, dt_s: f32, sys: &SystemSnapshot, _anim: &mut DefaultAnimBank, cmds: &mut ShellCmdQueue) {
        self.rullo.passa(dt_s, sys.motion_mano());
        let ultima = self.voci().len().saturating_sub(1) as u8;
        if self.scelta > ultima {
            self.scelta = ultima;
            self.rullo.vai(f32::from(ultima));
        }
        if !sys.ble_connected {
            self.ridice_s = 0.0;
        } else if self.ridice_s <= 0.0 {
            self.di(dice::APERTA, 0, cmds);
            self.ridice_s = RIDICE_S;
        } else {
            self.ridice_s -= dt_s;
        }
        if self.cercando() {
            let sente = matches!(board().voice(), Voice::Listening | Voice::Thinking);
            self.ascoltato |= sente;
            self.cerca_s = if sente { 0.0 } else { self.cerca_s + dt_s };
            // Il telefono ha detto perché non va, o non risponde: lo si legge un momento e si torna alla mappa.
            let stato = board().text(FIELD_STATUS).unwrap_or("");
            let detto_perche = self.ascoltato && !stato.is_empty() && !stato.ends_with("...");
            if self.cerca_s > if detto_perche { 4.0 } else { CERCA_S } {
                self.smetti(cmds);
                self.apri(Pagina::Mappa);
            }
        }
    }

    fn state_hash(&self, hasher: &mut StateHasher) {
        hasher.write_u32(u32::from_le_bytes([self.pagina as u8, self.scelta, self.vicino, u8::from(self.ascoltato)]));
        hasher.write_f32_quantized(self.rullo.dove(), 0.004);
        hasher.write_u32(board().revision());
    }

    fn render<B: RenderBackend>(&mut self, painter: &mut StereoPainter<'_, B>, sys: &SystemSnapshot, _anim: &mut DefaultAnimBank, _hits: &mut HitTable<32>) {
        match self.pagina {
            Pagina::Mappa => disegno::mappa_e_svolta(painter, sys, self.vicino),
            Pagina::Cerca if self.cercando() => {
                let detto = |campo| board().text(campo).unwrap_or("");
                disegno::ricerca(painter, sys, board().voice(), self.ascoltato, detto(FIELD_DRAFT), detto(FIELD_STATUS));
            }
            Pagina::Cerca if posti().1.next().is_none() => disegno::niente(painter, posti().0),
            Pagina::Elenco | Pagina::Cerca => {
                for (n, voce) in self.voci().into_iter().enumerate() {
                    disegno::voce(painter, n as f32 - self.rullo.dove(), voce);
                }
            }
        }
    }
}
