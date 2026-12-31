#![cfg_attr(not(test), no_std)]
//! Unified Application SDK contract for io-local.
//!
//! Every built-in OS application (`io-local-app-hub`, `io-local-app-nav`, `io-local-app-reader`,
//! `io-local-app-music`, `io-local-app-settings`) lives in its own crate and implements
//! [`IoLocalApp`], depending only on backend-agnostic primitives (`io-local-ui`, `io-local-anim`,
//! `io-local-icons`, `io-local-protocol`) so the exact same code runs on Cortex-M55 + GC265
//! and on the PC 60 fps desktop simulator.

use heapless::{String, Vec};
use io_local_anim::DefaultAnimBank;
use io_local_icons::Icon;
use io_local_protocol::{AppPayload, HostedReply};
use io_local_protocol::music::MusicControl;
use io_local_protocol::notify::{NotificationToast, NotifyAppKind};
use io_local_protocol::reader::ReaderProgress;
use io_local_protocol::system::{Azione, OrdineMenu, WakeMode};
use io_local_ui::{HitTable, RenderBackend, StateHasher, StereoPainter, WidgetId};

pub mod edge;
pub mod tilt;

/// Stable identifier of every built-in io-local application.
///
/// Discriminants match `GlassesStatus.active_app` in `io-local-protocol`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppId {
    /// The app menu: a row of the apps, chosen by turning the head or the crown.
    #[default]
    Hub = 0,
    /// Amap 3D vector & light-disturbance navigation.
    Nav = 1,
    /// Offline Chinese book reader (pitch-follow & roll-speed auto scroll).
    Reader = 2,
    /// QQ Music spring-scrolled char-by-char gradient lyrics & playback control.
    Music = 3,
    /// Virtual large-screen system settings.
    Settings = 4,
    /// Relay-powered dashboard, captions, logs and assistant.
    Dashboard = 5,
    /// Apps that run on the phone: the list of them, and the screen of the open one.
    Hosted = 6,
}

impl AppId {
    pub const ALL: [AppId; 7] = [
        AppId::Hub,
        AppId::Nav,
        AppId::Reader,
        AppId::Music,
        AppId::Settings,
        AppId::Dashboard,
        AppId::Hosted,
    ];

    #[inline]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Hub),
            1 => Some(Self::Nav),
            2 => Some(Self::Reader),
            3 => Some(Self::Music),
            4 => Some(Self::Settings),
            5 => Some(Self::Dashboard),
            6 => Some(Self::Hosted),
            _ => None,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Hub => "Home",
            Self::Nav => "Navigatore",
            Self::Reader => "Lettura",
            Self::Music => "Musica",
            Self::Settings => "Impostazioni",
            Self::Dashboard => "Home",
            Self::Hosted => "App",
        }
    }

    #[inline]
    pub const fn icon(self) -> Icon {
        match self {
            Self::Hub => Icon::AppHome,
            Self::Nav => Icon::AppNav,
            Self::Reader => Icon::AppReader,
            Self::Music => Icon::AppMusic,
            Self::Settings => Icon::AppSettings,
            Self::Dashboard => Icon::AppHome,
            Self::Hosted => Icon::AppHome,
        }
    }
}

/// Capabilities & power-saving render hints advertised by an active [`IoLocalApp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AppCapabilities {
    /// Whether this app wants the subpixel radial IMU pointer active.
    ///
    /// By default only the Shell's double-click Quick Panel enables the pointer;
    /// apps opt in selectively as needed.
    pub imu_pointer: bool,
    /// Whether head orientation changes (`ImuMotion`) affect visual layout or scrolling
    /// (e.g., Spatial Hub, Settings list, 3D Nav parallax, Reader head scroll).
    pub uses_imu_spatial: bool,
    /// Whether the app currently has live continuous motion requiring periodic redraws
    /// (e.g., 3D nav advancing, music playing lyrics, reader auto-scrolling).
    /// Returning `false` allows the OS to gate GPU & display clocks to zero power!
    pub continuous_render: bool,
    /// Whether a quick downward nod gesture should be delivered as `NodConfirm`.
    pub allow_nod_confirm: bool,
}

/// Unified input events routed from `io-local-shell` to the active [`IoLocalApp`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AppInput {
    /// Optical crown rotated by signed detents (`<0` prev/up, `>0` next/down).
    CrownRotate(i16),
    /// Short crown press ("confirm").
    CrownPress,
    /// Temple side tap detected by IMU high-pass impulse detector.
    TempleTap,
    /// Contextual nod confirmation (only delivered when `allow_nod_confirm` is true).
    NodConfirm,
    /// Click on a hit-tested interactive widget when `imu_pointer` is enabled.
    PointerClick(WidgetId),
    /// Currently hovered hit-tested widget (or `None`) when `imu_pointer` is enabled.
    PointerHover(Option<WidgetId>),
    /// Continuous 3DoF head orientation & rates (delivered while screen is active).
    ImuMotion {
        yaw_deg: f32,
        pitch_deg: f32,
        roll_deg: f32,
        yaw_rate_dps: f32,
        pitch_rate_dps: f32,
        dt_s: f32,
    },
}

/// Read-only system telemetry & preference snapshot visible to every app.
#[derive(Debug, Clone)]
pub struct SystemSnapshot {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    /// 1 = Monday .. 7 = Sunday (0 = unknown).
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,

    pub battery_left_pct: u8,
    pub battery_right_pct: u8,
    pub phone_battery_pct: u8,
    pub phone_charging: bool,

    pub ble_connected: bool,
    pub temple_open: bool,
    pub ambient_lux: u16,

    /// Unread notification icons surfaced on Glance status bar.
    pub unread_count: u8,
    pub unread_apps: [NotifyAppKind; 4],

    /// User preferences synced between Glasses Settings, Quick Panel, and Companion App.
    pub wake_mode: WakeMode,
    /// `0` = Near 1.5m, `1` = Med 2.5m, `2` = Far 5.0m.
    pub distance_preset: u8,
    /// `0..=255` panel brightness level.
    pub brightness: u8,
    /// `0..=160` stereo parallax intensity percentage (100 = 1.0x).
    pub parallax_pct: u8,
    /// Ultra-clean light-disturbance home clock mode.
    pub light_home: bool,
    /// `0` = Low, `1` = Medium, `2` = High temple tap sensitivity.
    pub tap_sensitivity: u8,
    /// Auto-wake pitch threshold angle in degrees (0..=60).
    pub wake_angle_deg: u8,
    /// Top-left real-time FPS / GPU / Atlas / IMU debug overlay toggle.
    pub debug_hud: bool,
    /// Live captions preference synchronized by the clean-room companion.
    pub captions_enabled: bool,
    /// Live translation preference synchronized by the clean-room companion.
    pub translation_enabled: bool,
    /// Top panel row of the picture, `0..=60`.
    pub picture_row: u8,
    /// "Look around": turning the head on the resting dashboard brings what is beside it into
    /// view. On as it comes; the wearer can switch it off, and that is remembered.
    pub look_around: bool,
    /// "Hold to open": in the app menu, resting the head on an item opens it with nothing
    /// pressed. Off unless the wearer switches it on.
    pub dwell_open: bool,
    /// "Motion": true (as it comes) is Full, false is Reduced: things change at once.
    pub motion_full: bool,
    /// "Factory depth": the two eyes' pictures are set as the factory measured this pair. Off
    /// as it comes: then by the fixed steps every pair has.
    pub factory_depth: bool,
    /// How far the crown is turned for one step: `0` Light, `1` Medium (as it comes), `2` Firm.
    pub crown_level: u8,
    /// Con quale disegno si scrivono i numeri: `0` Alti (di serie), `1` Pieni, `2` Tondi.
    pub cifre: u8,
    /// Il verso della rotella: `0` Naturale (di serie, come sul sistema di RayNeo), `1` Inverso. Lo applica la shell, in un
    /// posto solo: a un'app gli scatti arrivano già girati.
    pub verso: u8,
    /// Cosa fanno gira, clic, doppio clic, tieni premuto e tocco sulla tempia, scelto nell'app.
    pub gesti: [Azione; 5],
    /// Le app nella fila e il loro ordine, scelti nell'app. Vuoto: come di serie.
    pub menu: OrdineMenu,
    /// "Extra memory": its clock is kept on, for apps to use it. On as it comes.
    pub extra_memory: bool,
    /// How that stands: 0 off, 1 ready, 2 not now, 3 switched off by itself, 4 in use by the
    /// trial's step 5, 16 and up not available (`io_local_hal::psram_keep::Keep::note`).
    pub extra_memory_note: u8,
    /// Whether things move now: the setting, and Reduced whatever it says while the wearer
    /// walks or the battery is low. The shell keeps this; apps only read it.
    pub motion: io_local_ui::motion::MotionPolicy,
    /// How loud the speech the microphone hears now is, 1 to 255; 0 when it hears none (or
    /// is not listening). For the listening mark only.
    pub speech_level: u8,
    /// The way the head faces, whole degrees right of north, while the compass is set up and
    /// was read in the last three seconds (it is read only with the display on); `None`
    /// otherwise. `compass_true`: from true north (the phone has sent the declination), else
    /// from magnetic north. `compass_set_up`: the set-up has been done, heading or not.
    pub compass_deg: Option<u16>,
    pub compass_true: bool,
    pub compass_set_up: bool,
    /// Set only for the `on_enter` of the dashboard app when the app menu opened it at a view
    /// ([`ShellCmd::OpenDashboard`]); `None` at every other time, and then the dashboard
    /// comes up as it always has.
    pub launch_view: Option<DashboardView>,
    /// Apps that move with the head hold still: a banner is on the display, or the display is
    /// only now coming on or changing apps. The shell keeps this; apps only read it.
    pub hold_still: bool,
    /// Sopra la pagina c'è l'assistente: chi se ne va da solo, lasciato stare, aspetta.
    pub sopra: bool,
    /// The dashboard that is home: 0 the built-in one, else the slot of one made in Lens (1 to
    /// 8); which slots are full, a bit each; and the name of the one that is home.
    pub dashboard: u8,
    pub dashboards: u8,
    pub dashboard_name: String<20>,
    /// About how many words of the graphics chip's command list what is drawn over the app will
    /// take: a banner, a panel. The shell keeps this; apps that can leave something out read it.
    pub words_above: u16,
    /// How far down from the top a banner covers everything now, in pixels.
    pub covered_px: u8,
    /// A copy of the picture is going to the phone (`io_local_protocol::mirror`): the shell puts
    /// a mark in the top right corner of whatever is shown.
    pub mirroring: bool,
    /// Milliseconds of the glasses' own clock, right at each input and each tick, however long
    /// the display's loop slept before it. It comes round again after 49 days.
    pub now_ms: u32,
    /// `now_ms` when the crown last moved before this input, whatever that did: a turn that
    /// woke the display or went to a panel never reaches the app.
    pub crown_moved_ms: Option<u32>,

    /// Active ear-touch handoff projection state & hardware telemetry.
    pub handoff_active: bool,
    pub font_ready: bool,
    pub fps_x10: u16,

    /// Live render/hardware performance telemetry surfaced in the optional top-left Debug HUD.
    pub perf_build_us: u32,
    pub perf_gpu_us: u32,
    pub perf_pack_us: u32,
    pub perf_scan_us: u32,
    pub perf_draws: u16,
    pub perf_replayed: bool,
    pub perf_atlas_hits: u32,
    pub perf_atlas_misses: u32,
    pub perf_atlas_evicts: u32,
    pub imu_yaw_x10: i16,
    pub imu_pitch_x10: i16,

    /// Optional ultra-minimal live activity lines for Glance / Hub footer.
    pub live_nav_hint: String<64>,
    pub live_music_hint: String<64>,
}

impl Default for SystemSnapshot {
    fn default() -> Self {
        Self {
            year: 2026,
            month: 12,
            day: 20,
            weekday: 7,
            hour: 18,
            minute: 47,
            second: 0,
            battery_left_pct: 82,
            battery_right_pct: 80,
            phone_battery_pct: 74,
            phone_charging: false,
            ble_connected: false,
            temple_open: true,
            ambient_lux: 220,
            unread_count: 0,
            unread_apps: [NotifyAppKind::Generic; 4],
            wake_mode: WakeMode::HeadUp,
            distance_preset: 1,
            brightness: 210,
            parallax_pct: 100,
            light_home: false,
            tap_sensitivity: 1,
            wake_angle_deg: 19,
            debug_hud: false,
            captions_enabled: true,
            translation_enabled: true,
            picture_row: 60,
            look_around: true,
            dwell_open: false,
            motion_full: true,
            factory_depth: false,
            crown_level: 1,
            cifre: 0,
            verso: 0,
            gesti: [Azione::Solito; 5],
            menu: OrdineMenu::default(),
            extra_memory: true,
            extra_memory_note: 0,
            motion: io_local_ui::motion::MotionPolicy::Full,
            speech_level: 0,
            compass_deg: None,
            compass_true: false,
            compass_set_up: false,
            launch_view: None,
            hold_still: false,
            sopra: false,
            dashboard: 0,
            dashboards: 0,
            dashboard_name: String::new(),
            words_above: 0,
            covered_px: 0,
            mirroring: false,
            now_ms: 0,
            crown_moved_ms: None,
            handoff_active: false,
            font_ready: false,
            fps_x10: 600,
            perf_build_us: 0,
            perf_gpu_us: 0,
            perf_pack_us: 0,
            perf_scan_us: 0,
            perf_draws: 0,
            perf_replayed: true,
            perf_atlas_hits: 0,
            perf_atlas_misses: 0,
            perf_atlas_evicts: 0,
            imu_yaw_x10: 0,
            imu_pitch_x10: 0,
            live_nav_hint: String::new(),
            live_music_hint: String::new(),
        }
    }
}

impl SystemSnapshot {
    /// Se si muove quello che risponde a una mano: il rullo sotto la rotella, la pagina che si apre. Lo decide solo chi li
    /// porta: camminando, o con poca carica, si fermano gli abbellimenti ([`Self::motion`]), non la risposta a un gesto.
    #[inline]
    pub const fn motion_mano(&self) -> io_local_ui::motion::MotionPolicy {
        if self.motion_full { io_local_ui::motion::MotionPolicy::Full } else { io_local_ui::motion::MotionPolicy::Reduced }
    }

    #[inline]
    pub const fn weekday_zh(&self) -> &'static str {
        match self.weekday {
            1 => "Mon",
            2 => "Tue",
            3 => "Wed",
            4 => "Thu",
            5 => "Fri",
            6 => "Sat",
            7 => "Sun",
            _ => "",
        }
    }

    /// The day of the week as the wearer reads it. (The phone's lines keep the English one,
    /// which [`Self::weekday_zh`] is for.)
    #[inline]
    pub const fn weekday_it(&self) -> &'static str {
        match self.weekday {
            1 => "lun",
            2 => "mar",
            3 => "mer",
            4 => "gio",
            5 => "ven",
            6 => "sab",
            7 => "dom",
            _ => "",
        }
    }

    #[inline]
    pub const fn distance_label(&self) -> &'static str {
        match self.distance_preset {
            0 => "1.5m",
            2 => "5.0m",
            _ => "2.5m",
        }
    }

    /// Le parole della lente per la distanza e per cosa accende lo schermo.
    pub const fn distanza(&self) -> &'static str {
        match self.distance_preset {
            0 => "1,5 m",
            2 => "5 m",
            _ => "2,5 m",
        }
    }

    pub const fn accensione(&self) -> &'static str {
        match self.wake_mode {
            WakeMode::HeadUp => "Testa su",
            WakeMode::HeadDown => "Testa giù",
            WakeMode::Off => "Un clic",
        }
    }

    #[inline]
    pub const fn wake_mode_label(&self) -> &'static str {
        match self.wake_mode {
            WakeMode::Off => "Off",
            WakeMode::HeadUp => "Head-up wake",
            WakeMode::HeadDown => "Head-down wake",
        }
    }

    #[inline]
    pub const fn tap_sensitivity_label(&self) -> &'static str {
        match self.tap_sensitivity {
            0 => "Low (firm taps)",
            2 => "High (light taps)",
            _ => "Medium (default)",
        }
    }

    #[inline]
    pub fn parallax_scale(&self) -> f32 {
        (self.parallax_pct as f32) * 0.01
    }

    /// Hash fields that commonly appear in status bars / app headers for `DirtyTracker`.
    pub fn hash_clock_and_power(&self, h: &mut StateHasher) {
        h.write_u8(self.hour);
        h.write_u8(self.minute);
        h.write_u8(self.day);
        h.write_u8(self.weekday);
        h.write_u8(self.battery_left_pct);
        h.write_u8(self.battery_right_pct);
        h.write_u8(self.phone_battery_pct);
        h.write_bool(self.ble_connected);
        h.write_u8(self.unread_count);
    }
}

/// Settings mutations emitted by Settings App or Quick Panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingDelta {
    CycleWakeMode,
    SetWakeMode(WakeMode),
    CycleDistancePreset,
    SetDistancePreset(u8),
    SetBrightness(u8),
    ToggleLookAround,
    ToggleDwellOpen,
    ToggleMotion,
    ToggleExtraMemory,
    SetCrownLevel(u8),
    ToggleVerso,
    SetCifre(u8),
    SetTapSensitivity(u8),
    RequestStockRollback,
}

/// The views of the dashboard app that the app menu can open directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DashboardView {
    Todos,
    Live,
    /// Today: the agenda and the meetings written up.
    Day,
    /// Claude, listening as soon as it opens: what a double press of the crown means.
    Claude,
    /// La traduzione, da far partire con un clic.
    Traduci,
    /// La strada con la mappa. Se non si va da nessuna parte ascolta Claude, per dirgli dove.
    Strada,
}

/// Commands an [`IoLocalApp`] emits back to `io-local-shell`.
#[derive(Debug, Clone)]
pub enum ShellCmd {
    /// Launch another app with a spatial zoom anchor `(x, y)` in viewport coordinates.
    OpenApp {
        app: AppId,
        anchor: (f32, f32),
    },
    /// Open the app menu (`AppId::Hub`) over the app that asks: what a press of the crown on
    /// the resting dashboard does.
    OpenMenu,
    /// Open the dashboard app at one of its views. The shell puts the view in
    /// [`SystemSnapshot::launch_view`] for the `on_enter` it then gives the dashboard.
    OpenDashboard(DashboardView),
    /// Exit the current app and return to the home app (the app menu if none is set).
    CloseApp,
    /// Immediately power down displays and enter sleep.
    SleepNow,
    /// Apply a system setting change (and mirror to Companion App if connected).
    UpdateSetting(SettingDelta),
    /// Push a playback control command to the phone (QQ Music / MediaSession).
    SendMusicControl(MusicControl),
    /// Sync reading progress back to phone Bookshelf.
    SendReaderProgress(ReaderProgress),
    /// Request the next UTF-8 text chunk from phone Bookshelf.
    RequestReaderChunk {
        book_id: u32,
        offset: u32,
    },
    /// Tell the phone what the wearer did in the dashboard (mark done, reply, speak...).
    SendDashboardAction(DashboardAction),
    /// Tell the phone about the hosted app: opened, the crown, what is on the display.
    SendHosted(HostedReply),
    /// Surface a brief top-level preview notification toast.
    ShowToast(NotificationToast),
    /// Update background Glance/Hub summary hint for Nav or Music.
    SetLiveNavHint(String<64>),
    SetLiveMusicHint(String<64>),
}

/// What the wearer did in the dashboard. The phone acts on it; the glasses only report it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DashboardActionKind {
    /// The dashboard was opened: send everything again.
    Refresh,
    /// To-do `index` is done.
    TodoDone,
    /// Start listening on the phone. `arg` 0 is a question for the assistant.
    Listen,
    /// Stop listening and transcribe what was said.
    StopListening,
    /// Send the dictated text.
    SendDraft,
    /// Throw the dictated text away, or cancel listening.
    DiscardDraft,
    /// Live translation on (`arg` 1) or off (`arg` 0).
    Translate,
    /// Keep and send nothing that is heard for `arg` minutes; `arg` 0 ends that now.
    Pause,
}

impl DashboardActionKind {
    /// The name this action has on the wire.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Refresh => "refresh",
            Self::TodoDone => "todoDone",
            Self::Listen => "listen",
            Self::StopListening => "stopListening",
            Self::SendDraft => "sendDraft",
            Self::DiscardDraft => "discardDraft",
            Self::Translate => "translate",
            Self::Pause => "pause",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DashboardAction {
    pub kind: DashboardActionKind,
    pub index: u8,
    /// Revision of the list `index` points into, as the phone last sent it.
    pub rev: u8,
    pub arg: u8,
}

/// The number of a banner the glasses put up themselves (a timer that has run out), not one for a
/// phone notification: it is not counted as unread, and a press of the crown puts it away.
pub const OWN_TOAST_ID: u32 = 0x5449_4D45;

/// Fixed-capacity command queue passed into [`IoLocalApp`] callbacks.
pub type ShellCmdQueue = Vec<ShellCmd, 4>;

/// Core application trait implemented by every standalone app crate in `crates/apps/*`.
pub trait IoLocalApp {
    /// Stable app identifier.
    fn id(&self) -> AppId;

    /// Current interaction & power-saving capabilities.
    fn capabilities(&self) -> AppCapabilities;

    /// Called once when this app becomes the active foreground app.
    fn on_enter(&mut self, _sys: &SystemSnapshot) {}

    /// Called once when leaving this app.
    fn on_exit(&mut self) {}

    /// Handle hardware input, gestures, pointer click, or IMU motion.
    fn on_input(
        &mut self,
        input: AppInput,
        sys: &SystemSnapshot,
        anim: &mut DefaultAnimBank,
        cmds: &mut ShellCmdQueue,
    );

    /// Handle inbound BLE application payloads decoded by `io-local-protocol`.
    fn on_protocol(
        &mut self,
        _payload: &AppPayload,
        _sys: &SystemSnapshot,
        _cmds: &mut ShellCmdQueue,
    ) {
    }

    /// Periodic time step (`dt_s` in seconds) for app-local timers/scrolls/simulations.
    fn tick(
        &mut self,
        _dt_s: f32,
        _sys: &SystemSnapshot,
        _anim: &mut DefaultAnimBank,
        _cmds: &mut ShellCmdQueue,
    ) {
    }

    /// Whether the display should stay on although the wearer has not touched anything, because
    /// what is on it is being followed: a route, a translation, speech being taken down.
    fn stays_awake(&self) -> bool {
        false
    }

    /// A long press while this app is the home screen: go back to its first screen. `false` if
    /// it is already there, and the long press then puts the display to sleep.
    fn go_home(&mut self, _sys: &SystemSnapshot, _cmds: &mut ShellCmdQueue) -> bool {
        false
    }

    /// Whether a press of the crown must wait until it is known that no second press follows
    /// (about a third of a second), rather than act at once. True for what cannot be taken
    /// back: something is sent, or done for good. An app that says nothing waits.
    fn press_waits(&self, _sys: &SystemSnapshot) -> bool {
        true
    }

    /// The press just acted on was the first of a double press, which means something else:
    /// put things back as they were before it. The app is still the one on the display.
    /// Called only after a press for which [`Self::press_waits`] was false.
    fn undo_press(&mut self) {}

    /// Contribute visible app state into `hasher` so `DirtyTracker` skips redundant frames
    /// and sleeps GPU/display clocks whenever nothing on screen has changed.
    fn state_hash(&self, hasher: &mut StateHasher);

    /// Render the app into `painter` using `anim` for nonlinear springs/transitions
    /// and registering any clickable pointer regions into `hits`.
    fn render<B: RenderBackend>(
        &mut self,
        painter: &mut StereoPainter<'_, B>,
        sys: &SystemSnapshot,
        anim: &mut DefaultAnimBank,
        hits: &mut HitTable<32>,
    );
}

/// Static dispatch registry implemented by the OS assembler (`io-local-firmware` / `io-local-desktop-sim`)
/// to expose all independent app crates to `io-local-shell` with zero dynamic allocation or trait-object overhead.
/// Com'è messo l'assistente che sta sopra le app.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sopra {
    pub aperto: bool,
    /// Quanti punti copre in fondo alla lente.
    pub alto: f32,
    pub si_muove: bool,
}

pub trait AppRegistry {
    fn capabilities(&self, id: AppId) -> AppCapabilities;
    /// See [`IoLocalApp::stays_awake`].
    fn stays_awake(&self, _id: AppId) -> bool {
        false
    }
    /// Se davanti c'è la schermata dell'ora, ferma: lì girare, premere e tenere premuto possono fare altro.
    fn sull_ora(&self, _id: AppId) -> bool {
        false
    }
    /// See [`IoLocalApp::go_home`].
    fn go_home(&mut self, _id: AppId, _sys: &SystemSnapshot, _cmds: &mut ShellCmdQueue) -> bool {
        false
    }
    /// The longest the open app may be left before its next [`Self::tick`], in milliseconds,
    /// when it keeps time of its own with nothing moving on the display. `None`: any time.
    fn look_in_ms(&self, _id: AppId) -> Option<u32> {
        None
    }
    /// See [`IoLocalApp::press_waits`].
    fn press_waits(&self, _id: AppId, _sys: &SystemSnapshot) -> bool {
        true
    }
    /// See [`IoLocalApp::undo_press`].
    fn undo_press(&mut self, _id: AppId) {}

    /// Chiama l'assistente sopra quello che c'è, qualunque app sia; `strada` per chiedergli dove andare. Falso se qui non ce n'è uno.
    fn assistente_chiama(&mut self, _strada: bool, _sys: &SystemSnapshot, _cmds: &mut ShellCmdQueue) -> bool {
        false
    }
    /// Quello che dice quando lo si è chiamato a voce. Falso se qui non ce n'è uno.
    fn assistente_dice(&mut self, _parole: &str) -> bool {
        false
    }
    fn assistente_gesto(&mut self, _input: AppInput, _cmds: &mut ShellCmdQueue) {}
    /// Se ne va: subito, o scivolando via.
    fn assistente_chiudi(&mut self, _subito: bool, _cmds: &mut ShellCmdQueue) {}
    /// Dà com'è messo dopo: vedi [`Sopra`].
    fn assistente_tick(&mut self, _dt_s: f32, _sys: &SystemSnapshot, _cmds: &mut ShellCmdQueue) -> Sopra {
        Sopra::default()
    }
    /// Non c'è nessuna strada da seguire: chi la apre deve prima dire dove va.
    fn senza_strada(&self) -> bool {
        false
    }
    fn assistente_hash(&self, _hasher: &mut StateHasher) {}
    fn assistente_render<B: RenderBackend>(&self, _painter: &mut StereoPainter<'_, B>) {}
    fn on_enter(&mut self, id: AppId, sys: &SystemSnapshot);
    fn on_exit(&mut self, id: AppId);
    fn on_input(
        &mut self,
        id: AppId,
        input: AppInput,
        sys: &SystemSnapshot,
        anim: &mut DefaultAnimBank,
        cmds: &mut ShellCmdQueue,
    );
    /// Route an inbound `0xF1` protocol payload to its owning app (even when running in background!).
    fn on_protocol(&mut self, payload: &AppPayload, sys: &SystemSnapshot, cmds: &mut ShellCmdQueue);
    fn tick(
        &mut self,
        id: AppId,
        dt_s: f32,
        sys: &SystemSnapshot,
        anim: &mut DefaultAnimBank,
        cmds: &mut ShellCmdQueue,
    );
    fn state_hash(&self, id: AppId, hasher: &mut StateHasher);
    fn render<B: RenderBackend>(
        &mut self,
        id: AppId,
        painter: &mut StereoPainter<'_, B>,
        sys: &SystemSnapshot,
        anim: &mut DefaultAnimBank,
        hits: &mut HitTable<32>,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_id_roundtrips_and_metadata_valid() {
        for app in AppId::ALL {
            assert_eq!(AppId::from_u8(app.as_u8()), Some(app));
            assert!(!app.label().is_empty());
        }
        assert_eq!(AppId::from_u8(99), None);
    }

    #[test]
    fn the_switches_come_as_the_wearer_uses_them() {
        let sys = SystemSnapshot::default();
        // Look around on and motion full: what the glasses are worn with every day.
        assert!(sys.look_around && sys.motion_full);
        assert_eq!(sys.motion, io_local_ui::motion::MotionPolicy::Full);
        // Opening by resting the head, the quiet home and the read-out in the corner: off.
        assert!(!sys.dwell_open && !sys.light_home && !sys.debug_hud);
    }

    #[test]
    fn system_snapshot_defaults_and_labels() {
        let sys = SystemSnapshot::default();
        assert_eq!(sys.distance_label(), "2.5m");
        assert_eq!(sys.wake_mode_label(), "Head-up wake");
        assert_eq!(sys.weekday_zh(), "Sun");
        assert!((sys.parallax_scale() - 1.0).abs() < 1e-6);
    }
}
