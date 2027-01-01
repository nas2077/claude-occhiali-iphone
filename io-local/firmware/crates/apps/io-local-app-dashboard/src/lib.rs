#![cfg_attr(not(test), no_std)]
//! La Home e le pagine che stanno con lei: il calendario, le cose da fare, il Life Log, la traduzione e le notifiche.
//!
//! - Sulla Home la rotella non fa niente e un clic apre il menu. (Una Home fatta in Lens ha righe da scegliere: lì gira fra quelle.)
//! - In una pagina la rotella scorre, un clic agisce su quello che è acceso, e tenendo premuto si torna alla Home.
//! - Niente si apre, si chiude o cambia pagina da solo.
//!
//! Le parole le manda il telefono (Lens), che fa anche ogni ricerca; gli occhiali tengono l'ultima cosa detta e riferiscono i gesti.

pub mod assistente;
mod board;
pub mod focus;
pub mod home;
mod italiano;
pub mod made;
mod music;
mod pagine;

pub use board::*;
pub use music::{now_playing, playing};

use heapless::String;
use io_local_anim::DefaultAnimBank;
use io_local_app_sdk::{
    AppCapabilities, AppId, AppInput, DashboardAction, DashboardActionKind, DashboardView, IoLocalApp, ShellCmd,
    ShellCmdQueue, SystemSnapshot,
};
use io_local_ui::motion::MotionPolicy;
use io_local_ui::{HitTable, RectF, RenderBackend, StateHasher, StereoPainter, TextAlign};

// The firmware's single-core executor and the desktop simulator both access this cooperatively.
// Raw pointers avoid creating multiple `static mut` references under Rust 2024's lint rules.
static mut BOARD: Board = Board::new();

pub fn board() -> &'static Board {
    unsafe { &*core::ptr::addr_of!(BOARD) }
}

fn board_mut() -> &'static mut Board {
    unsafe { &mut *core::ptr::addr_of_mut!(BOARD) }
}

/// Take one value from the phone (see `io_local_bt::dashboard_wire`).
pub fn update(field: u8, index: u8, count: u8, rev: u8, value: &[u8]) {
    board_mut().apply(field, index, count, rev, value);
}

/// The banner to put up for a card, a task or a reminder that has just come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardBanner {
    /// What it is: "Card", "To-do" or "Reminder".
    pub title: &'static str,
    /// All of its words: its first line and the lines that go on from it.
    pub words: String<CARD_BYTES>,
    /// How long to show it, longer the more there is to read.
    pub ms: u16,
}

/// [`update`], and the banner to put up if what came was a card, a task or a reminder, or
/// more of the one before (then the banner is the whole of it so far, in place of the one
/// already up). What is merely heard never gives one.
pub fn update_for_banner(field: u8, index: u8, count: u8, rev: u8, value: &[u8]) -> Option<CardBanner> {
    let before = board().live_cards();
    update(field, index, count, rev, value);
    if board().live_cards() == before {
        return None;
    }
    let (kind, words) = board().newest_card()?;
    let title = match kind {
        LiveKind::Task => "Da fare",
        LiveKind::Reminder => "Promemoria",
        _ => "Scheda",
    };
    Some(CardBanner { title, ms: banner_ms(words.len()), words })
}

/// Take one plain field from the phone.
pub fn update_feed(field: u8, value: &[u8]) {
    update(field, 0, 0, 0, value);
}

/// Read one plain field (host tools and tests; the firmware only renders it).
pub fn feed_value(field: u8) -> Option<&'static str> {
    board().text(field)
}

/// Forget everything the phone said (host tools and tests).
/// Keep a phone notification that was just shown, for the history screen.
pub fn notified(app: &str, from: &str, body: &str, minute: u16) {
    board_mut().notified(app, from, body, minute);
}

/// The time of day last given by `clock`, in minutes after midnight.
static CLOCK_MINUTE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Tell the dashboard the time, for the part of the firmware that has no clock of its own.
pub fn clock(hour: u8, minute: u8) {
    CLOCK_MINUTE.store(hour as u32 * 60 + minute as u32, core::sync::atomic::Ordering::Relaxed);
}

/// `notified`, stamped with the time last given by `clock`.
pub fn notified_now(app: &str, from: &str, body: &str) {
    let minute = CLOCK_MINUTE.load(core::sync::atomic::Ordering::Relaxed) as u16;
    notified(app, from, body, minute);
}

/// The kept notifications count as looked at (host tools; the firmware's are, when opened).
pub fn read_notices() {
    board_mut().mark_read();
}

pub fn reset() {
    let _ = (made::choose(None), made::preview(None, 0));
    *board_mut() = Board::new();
    now_playing(&io_local_bt::ams::NowPlaying::new());
    uptime(0);
}

/// A timer that has run out by the time last given to `uptime`: what it was for. It is then
/// forgotten, so each is told of once. The firmware asks this even while the display is off,
/// and puts up the banner that wakes it.
pub fn timer_rings() -> Option<String<TIMER_LABEL>> {
    board_mut().timer_rings(uptime_ms())
}

/// How long the firmware may leave it before giving `uptime` and asking `timer_rings` again, in
/// milliseconds: until the countdown next shows a new second while the display is `showing`
/// it, else until the soonest timer ends. `u32::MAX` when no timer is running.
pub fn timer_wait_ms(showing: bool) -> u32 {
    let Some(left_ms) = board().timer_left_ms(uptime_ms()) else {
        return u32::MAX;
    };
    if showing { (left_ms + 999) % 1000 + 1 } else { left_ms }.max(20)
}

/// Quanti minuti dura la pausa dell'ascolto chiesta dal Life Log.
pub const PAUSE_MINUTES: u8 = 30;
/// Quanto si aspetta che il telefono cominci, prima di dire che non risponde.
const ATTESA_S: f32 = 4.0;
/// Seconds one click of the crown goes back through what was heard.
pub const REWIND_STEP_S: u32 = 15;
/// Seconds a rewound page waits for the crown before it follows what is said again.
pub const REWIND_IDLE_S: f32 = 20.0;
/// Seconds after a line arrives that the page keeps the display on.
pub const LIVE_AWAKE_S: f32 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Glance,
    Todos,
    /// Il calendario: gli impegni di oggi, e il mese.
    Day,
    Translate,
    /// Le notifiche arrivate da poco, la più nuova per prima.
    Notices,
    /// Il Life Log: quello che si sta dicendo adesso, e i momenti della giornata.
    Live,
}

#[derive(Debug, Clone, Default)]
pub struct DashboardApp {
    view: View,
    /// La riga scelta nell'elenco davanti, o quante righe è scorso.
    at: u8,
    /// Nel Life Log: aperto quello scelto, in diretta o un momento, e quante righe è scorso.
    aperto: bool,
    scorso: u8,
    /// Il momento scelto nel Life Log: dov'era e quando è cominciato. Ne arrivano di nuovi sopra, e si resta su quello.
    scelto: (u8, String<24>),
    /// Il momento aperto com'era prima che l'elenco cominciasse a cambiare: le righe arrivano una alla volta.
    letto: MeetingNote,
    /// L'ultima lavagna intera: mentre i momenti arrivano la pagina non si ridisegna.
    vista: u32,
    /// A short message from the glasses themselves, shown on the bottom line for a moment.
    flash: String<64>,
    flash_left_s: f32,
    /// Ask the phone for everything the next time there is a chance to.
    refresh_due: bool,
    /// La traduzione comincia aprendo la pagina.
    traduci_due: bool,
    /// Chiesto al telefono di tradurre o di smettere: cosa faceva, e quanto lo si aspetta ancora.
    attesa: Option<(Voice, f32)>,
    /// The clock and link state last seen, so the screen redraws when they change.
    seen: (u8, u8, bool),
    /// Quello che la Home mostra adesso, e il suo segno: calcolato una volta per passo.
    casa: Option<focus::Focus>,
    home_mark: u64,
    /// Clicks of the crown the live page is rewound by; 0 follows what is said.
    rewind: u8,
    /// The time of the newest line when rewinding began, which the clicks count back from.
    rewind_from: u32,
    rewind_idle_s: f32,
    /// How many Live lines had arrived at the last look, and how long ago the last one came.
    live_seen: u32,
    /// Quante frasi si vedevano all'ultimo sguardo, contate dalla prima arrivata.
    live_mostrate: u32,
    /// Dove poggia l'ultima frase in diretta.
    live_fondo: f32,
    live_quiet_s: f32,
    moves: focus::HomeMotion,
    /// The to-do ticked off on a made page a moment ago.
    tick_off: focus::TickOff,
    policy: MotionPolicy,
    /// Come `policy`, per quello che risponde a una mano: vedi `SystemSnapshot::motion_mano`.
    mano: MotionPolicy,
    /// With a made dashboard as home: a mark of all it shows, and what the crown is on.
    made_mark: Option<u64>,
    made_at: made::Choice,
    /// Aperta, e non ancora lasciata per un'altra.
    davanti: bool,
    /// How things were before the last press; see `undo_press`.
    before: Before,
}

/// What a press that acts at once can change, as it was before it.
#[derive(Debug, Clone, Default)]
struct Before {
    view: View,
    at: u8,
    aperto: bool,
    scorso: u8,
    rewind: u8,
    unread: u8,
    tick_off: focus::TickOff,
    made_at: made::Choice,
}

impl Before {
    const NIENTE: Self = Self { view: View::Glance, at: 0, aperto: false, scorso: 0, rewind: 0, unread: 0, tick_off: focus::TickOff::new(), made_at: made::Choice::NONE };
}

impl DashboardApp {
    pub const fn new() -> Self {
        Self {
            view: View::Glance,
            at: 0,
            aperto: false,
            scorso: 0,
            scelto: (0, String::new()),
            letto: MeetingNote { when: String::new(), title: String::new(), summary: String::new(), actions: String::new() },
            vista: 0,
            flash: String::new(),
            flash_left_s: 0.0,
            refresh_due: false,
            traduci_due: false,
            attesa: None,
            seen: (0, 0, false),
            casa: None,
            home_mark: 0,
            rewind: 0,
            rewind_from: 0,
            rewind_idle_s: 0.0,
            live_seen: 0,
            live_mostrate: 0,
            live_fondo: pagine::BASSO,
            live_quiet_s: LIVE_AWAKE_S,
            moves: focus::HomeMotion::new(),
            tick_off: focus::TickOff::new(),
            policy: MotionPolicy::Full,
            mano: MotionPolicy::Full,
            made_mark: None,
            made_at: made::Choice::NONE,
            davanti: false,
            before: Before::NIENTE,
        }
    }

    fn keep_before(&mut self) {
        self.before = Before {
            view: self.view,
            at: self.at,
            aperto: self.aperto,
            scorso: self.scorso,
            rewind: self.rewind,
            unread: board().unread() as u8,
            tick_off: self.tick_off.clone(),
            made_at: self.made_at,
        };
    }

    /// How soon the next tick is wanted.
    pub fn look_in_ms(&self) -> Option<u32> {
        if !self.on_made() {
            return None;
        }
        // On a made page nothing is drawn while a to-do ticked off can be had back, or while the
        // crown rests on a row: only the end of either is waited for.
        let undo = self.tick_off.ticked().map(|ticked| focus::UNDO_MS.saturating_sub(ticked.ms).max(50));
        [undo, self.made_at.look_in_ms()].into_iter().flatten().min()
    }

    /// A made dashboard is what the resting dashboard shows now.
    fn on_made(&self) -> bool {
        self.view == View::Glance && made::is_home()
    }

    /// The to-do ticked off a moment ago, by what it says: struck through on a made page.
    fn struck(&self) -> Option<&str> {
        self.tick_off.ticked().map(|ticked| ticked.title.as_str())
    }

    /// A press on a made page: does what the row the crown is on says, or has back the to-do
    /// ticked off a moment ago. False when there is neither: a press is then the app menu.
    fn press_made(&mut self, which: u8, sys: &SystemSnapshot, cmds: &mut ShellCmdQueue) -> bool {
        if self.tick_off.ticked().is_some() {
            self.tick_off.settled();
            return true;
        }
        let Some(on) = self.made_at.on(which) else { return false };
        let act = made::hits(which, sys, None).iter().find(|hit| (hit.0, hit.1) == on).map(|hit| hit.2.act);
        self.made_at = made::Choice::NONE;
        let Some(act) = act else { return false };
        let (view, at) = match act {
            made::Act::Tick(todo) => {
                self.tick_off.tick_at(todo, board().todos());
                return true;
            }
            made::Act::Todo(at) => (View::Todos, at),
            made::Act::Todos => (View::Todos, 0),
            made::Act::Agenda => (View::Day, 0),
            made::Act::Cards => (View::Live, 0),
            made::Act::Notice(at) => (View::Notices, at),
            made::Act::Notices => (View::Notices, 0),
            made::Act::Music => {
                let _ = cmds.push(ShellCmd::OpenApp { app: AppId::Music, anchor: (270.0, 110.0) });
                return true;
            }
            made::Act::Route => {
                let _ = cmds.push(ShellCmd::OpenApp { app: AppId::Nav, anchor: (270.0, 110.0) });
                return true;
            }
        };
        if view == View::Notices {
            board_mut().mark_read();
        }
        self.rewind = 0;
        self.aperto = false;
        self.at = at;
        self.view = view;
        true
    }

    /// How far back the Live page is rewound, in seconds; 0 when it follows what is said.
    pub fn rewound_s(&self) -> u32 {
        if self.in_diretta() { self.rewind as u32 * REWIND_STEP_S } else { 0 }
    }

    /// The Live lines to show: all of them, or when rewound those up to that moment.
    fn live_lines(&self) -> &'static [LiveLine] {
        let lines = board().live();
        if self.rewind == 0 {
            return lines;
        }
        let until = self.rewind_from.saturating_sub(self.rewind as u32 * REWIND_STEP_S);
        // At least the oldest line: the furthest back there is to go.
        let shown = lines.iter().take_while(|line| line.at <= until).count().max(1);
        &lines[..shown.min(lines.len())]
    }

    /// One click of the crown on the Live page: back through what was heard, or towards now.
    fn rewind_by(&mut self, back: bool) -> bool {
        let lines = board().live();
        let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
            return false;
        };
        self.rewind_idle_s = 0.0;
        if self.rewind == 0 {
            if !back {
                return false;
            }
            self.rewind_from = last.at;
        }
        if !back {
            self.rewind -= 1;
            return true;
        }
        let most = self.rewind_from.saturating_sub(first.at).div_ceil(REWIND_STEP_S);
        if (self.rewind as u32) < most {
            self.rewind += 1;
            return true;
        }
        self.say("Più indietro non c'è altro.");
        false
    }

    pub fn view(&self) -> View {
        self.view
    }

    /// Il Life Log mostra quello che si sta dicendo.
    pub(crate) fn in_diretta(&self) -> bool {
        self.view == View::Live && self.aperto && self.at == 0
    }

    /// Nel Life Log l'elenco cambia sopra la voce scelta: la si ritrova, un momento da quando è cominciato e la pausa sempre in
    /// fondo. Se non c'è più si torna all'elenco.
    fn resta_sul_momento(&mut self) {
        if self.arrivano() {
            return;
        }
        let nuova = self.vista != board().revision();
        self.vista = board().revision();
        let momenti = board().meetings();
        if self.view != View::Live || self.at == 0 {
            self.scelto = Default::default();
            return;
        }
        let nome = |at: u8| momenti.get(at as usize - 1).map_or("pausa", |uno| uno.when.as_str());
        if self.scelto.0 == self.at && self.scelto.1 != nome(self.at) {
            match (1..=momenti.len() as u8 + 1).find(|at| nome(*at) == self.scelto.1) {
                Some(nuovo) => {
                    if !self.aperto {
                        self.moves.sposta(f32::from(nuovo) - f32::from(self.at));
                    }
                    self.at = nuovo;
                }
                None => self.aperto = false,
            }
        }
        self.scelto.0 = self.at;
        self.scelto.1.clear();
        let _ = self.scelto.1.push_str(nome(self.at));
        if let Some(momento) = momenti.get(self.at as usize - 1).filter(|_| nuova && self.aperto) {
            self.letto = momento.clone();
        }
    }

    /// Il momento aperto nel Life Log.
    pub(crate) fn momento(&self) -> Option<&MeetingNote> {
        if self.view != View::Live || !self.aperto {
            return None;
        }
        if self.arrivano() {
            return Some(&self.letto).filter(|_| self.at > 0);
        }
        (self.at as usize).checked_sub(1).and_then(|at| board().meetings().get(at))
    }

    /// L'elenco dei momenti è a metà, e il telefono c'è ancora per finirlo.
    fn arrivano(&self) -> bool {
        self.view == View::Live && self.seen.2 && board().meetings_partial()
    }

    /// Quante voci, o righe da scorrere, ha la pagina davanti.
    fn quante(&self) -> usize {
        match self.view {
            View::Todos => board().todos().len(),
            View::Day => pagine::da_scorrere(board()) + 1,
            View::Notices => board().notices().len(),
            // In diretta, i momenti, e la pausa.
            View::Live => board().meetings().len() + 2,
            View::Glance | View::Translate => 1,
        }
    }

    fn say(&mut self, text: &str) {
        self.flash.clear();
        push_clipped(&mut self.flash, text);
        self.flash_left_s = 3.0;
    }

    /// Report something the wearer did. Returns false, and says why, if it cannot be sent.
    fn act(
        &mut self,
        sys: &SystemSnapshot,
        cmds: &mut ShellCmdQueue,
        kind: DashboardActionKind,
        index: u8,
        rev: Option<u8>,
        arg: u8,
    ) -> bool {
        if !sys.ble_connected {
            self.say("Telefono non collegato.");
            return false;
        }
        let Some(rev) = rev else {
            self.say("Sto aggiornando, riprova.");
            return false;
        };
        let action = DashboardAction {
            kind,
            index,
            rev,
            arg,
        };
        if cmds.push(ShellCmd::SendDashboardAction(action)).is_err() {
            self.say("Occupato, riprova.");
            return false;
        }
        true
    }

    /// Il telefono ci mette un momento a rispondere, e può non rispondere: intanto la pagina dice che il gesto è arrivato.
    fn chiede(&mut self, sys: &SystemSnapshot, cmds: &mut ShellCmdQueue, kind: DashboardActionKind, arg: u8) {
        let adesso = board().voice();
        let gia_chiesto = self.attesa.is_some_and(|(prima, _)| prima == adesso);
        if !gia_chiesto && self.act(sys, cmds, kind, 0, Some(0), arg) {
            self.attesa = Some((adesso, ATTESA_S));
        }
    }

    /// Stop anything the phone is doing for the view being left.
    fn leave(&mut self, sys: &SystemSnapshot, cmds: &mut ShellCmdQueue) {
        // Anche quello chiesto un attimo fa e non ancora cominciato: se no il microfono si accende a pagina chiusa.
        let chiesto = self.attesa.take().is_some_and(|(prima, _)| prima == Voice::Idle);
        self.traduci_due = false;
        if self.view == View::Translate && (board().voice() == Voice::Translating || chiesto) {
            self.act(sys, cmds, DashboardActionKind::Translate, 0, Some(0), 0);
        }
    }

    fn turn(&mut self, step: i16, sys: &SystemSnapshot) {
        let back = step < 0;
        match self.view {
            View::Glance => {
                if self.on_made() && self.tick_off.ticked().is_none() {
                    let which = made::home_page();
                    self.made_at.turn(back, which, &made::hits(which, sys, None), false);
                }
            }
            View::Live if self.in_diretta() => {
                if !self.rewind_by(back) {
                    self.moves.tira(!back, true, self.mano);
                }
            }
            View::Live if self.aperto => {
                let righe = self.momento().map_or(0, pagine::righe_momento);
                let prima = self.scorso;
                self.scorso = stepped(prima, step, righe.saturating_sub(pagine::RIGHE_MOMENTO) + 1);
                if self.scorso == prima {
                    self.moves.tira(!back, true, self.mano);
                }
            }
            View::Translate => {}
            View::Todos | View::Day | View::Notices | View::Live => {
                let (prima, quante) = (self.at, self.quante());
                self.at = stepped(prima, step, quante);
                if self.at == prima {
                    self.moves.tira(!back, self.view == View::Day || self.view == View::Notices || quante == 0, self.mano);
                }
            }
        }
    }

    fn press(&mut self, sys: &SystemSnapshot, cmds: &mut ShellCmdQueue) {
        match self.view {
            View::Glance => {
                if !(self.on_made() && self.press_made(made::home_page(), sys, cmds)) {
                    let _ = cmds.push(ShellCmd::OpenMenu);
                }
            }
            View::Todos => {
                let at = self.at as usize;
                let Some(todo) = board().todos().get(at) else {
                    return;
                };
                let mut done = String::<64>::new();
                push_clipped(&mut done, "Fatto: ");
                push_clipped(&mut done, &todo.title);
                let rev = board().todo_rev();
                if self.act(sys, cmds, DashboardActionKind::TodoDone, self.at, rev, 0) {
                    board_mut().drop_todo(at);
                    self.moves.togli(self.at, self.mano);
                    self.at = self.at.min(board().todos().len().saturating_sub(1) as u8);
                    self.say(&done);
                }
            }
            // Qui non c'è niente da scegliere: si legge e si scorre.
            View::Notices | View::Day => {}
            View::Translate => {
                let on = board().voice() == Voice::Translating;
                self.chiede(sys, cmds, DashboardActionKind::Translate, u8::from(!on));
            }
            // Indietro nel tempo, un clic torna ad adesso; se no torna all'elenco.
            View::Live if self.in_diretta() && self.rewind > 0 => self.rewind = 0,
            View::Live if self.aperto => self.aperto = false,
            View::Live if self.at as usize == board().meetings().len() + 1 => {
                let minuti = if self.in_pausa(sys) { 0 } else { PAUSE_MINUTES };
                self.act(sys, cmds, DashboardActionKind::Pause, 0, Some(0), minuti);
            }
            View::Live => {
                if let Some(momento) = (self.at as usize).checked_sub(1).and_then(|at| board().meetings().get(at)) {
                    self.letto = momento.clone();
                }
                self.aperto = true;
                self.scorso = 0;
                self.rewind = 0;
            }
        }
    }

    fn in_pausa(&self, sys: &SystemSnapshot) -> bool {
        board().paused(sys.hour as u16 * 60 + sys.minute as u16).is_some()
    }

    /// La Home, ferma.
    pub fn sull_ora(&self) -> bool {
        self.view == View::Glance
    }

    /// Dove poggia l'ultima frase in diretta: più su con la barra del tempo sotto, o con un avviso.
    fn fondo_diretta(&self, sys: &SystemSnapshot) -> f32 {
        if !self.avviso(sys).is_empty() {
            169.0
        } else if self.rewound_s() > 0 {
            186.0
        } else {
            pagine::BASSO
        }
    }

    /// Da dove l'avviso in fondo copre la pagina: fra una riga e l'altra, mai a metà.
    fn copre_da(&self) -> f32 {
        match self.view {
            View::Day | View::Live if self.view == View::Day || self.aperto => 186.0,
            _ => 174.0,
        }
    }

    /// Quello che gli occhiali o il telefono dicono per un momento, in fondo alla pagina.
    fn avviso(&self, sys: &SystemSnapshot) -> &str {
        if !self.flash.is_empty() {
            self.flash.as_str()
        } else if board().stato_letto || sys.sopra {
            ""
        } else {
            board().text(FIELD_STATUS).unwrap_or("")
        }
    }
}

/// `at` spostato di `step`, senza uscire dalle `count` voci.
fn stepped(at: u8, step: i16, count: usize) -> u8 {
    (i32::from(at) + i32::from(step)).clamp(0, count.saturating_sub(1) as i32) as u8
}

/// Append as much of `text` as fits, never splitting a character.
fn push_clipped<const N: usize>(out: &mut String<N>, text: &str) {
    for character in text.chars() {
        if out.push(character).is_err() {
            break;
        }
    }
}

impl IoLocalApp for DashboardApp {
    fn id(&self) -> AppId {
        AppId::Dashboard
    }

    fn capabilities(&self) -> AppCapabilities {
        AppCapabilities { continuous_render: self.moves.wants_frames(), ..AppCapabilities::default() }
    }

    fn stays_awake(&self) -> bool {
        // While people are talking on the live page, as for a translation; and while a dashboard is being made on the
        // phone, for as long as it is shown here.
        let following = self.in_diretta() && self.live_quiet_s < LIVE_AWAKE_S;
        board().voice() != Voice::Idle || following || made::previewing()
    }

    fn go_home(&mut self, sys: &SystemSnapshot, cmds: &mut ShellCmdQueue) -> bool {
        if self.view == View::Glance {
            return false;
        }
        self.leave(sys, cmds);
        self.flash.clear();
        (self.at, self.aperto, self.scorso) = (0, false, 0);
        self.view = View::Glance;
        true
    }

    /// What only opens, closes or moves something here acts at once. What the phone acts on waits: a translation begun, a
    /// to-do done in the list, a pause.
    fn press_waits(&self, _sys: &SystemSnapshot) -> bool {
        match self.view {
            View::Todos | View::Translate => true,
            View::Live => !self.aperto && self.at as usize == board().meetings().len() + 1,
            View::Glance | View::Day | View::Notices => false,
        }
    }

    fn undo_press(&mut self) {
        let before = core::mem::take(&mut self.before);
        if self.view == View::Notices && before.view != View::Notices {
            board_mut().unread_again(before.unread);
        }
        self.view = before.view;
        self.at = before.at;
        self.aperto = before.aperto;
        self.scorso = before.scorso;
        self.rewind = before.rewind;
        self.tick_off = before.tick_off;
        self.made_at = before.made_at;
    }

    fn on_exit(&mut self) {
        self.davanti = false;
        self.casa = None;
    }

    fn on_enter(&mut self, sys: &SystemSnapshot) {
        // Sempre dalla Home, a meno che il menu non abbia chiesto una pagina.
        // Se era già davanti la pagina nuova arriva come le altre.
        let prima = self.davanti.then(|| core::mem::replace(&mut self.moves, focus::HomeMotion::new()));
        *self = Self::new();
        self.davanti = true;
        self.policy = sys.motion;
        self.mano = sys.motion_mano();
        match prima {
            Some(prima) => self.moves = prima,
            None => self.moves.wake(),
        }
        self.view = match sys.launch_view {
            Some(DashboardView::Todos) => View::Todos,
            Some(DashboardView::Live) => View::Live,
            Some(DashboardView::Day) => View::Day,
            Some(DashboardView::Traduci) => View::Translate,
            Some(DashboardView::Notifiche) => {
                board_mut().mark_read();
                View::Notices
            }
            None => View::Glance,
        };
        if self.view == View::Day {
            // Gli impegni già finiti restano sopra: si parte da quello di adesso.
            self.at = pagine::da_dove(board(), sys.hour as u16 * 60 + sys.minute as u16);
        }
        // A view opened from the app menu has what the resting dashboard had a moment ago:
        // asking for it all again would have the lists change under the wearer's first press.
        self.refresh_due = sys.launch_view.is_none();
        self.traduci_due = self.view == View::Translate && board().voice() != Voice::Translating;
        // Lines that came while the app was shut are not people talking now.
        self.live_seen = board().live_count();
    }

    fn on_input(
        &mut self,
        input: AppInput,
        sys: &SystemSnapshot,
        anim: &mut DefaultAnimBank,
        cmds: &mut ShellCmdQueue,
    ) {
        if matches!(input, AppInput::CrownRotate(_) | AppInput::CrownPress) {
            // What the last press said is old news once the wearer does something else.
            self.flash.clear();
        }
        if input == AppInput::CrownPress {
            self.keep_before();
        }
        match input {
            AppInput::CrownRotate(steps) if steps != 0 => self.turn(steps, sys),
            AppInput::CrownPress => self.press(sys, cmds),
            // A tap on the temple is felt as a jolt, and pressing the crown jolts the glasses too:
            // it used to stop a translation a second after the press that started it. So while
            // the phone is listening or translating, a tap does nothing.
            AppInput::TempleTap if board().voice() != Voice::Idle => {}
            // Aggiustandosi gli occhiali si tocca la tempia: una cosa da fare non si segna fatta così, il telefono non la ridà.
            AppInput::TempleTap if self.view == View::Todos => {}
            // Per il resto un tocco è come un clic.
            AppInput::TempleTap => self.on_input(AppInput::CrownPress, sys, anim, cmds),
            _ => {}
        }
    }

    fn tick(
        &mut self,
        dt_s: f32,
        sys: &SystemSnapshot,
        _anim: &mut DefaultAnimBank,
        cmds: &mut ShellCmdQueue,
    ) {
        self.seen = (sys.hour, sys.minute, sys.ble_connected);
        self.policy = sys.motion;
        self.mano = sys.motion_mano();
        // A to-do ticked off on a made page: once it can no longer be had back the
        // phone is told, with the row it has in the list as the list is now.
        if self.tick_off.tick(dt_s) {
            match self.tick_off.settle(board().todos(), board().todo_rev()) {
                focus::Settled::Send { index, rev } => {
                    if self.act(sys, cmds, DashboardActionKind::TodoDone, index, Some(rev), 0) {
                        board_mut().drop_todo(index as usize);
                    }
                    self.tick_off.settled();
                }
                focus::Settled::Gone => self.tick_off.settled(),
                focus::Settled::Wait => {}
            }
        }
        if self.view != View::Glance {
            self.tick_off = focus::TickOff::new();
        }
        board_mut().age_notices();
        self.resta_sul_momento();
        // Il telefono può mandare un elenco più corto di quello che si stava guardando: si resta sull'ultima voce che c'è.
        let ultima = self.quante().saturating_sub(1) as u8;
        if self.at > ultima {
            self.at = ultima;
            self.aperto = false;
        }
        self.made_at.tick(dt_s);
        let on_made = self.on_made();
        self.made_mark = on_made.then(|| self.mark_made(sys));
        // Quello che la Home mostra: si ridisegna quando cambia quello, non ogni volta che il telefono dice qualcosa.
        self.casa = (self.view == View::Glance && !on_made).then(|| focus::focus(board(), sys));
        self.home_mark = self.casa.as_ref().map_or(0, |home| {
            let mut mark = StateHasher::new();
            home.mark(&mut mark);
            mark.write_u8(sys.accanto);
            mark.write_u32(u32::from(sys.year) << 16 | u32::from(sys.month) << 8 | u32::from(sys.day));
            mark.finish()
        });
        // A made page has nothing that moves by itself; its microphone sign holds still.
        let speech = if on_made { 0 } else { sys.speech_level };
        self.moves.tick(dt_s, self.casa.as_ref(), speech, self.policy);
        let elenco = if self.aperto { self.scorso } else { self.at };
        self.moves.gira(self.view as u8 | u8::from(self.aperto) << 4, f32::from(elenco), self.mano);
        if let Some((prima, resta)) = &mut self.attesa {
            *resta -= dt_s;
            let scaduta = *resta <= 0.0;
            if board().voice() != *prima || self.view != View::Translate {
                self.attesa = None;
            } else if scaduta {
                self.attesa = None;
                self.say("Il telefono non risponde.");
            }
        }
        if self.flash_left_s > 0.0 {
            self.flash_left_s -= dt_s;
            if self.flash_left_s <= 0.0 {
                self.flash.clear();
            }
        }
        let count = board().live_count();
        if count != self.live_seen {
            self.live_seen = count;
            self.live_quiet_s = 0.0;
        } else if self.live_quiet_s < LIVE_AWAKE_S {
            self.live_quiet_s += dt_s;
        }
        if self.rewind > 0 {
            self.rewind_idle_s += dt_s;
            if self.rewind_idle_s >= REWIND_IDLE_S || !self.in_diretta() {
                self.rewind = 0;
            }
        }
        // In diretta le frasi scorrono fino al loro posto, che ne sia arrivata una o che si vada indietro nel tempo.
        let lines = board().live();
        let mostrate = count.wrapping_sub((lines.len() - self.live_lines().len()) as u32);
        let mosse = mostrate.wrapping_sub(self.live_mostrate) as i32;
        self.live_mostrate = mostrate;
        if mosse != 0 && self.in_diretta() {
            let quante = mosse.unsigned_abs() as usize;
            let ora = self.live_lines().len();
            if mosse > 0 && quante < ora {
                self.moves.spinge(pagine::alte(lines, ora - quante, ora), self.mano);
            } else if mosse < 0 && ora + quante <= lines.len() {
                self.moves.spinge(-pagine::alte(lines, ora, ora + quante), self.mano);
            }
        }
        let fondo = self.fondo_diretta(sys);
        if fondo != self.live_fondo {
            if self.in_diretta() {
                self.moves.spinge(self.live_fondo - fondo, self.mano);
            }
            self.live_fondo = fondo;
        }
        if self.traduci_due {
            self.traduci_due = false;
            self.chiede(sys, cmds, DashboardActionKind::Translate, 1);
        }
        if self.refresh_due && sys.ble_connected {
            let refresh = DashboardAction { kind: DashboardActionKind::Refresh, index: 0, rev: 0, arg: 0 };
            if cmds.push(ShellCmd::SendDashboardAction(refresh)).is_ok() {
                self.refresh_due = false;
            }
        }
    }

    fn state_hash(&self, hasher: &mut StateHasher) {
        hasher.write_u32(u32::from_le_bytes([self.view as u8 | u8::from(self.aperto) << 4, self.at, self.scorso, self.rewind]));
        hasher.write_u32(u32::from_le_bytes([self.seen.0, self.seen.1, u8::from(self.seen.2), u8::from(self.attesa.is_some())]));
        hasher.write_str(&self.flash);
        if let Some(mark) = self.made_mark {
            hasher.write_u64(mark);
            self.made_at.mark(hasher);
            self.tick_off.mark(hasher);
        } else if self.casa.is_some() {
            hasher.write_u64(self.home_mark);
            // The listening mark, only while speech is heard: nothing is written otherwise.
            if let Some(bars) = self.moves.bars(self.policy) {
                hasher.write_bytes(&bars);
            }
        } else {
            hasher.write_u32(if self.arrivano() { self.vista } else { board().revision() });
            // A timer counting down redraws the screen each second.
            hasher.write_u32(board().timer(uptime_ms()).map_or(u32::MAX, |(left, _, _)| left));
        }
    }

    fn render<B: RenderBackend>(
        &mut self,
        painter: &mut StereoPainter<'_, B>,
        sys: &SystemSnapshot,
        _anim: &mut DefaultAnimBank,
        _hits: &mut HitTable<32>,
    ) {
        let moves = self.moves.frame(self.policy);
        let ((arrivata, da), cede) = (moves.pagina, moves.cede);
        if arrivata >= 1.0 && cede == 0.0 {
            self.disegna(painter, sys);
        } else {
            // Una pagina che prende il posto di un'altra arriva dalla parte in cui si va, e si accende arrivando. Una dove
            // non c'è altro cede un poco allo scatto e torna.
            let come = io_local_ui::VisualProps::IDENTITY.with_offset(0.0, da * 56.0 * (1.0 - arrivata) - cede).with_opacity((0.15 + arrivata * 1.6).min(1.0));
            painter.with_layer(come, |painter| self.disegna(painter, sys));
        }
        // Un avviso sta fermo, qualunque cosa faccia la pagina sotto.
        if !self.on_made() && self.view != View::Glance {
            pagine::avviso(painter, self.avviso(sys), self.copre_da());
        }
        self.moves.drew(self.policy);
    }
}

impl DashboardApp {
    /// Works out the mark of the made page in view, if anything it shows may have changed.
    fn mark_made(&self, sys: &SystemSnapshot) -> u64 {
        let mut mark = StateHasher::new();
        mark.write_u64(made::refresh(0, made::home_page(), sys, self.struck()));
        made::signs_mark(sys, &mut mark);
        mark.finish()
    }

    fn disegna<B: RenderBackend>(&self, painter: &mut StereoPainter<'_, B>, sys: &SystemSnapshot) {
        if self.on_made() {
            let home = made::home_page();
            made::draw_page(painter, 0, home, sys, self.struck(), self.made_at.on(home), false);
            made::draw_signs(painter, sys);
        } else if self.view == View::Glance {
            let moves = self.moves.frame(self.policy);
            match &self.casa {
                Some(home) => focus::draw(painter, home, sys, &moves),
                None => focus::draw(painter, &focus::focus(board(), sys), sys, &moves),
            }
        } else {
            self.draw_pagina(painter, sys);
        }
    }
}

/// What to draw beside the temperature, read from the words the phone's weather service uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sky {
    Sun,
    Moon,
    PartCloud,
    Cloud,
    Rain,
    Snow,
    Storm,
    Fog,
}

impl Sky {
    pub fn of(words: &str, hour: u8) -> Self {
        let mut lower = String::<96>::new();
        for c in words.chars() {
            let _ = lower.push(c.to_ascii_lowercase());
        }
        // By bytes: the same answer as `str::contains` for these words, without core's
        // string searcher (2 KB) in the image.
        let has = |part: &str| lower.as_bytes().windows(part.len()).any(|at| at == part.as_bytes());
        if has("thunder") || has("storm") || has("hurricane") {
            Sky::Storm
        } else if has("snow") || has("sleet") || has("flurr") || has("blizzard") || has("hail") || has("wintry") {
            Sky::Snow
        } else if has("rain") || has("drizzle") || has("shower") {
            Sky::Rain
        } else if has("fog") || has("haze") || has("smok") || has("mist") || has("dust") {
            Sky::Fog
        } else if has("partly") || has("mostly clear") || has("mostly sunny") {
            Sky::PartCloud
        } else if has("cloud") || has("overcast") || has("breezy") || has("wind") {
            Sky::Cloud
        } else if !(6..19).contains(&hour) {
            Sky::Moon
        } else {
            Sky::Sun
        }
    }
}

#[cfg(test)]
mod tests;
