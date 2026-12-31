//! Claude con due clic: una striscia sopra quello che si sta guardando, mai un'altra pagina.
//!
//! Un test solo, nel suo processo: il cruscotto è uno per tutto il programma.

use io_local_app_dashboard::{self as dashboard, *};
use io_local_app_hub::MenuTarget;
use io_local_app_sdk::{AppId, DashboardActionKind as Kind};
use io_local_desktop_sim::{IoLocalAppSet, SoftBackend, render_mono};
use io_local_protocol::notify::NotifyMessage;
use io_local_shell::{IoLocalShell, PowerState, ShellInput, ShellOutbound, own_card_toast};

struct Rig {
    shell: IoLocalShell,
    apps: IoLocalAppSet,
    ms: u32,
    detto: Vec<Kind>,
}

impl Rig {
    fn new() -> Self {
        dashboard::reset();
        let mut apps = IoLocalAppSet::new();
        let mut shell = IoLocalShell::new_active(&mut apps);
        shell.set_now_ms(10_000);
        let sys = shell.system_mut();
        (sys.ble_connected, sys.hour, sys.minute) = (true, 9, 41);
        shell.set_home(AppId::Dashboard, &mut apps);
        let mut rig = Self { shell, apps, ms: 10_000, detto: Vec::new() };
        rig.passa(1_500);
        rig.detto.clear();
        rig
    }
    fn sente(&mut self) {
        for event in self.shell.drain_outbound() {
            if let ShellOutbound::SendDashboardAction(azione) = event && azione.kind != Kind::Refresh {
                self.detto.push(azione.kind);
            }
        }
    }
    fn fa(&mut self, input: ShellInput) {
        self.shell.set_now_ms(self.ms);
        self.shell.handle_input(input, &mut self.apps);
        self.sente();
    }
    fn passa(&mut self, ms: u32) {
        for _ in 0..ms / 20 {
            self.ms += 20;
            self.shell.set_now_ms(self.ms);
            self.shell.tick(0.02, &mut self.apps);
            self.sente();
        }
    }
    fn detto(&mut self) -> Vec<Kind> {
        std::mem::take(&mut self.detto)
    }
    fn foto(&mut self) -> Vec<u8> {
        let mut backend = SoftBackend::without_font();
        render_mono(&mut self.shell, &mut self.apps, &mut backend);
        backend.snapshot_l8()
    }
    fn stato(&self) -> (PowerState, AppId, String) {
        (self.shell.power_state(), self.shell.active_app(), format!("{:?} {:?}", self.apps.dashboard().view(), self.apps.hub.focused()))
    }
}

fn risponde(domanda: &str, risposta: &str, rig: &mut Rig) {
    update_feed(FIELD_VOICE, b"listening");
    rig.passa(400);
    // Le parole arrivano mentre si dicono, e quando si smette il telefono manda da solo.
    update_feed(FIELD_DRAFT, domanda.split(' ').next().unwrap().as_bytes());
    rig.passa(300);
    update_feed(FIELD_DRAFT, domanda.as_bytes());
    rig.passa(1_000);
    update_feed(FIELD_VOICE, b"idle");
    update_feed(FIELD_DRAFT, b"");
    update_feed(FIELD_STATUS, b"Ci penso...");
    rig.passa(1_500);
    update_feed(FIELD_LAST_ANSWER, risposta.as_bytes());
    update_feed(FIELD_STATUS, b"");
    rig.passa(500);
}

#[test]
fn due_clic_e_claude_sta_sopra_senza_cambiare_pagina() {
    // Da ogni pagina: si apre, risponde, si chiude, e la pagina è quella di prima fino all'ultimo punto.
    for dove in ["ora", "menu", "da fare", "impostazioni", "strada"] {
        let mut rig = Rig::new();
        match dove {
            "menu" => rig.shell.open_menu(&mut rig.apps),
            "da fare" => {
                rig.shell.open_menu(&mut rig.apps);
                rig.passa(500);
                assert!(rig.apps.hub.focus(MenuTarget::View(io_local_app_sdk::DashboardView::Todos)));
                rig.fa(ShellInput::CrownShortPress);
            }
            "impostazioni" => rig.shell.open_settings(&mut rig.apps),
            "strada" => update_feed(FIELD_NAV, "450 m\x1fVia Carducci\x1f2,1 km\x1f\x1fvia\x1fright".as_bytes()),
            _ => {}
        }
        rig.passa(2_000);
        rig.detto();
        let (prima, foto) = (rig.stato(), rig.foto());
        rig.fa(ShellInput::CrownDoubleClick);
        rig.passa(600);
        assert_eq!(rig.stato(), prima, "{dove}: ha cambiato pagina");
        assert_eq!(rig.detto(), [Kind::Listen], "{dove}");
        assert!(rig.foto() != foto, "{dove}: non si vede niente");
        risponde("Quanto manca?", "Ottocento metri.", &mut rig);
        assert_eq!(rig.stato(), prima, "{dove}: ha cambiato pagina rispondendo");
        for t in 0..90 {
            rig.passa(100);
            assert_eq!(rig.stato(), prima, "{dove}: dopo {t}");
        }
        assert!(rig.foto() == foto, "{dove}: la pagina non è tornata com'era");
        assert_eq!(rig.detto(), [], "{dove}: ha detto altro al telefono");
    }

    // La rotella e il clic sono suoi finché c'è, e la pagina sotto non si muove.
    let mut rig = Rig::new();
    rig.shell.open_menu(&mut rig.apps);
    rig.passa(1_000);
    rig.detto();
    let prima = rig.stato();
    rig.fa(ShellInput::CrownDoubleClick);
    update_feed(FIELD_VOICE, b"listening");
    rig.passa(400);
    rig.fa(ShellInput::CrownShortPress);
    assert_eq!(rig.detto(), [Kind::Listen, Kind::StopListening], "un clic: ho finito di parlare");
    rig.fa(ShellInput::CrownRotate(1));
    assert_eq!(rig.detto(), [Kind::DiscardDraft], "girare annulla");
    update_feed(FIELD_VOICE, b"idle");
    rig.passa(1_000);
    assert_eq!(rig.stato(), prima);
    rig.fa(ShellInput::CrownRotate(1));
    rig.passa(500);
    assert_ne!(rig.stato(), prima, "chiusa, la rotella è di nuovo del menu");

    // Il telefono che non risponde, che dà un errore, e una seconda domanda subito dopo con lo stesso avviso ancora lì.
    let mut rig = Rig::new();
    let foto = rig.foto();
    rig.fa(ShellInput::CrownDoubleClick);
    rig.passa(5_000);
    assert!(rig.foto() != foto, "dice che il telefono non risponde");
    update_feed(FIELD_STATUS, "Il microfono è già in uso.".as_bytes());
    rig.fa(ShellInput::CrownDoubleClick);
    update_feed(FIELD_VOICE, b"listening");
    rig.passa(500);
    risponde("Che ore sono?", "Le dieci meno venti.", &mut rig);
    rig.passa(9_000);
    assert!(rig.foto() == foto, "se n'è andata, e l'avviso già detto non torna sulla pagina");
    rig.shell.system_mut().ble_connected = false;
    rig.detto();
    rig.fa(ShellInput::CrownDoubleClick);
    rig.passa(500);
    assert_eq!(rig.detto(), []);
    assert_eq!(rig.shell.active_app(), AppId::Dashboard);

    // A lente spenta la accende; tenere premuto la chiude; spenta la lente non resta aperta.
    let mut rig = Rig::new();
    rig.shell.sleep(false);
    rig.passa(1_500);
    rig.fa(ShellInput::CrownDoubleClick);
    assert_eq!(rig.shell.power_state(), PowerState::Active);
    assert_eq!(rig.detto(), [Kind::Listen]);
    update_feed(FIELD_VOICE, b"listening");
    rig.passa(40_000);
    assert_eq!(rig.shell.power_state(), PowerState::Active, "mentre ascolta resta accesa");
    rig.shell.sleep(false);
    rig.passa(1_000);
    assert_eq!(rig.detto(), [Kind::DiscardDraft], "spenta la lente, il microfono si chiude");
    assert!(!rig.shell.should_power_display());

    // Il Navigatore è un'app: aprendolo Claude non chiede niente. Ma una strada chiesta a Claude lo apre.
    let mut rig = Rig::new();
    rig.shell.open_menu(&mut rig.apps);
    rig.passa(500);
    assert!(rig.apps.hub.focus(MenuTarget::App(AppId::Nav)));
    rig.detto();
    rig.fa(ShellInput::CrownShortPress);
    rig.passa(1_000);
    assert_eq!((rig.shell.active_app(), rig.detto(), rig.shell.assistente().aperto), (AppId::Nav, vec![Kind::Mappa], false));
    rig.shell.open_menu(&mut rig.apps);
    rig.passa(500);
    rig.fa(ShellInput::CrownDoubleClick);
    risponde("In via del Carroccio", "In bici verso via del Carroccio.", &mut rig);
    assert_eq!(rig.shell.active_app(), AppId::Hub);
    update_feed(FIELD_NAV, "450 m\x1fVia Carducci\x1f2,1 km\x1f\x1fvia\x1fright".as_bytes());
    rig.passa(500);
    assert_eq!(rig.shell.active_app(), AppId::Nav);
    assert!(rig.shell.assistente().aperto, "la risposta si finisce di leggere");
    rig.passa(9_000);
    assert!(!rig.shell.assistente().aperto);
    // In cammino una domanda qualunque non sposta niente.
    rig.shell.open_menu(&mut rig.apps);
    rig.passa(500);
    rig.fa(ShellInput::CrownDoubleClick);
    rig.passa(500);
    assert_eq!(rig.shell.active_app(), AppId::Hub);
    let mut rig = Rig::new();
    rig.shell.sleep(false);
    rig.passa(1_500);

    // Chiamato a voce, a lente spenta e sopra una pagina: la stessa striscia, non un avviso a tutta lente.
    update_feed(FIELD_VOICE, b"idle");
    for parole in ["Claude: thinking...", "Claude: Alle 21:37 hai il dentista."] {
        rig.shell.on_notify_message(NotifyMessage::Toast(own_card_toast("Scheda", parole, 5_000)));
        assert!(rig.shell.should_power_display(), "va accesa");
        rig.passa(700);
        assert!(!rig.shell.toast().is_visible());
        assert_eq!(rig.shell.power_state(), PowerState::Active);
    }
    assert_eq!(rig.detto(), []);
}
