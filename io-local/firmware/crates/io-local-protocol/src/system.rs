//! System channel (`CHANNEL_SYSTEM = 0x0F`) binary messages.
//!
//! Wire envelope on RNLink `Business::System (0x0F)`:
//! ```text
//! [version: u8 = 0x01][msg_tag: u8][payload...]
//! ```
//!
//! Message tags:
//! - `0x01`: [`ClockSync`] (Phone -> Glasses, 10 bytes total)
//! - `0x02`: [`PhoneState`] (Phone -> Glasses, 6 bytes total)
//! - `0x03`: [`SettingsSync`] (Phone <-> Glasses, 9–12 bytes; optional debug/caption/translation fields)
//! - `0x04`: [`HandoffCmd`] (Phone -> Glasses, 3 bytes total)
//! - `0x05`: [`GlassesStatus`] (Glasses -> Phone, 10 bytes total)
//! - `0x06`: explicit settings read, answered with [`SettingsSync`]
//! - `0x07`: [`OwnSettings`] (Phone <-> Glasses, 9 bytes): the settings the glasses keep
//!   themselves. Every one from the phone is answered with all of them as they then stand
//! - `0x08`: [`Gesti`] (Phone <-> Glasses, 8 bytes): what the crown and the temple do. Answered whole, like `0x07`
//! - `0x0A`: [`OrdineMenu`] (Phone <-> Glasses, 4 to 15 bytes): which apps the menu has, and in what order
//! - `0x09`: back to RayNeo's own system (Phone -> Glasses, 5 bytes: `RN!` after the tag)

use crate::PROTOCOL_VERSION;
use crate::wire::{ProtoError, Reader, Writer};

/// RNLink business channel ID for system messages (`Business::System`).
pub const CHANNEL_SYSTEM: u8 = 0x0F;

/// Leading protocol magic / version byte on `CHANNEL_SYSTEM`.
pub const SYSTEM_PROTO_VERSION: u8 = PROTOCOL_VERSION;

/// `SystemMessage` wire tags.
pub const TAG_CLOCK_SYNC: u8 = 0x01;
pub const TAG_PHONE_STATE: u8 = 0x02;
pub const TAG_SETTINGS_SYNC: u8 = 0x03;
pub const TAG_HANDOFF_CMD: u8 = 0x04;
pub const TAG_GLASSES_STATUS: u8 = 0x05;
pub const TAG_SETTINGS_READ: u8 = 0x06;
pub const TAG_OWN_SETTINGS: u8 = 0x07;
pub const TAG_GESTI: u8 = 0x08;
pub const TAG_TORNA_ORIGINALE: u8 = 0x09;
pub const TAG_MENU: u8 = 0x0A;

/// What follows [`TAG_TORNA_ORIGINALE`]: a stray or cut message must never restart the glasses.
pub const PAROLA_ORIGINALE: [u8; 3] = *b"RN!";

/// What the third byte of [`OwnSettings`] says: which settings there are. A later one adds its
/// own after these and raises this; these stay where they are.
pub const OWN_SETTINGS_REVISION: u8 = 3;

/// In [`OwnSettings`], a setting that is left as it is.
const LEAVE: u8 = 0xFF;

/// Wall-clock time synchronization from Phone to Glasses (`tag = 0x01`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockSync {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// Companion phone power / screen / link status (`tag = 0x02`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhoneState {
    pub battery_pct: u8,
    pub charging: bool,
    pub screen_on: bool,
    pub rssi_dbm: i8,
}

/// Head-gesture wake mode configured in companion settings.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeMode {
    Off = 0,
    HeadUp = 1,
    HeadDown = 2,
}

impl WakeMode {
    #[inline]
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    #[inline]
    pub const fn from_u8(v: u8) -> Result<Self, ProtoError> {
        match v {
            0 => Ok(Self::Off),
            1 => Ok(Self::HeadUp),
            2 => Ok(Self::HeadDown),
            _ => Err(ProtoError::InvalidTag),
        }
    }
}

/// Glasses display / UX / gesture settings synchronized between Phone and Glasses (`tag = 0x03`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsSync {
    pub wake_mode: WakeMode,
    pub distance_preset: u8,
    pub brightness: u8,
    pub parallax_pct: u8,
    pub light_home: bool,
    pub tap_sensitivity: u8,
    pub wake_angle_deg: u8,
    /// Optional top-left real-time FPS / GPU / Atlas / IMU debug overlay toggle (wire byte 10).
    pub debug_hud: bool,
    /// Clean-room live captions toggle (wire byte 11; defaults to enabled for legacy peers).
    pub captions_enabled: bool,
    /// Clean-room live translation toggle (wire byte 12; defaults to enabled for legacy peers).
    pub translation_enabled: bool,
    /// Top panel row of the picture, `0..=60` (wire byte 13; a peer that leaves it out gets 60,
    /// the position this firmware has always used).
    pub picture_row: u8,
}

/// The settings that are kept on the glasses, where the wearer changes them too (`tag = 0x07`).
/// From the phone: those to change, `None` for the rest (all `None` only asks). From the
/// glasses: every one as it stands. They are apart from [`SettingsSync`] because the phone
/// writes that whole record back at each connection, and these must not be written over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OwnSettings {
    pub look_around: Option<bool>,
    /// "Motion": true is Full, false Reduced.
    pub motion_full: Option<bool>,
    /// "Crown": 0 Light, 1 Medium, 2 Firm.
    pub crown_level: Option<u8>,
    pub hold_to_open: Option<bool>,
    pub extra_memory: Option<bool>,
    /// From the glasses: how the extra memory stands (`io_local_hal::psram_keep::Keep::note`).
    pub extra_memory_note: u8,
    /// Con quale disegno si scrivono i numeri: 0 Alti, 1 Pieni, 2 Tondi. Dalla revisione 2.
    pub cifre: Option<u8>,
    /// Il verso della rotella: 0 Naturale, 1 Inverso. Dalla revisione 3.
    pub verso: Option<u8>,
}

/// Quello che un gesto fa, scelto nell'app. I numeri sono sul filo e nella memoria degli occhiali: non cambiano mai.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Azione {
    /// Quello che quel gesto fa di suo.
    #[default]
    Solito = 0,
    Claude = 1,
    /// La schermata dell'ora.
    Ora = 2,
    /// La fila delle app.
    App = 3,
    Strada = 4,
    Testi = 5,
    Traduci = 6,
    DaFare = 7,
    Giornata = 8,
    Pannello = 9,
    Spegni = 10,
    Niente = 11,
    /// Solo per la rotella girata.
    Luce = 12,
    /// Solo per la rotella girata: tutta l'immagine più su o più giù.
    Altezza = 13,
}

impl Azione {
    pub const fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::Solito,
            1 => Self::Claude,
            2 => Self::Ora,
            3 => Self::App,
            4 => Self::Strada,
            5 => Self::Testi,
            6 => Self::Traduci,
            7 => Self::DaFare,
            8 => Self::Giornata,
            9 => Self::Pannello,
            10 => Self::Spegni,
            11 => Self::Niente,
            12 => Self::Luce,
            13 => Self::Altezza,
            _ => return None,
        })
    }

    /// Girare muove, regola o non fa niente; premere e toccare non regolano.
    pub const fn per_girare(self) -> bool {
        matches!(self, Self::Solito | Self::Niente | Self::Luce | Self::Altezza)
    }

    pub const fn per_premere(self) -> bool {
        !matches!(self, Self::Luce | Self::Altezza)
    }
}

/// Quante voci si possono mettere nella fila delle app: i loro numeri vanno da 0 a questo meno uno.
/// 0 Home, 1 Da fare, 2 Dal vivo, 3 Agenti, 4 Giornata, 5 Navigatore, 6 Testi, 7 App, 8 Impostazioni, 9 Claude, 10 Traduci.
pub const VOCI_MENU: usize = 11;
const VOCE_HOME: u8 = 0;
const VOCE_IMPOSTAZIONI: u8 = 8;

/// La fila delle app scelta sul telefono (`tag = 0x0A`). Vuota: com'è di serie.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OrdineMenu {
    quante: u8,
    voci: [u8; VOCI_MENU],
}

impl OrdineMenu {
    /// Tiene le voci che esistono, una volta sola. Home resta la prima e Impostazioni l'ultima: da lì si torna sempre indietro.
    pub fn new(chieste: &[u8]) -> Self {
        let mut ordine = Self::default();
        if chieste.is_empty() {
            return ordine;
        }
        ordine.metti(VOCE_HOME);
        for &voce in chieste {
            if voce != VOCE_IMPOSTAZIONI {
                ordine.metti(voce);
            }
        }
        ordine.metti(VOCE_IMPOSTAZIONI);
        ordine
    }

    fn metti(&mut self, voce: u8) {
        if (voce as usize) < VOCI_MENU && !self.voci().contains(&voce) {
            self.voci[self.quante as usize] = voce;
            self.quante += 1;
        }
    }

    pub fn voci(&self) -> &[u8] {
        &self.voci[..self.quante as usize]
    }
}

/// I gesti (`tag = 0x08`). Dal telefono: quelli da cambiare, `None` per gli altri. Dagli occhiali: tutti.
///
/// Girare, premere e tenere premuto cambiano solo sulla schermata dell'ora: dentro un menu o un'app continuano a muoversi, scegliere
/// e uscire, così non ci si chiude mai fuori. Doppio clic e tocco sulla tempia valgono dappertutto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gesti {
    pub gira: Option<Azione>,
    pub clic: Option<Azione>,
    pub doppio: Option<Azione>,
    pub lungo: Option<Azione>,
    pub tempia: Option<Azione>,
}

/// Cross-device continuity / handoff command from Phone to Glasses (`tag = 0x04`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandoffCmd {
    StartNav = 0,
    StartMusic = 1,
    StartReader = 2,
    WakeHome = 3,
    PauseByPhoneWake = 4,
    StopProjection = 5,
}

impl HandoffCmd {
    #[inline]
    pub const fn to_u8(self) -> u8 {
        self as u8
    }

    #[inline]
    pub const fn from_u8(v: u8) -> Result<Self, ProtoError> {
        match v {
            0 => Ok(Self::StartNav),
            1 => Ok(Self::StartMusic),
            2 => Ok(Self::StartReader),
            3 => Ok(Self::WakeHome),
            4 => Ok(Self::PauseByPhoneWake),
            5 => Ok(Self::StopProjection),
            _ => Err(ProtoError::InvalidTag),
        }
    }
}

/// Periodic live status report from Glasses to Phone (`tag = 0x05`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlassesStatus {
    pub screen_on: bool,
    pub active_app: u8,
    pub bat_left: u8,
    pub bat_right: u8,
    pub worn: bool,
    pub handoff_active: bool,
    pub fps_x10: u16,
}

/// Top-level message enum for [`CHANNEL_SYSTEM`] (`0x0F`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemMessage {
    ClockSync(ClockSync),
    PhoneState(PhoneState),
    SettingsSync(SettingsSync),
    /// Explicit settings read request (`tag = 0x06`), answered with the current [`SettingsSync`].
    SettingsRead,
    OwnSettings(OwnSettings),
    Gesti(Gesti),
    /// Torna al sistema originale di RayNeo, subito.
    TornaOriginale,
    /// `None`: il telefono chiede solo com'è adesso.
    Menu(Option<OrdineMenu>),
    HandoffCmd(HandoffCmd),
    GlassesStatus(GlassesStatus),
}

impl SystemMessage {
    /// Encode this message into `out`, returning total bytes written.
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, ProtoError> {
        let mut w = Writer::new(out);
        w.write_u8(SYSTEM_PROTO_VERSION)?;
        match self {
            Self::ClockSync(m) => {
                w.write_u8(TAG_CLOCK_SYNC)?;
                w.write_u16(m.year)?;
                w.write_u8(m.month)?;
                w.write_u8(m.day)?;
                w.write_u8(m.weekday)?;
                w.write_u8(m.hour)?;
                w.write_u8(m.minute)?;
                w.write_u8(m.second)?;
            }
            Self::PhoneState(m) => {
                w.write_u8(TAG_PHONE_STATE)?;
                w.write_u8(m.battery_pct)?;
                w.write_bool(m.charging)?;
                w.write_bool(m.screen_on)?;
                w.write_i8(m.rssi_dbm)?;
            }
            Self::SettingsSync(m) => {
                w.write_u8(TAG_SETTINGS_SYNC)?;
                w.write_u8(m.wake_mode.to_u8())?;
                w.write_u8(m.distance_preset)?;
                w.write_u8(m.brightness)?;
                w.write_u8(m.parallax_pct)?;
                w.write_bool(m.light_home)?;
                w.write_u8(m.tap_sensitivity)?;
                w.write_u8(m.wake_angle_deg)?;
                w.write_bool(m.debug_hud)?;
                w.write_bool(m.captions_enabled)?;
                w.write_bool(m.translation_enabled)?;
                w.write_u8(m.picture_row)?;
            }
            Self::SettingsRead => {
                w.write_u8(TAG_SETTINGS_READ)?;
            }
            Self::OwnSettings(m) => {
                w.write_u8(TAG_OWN_SETTINGS)?;
                w.write_u8(OWN_SETTINGS_REVISION)?;
                w.write_u8(m.look_around.map_or(LEAVE, u8::from))?;
                w.write_u8(m.motion_full.map_or(LEAVE, u8::from))?;
                w.write_u8(m.crown_level.unwrap_or(LEAVE))?;
                w.write_u8(m.hold_to_open.map_or(LEAVE, u8::from))?;
                w.write_u8(m.extra_memory.map_or(LEAVE, u8::from))?;
                w.write_u8(m.extra_memory_note)?;
                w.write_u8(m.cifre.unwrap_or(LEAVE))?;
                w.write_u8(m.verso.unwrap_or(LEAVE))?;
            }
            Self::Gesti(g) => {
                w.write_u8(TAG_GESTI)?;
                w.write_u8(1)?;
                for azione in [g.gira, g.clic, g.doppio, g.lungo, g.tempia] {
                    w.write_u8(azione.map_or(LEAVE, |a| a as u8))?;
                }
            }
            Self::Menu(ordine) => {
                w.write_u8(TAG_MENU)?;
                w.write_u8(1)?;
                match ordine {
                    None => w.write_u8(LEAVE)?,
                    Some(ordine) => {
                        w.write_u8(ordine.quante)?;
                        for &voce in ordine.voci() {
                            w.write_u8(voce)?;
                        }
                    }
                }
            }
            Self::TornaOriginale => {
                w.write_u8(TAG_TORNA_ORIGINALE)?;
                for b in PAROLA_ORIGINALE {
                    w.write_u8(b)?;
                }
            }
            Self::HandoffCmd(cmd) => {
                w.write_u8(TAG_HANDOFF_CMD)?;
                w.write_u8(cmd.to_u8())?;
            }
            Self::GlassesStatus(m) => {
                w.write_u8(TAG_GLASSES_STATUS)?;
                w.write_bool(m.screen_on)?;
                w.write_u8(m.active_app)?;
                w.write_u8(m.bat_left)?;
                w.write_u8(m.bat_right)?;
                w.write_bool(m.worn)?;
                w.write_bool(m.handoff_active)?;
                w.write_u16(m.fps_x10)?;
            }
        }
        Ok(w.pos())
    }

    /// Decode a [`SystemMessage`] from an RNLink `0x0F` payload slice.
    pub fn decode(buf: &[u8]) -> Result<Self, ProtoError> {
        let mut r = Reader::new(buf);
        let ver = r.read_u8()?;
        if ver != SYSTEM_PROTO_VERSION {
            return Err(ProtoError::UnsupportedVersion);
        }
        let tag = r.read_u8()?;
        match tag {
            TAG_CLOCK_SYNC => Ok(Self::ClockSync(ClockSync {
                year: r.read_u16()?,
                month: r.read_u8()?,
                day: r.read_u8()?,
                weekday: r.read_u8()?,
                hour: r.read_u8()?,
                minute: r.read_u8()?,
                second: r.read_u8()?,
            })),
            TAG_PHONE_STATE => Ok(Self::PhoneState(PhoneState {
                battery_pct: r.read_u8()?,
                charging: r.read_bool()?,
                screen_on: r.read_bool()?,
                rssi_dbm: r.read_i8()?,
            })),
            TAG_SETTINGS_SYNC => {
                let wake_mode = WakeMode::from_u8(r.read_u8()?)?;
                let distance_preset = r.read_u8()?;
                let brightness = r.read_u8()?;
                let parallax_pct = r.read_u8()?;
                let light_home = r.read_bool()?;
                let tap_sensitivity = r.read_u8()?;
                let wake_angle_deg = r.read_u8()?;
                let debug_hud = match r.read_bool() {
                    Ok(v) => v,
                    Err(ProtoError::UnexpectedEof) => false,
                    Err(e) => return Err(e),
                };
                let captions_enabled = match r.read_bool() {
                    Ok(v) => v,
                    Err(ProtoError::UnexpectedEof) => true,
                    Err(e) => return Err(e),
                };
                let translation_enabled = match r.read_bool() {
                    Ok(v) => v,
                    Err(ProtoError::UnexpectedEof) => true,
                    Err(e) => return Err(e),
                };
                let picture_row = match r.read_u8() {
                    Ok(v) => v.min(60),
                    Err(ProtoError::UnexpectedEof) => 60,
                    Err(e) => return Err(e),
                };
                Ok(Self::SettingsSync(SettingsSync {
                    wake_mode,
                    distance_preset,
                    brightness,
                    parallax_pct,
                    light_home,
                    tap_sensitivity,
                    wake_angle_deg,
                    debug_hud,
                    captions_enabled,
                    translation_enabled,
                    picture_row,
                }))
            }
            TAG_SETTINGS_READ => Ok(Self::SettingsRead),
            TAG_OWN_SETTINGS => {
                // A later revision only adds after these.
                let revision = r.read_u8()?;
                let mut most = |top: u8| match r.read_u8()? {
                    LEAVE => Ok(None),
                    value if value <= top => Ok(Some(value)),
                    _ => Err(ProtoError::InvalidTag),
                };
                let mut own = OwnSettings {
                    look_around: most(1)?.map(|on| on != 0),
                    motion_full: most(1)?.map(|on| on != 0),
                    crown_level: most(2)?,
                    hold_to_open: most(1)?.map(|on| on != 0),
                    extra_memory: most(1)?.map(|on| on != 0),
                    ..OwnSettings::default()
                };
                own.extra_memory_note = r.read_u8()?;
                for (da, fino, dove) in [(2, 2, &mut own.cifre), (3, 1, &mut own.verso)] {
                    if revision >= da {
                        *dove = match r.read_u8()? {
                            LEAVE => None,
                            n if n <= fino => Some(n),
                            _ => return Err(ProtoError::InvalidTag),
                        };
                    }
                }
                Ok(Self::OwnSettings(own))
            }
            TAG_GESTI => {
                let _revisione = r.read_u8()?;
                let mut azione = |girare: bool| match r.read_u8()? {
                    LEAVE => Ok(None),
                    v => match Azione::from_u8(v) {
                        Some(a) if (girare && a.per_girare()) || (!girare && a.per_premere()) => Ok(Some(a)),
                        _ => Err(ProtoError::InvalidTag),
                    },
                };
                Ok(Self::Gesti(Gesti { gira: azione(true)?, clic: azione(false)?, doppio: azione(false)?, lungo: azione(false)?, tempia: azione(false)? }))
            }
            TAG_MENU => {
                let _revisione = r.read_u8()?;
                Ok(Self::Menu(match r.read_u8()? {
                    LEAVE => None,
                    quante => Some(OrdineMenu::new(r.read_exact(quante as usize)?)),
                }))
            }
            TAG_TORNA_ORIGINALE => {
                for b in PAROLA_ORIGINALE {
                    if r.read_u8()? != b {
                        return Err(ProtoError::InvalidTag);
                    }
                }
                Ok(Self::TornaOriginale)
            }
            TAG_HANDOFF_CMD => Ok(Self::HandoffCmd(HandoffCmd::from_u8(r.read_u8()?)?)),
            TAG_GLASSES_STATUS => Ok(Self::GlassesStatus(GlassesStatus {
                screen_on: r.read_bool()?,
                active_app: r.read_u8()?,
                bat_left: r.read_u8()?,
                bat_right: r.read_u8()?,
                worn: r.read_bool()?,
                handoff_active: r.read_bool()?,
                fps_x10: r.read_u16()?,
            })),
            _ => Err(ProtoError::InvalidTag),
        }
    }
}
