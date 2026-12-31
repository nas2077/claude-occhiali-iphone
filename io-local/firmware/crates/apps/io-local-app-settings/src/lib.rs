#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
//! Settings (`AppId::Settings`): a list of large rows in the manner of the app menu.
//!
//! - A roller: the chosen row stands in the middle, large, with its value under it; its neighbours
//!   wait above and below. An open value takes the lens and the row's name steps up over it.
//! - Rows are chosen by the pitch of the head (4 degrees a row, a dead zone of 1 degree, the
//!   same hysteresis as the menu and, as there, two rows at most from where the head last
//!   rested: [`io_local_app_sdk::tilt`]) and by steps of the crown.
//! - A press flips a switch at once, and opens a value that has more than two settings: while
//!   it is open the crown's steps change it, the head moves nothing, and a press closes it.
//! - Nothing opens or changes by resting on it, and a nod does nothing.

use core::fmt::Write as _;

use heapless::String;
use io_local_anim::DefaultAnimBank;
use io_local_app_sdk::tilt::{TiltConfig, TiltSelect};
use io_local_app_sdk::{
    AppCapabilities, AppId, AppInput, IoLocalApp, SettingDelta, ShellCmd, ShellCmdQueue,
    SystemSnapshot,
};
use io_local_protocol::system::WakeMode;
use io_local_ui::motion::{Glide, Ms};
use io_local_ui::rullo::Rullo;
use io_local_ui::{
    HitTable, MenuIcon, RectF, RenderBackend, StateHasher, StereoPainter, TextAlign, draw_menu_icon, standby,
};

/// How many rows the list has.
pub const SETTINGS_COUNT: usize = 13;

/// Degrees of pitch from one row to the next, the slack round each row's middle, and how many
/// rows the head reaches from where it last rested (eleven rows are 40 degrees: too far).
pub const LIST: TiltConfig = TiltConfig { deg_per_item: 4.0, dead_deg: 1.0, reach: 2 };

/// Brightness for each step of the crown while its value is open (`15..=255`).
pub const BRIGHTNESS_CROWN_STEP: i16 = 15;

/// Le righe, nell'ordine in cui si vedono. Poche: sulla lente c'è quello che si cambia portandoli; il resto (le schermate,
/// l'altezza) sta nell'app. I nomi e i valori sono gli stessi dell'app.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingRow {
    /// Panel brightness, `0..=100 %`.
    Brightness = 0,
    /// How far away the picture is focused: 1.5, 2.5 or 5 m.
    DistancePreset = 1,
    /// Cosa accende lo schermo, oltre a un clic.
    WakeMode = 2,
    /// Con quale disegno si scrivono i numeri.
    Cifre = 3,
    /// Completo: le cose scivolano; Ridotto: cambiano e basta.
    Motion = 4,
    /// Da che parte gira la rotella.
    Verso = 5,
    /// How far the crown is turned for one step: Light, Medium or Firm.
    CrownFeel = 6,
    /// How light a tap on the temple counts.
    TapSensitivity = 7,
    /// Turning the head on the resting dashboard shows what is beside it.
    LookAround = 8,
    /// Resting the head on an item of the app menu opens it.
    HoldToOpen = 9,
    /// "Memoria extra": its clock is kept on, at a small cost.
    ExtraMemory = 10,
    /// Batteries and link.
    AboutSystem = 11,
    /// Back to the stock firmware, after a second press.
    StockRollback = 12,
}

/// Alias for [`SettingRow`].
pub type SettingKind = SettingRow;

/// What a press does to a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// On or off: a press flips it.
    Switch,
    /// More than two settings: a press opens it for the crown.
    Value,
    /// Something of its own (About, Roll Back).
    Other,
}

impl SettingRow {
    pub const ALL: [Self; SETTINGS_COUNT] = [
        Self::Brightness,
        Self::DistancePreset,
        Self::WakeMode,
        Self::Cifre,
        Self::Motion,
        Self::Verso,
        Self::CrownFeel,
        Self::TapSensitivity,
        Self::LookAround,
        Self::HoldToOpen,
        Self::ExtraMemory,
        Self::AboutSystem,
        Self::StockRollback,
    ];

    #[inline]
    pub const fn from_index(index: usize) -> Option<Self> {
        if index < SETTINGS_COUNT { Some(Self::ALL[index]) } else { None }
    }

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Brightness => "Luce",
            Self::DistancePreset => "Distanza",
            Self::WakeMode => "Accensione",
            Self::Cifre => "Numeri",
            Self::Motion => "Movimento",
            Self::Verso => "Verso",
            Self::CrownFeel => "Scatto",
            Self::TapSensitivity => "Tocco",
            Self::LookAround => "Guardati intorno",
            Self::HoldToOpen => "Apri quando mi fermo",
            Self::ExtraMemory => "Memoria extra",
            Self::AboutSystem => "Informazioni",
            Self::StockRollback => "Torna a RayNeo",
        }
    }

    #[inline]
    pub const fn icon(self) -> MenuIcon {
        match self {
            Self::Brightness => MenuIcon::Brightness,
            Self::DistancePreset => MenuIcon::Focus,
            Self::WakeMode => MenuIcon::Wake,
            Self::Cifre => MenuIcon::Dashboard,
            Self::Motion => MenuIcon::Motion,
            Self::Verso => MenuIcon::Parallax,
            Self::CrownFeel => MenuIcon::Settings,
            Self::TapSensitivity => MenuIcon::Tap,
            Self::LookAround => MenuIcon::LookAround,
            Self::HoldToOpen => MenuIcon::Hold,
            Self::ExtraMemory => MenuIcon::Apps,
            Self::AboutSystem => MenuIcon::About,
            Self::StockRollback => MenuIcon::RollBack,
        }
    }

    #[inline]
    pub const fn kind(self) -> RowKind {
        match self {
            Self::LookAround | Self::HoldToOpen | Self::Motion | Self::Verso | Self::ExtraMemory => RowKind::Switch,
            Self::Brightness | Self::DistancePreset | Self::TapSensitivity | Self::WakeMode | Self::Cifre | Self::CrownFeel => RowKind::Value,
            Self::AboutSystem | Self::StockRollback => RowKind::Other,
        }
    }

    /// How full the row's meter is, for the one row that has it.
    fn meter(self, sys: &SystemSnapshot) -> Option<f32> {
        match self {
            Self::Brightness => Some(sys.brightness as f32 / 255.0),
            _ => None,
        }
    }
}

/// See the crate.
#[derive(Debug, Clone)]
pub struct SettingsApp {
    tilt: TiltSelect,
    /// The chosen row's value is open for the crown.
    editing: bool,
    /// Dove sta il rullo: segue la testa e gli scatti.
    rullo: Rullo,
    /// Roll Back's two choices are open: Cancel, which is chosen as they open, and Roll back.
    rollback_armed: bool,
    /// "Roll back" is the one chosen.
    rollback_chosen: bool,
    /// Seconds the two choices have been left alone.
    rollback_idle_s: f32,
    about_show_ble: bool,
    /// Un segno di tutti i valori: si ridisegna quando cambia.
    shown: u64,
    /// Before the last press: the value open, Roll Back's choices open, its choice, and what
    /// About showed. See `undo_press`.
    before: (bool, bool, bool, bool),
    /// How open the chosen row's value (or Roll Back's choices) is, 0 to 1.
    apre: Glide,
    /// The time, in milliseconds since the app was made, for the glide.
    now: Ms,
    part_ms: f32,
}

impl Default for SettingsApp {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

/// Seconds Roll Back's two choices stay open when left alone, before they close with
/// nothing done.
pub const ROLLBACK_IDLE_S: f32 = 8.0;

impl SettingsApp {
    pub const fn new() -> Self {
        Self {
            tilt: TiltSelect::new(LIST),
            editing: false,
            rullo: Rullo::at(0.0),
            rollback_armed: false,
            rollback_chosen: false,
            rollback_idle_s: 0.0,
            about_show_ble: false,
            shown: 0,
            before: (false, false, false, false),
            apre: Glide::at(0.0),
            now: 0,
            part_ms: 0.0,
        }
    }

    #[inline]
    pub const fn selected_index(&self) -> usize {
        self.tilt.selected() as usize
    }

    #[inline]
    pub const fn selected_row(&self) -> SettingRow {
        SettingRow::ALL[self.tilt.selected() as usize]
    }

    /// The chosen row's value is open: the crown's steps change it.
    #[inline]
    pub const fn is_editing(&self) -> bool {
        self.editing
    }

    #[inline]
    pub const fn is_rollback_armed(&self) -> bool {
        self.rollback_armed
    }

    /// Roll Back's choices are open and "Roll back" is the one chosen: a press now does it.
    pub const fn is_rollback_chosen(&self) -> bool {
        self.rollback_armed && self.rollback_chosen
    }

    /// Put Roll Back's choices away with nothing done.
    fn cancel_rollback(&mut self) {
        self.rollback_armed = false;
        self.rollback_chosen = false;
        self.rollback_idle_s = 0.0;
    }

    /// The About row is showing the link, not the batteries.
    #[inline]
    pub const fn about_shows_ble(&self) -> bool {
        self.about_show_ble
    }

    /// The pitch model behind the list.
    pub const fn tilt(&self) -> &TiltSelect {
        &self.tilt
    }

    /// Choose `row`, as steps of the crown would.
    pub fn select_row(&mut self, row: SettingRow) {
        let moved = self.tilt.step(row.index() as i32 - self.selected_index() as i32);
        self.chose(moved);
    }

    pub fn format_about_summary(sys: &SystemSnapshot, out: &mut String<80>) {
        out.clear();
        // Una riga sola, che sulla lente ci sta intera.
        let _ = out.push_str("Bussola ");
        // The heading only while the compass is being read; "true" once the phone has said
        // how far magnetic north is from true north here.
        match (sys.compass_set_up, sys.compass_deg) {
            (false, _) => {
                let _ = out.push_str("da tarare");
            }
            (true, None) => {
                let _ = out.push_str("tarata");
            }
            (true, Some(deg)) => {
                let _ = write!(out, "tarata, {deg}\u{b0}{}", if sys.compass_true { " veri" } else { "" });
            }
        }
    }

    #[inline]
    pub const fn brightness_to_pct(brightness: u8) -> u8 {
        (((brightness as u16) * 100 + 127) / 255) as u8
    }

    #[inline]
    pub fn sync_snapshot(&mut self, sys: &SystemSnapshot) {
        let mut segno = StateHasher::new();
        for n in [
            sys.wake_mode.to_u8(), sys.distance_preset, sys.brightness, sys.tap_sensitivity, sys.look_around as u8, sys.dwell_open as u8,
            sys.motion_full as u8, sys.crown_level, sys.verso, sys.cifre, sys.extra_memory as u8, sys.extra_memory_note,
            sys.ble_connected as u8, sys.battery_left_pct, sys.battery_right_pct, sys.compass_set_up as u8, sys.compass_true as u8,
        ] {
            segno.write_u8(n);
        }
        // La bussola si legge solo sotto Informazioni.
        if self.selected_row() == SettingRow::AboutSystem {
            segno.write_u32(sys.compass_deg.map_or(u32::MAX, u32::from));
        }
        self.shown = segno.finish();
    }

    fn chose(&mut self, moved: bool) {
        if moved {
            self.cancel_rollback();
            self.editing = false;
        }
    }

    fn easing(&self) -> bool {
        self.rullo.muove() || self.tilt.position() != self.rullo.verso() || self.apre.wants_frame(self.now)
    }

    /// Steps of the crown on a row whose value is open.
    fn adjust(&mut self, row: SettingRow, delta: i16, sys: &SystemSnapshot, cmds: &mut ShellCmdQueue) {
        let setting = match row {
            SettingRow::Brightness => {
                let next = (sys.brightness as i16 + delta.saturating_mul(BRIGHTNESS_CROWN_STEP)).clamp(15, 255) as u8;
                (next != sys.brightness).then_some(SettingDelta::SetBrightness(next))
            }
            SettingRow::DistancePreset => {
                let next = (sys.distance_preset as i16 + delta).clamp(0, 2) as u8;
                (next != sys.distance_preset).then_some(SettingDelta::SetDistancePreset(next))
            }
            SettingRow::TapSensitivity => {
                let next = (sys.tap_sensitivity as i16 + delta).clamp(0, 2) as u8;
                (next != sys.tap_sensitivity).then_some(SettingDelta::SetTapSensitivity(next))
            }
            SettingRow::Cifre => {
                let next = (sys.cifre as i16).saturating_add(delta).clamp(0, 2) as u8;
                (next != sys.cifre).then_some(SettingDelta::SetCifre(next))
            }
            SettingRow::CrownFeel => {
                let next = (sys.crown_level as i16).saturating_add(delta).clamp(0, 2) as u8;
                (next != sys.crown_level).then_some(SettingDelta::SetCrownLevel(next))
            }
            SettingRow::WakeMode => {
                let now = match sys.wake_mode {
                    WakeMode::Off => 0i32,
                    WakeMode::HeadUp => 1,
                    WakeMode::HeadDown => 2,
                };
                let next = match (now + delta as i32).rem_euclid(3) {
                    0 => WakeMode::Off,
                    1 => WakeMode::HeadUp,
                    _ => WakeMode::HeadDown,
                };
                (next != sys.wake_mode).then_some(SettingDelta::SetWakeMode(next))
            }
            _ => None,
        };
        if let Some(setting) = setting {
            let _ = cmds.push(ShellCmd::UpdateSetting(setting));
        } else {
            // Più di così non va: il valore cede e torna.
            self.rullo.tira(delta > 0, 0.08);
        }
    }

    /// A press or a tap on the chosen row.
    fn press(&mut self, cmds: &mut ShellCmdQueue) {
        self.before = (self.editing, self.rollback_armed, self.rollback_chosen, self.about_show_ble);
        let setting = match self.selected_row() {
            SettingRow::LookAround => Some(SettingDelta::ToggleLookAround),
            SettingRow::Verso => Some(SettingDelta::ToggleVerso),
            SettingRow::HoldToOpen => Some(SettingDelta::ToggleDwellOpen),
            SettingRow::Motion => Some(SettingDelta::ToggleMotion),
            SettingRow::ExtraMemory => Some(SettingDelta::ToggleExtraMemory),
            SettingRow::AboutSystem => {
                self.about_show_ble = !self.about_show_ble;
                None
            }
            SettingRow::StockRollback if !self.rollback_armed => {
                // The first press only opens the two choices, with Cancel chosen.
                self.rollback_armed = true;
                self.rollback_chosen = false;
                self.rollback_idle_s = 0.0;
                self.tilt.let_go();
                None
            }
            SettingRow::StockRollback => {
                // The second does it only if the crown was turned to "Roll back" in between.
                let chosen = self.rollback_chosen;
                self.cancel_rollback();
                self.tilt.let_go();
                chosen.then_some(SettingDelta::RequestStockRollback)
            }
            SettingRow::Brightness
            | SettingRow::DistancePreset
            | SettingRow::TapSensitivity
            | SettingRow::WakeMode
            | SettingRow::Cifre
            | SettingRow::CrownFeel => {
                self.editing = !self.editing;
                // The head was free to move while the value was open: start from where it is.
                self.tilt.let_go();
                None
            }
        };
        if let Some(setting) = setting {
            let _ = cmds.push(ShellCmd::UpdateSetting(setting));
        }
    }

    fn value(&self, row: SettingRow, sys: &SystemSnapshot, out: &mut String<24>) {
        out.clear();
        let on_off = |on: bool| if on { "Sì" } else { "No" };
        let word = match row {
            SettingRow::Brightness => {
                let _ = write!(out, "{}%", Self::brightness_to_pct(sys.brightness));
                return;
            }
            SettingRow::AboutSystem if !self.about_show_ble => {
                let _ = write!(out, "Batterie {}% e {}%", sys.battery_left_pct.min(100), sys.battery_right_pct.min(100));
                return;
            }
            SettingRow::AboutSystem => {
                if sys.ble_connected { "Collegati" } else { "Scollegati" }
            }
            SettingRow::DistancePreset => sys.distanza(),
            // Poco sensibile vuol dire che il tocco dev'essere deciso.
            SettingRow::TapSensitivity => ["Deciso", "Medio", "Leggero"][sys.tap_sensitivity.min(2) as usize],
            SettingRow::CrownFeel => ["Leggero", "Medio", "Duro"][sys.crown_level.min(2) as usize],
            SettingRow::Cifre => ["Alti", "Pieni", "Tondi"][sys.cifre.min(2) as usize],
            SettingRow::Verso => ["Naturale", "Inverso"][sys.verso.min(1) as usize],
            SettingRow::WakeMode => sys.accensione(),
            SettingRow::LookAround => on_off(sys.look_around),
            SettingRow::HoldToOpen => on_off(sys.dwell_open),
            SettingRow::ExtraMemory if sys.extra_memory && sys.extra_memory_note >= 16 => "Non c'è",
            SettingRow::ExtraMemory => on_off(sys.extra_memory),
            SettingRow::Motion => {
                if sys.motion_full { "Completo" } else { "Ridotto" }
            }
            SettingRow::StockRollback => "Il sistema originale",
        };
        let _ = out.push_str(word);
    }
}

impl IoLocalApp for SettingsApp {
    #[inline]
    fn id(&self) -> AppId {
        AppId::Settings
    }

    #[inline]
    fn capabilities(&self) -> AppCapabilities {
        AppCapabilities {
            imu_pointer: false,
            uses_imu_spatial: true,
            // While Roll Back's choices are open the app is looked in on, so that they close
            // by themselves on time.
            continuous_render: self.easing() || self.rollback_armed,
            // A nod is a pitch of the head, and pitch moves the rows here: it confirms nothing.
            allow_nod_confirm: false,
        }
    }

    /// Roll Back's answer cannot be taken back, and the extra memory is started by its switch.
    /// Of the rest the shell keeps what a setting was.
    fn press_waits(&self, _sys: &SystemSnapshot) -> bool {
        self.rollback_armed || self.selected_row() == SettingRow::ExtraMemory
    }

    fn undo_press(&mut self) {
        (self.editing, self.rollback_armed, self.rollback_chosen, self.about_show_ble) = self.before;
        self.rollback_idle_s = 0.0;
    }

    fn on_enter(&mut self, sys: &SystemSnapshot) {
        self.sync_snapshot(sys);
        // The row last chosen is kept; where the head is now is its middle.
        let at = self.tilt.selected();
        self.tilt.open(SETTINGS_COUNT as u8, at);
        self.rullo.metti(at as f32);
        self.apre.snap(0.0);
        self.editing = false;
        self.cancel_rollback();
    }

    fn on_exit(&mut self) {
        self.editing = false;
        self.cancel_rollback();
    }

    fn on_input(
        &mut self,
        input: AppInput,
        sys: &SystemSnapshot,
        _anim: &mut DefaultAnimBank,
        cmds: &mut ShellCmdQueue,
    ) {
        self.sync_snapshot(sys);
        match input {
            AppInput::CrownRotate(steps) if steps != 0 => {
                if self.rollback_armed {
                    // Down or right is "Roll back", up or left is Cancel; neither does anything yet.
                    self.rollback_chosen = steps > 0;
                    self.rollback_idle_s = 0.0;
                } else if self.editing {
                    self.adjust(self.selected_row(), steps, sys, cmds);
                } else {
                    let moved = self.tilt.step(i32::from(steps));
                    self.chose(moved);
                    if !moved {
                        self.rullo.tira(steps > 0, 0.12);
                    }
                }
            }
            AppInput::CrownPress | AppInput::TempleTap => self.press(cmds),
            AppInput::ImuMotion { pitch_deg, pitch_rate_dps, .. } => {
                if self.editing || self.rollback_armed || sys.hold_still {
                    self.tilt.let_go();
                    return;
                }
                // The sensor's pitch grows upward; the rows run downward.
                let moved = self.tilt.motion(-pitch_deg, -pitch_rate_dps, pitch_rate_dps);
                self.chose(moved);
            }
            _ => {}
        }
    }

    fn tick(
        &mut self,
        dt_s: f32,
        sys: &SystemSnapshot,
        _anim: &mut DefaultAnimBank,
        _cmds: &mut ShellCmdQueue,
    ) {
        self.sync_snapshot(sys);
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        if self.rollback_armed {
            self.rollback_idle_s += dt_s;
            if self.rollback_idle_s >= ROLLBACK_IDLE_S {
                self.cancel_rollback();
            }
        }
        let policy = sys.motion_mano();
        let dt = if self.apre.wants_frame(self.now) { io_local_anim::passo(dt_s, false) } else { dt_s };
        self.part_ms += dt.min(3600.0) * 1000.0;
        let whole = self.part_ms as u32;
        self.part_ms -= whole as f32;
        self.now += whole as Ms;
        let moved = self.tilt.tick(dt_s);
        self.chose(moved);
        let aperta = if self.editing || self.rollback_armed { 1.0 } else { 0.0 };
        if self.apre.target() != aperta {
            self.apre.set(self.now, aperta, policy);
        }
        self.rullo.vai(self.tilt.position());
        self.rullo.passa(dt_s, policy);
    }

    fn state_hash(&self, hasher: &mut StateHasher) {
        hasher.write_u8(AppId::Settings.as_u8());
        hasher.write_u8(self.tilt.selected());
        hasher.write_f32_quantized(self.rullo.dove(), 0.004);
        hasher.write_f32_quantized(self.apre.value(self.now), 0.01);
        hasher.write_bool(self.editing);
        hasher.write_bool(self.rollback_armed);
        hasher.write_bool(self.rollback_chosen);
        hasher.write_bool(self.about_show_ble);
        hasher.write_bool(self.tilt.walking());
        hasher.write_u64(self.shown);
    }

    fn render<B: RenderBackend>(
        &mut self,
        painter: &mut StereoPainter<'_, B>,
        sys: &SystemSnapshot,
        _anim: &mut DefaultAnimBank,
        _hits: &mut HitTable<32>,
    ) {
        self.sync_snapshot(sys);
        let chosen = self.selected_row();
        let apre = self.apre.value(self.now);
        let mut value = String::<24>::new();
        self.value(chosen, sys, &mut value);
        if apre > 0.002 && chosen == SettingRow::StockRollback {
            return self.draw_ritorno(painter, apre);
        }
        for row in SettingRow::ALL {
            let d = row.index() as f32 - self.rullo.dove();
            let on = row == chosen;
            if libm::fabsf(d) > 1.7 || (on && apre > 0.002) {
                continue;
            }
            let mut about = String::<80>::new();
            let under = match row {
                _ if !on => "",
                _ if self.tilt.walking() => "Cammini: usa la rotella",
                SettingRow::AboutSystem if self.about_show_ble => {
                    Self::format_about_summary(sys, &mut about);
                    about.as_str()
                }
                _ => value.as_str(),
            };
            painter.with_opacity(1.0 - apre, |p| standby::voce(p, d, standby::Segno::Menu(row.icon()), row.label(), under));
        }
        if apre > 0.002 {
            let cede = self.rullo.dove() - self.rullo.verso();
            painter.with_offset(0.0, -cede * standby::PASSO, |painter| standby::aperta(painter, apre, chosen.icon(), chosen.label(), &value, chosen.meter(sys)));
        }
    }
}

impl SettingsApp {
    /// Tornare al sistema di RayNeo: la domanda, e le due risposte in fila. Quella scelta è piena e sottolineata.
    fn draw_ritorno<B: RenderBackend>(&self, painter: &mut StereoPainter<'_, B>, apre: f32) {
        painter.with_opacity(apre, |p| {
            draw_menu_icon(p, MenuIcon::RollBack, 66.0, standby::MID_Y, 80.0, 6.0, standby::PIENA, 255);
            standby::riga(p, "Torni al sistema di RayNeo?", 134.0, 58.0, 30.0, 388.0, standby::MEDIA, TextAlign::Left);
            let mut x = 134.0;
            for (parola, scelta) in [("Annulla", !self.rollback_chosen), ("Torna", self.rollback_chosen)] {
                let luce = if scelta { standby::PIENA } else { standby::LIEVE };
                let largo = standby::riga(p, parola, x, 148.0, 58.0, 240.0, luce, TextAlign::Left);
                if scelta {
                    p.fill_rect(RectF::new(x, 164.0, largo, 5.0), 2.5, standby::PIENA, 255);
                }
                x += largo + 36.0;
            }
        });
    }
}

#[cfg(test)]
mod tests;
