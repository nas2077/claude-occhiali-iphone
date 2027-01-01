//! Static [`AppRegistry`] assembling all 5 independent io-local application crates
//! (`HubApp`, `NavApp`, `ReaderApp`, `MusicApp`, `SettingsApp`) with zero dynamic dispatch
//! and minimal stack footprint on Cortex-M55.

use core::mem::MaybeUninit;

use io_local_anim::DefaultAnimBank;
use io_local_app_dashboard::DashboardApp;
use io_local_app_dashboard::assistente::Assistente;
use io_local_app_hosted::HostedAppHost;
use io_local_app_hub::HubApp;
use io_local_app_nav::NavApp;
use io_local_app_reader::ReaderApp;
use io_local_app_sdk::{
    AppCapabilities, AppId, AppInput, AppRegistry, IoLocalApp, ShellCmdQueue, Sopra, SystemSnapshot,
};
use io_local_app_settings::SettingsApp;
use io_local_protocol::AppPayload;
use io_local_ui::{HitTable, RenderBackend, StateHasher, StereoPainter};

/// La musica sugli occhiali non c'è: nessuna voce la apre e il telefono non la manda. Al suo posto questa, che torna subito
/// alla Home; lo spazio che prendeva serve a disegnare più in fretta tutto il resto.
pub struct MusicApp;

impl MusicApp {
    const fn new_standby() -> Self {
        Self
    }
}

impl IoLocalApp for MusicApp {
    fn id(&self) -> AppId {
        AppId::Music
    }
    fn capabilities(&self) -> AppCapabilities {
        AppCapabilities::default()
    }
    fn on_enter(&mut self, _sys: &SystemSnapshot) {}
    fn on_input(&mut self, _input: AppInput, _sys: &SystemSnapshot, _anim: &mut DefaultAnimBank, _cmds: &mut ShellCmdQueue) {}
    fn tick(&mut self, _dt_s: f32, _sys: &SystemSnapshot, _anim: &mut DefaultAnimBank, cmds: &mut ShellCmdQueue) {
        let _ = cmds.push(io_local_app_sdk::ShellCmd::CloseApp);
    }
    fn state_hash(&self, _hasher: &mut StateHasher) {}
    fn render<B: RenderBackend>(&mut self, _painter: &mut StereoPainter<'_, B>, _sys: &SystemSnapshot, _anim: &mut DefaultAnimBank, _hits: &mut HitTable<32>) {}
}

/// Complete io-local application suite implementing [`AppRegistry`].
pub struct IoLocalAppSet {
    pub hub: HubApp,
    pub nav: NavApp,
    pub reader: ReaderApp,
    pub music: MusicApp,
    pub settings: SettingsApp,
    dashboard: DashboardApp,
    pub hosted: HostedAppHost,
    assistente: Assistente,
}

impl Default for IoLocalAppSet {
    fn default() -> Self {
        Self::new()
    }
}

impl IoLocalAppSet {
    /// Construct a fresh [`IoLocalAppSet`] with all 5 built-in OS applications initialized
    /// (`NavApp`, `ReaderApp`, and `MusicApp` start in honest standby mode until live Companion
    /// packets arrive).
    pub fn new() -> Self {
        Self {
            hub: HubApp::new(),
            nav: NavApp::new_standby(),
            reader: ReaderApp::new_standby(),
            music: MusicApp::new_standby(),
            settings: SettingsApp::new(),
            dashboard: DashboardApp::new(),
            hosted: HostedAppHost::new(),
            assistente: Assistente::new(),
        }
    }

    /// Initialize an [`IoLocalAppSet`] field-by-field directly into static `.bss` storage
    /// so the 32 KiB Cortex-M55 stack never holds the full ~12 KiB aggregate at once.
    pub fn init_in_place(slot: &mut MaybeUninit<Self>) -> &mut Self {
        let ptr = slot.as_mut_ptr();
        unsafe {
            core::ptr::addr_of_mut!((*ptr).hub).write(HubApp::new());
            core::ptr::addr_of_mut!((*ptr).nav).write(NavApp::new_standby());
            core::ptr::addr_of_mut!((*ptr).reader).write(ReaderApp::new_standby());
            core::ptr::addr_of_mut!((*ptr).music).write(MusicApp::new_standby());
            core::ptr::addr_of_mut!((*ptr).settings).write(SettingsApp::new());
            core::ptr::addr_of_mut!((*ptr).dashboard).write(DashboardApp::new());
            core::ptr::addr_of_mut!((*ptr).hosted).write(HostedAppHost::new());
            core::ptr::addr_of_mut!((*ptr).assistente).write(Assistente::new());
            slot.assume_init_mut()
        }
    }
}

impl AppRegistry for IoLocalAppSet {
    fn assistente_chiama(&mut self, sys: &SystemSnapshot, cmds: &mut ShellCmdQueue) -> bool {
        self.assistente.chiama(sys, cmds);
        true
    }

    fn assistente_dice(&mut self, parole: &str) -> bool {
        self.assistente.dice(parole);
        true
    }

    fn assistente_gesto(&mut self, input: AppInput, cmds: &mut ShellCmdQueue) {
        self.assistente.gesto(input, cmds);
    }

    fn assistente_chiudi(&mut self, subito: bool, cmds: &mut ShellCmdQueue) {
        self.assistente.chiudi(cmds);
        if subito {
            self.assistente.spegni();
        }
    }

    fn assistente_tick(&mut self, dt_s: f32, sys: &SystemSnapshot, cmds: &mut ShellCmdQueue) -> Sopra {
        self.assistente.tick(dt_s, sys, cmds);
        Sopra { aperto: self.assistente.aperta(), alto: self.assistente.alta(), largo: self.assistente.larga(), si_muove: self.assistente.si_muove() }
    }

    fn assistente_hash(&self, hasher: &mut StateHasher) {
        self.assistente.state_hash(hasher);
    }

    fn assistente_render<B: RenderBackend>(&self, painter: &mut StereoPainter<'_, B>) {
        self.assistente.render(painter);
    }

    #[inline]
    fn stays_awake(&self, id: AppId) -> bool {
        match id {
            AppId::Dashboard => self.dashboard.stays_awake(),
            AppId::Reader => self.reader.stays_awake(),
            AppId::Nav => self.nav.stays_awake(),
            _ => false,
        }
    }

    fn sull_ora(&self, id: AppId) -> bool {
        id == AppId::Dashboard && self.dashboard.sull_ora()
    }

    #[inline]
    fn go_home(&mut self, id: AppId, sys: &SystemSnapshot, cmds: &mut ShellCmdQueue) -> bool {
        id == AppId::Dashboard && self.dashboard.go_home(sys, cmds)
    }

    fn press_waits(&self, id: AppId, sys: &SystemSnapshot) -> bool {
        match id {
            AppId::Hub => self.hub.press_waits(sys),
            AppId::Nav => self.nav.press_waits(sys),
            AppId::Reader => self.reader.press_waits(sys),
            AppId::Music => self.music.press_waits(sys),
            AppId::Settings => self.settings.press_waits(sys),
            AppId::Dashboard => self.dashboard.press_waits(sys),
            AppId::Hosted => self.hosted.press_waits(sys),
        }
    }

    fn undo_press(&mut self, id: AppId) {
        match id {
            AppId::Hub => self.hub.undo_press(),
            AppId::Nav => self.nav.undo_press(),
            AppId::Reader => self.reader.undo_press(),
            AppId::Music => self.music.undo_press(),
            AppId::Settings => self.settings.undo_press(),
            AppId::Dashboard => self.dashboard.undo_press(),
            AppId::Hosted => self.hosted.undo_press(),
        }
    }

    #[inline]
    fn capabilities(&self, id: AppId) -> AppCapabilities {
        match id {
            AppId::Hub => self.hub.capabilities(),
            AppId::Nav => self.nav.capabilities(),
            AppId::Reader => self.reader.capabilities(),
            AppId::Music => self.music.capabilities(),
            AppId::Settings => self.settings.capabilities(),
            AppId::Dashboard => self.dashboard.capabilities(),
            AppId::Hosted => self.hosted.capabilities(),
        }
    }

    #[inline]
    fn look_in_ms(&self, id: AppId) -> Option<u32> {
        match id {
            AppId::Hosted => self.hosted.look_in_ms(),
            AppId::Reader => self.reader.look_in_ms(),
            AppId::Dashboard => self.dashboard.look_in_ms(),
            AppId::Music => None,
            _ => None,
        }
    }

    #[inline]
    fn on_enter(&mut self, id: AppId, sys: &SystemSnapshot) {
        match id {
            AppId::Hub => self.hub.on_enter(sys),
            AppId::Nav => self.nav.on_enter(sys),
            AppId::Reader => self.reader.on_enter(sys),
            AppId::Music => self.music.on_enter(sys),
            AppId::Settings => self.settings.on_enter(sys),
            AppId::Dashboard => self.dashboard.on_enter(sys),
            AppId::Hosted => self.hosted.on_enter(sys),
        }
    }

    #[inline]
    fn on_exit(&mut self, id: AppId) {
        match id {
            AppId::Hub => self.hub.on_exit(),
            AppId::Nav => self.nav.on_exit(),
            AppId::Reader => self.reader.on_exit(),
            AppId::Music => self.music.on_exit(),
            AppId::Settings => self.settings.on_exit(),
            AppId::Dashboard => self.dashboard.on_exit(),
            AppId::Hosted => self.hosted.on_exit(),
        }
    }

    #[inline]
    fn on_input(
        &mut self,
        id: AppId,
        input: AppInput,
        sys: &SystemSnapshot,
        anim: &mut DefaultAnimBank,
        cmds: &mut ShellCmdQueue,
    ) {
        match id {
            AppId::Hub => self.hub.on_input(input, sys, anim, cmds),
            AppId::Nav => self.nav.on_input(input, sys, anim, cmds),
            AppId::Reader => self.reader.on_input(input, sys, anim, cmds),
            AppId::Music => self.music.on_input(input, sys, anim, cmds),
            AppId::Settings => self.settings.on_input(input, sys, anim, cmds),
            AppId::Dashboard => self.dashboard.on_input(input, sys, anim, cmds),
            AppId::Hosted => self.hosted.on_input(input, sys, anim, cmds),
        }
    }

    #[inline]
    fn on_protocol(
        &mut self,
        payload: &AppPayload,
        sys: &SystemSnapshot,
        cmds: &mut ShellCmdQueue,
    ) {
        match payload {
            // La strada arriva con le parole del cruscotto (`FIELD_NAV`), non da qui.
            AppPayload::Nav(_) => {}
            AppPayload::Music(_) => self.music.on_protocol(payload, sys, cmds),
            AppPayload::Reader(_) => self.reader.on_protocol(payload, sys, cmds),
            AppPayload::Hosted(_) => self.hosted.on_protocol(payload, sys, cmds),
        }
    }

    #[inline]
    fn tick(
        &mut self,
        id: AppId,
        dt_s: f32,
        sys: &SystemSnapshot,
        anim: &mut DefaultAnimBank,
        cmds: &mut ShellCmdQueue,
    ) {
        match id {
            AppId::Hub => self.hub.tick(dt_s, sys, anim, cmds),
            AppId::Nav => self.nav.tick(dt_s, sys, anim, cmds),
            AppId::Reader => self.reader.tick(dt_s, sys, anim, cmds),
            AppId::Music => self.music.tick(dt_s, sys, anim, cmds),
            AppId::Settings => self.settings.tick(dt_s, sys, anim, cmds),
            AppId::Dashboard => self.dashboard.tick(dt_s, sys, anim, cmds),
            AppId::Hosted => self.hosted.tick(dt_s, sys, anim, cmds),
        }
    }

    #[inline]
    fn state_hash(&self, id: AppId, hasher: &mut StateHasher) {
        match id {
            AppId::Hub => self.hub.state_hash(hasher),
            AppId::Nav => self.nav.state_hash(hasher),
            AppId::Reader => self.reader.state_hash(hasher),
            AppId::Music => self.music.state_hash(hasher),
            AppId::Settings => self.settings.state_hash(hasher),
            AppId::Dashboard => self.dashboard.state_hash(hasher),
            AppId::Hosted => self.hosted.state_hash(hasher),
        }
    }

    #[inline]
    fn render<B: RenderBackend>(
        &mut self,
        id: AppId,
        painter: &mut StereoPainter<'_, B>,
        sys: &SystemSnapshot,
        anim: &mut DefaultAnimBank,
        hits: &mut HitTable<32>,
    ) {
        match id {
            AppId::Hub => self.hub.render(painter, sys, anim, hits),
            AppId::Nav => self.nav.render(painter, sys, anim, hits),
            AppId::Reader => self.reader.render(painter, sys, anim, hits),
            AppId::Music => self.music.render(painter, sys, anim, hits),
            AppId::Settings => self.settings.render(painter, sys, anim, hits),
            AppId::Dashboard => self.dashboard.render(painter, sys, anim, hits),
            AppId::Hosted => self.hosted.render(painter, sys, anim, hits),
        }
    }
}
