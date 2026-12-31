#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
//! Settings (`AppId::Settings`): a list of large rows in the manner of the app menu.
//!
//! - Un elenco: la riga scelta sta in mezzo ed è accesa, ogni riga ha a destra il suo valore.
//! - La rotella muove la scelta; un clic cambia subito un interruttore, e apre un valore che ha più di due posizioni: finché
//!   è aperto la rotella cambia quello, e un altro clic lo chiude.
//! - La testa non muove niente, e niente si apre o si cambia da solo.

use core::fmt::Write as _;

use heapless::String;
use io_local_anim::DefaultAnimBank;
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

/// Brightness for each step of the crown while its value is open (`15..=255`).
pub const BRIGHTNESS_CROWN_STEP: i16 = 15;

/// Le righe, nell'ordine in cui si vedono. Poche: sulla lente c'è quello che si cambia portandoli; il resto (le schermate,
/// l'altezza) sta nell'app. I nomi e i valori sono gli stessi dell'app.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingRow {
    /// Panel brightness, `0..=100 %`.
    Brightness = 0,
    /// La luce segue quella che c'è intorno.
    LuceAuto = 1,
    /// Con quale disegno si scrivono i numeri dell'ora.
    Cifre = 2,
    /// Cosa c'è a destra dell'ora sulla Home.
    Accanto = 3,
    /// How far away the picture is focused: 1.5, 2.5 or 5 m.
    DistancePreset = 4,
    /// Cosa accende lo schermo, oltre a un clic.
    WakeMode = 5,
    /// Completo: le cose scivolano; Ridotto: cambiano e basta.
    Motion = 6,
    /// Da che parte gira la rotella.
    Verso = 7,
    /// How far the crown is turned for one step: Light, Medium or Firm.
    CrownFeel = 8,
    /// How light a tap on the temple counts.
    TapSensitivity = 9,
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
        Self::LuceAuto,
        Self::Cifre,
        Self::Accanto,
        Self::DistancePreset,
        Self::WakeMode,
        Self::Motion,
        Self::Verso,
        Self::CrownFeel,
        Self::TapSensitivity,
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
            Self::Cifre => "Orologio",
            Self::Motion => "Movimento",
            Self::Verso => "Verso",
            Self::CrownFeel => "Scatto",
            Self::TapSensitivity => "Tocco",
            Self::LuceAuto => "Luce automatica",
            Self::Accanto => "Accanto all’ora",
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
            Self::Verso => MenuIcon::Verso,
            Self::CrownFeel => MenuIcon::Settings,
            Self::TapSensitivity => MenuIcon::Tap,
            Self::LuceAuto => MenuIcon::LuceAuto,
            Self::Accanto => MenuIcon::Day,
            Self::ExtraMemory => MenuIcon::Memoria,
            Self::AboutSystem => MenuIcon::About,
            Self::StockRollback => MenuIcon::RollBack,
        }
    }

    #[inline]
    pub const fn kind(self) -> RowKind {
        match self {
            Self::LuceAuto | Self::Motion | Self::Verso | Self::ExtraMemory => RowKind::Switch,
            Self::Brightness | Self::DistancePreset | Self::TapSensitivity | Self::WakeMode | Self::Cifre | Self::Accanto | Self::CrownFeel => RowKind::Value,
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
    scelta: u8,
    /// The chosen row's value is open for the crown.
    editing: bool,
    /// Dove sta il rullo: segue gli scatti.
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
    /// How open a row's value (or Roll Back's choices) is, 0 to 1, and which row: while it closes the choice can move on.
    apre: Glide,
    aperta: u8,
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
            scelta: 0,
            editing: false,
            rullo: Rullo::at(0.0),
            rollback_armed: false,
            rollback_chosen: false,
            rollback_idle_s: 0.0,
            about_show_ble: false,
            shown: 0,
            before: (false, false, false, false),
            apre: Glide::at(0.0),
            aperta: 0,
            now: 0,
            part_ms: 0.0,
        }
    }

    #[inline]
    pub const fn selected_index(&self) -> usize {
        self.scelta as usize
    }

    #[inline]
    pub const fn selected_row(&self) -> SettingRow {
        SettingRow::ALL[self.scelta as usize]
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

    /// Choose `row`, as steps of the crown would.
    pub fn select_row(&mut self, row: SettingRow) {
        self.muovi(row.index() as i32 - self.selected_index() as i32);
    }

    /// Scatti della rotella: l'elenco ha una cima e un fondo, e lì cede e torna.
    fn muovi(&mut self, scatti: i32) {
        let voluta = (self.scelta as i32 + scatti).clamp(0, SETTINGS_COUNT as i32 - 1) as u8;
        if voluta == self.scelta {
            return self.rullo.tira(scatti > 0, 0.12);
        }
        self.scelta = voluta;
        self.rullo.vai(voluta as f32);
        self.cancel_rollback();
        self.editing = false;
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
            sys.wake_mode.to_u8(), sys.distance_preset, sys.brightness, sys.tap_sensitivity, sys.luce_auto as u8, sys.accanto,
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

    fn easing(&self) -> bool {
        self.rullo.muove() || self.apre.wants_frame(self.now)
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
            SettingRow::Accanto => {
                let next = (sys.accanto as i16).saturating_add(delta).clamp(0, 2) as u8;
                (next != sys.accanto).then_some(SettingDelta::SetAccanto(next))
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
            SettingRow::LuceAuto => Some(SettingDelta::ToggleLuceAuto),
            SettingRow::Verso => Some(SettingDelta::ToggleVerso),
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
                None
            }
            SettingRow::StockRollback => {
                // The second does it only if the crown was turned to "Roll back" in between.
                let chosen = self.rollback_chosen;
                self.cancel_rollback();
                chosen.then_some(SettingDelta::RequestStockRollback)
            }
            SettingRow::Brightness
            | SettingRow::DistancePreset
            | SettingRow::TapSensitivity
            | SettingRow::WakeMode
            | SettingRow::Cifre
            | SettingRow::Accanto
            | SettingRow::CrownFeel => {
                self.editing = !self.editing;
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
            SettingRow::Cifre => ["Sottile", "Pieno", "Tondo"][sys.cifre.min(2) as usize],
            SettingRow::Verso => ["Naturale", "Inverso"][sys.verso.min(1) as usize],
            SettingRow::WakeMode => sys.accensione(),
            SettingRow::LuceAuto => on_off(sys.luce_auto),
            SettingRow::Accanto => ["Il mese", "Gli impegni", "Niente"][sys.accanto.min(2) as usize],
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
            uses_imu_spatial: false,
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
        // Si comincia sempre dalla prima: l'ultima è tornare al sistema di RayNeo.
        self.scelta = 0;
        self.rullo.metti(0.0);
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
                    self.muovi(i32::from(steps));
                }
            }
            AppInput::CrownPress | AppInput::TempleTap => self.press(cmds),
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
        let aperta = if self.editing || self.rollback_armed { 1.0 } else { 0.0 };
        if self.apre.target() != aperta {
            self.apre.set(self.now, aperta, policy);
            if aperta > 0.0 {
                self.aperta = self.scelta;
            }
        }
        self.rullo.passa(dt_s, policy);
    }

    fn state_hash(&self, hasher: &mut StateHasher) {
        hasher.write_u8(AppId::Settings.as_u8());
        hasher.write_u8(self.scelta);
        hasher.write_f32_quantized(self.rullo.dove(), 0.004);
        hasher.write_f32_quantized(self.apre.value(self.now), 0.01);
        hasher.write_bool(self.editing);
        hasher.write_bool(self.rollback_armed);
        hasher.write_bool(self.rollback_chosen);
        hasher.write_bool(self.about_show_ble);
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
        let aperta = SettingRow::ALL.get(self.aperta as usize).copied().unwrap_or(chosen);
        let mut value = String::<24>::new();
        self.value(aperta, sys, &mut value);
        if apre > 0.002 && aperta == SettingRow::StockRollback {
            return self.draw_ritorno(painter, apre);
        }
        for row in SettingRow::ALL {
            let d = row.index() as f32 - self.rullo.dove();
            let on = row == chosen;
            if libm::fabsf(d) > 2.4 || (row == aperta && apre > 0.002) {
                continue;
            }
            // Ogni riga dice già com'è: per saperlo non serve arrivarci.
            let mut suo = String::<24>::new();
            self.value(row, sys, &mut suo);
            if on && row == SettingRow::AboutSystem && self.about_show_ble {
                let mut about = String::<80>::new();
                Self::format_about_summary(sys, &mut about);
                standby::voce(painter, d, standby::Segno::Menu(row.icon()), &about, &suo);
                continue;
            }
            painter.with_opacity(1.0 - apre, |p| standby::voce(p, d, standby::Segno::Menu(row.icon()), row.label(), &suo));
        }
        if apre > 0.002 {
            let d = aperta.index() as f32 - self.rullo.dove();
            painter.with_offset(0.0, d * standby::PASSO, |painter| standby::aperta(painter, apre, aperta.icon(), aperta.label(), &value, aperta.meter(sys)));
        }
    }
}

impl SettingsApp {
    /// Tornare al sistema di RayNeo: la domanda, e le due risposte in fila. Quella scelta è piena e sottolineata.
    fn draw_ritorno<B: RenderBackend>(&self, painter: &mut StereoPainter<'_, B>, apre: f32) {
        painter.with_opacity(apre, |p| {
            draw_menu_icon(p, MenuIcon::RollBack, standby::SEGNO_X, 72.0, 24.0, 2.4, standby::PIENA, 255);
            standby::riga(p, "Torni al sistema di RayNeo?", standby::PAROLE_X, 82.0, standby::NORMALE, 440.0, standby::PIENA, TextAlign::Left);
            let mut x = standby::PAROLE_X;
            for (parola, scelta) in [("Annulla", !self.rollback_chosen), ("Torna", self.rollback_chosen)] {
                let luce = if scelta { standby::PIENA } else { standby::LIEVE };
                let largo = standby::riga(p, parola, x, 140.0, standby::NORMALE, 200.0, luce, TextAlign::Left);
                if scelta {
                    p.fill_rect(RectF::new(x, 150.0, largo, 3.0), 1.5, standby::PIENA, 255);
                }
                x += largo + 40.0;
            }
        });
    }
}

#[cfg(test)]
mod tests;
