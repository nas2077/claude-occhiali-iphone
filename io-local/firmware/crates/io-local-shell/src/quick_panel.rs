//! Il pannello rapido: quello che si cambia più spesso, un rullo come il menu. Si apre solo se nell'app un gesto è messo su
//! «Pannello rapido». La rotella sceglie la voce, un clic la cambia o la apre.

use core::fmt::Write;

use heapless::String;
use io_local_anim::{Spring1D, SpringPreset, clamp01, passo};
use io_local_app_sdk::{SettingDelta, SystemSnapshot};
use io_local_ui::motion::MotionPolicy;
use io_local_ui::rullo::{Rullo, in_tondo};
use io_local_ui::standby::{self, Segno};
use io_local_ui::{MenuIcon, RenderBackend, StateHasher, StereoPainter};

/// Le tre luci fra cui gira un clic: 40, 70 e 95 per cento.
pub const LUCE_BASSA: u8 = 102;
pub const LUCE_MEDIA: u8 = 179;
pub const LUCE_ALTA: u8 = 242;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickAction {
    Luce,
    Distanza,
    Accensione,
    Impostazioni,
    Spegni,
}

impl QuickAction {
    pub const ALL: [Self; 5] = [Self::Luce, Self::Distanza, Self::Accensione, Self::Impostazioni, Self::Spegni];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Luce => "Luce",
            Self::Distanza => "Distanza",
            Self::Accensione => "Accensione",
            Self::Impostazioni => "Impostazioni",
            Self::Spegni => "Spegni",
        }
    }

    const fn icon(self) -> MenuIcon {
        match self {
            Self::Luce => MenuIcon::Brightness,
            Self::Distanza => MenuIcon::Focus,
            Self::Accensione => MenuIcon::Wake,
            Self::Impostazioni => MenuIcon::Settings,
            Self::Spegni => MenuIcon::Quiet,
        }
    }

    /// Com'è adesso, sotto la voce scelta.
    pub fn valore(self, sys: &SystemSnapshot) -> String<16> {
        let mut out = String::new();
        let _ = match self {
            Self::Luce => write!(out, "{}%", (sys.brightness as u16 * 100 + 127) / 255),
            Self::Distanza => out.write_str(sys.distanza()),
            Self::Accensione => out.write_str(sys.accensione()),
            Self::Impostazioni | Self::Spegni => Ok(()),
        };
        out
    }

    /// Se un clic si può disfare quando poi risulta essere il primo di due.
    pub const fn si_disfa(self) -> bool {
        !matches!(self, Self::Impostazioni | Self::Spegni)
    }
}

/// Cosa ha chiesto un clic.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum QuickPanelOutcome {
    /// Il pannello resta aperto: si vede subito com'è venuto.
    ApplySetting(SettingDelta),
    OpenSettings,
    SleepNow,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuickPanel {
    open: bool,
    /// Quanto è aperto, da 0 a 1.
    apre: Spring1D,
    scelta: u8,
    rullo: Rullo,
}

impl Default for QuickPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl QuickPanel {
    pub const fn new() -> Self {
        Self { open: false, apre: Spring1D::new(0.0, SpringPreset::Sheet), scelta: 0, rullo: Rullo::at(0.0) }
    }

    pub fn open(&mut self) {
        if !self.open {
            self.open = true;
            self.apre.set_target(1.0);
            self.scelta = 0;
            self.rullo.metti(0.0);
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.apre.set_target(0.0);
    }

    pub fn close_immediate(&mut self) {
        self.open = false;
        self.apre.snap(0.0);
    }

    pub const fn is_open(&self) -> bool {
        self.open
    }

    /// Aperto, o ancora in vista mentre si chiude.
    pub fn is_visible(&self) -> bool {
        self.open || self.apre.value() > 0.008
    }

    pub fn is_animating(&self) -> bool {
        !self.apre.is_settled(Spring1D::DEFAULT_EPS) || (self.open && self.rullo.muove())
    }

    pub fn open_progress(&self) -> f32 {
        clamp01(self.apre.value())
    }

    pub const fn selected(&self) -> QuickAction {
        QuickAction::ALL[self.scelta as usize]
    }

    pub fn tick(&mut self, dt_s: f32, policy: MotionPolicy) {
        if !self.apre.is_settled(Spring1D::DEFAULT_EPS) {
            self.apre.step(passo(dt_s, self.apre.velocity() == 0.0));
        }
        if policy == MotionPolicy::Reduced || self.apre.is_settled(Spring1D::DEFAULT_EPS) {
            self.apre.snap(self.apre.target());
        }
        self.rullo.passa(dt_s, policy);
    }

    /// Scatti della rotella: il rullo gira in tondo.
    pub fn gira(&mut self, scatti: i16) {
        let quante = QuickAction::ALL.len() as i32;
        self.scelta = (self.scelta as i32 + scatti as i32).rem_euclid(quante) as u8;
        self.rullo.vai(self.rullo.verso() + scatti as f32);
    }

    /// Un clic sulla voce scelta.
    pub fn premi(&mut self, sys: &SystemSnapshot) -> QuickPanelOutcome {
        match self.selected() {
            QuickAction::Luce => QuickPanelOutcome::ApplySetting(SettingDelta::SetBrightness(match sys.brightness {
                0..140 => LUCE_MEDIA,
                140..215 => LUCE_ALTA,
                _ => LUCE_BASSA,
            })),
            QuickAction::Distanza => QuickPanelOutcome::ApplySetting(SettingDelta::CycleDistancePreset),
            QuickAction::Accensione => QuickPanelOutcome::ApplySetting(SettingDelta::CycleWakeMode),
            QuickAction::Impostazioni => QuickPanelOutcome::OpenSettings,
            QuickAction::Spegni => QuickPanelOutcome::SleepNow,
        }
    }

    pub fn state_hash(&self, h: &mut StateHasher) {
        h.write_bool(self.open);
        h.write_f32_quantized(self.apre.value(), 0.005);
        h.write_u8(self.scelta);
        h.write_f32_quantized(self.rullo.dove(), 0.004);
    }

    pub fn render<B: RenderBackend>(&self, painter: &mut StereoPainter<'_, B>, sys: &SystemSnapshot) {
        // La pagina sotto se n'è già andata quando questo si accende: due scritte grandi una sull'altra non si leggono.
        let luce = clamp01(self.open_progress() * 2.0 - 1.0);
        if luce <= 0.0 {
            return;
        }
        painter.with_opacity(luce, |p| {
            for (n, voce) in QuickAction::ALL.into_iter().enumerate() {
                let d = in_tondo(n as f32, self.rullo.dove(), QuickAction::ALL.len());
                standby::voce(p, d, Segno::Menu(voce.icon()), voce.label(), &voce.valore(sys));
            }
        });
    }
}
