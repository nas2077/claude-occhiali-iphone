#![cfg_attr(not(test), no_std)]
//! Il menu (`AppId::Hub`): un rullo di app, scelte con la rotella e aperte con un clic. Nient'altro: la testa non muove niente, e
//! alla Home si torna tenendo premuto, come da ogni pagina.

use io_local_anim::DefaultAnimBank;
use io_local_app_sdk::{
    AppCapabilities, AppId, AppInput, DashboardView, IoLocalApp, ShellCmd, ShellCmdQueue,
    SystemSnapshot,
};
use io_local_protocol::system::{OrdineMenu, VOCI_MENU};
use io_local_ui::rullo::{Rullo, in_tondo};
use io_local_ui::standby::{self, Segno};
use io_local_ui::{HitTable, MenuIcon, RenderBackend, StateHasher, StereoPainter};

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

/// Le app, nell'ordine di serie. Niente Home (ci si torna tenendo premuto) e niente musica: gli occhiali non hanno altoparlanti.
pub const MENU_ITEMS: [MenuItem; 9] = [
    app(AppId::Reader, MenuIcon::Reader, "Teleprompter"),
    app(AppId::Nav, MenuIcon::Navigation, "Navigatore"),
    view(DashboardView::Live, MenuIcon::Live, "Life Log"),
    view(DashboardView::Day, MenuIcon::Day, "Calendario"),
    view(DashboardView::Todos, MenuIcon::Todos, "Da fare"),
    view(DashboardView::Notifiche, MenuIcon::Notifiche, "Notifiche"),
    view(DashboardView::Traduci, MenuIcon::Traduci, "Traduci"),
    app(AppId::Hosted, MenuIcon::Apps, "Le mie app"),
    app(AppId::Settings, MenuIcon::Settings, "Impostazioni"),
];

/// La voce che ha quel numero in `OrdineMenu`.
fn voce(numero: u8) -> Option<MenuItem> {
    let posto = match numero {
        6 => 0,
        5 => 1,
        2 => 2,
        4 => 3,
        1 => 4,
        11 => 5,
        10 => 6,
        7 => 7,
        8 => 8,
        _ => return None,
    };
    MENU_ITEMS.get(posto).copied()
}

/// La fila scelta sul telefono, o quella di serie.
fn fila(scelta: &OrdineMenu) -> heapless::Vec<MenuItem, VOCI_MENU> {
    match scelta.voci() {
        [] => MENU_ITEMS.into_iter().collect(),
        voci => {
            let scelte: heapless::Vec<MenuItem, VOCI_MENU> = voci.iter().filter_map(|&n| voce(n)).collect();
            if scelte.is_empty() { MENU_ITEMS.into_iter().collect() } else { scelte }
        }
    }
}

/// See the crate.
#[derive(Debug, Clone)]
pub struct HubApp {
    scelta: u8,
    items: heapless::Vec<MenuItem, VOCI_MENU>,
    rullo: Rullo,
    /// Le voci stanno in tondo: girando oltre la fine il rullo va avanti nello stesso verso, e qui c'è di quante voci.
    giro: f32,
}

impl Default for HubApp {
    fn default() -> Self {
        Self::new()
    }
}

impl HubApp {
    pub fn new() -> Self {
        Self { scelta: 0, items: fila(&OrdineMenu::default()), rullo: Rullo::at(0.0), giro: 0.0 }
    }

    pub const fn selected_index(&self) -> usize {
        self.scelta as usize
    }

    /// What a press would open now.
    pub fn focused(&self) -> MenuTarget {
        self.items[self.selected_index()].target
    }

    /// Choose the item that opens `target`, as steps of the crown would. `false` if the menu
    /// has none for it.
    pub fn focus(&mut self, target: MenuTarget) -> bool {
        match self.items.iter().position(|item| item.target == target) {
            Some(index) => {
                self.gira(index as i32 - self.scelta as i32);
                true
            }
            None => false,
        }
    }

    /// Back to the item the menu opens on.
    pub fn reset_focus(&mut self) {
        (self.scelta, self.giro) = (0, 0.0);
        self.rullo.metti(0.0);
    }

    /// Scatti della rotella. Oltre un'estremità si ricomincia dall'altra, e il rullo non torna indietro per tutta la fila.
    fn gira(&mut self, scatti: i32) {
        let quante = self.items.len() as i32;
        let voluta = self.scelta as i32 + scatti;
        if self.in_tondo() {
            self.scelta = voluta.rem_euclid(quante) as u8;
            self.giro += (voluta - self.scelta as i32) as f32;
        } else {
            self.scelta = voluta.clamp(0, quante - 1) as u8;
            if voluta != self.scelta as i32 {
                self.rullo.tira(scatti > 0, 0.12);
            }
        }
        self.rullo.vai(self.scelta as f32 + self.giro);
    }

    /// Le righe sulla lente sono cinque: con meno di sei voci la fila non fa il tondo, la stessa si vedrebbe due volte.
    fn in_tondo(&self) -> bool {
        self.items.len() >= 6
    }

    /// Quanto la voce `index` è sotto il centro, in voci.
    fn lontana(&self, index: usize) -> f32 {
        let (voce, dove) = (index as f32, self.rullo.dove());
        if self.in_tondo() { in_tondo(voce, dove, self.items.len()) } else { voce - dove }
    }

    /// Dove sta la voce `index`, dall'alto.
    pub fn item_y(&self, index: usize) -> f32 {
        standby::MID_Y + self.lontana(index) * standby::PASSO
    }
}

impl IoLocalApp for HubApp {
    fn id(&self) -> AppId {
        AppId::Hub
    }

    fn capabilities(&self) -> AppCapabilities {
        AppCapabilities { continuous_render: self.rullo.muove(), ..AppCapabilities::default() }
    }

    fn on_enter(&mut self, sys: &SystemSnapshot) {
        self.items = fila(&sys.menu);
        self.reset_focus();
    }

    fn on_input(
        &mut self,
        input: AppInput,
        _sys: &SystemSnapshot,
        _anim: &mut DefaultAnimBank,
        cmds: &mut ShellCmdQueue,
    ) {
        match input {
            AppInput::CrownRotate(steps) if steps != 0 => self.gira(i32::from(steps)),
            AppInput::CrownPress | AppInput::TempleTap => {
                let _ = cmds.push(match self.focused() {
                    MenuTarget::App(app) => ShellCmd::OpenApp { app, anchor: (standby::SEGNO_X, self.item_y(self.selected_index())) },
                    MenuTarget::View(view) => ShellCmd::OpenDashboard(view),
                });
            }
            _ => {}
        }
    }

    fn tick(&mut self, dt_s: f32, sys: &SystemSnapshot, _anim: &mut DefaultAnimBank, _cmds: &mut ShellCmdQueue) {
        if dt_s.is_finite() && dt_s > 0.0 {
            self.rullo.passa(dt_s, sys.motion_mano());
        }
    }

    fn state_hash(&self, hasher: &mut StateHasher) {
        hasher.write_u8(AppId::Hub.as_u8());
        hasher.write_u8(self.scelta);
        hasher.write_f32_quantized(self.lontana(0), 0.004);
    }

    fn render<B: RenderBackend>(
        &mut self,
        painter: &mut StereoPainter<'_, B>,
        _sys: &SystemSnapshot,
        _anim: &mut DefaultAnimBank,
        _hits: &mut HitTable<32>,
    ) {
        for (index, item) in self.items.iter().enumerate() {
            standby::voce(painter, self.lontana(index), Segno::Menu(item.icon), item.label, "");
        }
    }
}

#[cfg(test)]
mod tests;
