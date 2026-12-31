#![cfg_attr(not(test), no_std)]
//! The app menu (`AppId::Hub`): a row of large icons, one per app, chosen by turning the head
//! or the crown and opened with a press or a tap.
//!
//! - The item chosen stands in corner brackets at peak brightness, one size up; its
//!   neighbours are dimmer. The row moves under the head, smoothed so the sensor's small
//!   steps are not seen in it, and a rail below has one stop an item and a caret that says
//!   where the head is. The brackets glide from one item to the next; they do not jump.
//! - [`menu`] holds everything that is decided (7 degrees an item, the dead zone, the
//!   hysteresis, the hold while the head swings or the wearer walks, the ring of "Hold to
//!   open", going home after 8 s); this file only draws it and passes inputs on.
//! - Nothing is filled but dots and the caret, no line is thinner than 2 px, and text is 16,
//!   19 or 22 px: the measures are those of the approved mock-ups (`screens.py`, `menu()`).

use heapless::String;
use io_local_anim::DefaultAnimBank;
use io_local_app_sdk::tilt::part;
use io_local_app_sdk::{
    AppCapabilities, AppId, AppInput, DashboardView, IoLocalApp, ShellCmd, ShellCmdQueue,
    SystemSnapshot,
};
use io_local_protocol::system::{OrdineMenu, VOCI_MENU};
use io_local_ui::motion::{Glide, MotionPolicy, Ms};
use io_local_ui::{
    HitTable, MenuIcon, RenderBackend, StateHasher, StereoPainter, TextAlign, VIEWPORT_CX,
    VIEWPORT_W, draw_menu_icon, draw_rail_stop, draw_round_brackets, luma,
};

pub mod menu;

pub use menu::{Menu, MenuEvent};

/// What an entry of the menu opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuTarget {
    /// An app of its own.
    App(AppId),
    /// The dashboard app, at one of its views.
    View(DashboardView),
}

/// One entry of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuItem {
    pub target: MenuTarget,
    pub icon: MenuIcon,
    pub label: &'static str,
}

const fn app(app: AppId, icon: MenuIcon, label: &'static str) -> MenuItem {
    MenuItem { target: MenuTarget::App(app), icon, label }
}

const fn view(view: DashboardView, icon: MenuIcon, label: &'static str) -> MenuItem {
    MenuItem { target: MenuTarget::View(view), icon, label }
}

/// The one menu. The dashboard first, as the way home; then its four views, the two apps,
/// the apps that run on the phone, and Settings last, where one step back from the first item finds it. No Music: the glasses
/// have no speaker, and the launcher this replaces had no tile for it either.
pub const MENU_ITEMS: [MenuItem; 9] = [
    app(AppId::Dashboard, MenuIcon::Dashboard, "Home"),
    view(DashboardView::Todos, MenuIcon::Todos, "Da fare"),
    view(DashboardView::Live, MenuIcon::Live, "Dal vivo"),
    view(DashboardView::Agents, MenuIcon::Agents, "Agenti"),
    view(DashboardView::Day, MenuIcon::Day, "Giornata"),
    app(AppId::Nav, MenuIcon::Navigation, "Navigatore"),
    app(AppId::Reader, MenuIcon::Reader, "Testi"),
    app(AppId::Hosted, MenuIcon::Apps, "App"),
    app(AppId::Settings, MenuIcon::Settings, "Impostazioni"),
];

/// Le voci che non ci sono di serie: si aggiungono dal telefono. I numeri (`OrdineMenu`) vanno da [`MENU_ITEMS`] in poi.
const ALTRE: [MenuItem; 2] = [view(DashboardView::Claude, MenuIcon::Agents, "IA"), view(DashboardView::Traduci, MenuIcon::Live, "Traduci")];

fn voce(numero: u8) -> Option<MenuItem> {
    MENU_ITEMS.iter().chain(&ALTRE).nth(numero as usize).copied()
}

/// La fila scelta sul telefono, o quella di serie.
fn fila(scelta: &OrdineMenu) -> heapless::Vec<MenuItem, VOCI_MENU> {
    match scelta.voci() {
        [] => MENU_ITEMS.into_iter().collect(),
        voci => voci.iter().filter_map(|&n| voce(n)).collect(),
    }
}

/// The item the menu opens on, always: so everything else is in a known place from it, and a
/// press too many goes home, not somewhere new.
pub const MENU_START: u8 = 0;

// The four brightness tiers of the design: 15, 11, 7 and 4 of the display's 15.
const PEAK: u8 = luma::BRIGHT;
const TEXT: u8 = luma::TEXT;
const QUIET: u8 = luma::DIM;
const TRACE: u8 = luma::SUBTLE;

/// Pixels from one item to the next, and the key-content column outside which things fade.
const PITCH: f32 = 150.0;
const COLUMN_L: f32 = 56.0;
const COLUMN_R: f32 = 484.0;
const ICON_Y: f32 = 70.0;
const LABEL_Y: f32 = 132.0;
const RAIL_Y: f32 = 186.0;
/// Nine stops from edge to edge of the column (it was 60 with eight). With more they come closer.
const RAIL_GAP: f32 = 53.0;
// The mock-up has 213, which cuts the descenders at the foot of the 220 px display.
const HINT_Y: f32 = 210.0;
/// The row and the caret follow the head through a low-pass filter: two stages of this long
/// each, so about a tenth of a second behind the head in all. Short enough to feel joined
/// to the head, long enough that the sensor's steps (a tenth of a degree or two at a time,
/// which is two to five pixels of the row) and its noise are smoothed away; two stages
/// leave far less of them than one of twice the length. A step of the crown eases the same way.
const EASE_TAU_S: f32 = 0.3 / (2.0 * core::f32::consts::PI);

/// See the crate.
#[derive(Debug, Clone)]
pub struct HubApp {
    menu: Menu,
    items: heapless::Vec<MenuItem, VOCI_MENU>,
    /// Where the row is drawn, in items: the head's position, smoothed.
    shown: f32,
    /// The filter's first stage.
    mid: f32,
    dwell: bool,
    /// Where the brackets are, in items: they glide to the item chosen.
    mark: Glide,
    /// The time, in milliseconds since the menu was made, for the glide.
    now: Ms,
    part_ms: f32,
    policy: MotionPolicy,
}

impl Default for HubApp {
    fn default() -> Self {
        Self::new()
    }
}

impl HubApp {
    pub fn new() -> Self {
        let mut menu = Menu::new();
        menu.open(MENU_ITEMS.len() as u8, MENU_START);
        Self { menu, items: fila(&OrdineMenu::default()), shown: MENU_START as f32, mid: MENU_START as f32, dwell: false, mark: Glide::at(MENU_START as f32), now: 0, part_ms: 0.0, policy: MotionPolicy::Full }
    }

    /// The model behind the picture.
    pub const fn menu(&self) -> &Menu {
        &self.menu
    }

    pub const fn selected_index(&self) -> usize {
        self.menu.selected() as usize
    }

    /// What a press would open now.
    pub fn focused(&self) -> MenuTarget {
        self.items[self.menu.selected() as usize].target
    }

    /// Choose the item that opens `target`, as steps of the crown would. `false` if the menu
    /// has none for it.
    pub fn focus(&mut self, target: MenuTarget) -> bool {
        match self.items.iter().position(|item| item.target == target) {
            Some(index) => {
                self.menu.step(index as i32 - self.menu.selected() as i32);
                true
            }
            None => false,
        }
    }

    /// Back to the item the menu opens on.
    pub fn reset_focus(&mut self) {
        self.menu.open(self.items.len() as u8, MENU_START);
        self.shown = MENU_START as f32;
        self.mid = self.shown;
        self.mark.snap(MENU_START as f32);
    }

    /// The brackets go to the item chosen, if they are not on their way there already.
    fn follow(&mut self) {
        let to = self.menu.selected() as f32;
        if self.mark.target() != to {
            self.mark.set(self.now, to, self.policy);
        }
    }

    /// Where item `index` is drawn across the display.
    pub fn item_x(&self, index: usize) -> f32 {
        VIEWPORT_CX + (index as f32 - self.shown) * PITCH
    }

    fn easing(&self) -> bool {
        libm::fabsf(self.menu.position() - self.shown) > 0.002 || self.mark.wants_frame(self.now)
    }

    fn act(&mut self, event: MenuEvent, cmds: &mut ShellCmdQueue) {
        match event {
            MenuEvent::Open(index) => {
                let index = (index as usize).min(self.items.len() - 1);
                let anchor = (self.item_x(index), ICON_Y);
                let _ = cmds.push(match self.items[index].target {
                    MenuTarget::App(app) => ShellCmd::OpenApp { app, anchor },
                    MenuTarget::View(view) => ShellCmd::OpenDashboard(view),
                });
            }
            // Closing leads to the home app; where the menu is itself the bottom of
            // everything (no home app set) there is nowhere to go and it stays.
            MenuEvent::Home => {
                let _ = cmds.push(ShellCmd::CloseApp);
            }
            MenuEvent::Moved | MenuEvent::None => {}
        }
    }
}

impl IoLocalApp for HubApp {
    fn id(&self) -> AppId {
        AppId::Hub
    }

    fn capabilities(&self) -> AppCapabilities {
        AppCapabilities {
            imu_pointer: false,
            uses_imu_spatial: true,
            // Frames one after another only while the row is easing or the ring is on its way.
            continuous_render: self.easing() || self.menu.dwelling(self.dwell),
            // A nod never opens anything here: looking down at a step would.
            allow_nod_confirm: false,
        }
    }

    /// Opening an app or a view can be taken back by the shell, which knows where from. Non Claude, né la strada che
    /// senza una meta è lui: quando si aprono comincia ad ascoltare.
    fn press_waits(&self, _sys: &SystemSnapshot) -> bool {
        matches!(self.focused(), MenuTarget::View(DashboardView::Claude) | MenuTarget::App(AppId::Nav))
    }

    fn on_enter(&mut self, sys: &SystemSnapshot) {
        self.dwell = sys.dwell_open;
        self.items = fila(&sys.menu);
        self.reset_focus();
    }

    fn on_input(
        &mut self,
        input: AppInput,
        sys: &SystemSnapshot,
        _anim: &mut DefaultAnimBank,
        cmds: &mut ShellCmdQueue,
    ) {
        self.dwell = sys.dwell_open;
        let event = match input {
            AppInput::CrownRotate(steps) if steps != 0 => self.menu.step(i32::from(steps)),
            AppInput::CrownPress | AppInput::TempleTap => self.menu.press(),
            AppInput::ImuMotion { yaw_deg, yaw_rate_dps, pitch_rate_dps, .. } => {
                // The sensor's yaw grows to the left; the row's items run to the right.
                // The row is not moved here: it follows in `tick`, smoothed, so the sensor's
                // uneven steps do not show.
                self.menu.motion(-yaw_deg, -yaw_rate_dps, pitch_rate_dps, sys.hold_still)
            }
            _ => MenuEvent::None,
        };
        self.policy = sys.motion;
        self.follow();
        self.act(event, cmds);
    }

    fn tick(
        &mut self,
        dt_s: f32,
        sys: &SystemSnapshot,
        _anim: &mut DefaultAnimBank,
        cmds: &mut ShellCmdQueue,
    ) {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        self.dwell = sys.dwell_open;
        self.policy = sys.motion;
        self.part_ms += dt_s.min(3600.0) * 1000.0;
        let whole = self.part_ms as u32;
        self.part_ms -= whole as f32;
        self.now += whole as Ms;
        let event = self.menu.tick(dt_s, self.dwell && !sys.hold_still);
        self.follow();
        self.act(event, cmds);
        let to = self.menu.position();
        if self.policy == MotionPolicy::Reduced {
            (self.mid, self.shown) = (to, to);
        }
        // A long gap between two frames is taken in steps, so the two stages keep their shape.
        let mut left = dt_s.min(1.0);
        while left > 0.0 {
            let dt = left.min(0.02);
            left -= dt;
            self.mid += (to - self.mid) * part(dt, EASE_TAU_S);
            self.shown += (self.mid - self.shown) * part(dt, EASE_TAU_S);
        }
        if libm::fabsf(to - self.shown) <= 0.002 && libm::fabsf(to - self.mid) <= 0.002 {
            (self.mid, self.shown) = (to, to);
        }
    }

    fn state_hash(&self, hasher: &mut StateHasher) {
        hasher.write_u8(AppId::Hub.as_u8());
        hasher.write_u8(self.menu.selected());
        hasher.write_f32_quantized(self.shown, 0.004);
        hasher.write_f32_quantized(self.mark.value(self.now), 0.004);
        hasher.write_f32_quantized(self.menu.ring().unwrap_or(-1.0), 0.008);
        hasher.write_bool(self.menu.walking());
    }

    fn render<B: RenderBackend>(
        &mut self,
        painter: &mut StereoPainter<'_, B>,
        _sys: &SystemSnapshot,
        _anim: &mut DefaultAnimBank,
        _hits: &mut HitTable<32>,
    ) {
        let sel = self.selected_index();
        let ring = self.menu.ring();

        for (index, item) in self.items.iter().enumerate() {
            let x = self.item_x(index);
            if !(-40.0..=VIEWPORT_W + 40.0).contains(&x) {
                continue;
            }
            let away = libm::fabsf(index as f32 - self.shown);
            let on = index == sel;
            let (mut tone, size) = if on {
                (PEAK, 64.0 - 14.0 * (away * 1.6).min(1.0))
            } else if away < 1.0 {
                (if away < 0.75 { TEXT } else { QUIET }, 44.0 + 10.0 * (1.0 - away))
            } else {
                (QUIET, 40.0)
            };
            if !on && (ring.is_some() || !(COLUMN_L..=COLUMN_R).contains(&x)) {
                tone = TRACE;
            }
            draw_menu_icon(painter, item.icon, x, ICON_Y, size, if on { 3.0 } else { 2.4 }, tone, 255);
            painter.draw_text(item.label, x, LABEL_Y, if on { 22 } else { 19 }, tone, 255, TextAlign::Center);
            if !on {
                continue;
            }
            match ring {
                // The only ring, and the only arc that moves: this item is about to open.
                Some(full) => {
                    painter.stroke_circle(x, ICON_Y, 48.0, 2.0, TRACE, 255);
                    painter.stroke_arc(
                        x,
                        ICON_Y,
                        48.0,
                        -core::f32::consts::FRAC_PI_2,
                        core::f32::consts::TAU * full,
                        4.0,
                        PEAK,
                        255,
                    );
                }
                None => {
                    // The brackets, where they have glided to along the row.
                    let x = VIEWPORT_CX + (self.mark.value(self.now) - self.shown) * PITCH;
                    draw_round_brackets(painter, x - 74.0, 18.0, x + 74.0, 158.0, 12.0, 5.0, 2.0, PEAK, 255);
                }
            }
        }

        // The rail: where the head is among the items.
        let gap = RAIL_GAP.min(424.0 / (self.items.len() as f32 - 1.0).max(1.0));
        let first = VIEWPORT_CX - (self.items.len() as f32 - 1.0) * 0.5 * gap;
        let last = first + (self.items.len() as f32 - 1.0) * gap;
        painter.stroke_line(first, RAIL_Y, last, RAIL_Y, 2.0, true, TRACE, 255);
        for index in 0..self.items.len() {
            draw_rail_stop(painter, first + index as f32 * gap, RAIL_Y, index == sel, PEAK, QUIET);
        }
        let head = first + self.shown * gap;
        painter.fill_poly(
            &[(head - 7.0, RAIL_Y - 20.0), (head + 7.0, RAIL_Y - 20.0), (head, RAIL_Y - 10.0)],
            PEAK,
            255,
        );

        // One line of words. Captions are never dimmer than the text tier.
        let mut opening = String::<48>::new();
        let hint = if ring.is_some() {
            let _ = opening.push_str("Apro ");
            let _ = opening.push_str(self.items[sel].label);
            let _ = opening.push_str("  \u{b7}  guarda altrove per annullare");
            opening.as_str()
        } else if self.menu.walking() {
            "Cammini  \u{b7}  scegli con la rotella"
        } else {
            "Premi: apri  \u{b7}  due volte: IA"
        };
        painter.draw_text(hint, VIEWPORT_CX, HINT_Y, 16, TEXT, 255, TextAlign::Center);
    }
}

#[cfg(test)]
mod tests;
