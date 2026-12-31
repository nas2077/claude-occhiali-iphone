#![cfg_attr(not(test), no_std)]
//! Il menu (`AppId::Hub`): un rullo di voci, scelte con la corona o alzando e abbassando la testa, aperte con un clic.
//!
//! La voce scelta sta al centro ed è grande quanto la lente; quella prima e quella dopo si intravedono sopra e sotto.
//! [`menu`] contiene tutte le decisioni (sette gradi a voce, la tolleranza, la pausa mentre si cammina, l'anello di
//! «tieni lo sguardo», il ritorno a casa dopo otto secondi); qui si disegna e si passano i comandi.

use io_local_anim::DefaultAnimBank;
use io_local_app_sdk::tilt::part;
use io_local_app_sdk::{
    AppCapabilities, AppId, AppInput, DashboardView, IoLocalApp, ShellCmd, ShellCmdQueue,
    SystemSnapshot,
};
use io_local_protocol::system::{OrdineMenu, VOCI_MENU};
use io_local_ui::motion::MotionPolicy;
use io_local_ui::standby::{self, Segno};
use io_local_ui::{HitTable, MenuIcon, RenderBackend, StateHasher, StereoPainter, luma};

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
    app(AppId::Nav, MenuIcon::Navigation, "Strada"),
    app(AppId::Reader, MenuIcon::Reader, "Testi"),
    app(AppId::Hosted, MenuIcon::Apps, "Le mie app"),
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

/// Dove sta il segno della voce scelta: da lì nasce l'app che si apre.
const ICON_X: f32 = 66.0;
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
        Self { menu, items: fila(&OrdineMenu::default()), shown: MENU_START as f32, mid: MENU_START as f32, dwell: false, policy: MotionPolicy::Full }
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
    }

    /// Dove sta la voce `index`, dall'alto.
    pub fn item_y(&self, index: usize) -> f32 {
        standby::MID_Y + (index as f32 - self.shown) * standby::PASSO
    }

    fn easing(&self) -> bool {
        libm::fabsf(self.menu.position() - self.shown) > 0.002
    }

    fn act(&mut self, event: MenuEvent, cmds: &mut ShellCmdQueue) {
        match event {
            MenuEvent::Open(index) => {
                let index = (index as usize).min(self.items.len() - 1);
                let anchor = (ICON_X, self.item_y(index));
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
            AppInput::ImuMotion { pitch_deg, pitch_rate_dps, .. } => {
                // Il rullo sale e scende, quindi lo muove la testa che si alza e si abbassa. Per il sensore il su è
                // positivo, le voci invece scendono. Si muove in `tick`, addolcito: i gradini del sensore non si vedono.
                self.menu.motion(-pitch_deg, -pitch_rate_dps, pitch_rate_dps, sys.hold_still)
            }
            _ => MenuEvent::None,
        };
        self.policy = sys.motion;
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
        let event = self.menu.tick(dt_s, self.dwell && !sys.hold_still);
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
        for (index, item) in self.items.iter().enumerate() {
            standby::voce(painter, index as f32 - self.shown, Segno::Menu(item.icon), item.label, "");
        }
        // «Tieni lo sguardo per aprire»: l'anello si chiude attorno al segno, e quando è chiuso si apre.
        if let Some(full) = self.menu.ring() {
            let y = self.item_y(sel);
            painter.stroke_circle(ICON_X, y, 54.0, 3.0, luma::SUBTLE, 255);
            painter.stroke_arc(ICON_X, y, 54.0, -core::f32::consts::FRAC_PI_2, core::f32::consts::TAU * full, 5.0, luma::BRIGHT, 255);
        }
    }
}

#[cfg(test)]
mod tests;
