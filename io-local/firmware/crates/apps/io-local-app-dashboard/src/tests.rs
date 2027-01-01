//! La Home, le sue pagine e Claude: quello che si vede sulla lente, e quello che si dice al telefono.

use std::string::{String as Parole, ToString};
use std::sync::{Mutex, MutexGuard};
use std::vec::Vec;

use super::*;
use crate::assistente::Assistente;
use io_local_app_sdk::DashboardActionKind as Kind;
use io_local_prove::{Foglio, Regole};

// The board is one static, as on the glasses, so these tests take turns.
static TURN: Mutex<()> = Mutex::new(());

pub(crate) struct Glasses {
    pub app: DashboardApp,
    pub sys: SystemSnapshot,
    pub anim: DefaultAnimBank,
    _turn: MutexGuard<'static, ()>,
}

impl Glasses {
    pub(crate) fn new() -> Self {
        let turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        reset();
        let mut sys = SystemSnapshot::default();
        sys.ble_connected = true;
        (sys.year, sys.month, sys.day, sys.weekday) = (2026, 10, 14, 3);
        (sys.hour, sys.minute) = (15, 4);
        (sys.battery_left_pct, sys.battery_right_pct) = (80, 80);
        Self { app: DashboardApp::new(), sys, anim: DefaultAnimBank::new(), _turn: turn }
    }

    pub(crate) fn input(&mut self, input: AppInput) -> Vec<DashboardAction> {
        let mut cmds = ShellCmdQueue::new();
        self.app.on_input(input, &self.sys, &mut self.anim, &mut cmds);
        azioni(&cmds)
    }

    pub(crate) fn press(&mut self) -> Vec<DashboardAction> {
        self.input(AppInput::CrownPress)
    }

    /// One click down, as a turn of its own: the crown had stopped.
    pub(crate) fn down(&mut self) -> Vec<DashboardAction> {
        self.rest(500);
        self.input(AppInput::CrownRotate(1))
    }

    pub(crate) fn up(&mut self) -> Vec<DashboardAction> {
        self.rest(500);
        self.input(AppInput::CrownRotate(-1))
    }

    /// `ms` go by, and the dashboard is looked in on.
    pub(crate) fn rest(&mut self, ms: u32) {
        self.sys.now_ms = self.sys.now_ms.wrapping_add(ms);
        self.app.tick(0.0, &self.sys, &mut self.anim, &mut ShellCmdQueue::new());
    }

    /// `ms` di fotogrammi veri, uno dopo l'altro. Dà quello che si dice intanto al telefono.
    fn passano(&mut self, ms: u32) -> Vec<DashboardAction> {
        let mut cmds = ShellCmdQueue::new();
        let mut dette = Vec::new();
        for _ in 0..ms / 16 {
            self.sys.now_ms = self.sys.now_ms.wrapping_add(16);
            self.app.tick(0.016, &self.sys, &mut self.anim, &mut cmds);
            dette.extend(azioni(&cmds));
            cmds.clear();
        }
        dette
    }

    /// Dal menu.
    fn apri(&mut self, view: DashboardView) -> Vec<DashboardAction> {
        self.sys.launch_view = Some(view);
        self.app.on_enter(&self.sys);
        self.sys.launch_view = None;
        self.passano(600)
    }

    fn home(&mut self) {
        self.app.on_enter(&self.sys);
        self.passano(600);
    }

    pub(crate) fn foglio(&mut self) -> Foglio {
        let (app, sys, anim) = (&mut self.app, &self.sys, &mut self.anim);
        Foglio::di(|p| app.render(p, sys, anim, &mut HitTable::new()))
    }

    fn hash(&self) -> u64 {
        let mut hasher = StateHasher::new();
        self.app.state_hash(&mut hasher);
        hasher.finish()
    }
}

fn azioni(cmds: &ShellCmdQueue) -> Vec<DashboardAction> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            ShellCmd::SendDashboardAction(action) => Some(*action),
            _ => None,
        })
        .collect()
}

pub(crate) fn rows(field: u8, rev: u8, rows: &[&str]) {
    if rows.is_empty() {
        update(field, 0, 0, rev, b"");
    }
    for (index, row) in rows.iter().enumerate() {
        update(field, index as u8, rows.len() as u8, rev, row.as_bytes());
    }
}

fn action(kind: Kind, index: u8, rev: u8, arg: u8) -> DashboardAction {
    DashboardAction { kind, index, rev, arg }
}

/// Le pagine: niente è più alto di 24, tranne l'ora sulla Home.
const PAGINA: Regole = Regole { alta: 24.0, bassa: 12.0, contorni: 0, segni_liberi: false };
/// Sulla Home oggi sta dentro il suo cerchio, e le cifre dell'ora sono disegnate apposta.
const HOME: Regole = Regole { alta: 128.0, bassa: 12.0, contorni: 5, segni_liberi: true };

const LUNGA: &str = "Portare i documenti firmati dal commercialista prima che chiuda per le feste di fine anno";

// --- La Home ----------------------------------------------------------------------------------------

/// Quello che era successo sugli occhiali veri: girando la rotella sulla Home uscivano notifiche, traduzione e pausa.
#[test]
fn sulla_home_la_rotella_non_fa_niente_e_un_clic_apre_il_menu() {
    let mut glasses = Glasses::new();
    rows(FIELD_TODO, 1, &["Uno\x1f", "Due\x1f"]);
    notified("Messaggi", "Sara", "Arrivo", 900);
    glasses.home();
    let (prima, segno) = (glasses.foglio(), glasses.hash());
    for passi in [1, -1, 5, -9, 30, -30, 127, -128] {
        assert_eq!(glasses.input(AppInput::CrownRotate(passi)), []);
        glasses.passano(48);
        assert_eq!((glasses.app.view(), glasses.hash()), (View::Glance, segno));
        assert_eq!(glasses.foglio().scritte, prima.scritte);
        assert!(!glasses.app.capabilities().continuous_render, "non chiede nemmeno un fotogramma");
    }
    let mut cmds = ShellCmdQueue::new();
    glasses.app.on_input(AppInput::CrownPress, &glasses.sys, &mut glasses.anim, &mut cmds);
    assert!(matches!(cmds.as_slice(), [ShellCmd::OpenMenu]), "{cmds:?}");
    assert_eq!(glasses.app.view(), View::Glance);
}

#[test]
fn accanto_all_ora_c_e_il_mese_con_oggi_nel_cerchio() {
    let mut glasses = Glasses::new();
    glasses.home();
    let foglio = glasses.foglio();
    foglio.giusto("Home col mese", HOME);
    for parole in ["15:04", "Ottobre", "Mer 14 ott", "Nessun impegno oggi", "31"] {
        assert!(foglio.trova(parole).is_some(), "manca {parole:?}: {:?}", foglio.testi());
    }
    // Oggi è scritto in nero dentro un cerchio pieno.
    let oggi = foglio.scritte.iter().find(|s| s.testo == "14").unwrap();
    let cerchio = foglio.tratti.iter().find(|t| t.cosa == "un punto" && t.luce == 255).unwrap().riquadro;
    let r = oggi.riquadro();
    assert!(oggi.luce == 0 && r[0] > cerchio[0] && r[2] < cerchio[2] && r[1] > cerchio[1] && r[3] < cerchio[3], "{r:?} {cerchio:?}");
    assert!(((r[0] + r[2]) - (cerchio[0] + cerchio[2])).abs() < 1.5 && ((oggi.base * 2.0 - oggi.h) - (cerchio[1] + cerchio[3])).abs() < 1.5, "oggi non è in mezzo al cerchio");
}

#[test]
fn ogni_mese_sta_nella_lente_e_i_giorni_cadono_sotto_la_loro_iniziale() {
    let mut glasses = Glasses::new();
    // Il primo del mese, dal 2026 al 2028: gennaio 2026 comincia di giovedì.
    let mut settimana = 4u8;
    for (anno, bisestile) in [(2026, false), (2027, false), (2028, true)] {
        for (mese, lungo) in [31, if bisestile { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31].into_iter().enumerate() {
            for giorno in [1u8, 13, lungo] {
                (glasses.sys.year, glasses.sys.month, glasses.sys.day) = (anno, mese as u8 + 1, giorno);
                glasses.sys.weekday = (settimana - 1 + (giorno - 1) % 7) % 7 + 1;
                glasses.home();
                let foglio = glasses.foglio();
                foglio.giusto("mese", HOME);
                let numero = |n: u8| foglio.scritte.iter().find(|s| s.x > 340.0 && s.testo == n.to_string());
                assert!(numero(lungo).is_some() && numero(lungo + 1).is_none(), "{mese} {anno}");
                let iniziali: Vec<f32> = foglio.scritte.iter().filter(|s| s.h == 12.0).map(|s| s.x + s.larga() * 0.5).collect();
                let primo = numero(1).unwrap();
                assert!((primo.x + primo.larga() * 0.5 - iniziali[usize::from(settimana) - 1]).abs() < 1.0, "il primo di {mese} {anno}");
            }
            settimana = (settimana - 1 + lungo % 7) % 7 + 1;
        }
    }
    // Finché l'ora non si sa non c'è un mese inventato.
    (glasses.sys.month, glasses.sys.day, glasses.sys.weekday) = (0, 0, 0);
    glasses.home();
    glasses.foglio().giusto("senza data", HOME);
}

#[test]
fn si_sceglie_cosa_sta_accanto_all_ora_e_come_sono_le_cifre() {
    let mut glasses = Glasses::new();
    update_feed(FIELD_AGENDA, format!("960 1020 - {LUNGA}\n1080 1110 - Cena da Marco").as_bytes());
    rows(FIELD_TODO, 1, &[&format!("{}\x1foverdue 2h", &LUNGA[..70]), "Chiamare Sara\x1fFri"]);
    update_feed(FIELD_WEATHER, "18\u{b0}C Clear".as_bytes());
    for cifre in 0..3 {
        io_local_ui::standby::usa_cifre(cifre);
        for accanto in 0..3 {
            for (ora, minuto) in [(0, 0), (9, 41), (15, 4), (15, 55), (16, 30), (20, 58), (23, 59)] {
                glasses.sys.accanto = accanto;
                (glasses.sys.hour, glasses.sys.minute) = (ora, minuto);
                glasses.home();
                let foglio = glasses.foglio();
                foglio.giusto(&format!("accanto {accanto}, cifre {cifre}, {ora}:{minuto}"), HOME);
                assert_eq!(foglio.ha("Ottobre"), accanto == 0);
                assert_eq!(foglio.testi().iter().any(|t| t.starts_with("Chiamare")), accanto == 1);
            }
        }
    }
    io_local_ui::standby::usa_cifre(0);
}

#[test]
fn la_home_con_tutto_insieme_non_si_accavalla() {
    let mut glasses = Glasses::new();
    (glasses.sys.battery_right_pct, glasses.sys.ble_connected) = (14, false);
    update_feed(FIELD_WEATHER, "-12\u{b0}C Thunderstorms".as_bytes());
    update_feed(FIELD_RAIN, b"900 000233455420");
    update_feed(FIELD_PAUSE, b"934");
    update_feed(FIELD_TIMERS, format!("54000\x1f57000 {}\x1f58000 pane", &LUNGA[..20]).as_bytes());
    update_feed(FIELD_AGENDA, format!("890 929 899 {LUNGA}\n930 960 899 {LUNGA}").as_bytes());
    notified("Messaggi", "Sara", "Arrivo", 900);
    for accanto in 0..3 {
        glasses.sys.accanto = accanto;
        glasses.home();
        glasses.foglio().giusto("tutto insieme", HOME);
        for speech in [0, 200] {
            glasses.sys.speech_level = speech;
            glasses.passano(200);
            glasses.foglio().giusto("tutto insieme, con le voci", HOME);
        }
    }
}

#[test]
fn la_home_dice_la_prossima_cosa_e_quando() {
    let mut glasses = Glasses::new();
    update_feed(FIELD_AGENDA, b"540 570 - Riunione\n690 750 - Dentista\n840 900 815 Fornitore");
    let mut detto = |glasses: &mut Glasses, ora: u8, minuto: u8, cosa: &str, quando: &str| {
        (glasses.sys.hour, glasses.sys.minute) = (ora, minuto);
        glasses.home();
        let foglio = glasses.foglio();
        assert!(foglio.trova(cosa).is_some() && (quando.is_empty() || foglio.trova(quando).is_some()), "{ora}:{minuto}: {:?}", foglio.testi());
    };
    detto(&mut glasses, 9, 41, "Dentista", "alle 11:30");
    detto(&mut glasses, 11, 22, "Dentista", "tra 8 min");
    detto(&mut glasses, 11, 48, "Dentista", "ancora 42 min");
    detto(&mut glasses, 13, 27, "Fornitore", "parti tra 8 min");
    detto(&mut glasses, 13, 40, "Fornitore", "parti ora");
    detto(&mut glasses, 15, 4, "Nessun altro impegno oggi", "");
    update_feed(FIELD_RAIN, b"575 000233455420");
    detto(&mut glasses, 9, 41, "Pioggia tra 10 min", "per 40 min");
    // Con una strada da seguire, la prossima svolta.
    update_feed(FIELD_NAV, "120 m\u{1f}Gira a destra in Via Padova\u{1f}2,4 km\u{1f}\u{1f}Casa\u{1f}right".as_bytes());
    detto(&mut glasses, 9, 41, "Gira a destra in Via Padova", "120 m");
}

/// Era successo: «la domanda sull'ossigeno è apparsa completamente a caso». Qualunque cosa dica il telefono, sulla Home
/// non compare e non si apre niente.
#[test]
fn quello_che_dice_il_telefono_non_apre_niente_e_non_scrive_domande_sulla_home() {
    let mut glasses = Glasses::new();
    glasses.home();
    let prima = glasses.foglio().scritte;
    let detto = "Qual è il numero atomico dell'ossigeno?";
    for (campo, valore) in [
        (FIELD_LAST_QUESTION, detto),
        (FIELD_LAST_ANSWER, "Otto."),
        (FIELD_DRAFT, detto),
        (FIELD_STATUS, "Ci penso..."),
        (FIELD_VOICE, "thinking"),
        (FIELD_VOICE, ""),
        (FIELD_HIGHLIGHT, "Otto."),
        (FIELD_TRANSLATION, "Otto."),
        (FIELD_HEARD, detto),
        (FIELD_AGENTS, "relay - 2 working"),
        (FIELD_LIVE, "1\u{1f}h\u{1f}54000\u{1f}Otto."),
        (FIELD_NAV_PLACES, "\u{1f}Casa, 120 m"),
        (FIELD_TESTI, "auto\u{1f}Discorso"),
    ] {
        update_feed(campo, valore.as_bytes());
        glasses.passano(200);
        assert_eq!(glasses.app.view(), View::Glance, "{valore}");
        assert_eq!(glasses.foglio().scritte, prima, "{campo} {valore}");
    }
}

#[test]
fn la_home_si_ridisegna_solo_quando_cambia_quello_che_mostra() {
    let mut glasses = Glasses::new();
    glasses.home();
    let segno = glasses.hash();
    glasses.foglio();
    for _ in 0..100 {
        assert_eq!(glasses.passano(32), []);
        assert!(glasses.hash() == segno && !glasses.app.capabilities().continuous_render);
    }
    for campo in [FIELD_LAST_ANSWER, FIELD_TRANSLATION, FIELD_NAV_POSE, FIELD_TALLY] {
        update_feed(campo, b"80807f00");
        glasses.passano(32);
        assert_eq!(glasses.hash(), segno, "{campo}");
    }
    glasses.sys.minute = 5;
    glasses.passano(16);
    assert!(glasses.hash() != segno && glasses.app.capabilities().continuous_render, "la cifra del minuto gira");
    glasses.passano(600);
    glasses.foglio();
    assert!(!glasses.app.capabilities().continuous_render);
    // Un giorno nuovo sposta il cerchio.
    let segno = glasses.hash();
    (glasses.sys.day, glasses.sys.weekday) = (15, 4);
    glasses.passano(16);
    assert_ne!(glasses.hash(), segno);
}

/// Quello che era successo: muovendo la testa si muovevano le pagine.
#[test]
fn la_testa_non_muove_nessuna_pagina() {
    let mut glasses = Glasses::new();
    piena();
    for view in [None, Some(DashboardView::Day), Some(DashboardView::Todos), Some(DashboardView::Live), Some(DashboardView::Notifiche), Some(DashboardView::Traduci)] {
        match view {
            Some(view) => drop(glasses.apri(view)),
            None => glasses.home(),
        }
        let (segno, prima, quale) = (glasses.hash(), glasses.foglio().scritte, glasses.app.view());
        for n in 0..200 {
            let lontano = if n % 40 < 20 { 60.0 } else { -60.0 };
            let input = AppInput::ImuMotion { yaw_deg: lontano, pitch_deg: -lontano * 0.5, roll_deg: lontano * 0.3, yaw_rate_dps: lontano * 5.0, pitch_rate_dps: -lontano, dt_s: 0.01 };
            assert_eq!(glasses.input(input), []);
        }
        assert_eq!(glasses.input(AppInput::NodConfirm), []);
        glasses.passano(1_000);
        assert_eq!((glasses.app.view(), glasses.hash()), (quale, segno), "{view:?}");
        assert_eq!(glasses.foglio().scritte, prima);
        let capaci = glasses.app.capabilities();
        assert!(!capaci.uses_imu_spatial && !capaci.imu_pointer && !capaci.allow_nod_confirm);
    }
}

// --- Le pagine --------------------------------------------------------------------------------------

/// Tutto quello che il telefono può mandare, il più lungo che può.
fn piena() {
    let impegni: Vec<Parole> = (0..12).map(|n| format!("{} {} - {LUNGA} {n}", 480 + n * 60, 520 + n * 60)).collect();
    update_feed(FIELD_AGENDA, impegni.join("\n").as_bytes());
    let cose: Vec<Parole> = (0..8).map(|n| format!("{} {n}\x1foverdue 2h", &LUNGA[..70])).collect();
    rows(FIELD_TODO, 1, &cose.iter().map(|c| c.as_str()).collect::<Vec<_>>());
    let momenti: Vec<Parole> = (0..8).map(|n| format!("Tue 3:00 PM\x1f{} {n}\x1f{LUNGA} {LUNGA} {LUNGA}", &LUNGA[..40])).collect();
    rows(FIELD_MEETING, 3, &momenti.iter().map(|c| c.as_str()).collect::<Vec<_>>());
    for n in 0..8u8 {
        update(FIELD_MEETING_ACTIONS, n, 8, 3, format!("{LUNGA}. {LUNGA}.").as_bytes());
        notified("Messaggi", "Giovanni Battista Della Valle", &format!("{LUNGA} {LUNGA}"), 890 + u16::from(n));
    }
    for n in 0..MAX_LIVE as u32 {
        hear(n as u8, ["h", "c", "t", "r"][n as usize % 4], 54_000 + n * 6, &LUNGA[..80]);
    }
    update_feed(FIELD_WEATHER, "18\u{b0}C Thunderstorms".as_bytes());
    update_feed(FIELD_TRANSLATION, format!("{LUNGA}. {LUNGA}.").as_bytes());
    update_feed(FIELD_HEARD, format!("{LUNGA}. {LUNGA}.").as_bytes());
}

fn hear(seq: u8, kind: &str, time: u32, words: &str) {
    update_feed(FIELD_LIVE, format!("{seq}\x1f{kind}\x1f{time}\x1f{words}").as_bytes());
}

const PAGINE: [DashboardView; 5] = [DashboardView::Day, DashboardView::Todos, DashboardView::Live, DashboardView::Notifiche, DashboardView::Traduci];

/// Ogni pagina, piena e vuota, mentre la rotella gira forte: niente si accavalla, esce o è enorme, in nessun fotogramma.
#[test]
fn ogni_pagina_e_giusta_in_ogni_fotogramma_mentre_si_gira_forte() {
    for quanto in ["vuota", "corta", "piena"] {
        for view in PAGINE {
            let mut glasses = Glasses::new();
            match quanto {
                "piena" => piena(),
                "corta" => {
                    update_feed(FIELD_AGENDA, "960 1020 - Dentista".as_bytes());
                    rows(FIELD_TODO, 1, &["Pane\x1f"]);
                    rows(FIELD_MEETING, 1, &["Tue 3:00 PM\x1fCena\x1fSi va da Marco."]);
                    notified("Messaggi", "Sara", "Arrivo", 900);
                    hear(1, "h", 54_000, "Ciao");
                    update_feed(FIELD_TRANSLATION, b"Ciao");
                }
                _ => {}
            }
            glasses.apri(view);
            if view == DashboardView::Traduci && quanto != "vuota" {
                update_feed(FIELD_VOICE, b"translating");
            }
            let regole = Regole { segni_liberi: view == DashboardView::Day, ..PAGINA };
            let nome = format!("{view:?} {quanto}");
            glasses.foglio().giusto(&nome, regole);
            // Il Life Log ha anche due pagine dentro.
            for dentro in 0..if view == DashboardView::Live { 3 } else { 1 } {
                if dentro > 0 {
                    glasses.input(AppInput::CrownRotate(-40));
                    glasses.input(AppInput::CrownRotate(dentro - 1));
                    glasses.press();
                }
                let mut caso = 7u32;
                for n in 0..160 {
                    caso = caso.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    if n < 110 {
                        glasses.input(AppInput::CrownRotate(((caso >> 20) % 7) as i16 - 2));
                    }
                    glasses.passano([16, 16, 48, 112][(caso >> 10) as usize % 4]);
                    glasses.foglio().giusto_in_moto(&format!("{nome} {dentro}, fotogramma {n}"), regole);
                }
                glasses.passano(5_000);
                glasses.foglio().giusto(&format!("{nome} {dentro}, ferma"), regole);
                if view == DashboardView::Live && dentro > 0 {
                    glasses.app.aperto = false;
                    glasses.app.rewind = 0;
                }
            }
        }
    }
}

/// Il telefono si stacca a metà elenco: si vedono solo le righe arrivate, mai un cerchio senza parole.
#[test]
fn un_elenco_arrivato_a_meta_non_ha_righe_vuote() {
    let mut glasses = Glasses::new();
    for (n, cosa) in ["Pane", "Latte"].iter().enumerate() {
        update(FIELD_TODO, n as u8, 8, 3, cosa.as_bytes());
    }
    glasses.apri(DashboardView::Todos);
    glasses.input(AppInput::CrownRotate(6));
    glasses.passano(600);
    assert!(glasses.foglio().ha("Latte") && glasses.app.at == 1);
}

/// Un momento nuovo arriva sopra: quello che si legge, quello scelto e la pausa restano dove sono, senza che niente corra.
#[test]
fn nel_life_log_un_momento_nuovo_non_sposta_quello_che_si_guarda() {
    let due = ["15:00\x1fRiunione\x1fSi è deciso il prezzo.", "ieri 9:00\x1fColazione\x1fSi è parlato del viaggio."];
    let tre = ["16:10\x1fTelefonata\x1fHa chiamato Sara.", due[0], due[1]];
    for (scelta, aperto, cosa) in [(2, true, "Si è parlato del viaggio."), (2, false, "Colazione"), (3, false, "Metti in pausa"), (1, true, "Si è deciso il prezzo.")] {
        let mut glasses = Glasses::new();
        rows(FIELD_MEETING, 1, &due);
        glasses.apri(DashboardView::Live);
        glasses.input(AppInput::CrownRotate(scelta));
        glasses.passano(600);
        if aperto {
            glasses.press();
            glasses.passano(600);
        }
        let dove = |foglio: &Foglio| foglio.scritte.iter().find(|una| una.testo.contains(cosa)).map(|una| una.base);
        let prima = dove(&glasses.foglio());
        assert!(prima.is_some(), "{cosa}: {:?}", glasses.foglio().scritte);
        // Una riga alla volta, come via radio.
        for (n, riga) in tre.iter().enumerate() {
            let segno = glasses.hash();
            update(FIELD_MEETING, n as u8, 3, 2, riga.as_bytes());
            glasses.passano(64);
            if n < 2 {
                assert_eq!(glasses.hash(), segno, "a metà non si ridisegna");
                assert!(!aperto || dove(&glasses.foglio()) == prima, "{cosa}, a metà");
            }
        }
        assert_eq!(dove(&glasses.foglio()), prima, "{cosa}");
        assert_eq!(glasses.app.at, scelta as u8 + 1);
        glasses.passano(600);
        assert_eq!(dove(&glasses.foglio()), prima, "{cosa}, ferma");
    }
    // Quello aperto non c'è più: si torna all'elenco.
    let mut glasses = Glasses::new();
    rows(FIELD_MEETING, 1, &due);
    glasses.apri(DashboardView::Live);
    glasses.input(AppInput::CrownRotate(2));
    glasses.passano(300);
    glasses.press();
    glasses.passano(300);
    rows(FIELD_MEETING, 2, &tre[..2]);
    glasses.passano(300);
    assert!(!glasses.app.aperto && !glasses.app.in_diretta());
}

#[test]
fn gli_avvisi_in_fondo_non_stanno_sopra_ad_altre_parole_accese() {
    for view in PAGINE {
        let mut glasses = Glasses::new();
        piena();
        glasses.apri(view);
        update_feed(FIELD_STATUS, format!("{LUNGA} {LUNGA}").as_bytes());
        glasses.passano(100);
        let foglio = glasses.foglio();
        let avviso = foglio.scritte.last().unwrap();
        assert!(avviso.testo.starts_with(&LUNGA[..20]) && avviso.destra() <= 524.0);
        // Sotto c'è il nero, che copre tutto quello che toccherebbe.
        let nero = foglio.tratti.iter().rfind(|t| t.cosa == "un riquadro" && t.luce == 0).unwrap().riquadro;
        let r = avviso.riquadro();
        assert!(nero[1] < r[1] && nero[3] > r[3] && nero[0] <= 0.0 && nero[2] >= 540.0);
        foglio.giusto("avviso", Regole { segni_liberi: true, ..PAGINA });
        let tagliate: Vec<_> = foglio.scritte.iter().filter(|s| s.tagliata()).map(|s| (&s.testo, s.base)).collect();
        assert!(tagliate.is_empty(), "{view:?}: mezze lettere sopra all'avviso {tagliate:?}");
    }
}

#[test]
fn una_pagina_si_lascia_solo_tenendo_premuto() {
    for view in PAGINE {
        let mut glasses = Glasses::new();
        piena();
        glasses.apri(view);
        let quale = glasses.app.view();
        for passi in [-1, -1, -1, -20, -20, 40, 40, 1] {
            glasses.input(AppInput::CrownRotate(passi));
            glasses.passano(48);
        }
        glasses.passano(30_000);
        assert_eq!(glasses.app.view(), quale, "né girando né aspettando si esce");
        assert!(glasses.app.go_home(&glasses.sys, &mut ShellCmdQueue::new()));
        assert_eq!(glasses.app.view(), View::Glance);
        assert!(!glasses.app.go_home(&glasses.sys, &mut ShellCmdQueue::new()));
    }
}

#[test]
fn il_calendario_comincia_da_adesso_e_scorre_fino_in_fondo() {
    let mut glasses = Glasses::new();
    let impegni: Vec<Parole> = (0..9).map(|n| format!("{} {} - Cosa {n}", 480 + n * 60, 520 + n * 60)).collect();
    update_feed(FIELD_AGENDA, impegni.join("\n").as_bytes());
    (glasses.sys.hour, glasses.sys.minute) = (10, 30);
    glasses.apri(DashboardView::Day);
    let foglio = glasses.foglio();
    assert!(foglio.ha("9 impegni") && foglio.trova("Ottobre").is_some());
    // Quello di adesso è acceso, il primo in alto.
    let acceso: Vec<_> = foglio.scritte.iter().filter(|s| s.luce == 255 && s.testo.starts_with("Cosa")).collect();
    assert_eq!((acceso.len(), acceso[0].testo.as_str(), acceso[0].base), (1, "Cosa 2", 74.0));
    glasses.input(AppInput::CrownRotate(-30));
    glasses.passano(1_500);
    assert!(glasses.foglio().trova("Cosa 0").is_some());
    glasses.input(AppInput::CrownRotate(30));
    glasses.passano(1_500);
    let foglio = glasses.foglio();
    assert!(foglio.trova("Cosa 8").is_some() && foglio.trova("Cosa 4").is_some());
    assert_eq!(glasses.press(), []);

    update_feed(FIELD_AGENDA, b"");
    update_feed(FIELD_NEXT_EVENT, "Next: Dentista \u{b7} Wed 9:00 AM".as_bytes());
    glasses.apri(DashboardView::Day);
    let foglio = glasses.foglio();
    assert!(foglio.ha("Nessun impegno") && foglio.ha("Dentista, mer 9:00"), "{:?}", foglio.testi());
}

#[test]
fn una_cosa_da_fare_si_spunta_col_clic_e_il_telefono_lo_sa() {
    let mut glasses = Glasses::new();
    rows(FIELD_TODO, 7, &["Mandare le foto\x1f", "Chiamare Sam\x1fWed", "Prenotare\x1f"]);
    glasses.apri(DashboardView::Todos);
    glasses.down();
    // Il doppio clic è Claude: finché non si sa, il telefono non deve saperlo.
    assert!(glasses.app.press_waits(&glasses.sys));
    assert_eq!(glasses.press(), [action(Kind::TodoDone, 1, 7, 0)]);
    glasses.passano(16);
    let foglio = glasses.foglio();
    assert!(foglio.ha("Fatto: Chiamare Sam") && foglio.trova("Chiamare Sam").is_none());
    // La lista di qui non è più quella del telefono: si aspetta la prossima.
    assert_eq!(glasses.press(), []);
    rows(FIELD_TODO, 8, &["Mandare le foto\x1f", "Prenotare\x1f"]);
    assert_eq!(glasses.press(), [action(Kind::TodoDone, 1, 8, 0)]);
    // Un tocco sulla tempia non spunta niente.
    rows(FIELD_TODO, 9, &["Mandare le foto\x1f"]);
    assert_eq!(glasses.input(AppInput::TempleTap), []);
    // Mentre arriva una lista nuova, o senza telefono, niente.
    update(FIELD_TODO, 0, 2, 10, b"c\x1f");
    assert_eq!(glasses.press(), []);
    update(FIELD_TODO, 1, 2, 10, b"d\x1f");
    glasses.sys.ble_connected = false;
    assert_eq!(glasses.press(), []);
    glasses.passano(16);
    assert!(glasses.foglio().ha("Telefono non collegato."));
    update(FIELD_TODO, 0, 0, 11, b"");
    glasses.passano(4_000);
    assert!(glasses.foglio().ha("Tutto fatto"));
}

#[test]
fn spuntata_una_cosa_le_altre_salgono_a_prendere_il_posto() {
    let mut glasses = Glasses::new();
    rows(FIELD_TODO, 3, &["Uno\x1f", "Due\x1f", "Tre\x1f"]);
    glasses.apri(DashboardView::Todos);
    let dove = |glasses: &mut Glasses| glasses.foglio().scritte.iter().find(|s| s.testo == "Tre").unwrap().base;
    let prima = dove(&mut glasses);
    glasses.press();
    glasses.passano(16);
    let mut altezze = Vec::new();
    for _ in 0..60 {
        altezze.push(dove(&mut glasses));
        glasses.passano(16);
    }
    assert!(prima - altezze[0] < 12.0 && altezze.windows(2).all(|w| w[1] <= w[0] + 0.01), "{altezze:?}");
    assert!((prima - altezze[59] - io_local_ui::standby::PASSO).abs() < 0.5);
}

#[test]
fn alla_fine_di_ogni_elenco_lo_scatto_si_vede() {
    let mut glasses = Glasses::new();
    rows(FIELD_TODO, 1, &["Uno\x1f", "Due\x1f"]);
    notified("Messaggi", "Sara", "Arrivo", 900);
    for view in [DashboardView::Todos, DashboardView::Notifiche, DashboardView::Day, DashboardView::Live] {
        glasses.apri(view);
        glasses.input(AppInput::CrownRotate(20));
        glasses.passano(1_500);
        glasses.foglio();
        let ferma = glasses.foglio().scritte;
        glasses.input(AppInput::CrownRotate(1));
        assert!(glasses.app.capabilities().continuous_render, "{view:?}");
        glasses.passano(80);
        assert_ne!(glasses.foglio().scritte, ferma, "{view:?}: non si vede");
        glasses.passano(1_500);
        assert_eq!(glasses.foglio().scritte, ferma, "{view:?}: torna com'era");
    }
}

#[test]
fn se_l_elenco_si_accorcia_resta_l_ultima_voce_che_c_e() {
    let mut glasses = Glasses::new();
    rows(FIELD_MEETING, 1, &["Tue 3:00 PM\x1fUno\x1fa", "Tue 4:00 PM\x1fDue\x1fb", "Tue 5:00 PM\x1fTre\x1fc"]);
    glasses.apri(DashboardView::Live);
    for _ in 0..3 {
        glasses.down();
    }
    glasses.press();
    glasses.passano(400);
    assert!(glasses.foglio().trova("Tre").is_some() && glasses.foglio().trova("c").is_some());
    rows(FIELD_MEETING, 2, &["Tue 3:00 PM\x1fUno\x1fa"]);
    glasses.passano(600);
    let foglio = glasses.foglio();
    foglio.giusto("accorciato", PAGINA);
    assert!(foglio.trova("Uno").is_some() && foglio.trova("Tre").is_none());
}

#[test]
fn le_notifiche_sono_dalla_piu_nuova_una_per_pagina_e_contano_come_lette() {
    let mut glasses = Glasses::new();
    for n in 0..11u16 {
        notified("Posta", &format!("Persona {n}"), &format!("Testo {n}"), 890 + n);
    }
    assert_eq!((board().notices().len(), board().unread()), (8, 8));
    glasses.home();
    assert!(glasses.foglio().ha("8 nuove"));
    glasses.apri(DashboardView::Notifiche);
    assert_eq!(board().unread(), 0);
    let foglio = glasses.foglio();
    assert!(foglio.ha("Persona 10") && foglio.ha("Testo 10") && !foglio.ha("Persona 9"));
    glasses.down();
    glasses.passano(1_000);
    let foglio = glasses.foglio();
    assert!(foglio.ha("Persona 9") && !foglio.ha("Persona 10"));
    assert_eq!(glasses.press(), []);
    assert_eq!(glasses.app.view(), View::Notices);
}

#[test]
fn la_traduzione_comincia_aprendola_si_ferma_col_clic_e_uscendo() {
    let mut glasses = Glasses::new();
    assert_eq!(glasses.apri(DashboardView::Traduci), [action(Kind::Translate, 0, 0, 1)], "una volta sola");
    assert!(glasses.foglio().ha("Un attimo"));
    update_feed(FIELD_VOICE, b"translating");
    glasses.passano(32);
    assert!(glasses.foglio().ha("Ti ascolto e traduco") && glasses.app.stays_awake());
    update_feed(FIELD_TRANSLATION, "Dov'è la stazione?".as_bytes());
    update_feed(FIELD_HEARD, b"Wo ist der Bahnhof?");
    glasses.passano(32);
    let foglio = glasses.foglio();
    let (sopra, sotto) = (foglio.trova("Dov'è la stazione?").unwrap(), foglio.trova("Wo ist der Bahnhof?").unwrap());
    assert!(sopra.base < sotto.base && sopra.h > sotto.h && sopra.luce > sotto.luce);
    assert_eq!(glasses.press(), [action(Kind::Translate, 0, 0, 0)]);
    assert_eq!(glasses.press(), [], "già chiesto");
    update_feed(FIELD_VOICE, b"");
    glasses.passano(32);
    assert!(glasses.foglio().ha("Traduzione in pausa"));
    assert_eq!(glasses.press(), [action(Kind::Translate, 0, 0, 1)]);
    let mut cmds = ShellCmdQueue::new();
    glasses.app.go_home(&glasses.sys, &mut cmds);
    assert_eq!(azioni(&cmds), [action(Kind::Translate, 0, 0, 0)], "anche se non era ancora cominciata");
}

#[test]
fn se_il_telefono_non_risponde_la_traduzione_lo_dice() {
    let mut glasses = Glasses::new();
    glasses.apri(DashboardView::Traduci);
    glasses.passano(4_000);
    assert!(glasses.foglio().ha("Il telefono non risponde."));
    glasses.sys.ble_connected = false;
    glasses.apri(DashboardView::Traduci);
    assert!(glasses.foglio().ha("Telefono non collegato."));
}

// --- Il Life Log ------------------------------------------------------------------------------------

fn parlano() {
    for n in 0..9u32 {
        hear(n as u8, if n == 3 { "c" } else { "h" }, 54_000 + n * 5, &format!("detto a {}", n * 5));
    }
}

#[test]
fn il_life_log_ha_la_diretta_i_momenti_e_la_pausa() {
    let mut glasses = Glasses::new();
    parlano();
    rows(FIELD_MEETING, 3, &["Tue 3:00 PM\x1fProgetto\x1fSiamo d'accordo sul piano."]);
    update(FIELD_MEETING_ACTIONS, 0, 1, 3, b"Mandare le foto.");
    glasses.apri(DashboardView::Live);
    let foglio = glasses.foglio();
    for parole in ["In diretta", "Progetto", "Metti in pausa", "30 min"] {
        assert!(foglio.trova(parole).is_some(), "manca {parole:?}: {:?}", foglio.testi());
    }
    glasses.down();
    glasses.press();
    glasses.passano(400);
    let foglio = glasses.foglio();
    assert!(foglio.trova("Siamo d'accordo sul piano.").is_some() && foglio.trova("Da fare").is_some() && foglio.trova("Mandare le foto.").is_some());
    glasses.press();
    glasses.down();
    assert!(glasses.app.press_waits(&glasses.sys));
    assert_eq!(glasses.press(), [action(Kind::Pause, 0, 0, PAUSE_MINUTES)]);
    // In pausa lo dice il telefono, ed è lui che la toglie.
    update_feed(FIELD_PAUSE, b"934");
    glasses.passano(400);
    let foglio = glasses.foglio();
    assert!(foglio.ha("Riprendi l’ascolto") && foglio.trova("30 min").is_some());
    assert_eq!(glasses.press(), [action(Kind::Pause, 0, 0, 0)]);
}

#[test]
fn in_diretta_l_ultima_frase_e_in_fondo_e_accesa_e_la_rotella_torna_indietro_nel_tempo() {
    let mut glasses = Glasses::new();
    glasses.apri(DashboardView::Live);
    glasses.press();
    glasses.passano(400);
    assert!(glasses.foglio().ha("L’ascolto è spento"));
    update_feed(FIELD_MODE, b"LISTENING 2h");
    assert!(glasses.foglio().ha("Ti ascolto"));
    parlano();
    glasses.passano(32);
    assert!(glasses.app.stays_awake(), "mentre si parla resta accesa");
    let foglio = glasses.foglio();
    let ultima = foglio.trova("detto a 40").unwrap();
    assert!(ultima.luce == 255 && foglio.scritte.iter().filter(|s| s.testo.starts_with("detto")).all(|s| s.base <= ultima.base && (s.luce < 255 || s == ultima)));
    glasses.up();
    glasses.up();
    assert_eq!(glasses.app.rewound_s(), 30);
    glasses.passano(400);
    let foglio = glasses.foglio();
    foglio.giusto("indietro", Regole { segni_liberi: true, ..PAGINA });
    assert!(foglio.trova("30 s fa").is_some() && foglio.trova("detto a 10").is_some() && foglio.trova("detto a 15").is_none());
    // Più indietro di quello che c'è non si va, e un clic torna ad adesso.
    for _ in 0..9 {
        glasses.up();
    }
    assert_eq!(glasses.app.rewound_s(), 45);
    glasses.press();
    assert_eq!(glasses.app.rewound_s(), 0);
    // Lasciato lì, torna da solo.
    glasses.up();
    glasses.passano(20_100);
    assert_eq!(glasses.app.rewound_s(), 0);
    glasses.passano(30_000);
    assert!(!glasses.app.stays_awake(), "nessuno parla più");
    glasses.press();
    assert!(!glasses.app.in_diretta() && glasses.app.view() == View::Live);
}

#[test]
fn a_card_and_the_rest_of_it_get_one_banner_and_one_mark() {
    let mut glasses = Glasses::new();
    let live = |seq: u8, kind: &str, words: &str| update_for_banner(FIELD_LIVE, 0, 0, 0, format!("{seq}\x1f{kind}\x1f54000\x1f{words}").as_bytes());
    assert_eq!(live(0, "h", "what is the longest river here"), None);
    assert_eq!(update_for_banner(FIELD_MODE, 0, 0, 0, b"LISTENING 2h"), None);
    let banner = live(1, "c", "Claude: thinking...").unwrap();
    assert_eq!((banner.title, banner.words.as_str(), banner.ms), ("Scheda", "Claude: thinking...", 8_000));
    assert_eq!(live(1, "c", "Claude: thinking..."), None);
    let first = "Claude: The Columbia River is about 1,243 miles long. It starts in the Rocky Mountains of British";
    let rest = "Columbia, runs through Washington, and reaches the Pacific at Astoria, Oregon.";
    assert_eq!(live(2, "c", first).unwrap().words.as_str(), first);
    let banner = live(3, "+", rest).unwrap();
    let whole = format!("{first} {rest}");
    assert_eq!((banner.title, banner.words.as_str()), ("Scheda", whole.as_str()));
    assert!(banner.ms > 8_000 && banner.ms <= 16_000, "{}", banner.ms);
    glasses.apri(DashboardView::Live);
    glasses.press();
    glasses.passano(400);
    assert!(glasses.foglio().ha(&whole), "{:?}", glasses.foglio().testi());
    assert_eq!(live(4, "t", "Sam: send the deck").unwrap().title, "Da fare");
    assert_eq!(live(5, "r", "Dentist at 4").unwrap().title, "Promemoria");
}

// --- Quello che sa la bacheca -----------------------------------------------------------------------

#[test]
fn the_pause_is_counted_by_the_glasses_own_clock() {
    let _glasses = Glasses::new();
    let paused = |hour: u16, minute: u16| board().paused(hour * 60 + minute).map(|(left, _)| left);
    update_feed(FIELD_PAUSE, b"934");
    assert_eq!((paused(15, 4), paused(15, 5), paused(15, 33), paused(15, 34), paused(22, 0)), (Some(30), Some(29), Some(1), None, None));
    // A pause that ends after midnight.
    update_feed(FIELD_PAUSE, b"10");
    assert_eq!((paused(23, 50), paused(0, 5), paused(0, 10), paused(0, 11)), (Some(20), Some(5), None, None));
    for bad in ["soon", "1440", "-5", "12:30", ""] {
        update_feed(FIELD_PAUSE, b"10");
        update_feed(FIELD_PAUSE, bad.as_bytes());
        assert_eq!(paused(23, 50), None, "{bad}");
    }
    // The longest pause is twelve hours: an end further off than that is one already gone by.
    update_feed(FIELD_PAUSE, b"710");
    assert_eq!(paused(23, 50), Some(720));
    update_feed(FIELD_PAUSE, b"711");
    assert_eq!(paused(23, 50), None);
}

/// Seconds left of the soonest timer, and how many there are.
fn timer() -> Option<(u32, u8)> {
    board().timer(uptime_ms()).map(|(left, _, count)| (left, count as u8))
}

#[test]
fn timers_count_down_and_say_when_to_look_again() {
    let mut glasses = Glasses::new();
    assert_eq!((timer(), timer_wait_ms(true)), (None, u32::MAX));
    uptime(5_000);
    // Ten minutes, of which two seconds had gone by the phone's clock when it said so.
    update_feed(FIELD_TIMERS, b"54002\x1f54600 pasta");
    assert_eq!(timer(), Some((598, 1)));
    uptime(5_400);
    assert_eq!((timer(), timer_wait_ms(true), timer_wait_ms(false)), (Some((598, 1)), 600, 597_600));
    uptime(6_001);
    assert_eq!(timer(), Some((597, 1)));
    glasses.home();
    assert!(glasses.foglio().ha("pasta 10m"), "{:?}", glasses.foglio().testi());
    notified("Messaggi", "Sara", "Arrivo", 900);
    glasses.apri(DashboardView::Notifiche);
    assert!(glasses.foglio().trova("9:57").is_some(), "{:?}", glasses.foglio().testi());
    update_feed(FIELD_TIMERS, b"54003\x1f54600 pasta\x1f54063 tea\x1f58203 1h 10 min");
    assert_eq!(timer(), Some((60, 3)));
    for none in ["", "54003", "noon\x1f54600 pasta", "54003\x1f90000 pasta", "54003\x1fsoon pasta"] {
        update_feed(FIELD_TIMERS, b"54003\x1f54600 pasta");
        update_feed(FIELD_TIMERS, none.as_bytes());
        assert_eq!(timer(), None, "{none:?}");
    }
}

#[test]
fn a_timer_that_runs_out_is_told_of_once_and_not_started_again() {
    let _glasses = Glasses::new();
    uptime(1_000);
    update_feed(FIELD_TIMERS, b"86390\x1f5 10 min\x1f86395 tea");
    // Past midnight on the phone's clock: fifteen seconds, and five for the tea.
    assert_eq!((timer(), timer_rings()), (Some((5, 2)), None));
    uptime(5_999);
    assert_eq!((timer_rings(), timer_wait_ms(false)), (None, 20));
    uptime(6_000);
    assert_eq!(timer_rings().as_deref(), Some("tea"));
    assert_eq!((timer_rings(), timer()), (None, Some((10, 1))));
    // The phone, a moment behind, names the tea once more: it is not started again.
    update_feed(FIELD_TIMERS, b"86394\x1f5 10 min\x1f86395 tea");
    assert_eq!(timer(), Some((10, 1)));
    // Told again of one already counting, later than it really is, the earlier end stands.
    uptime(9_000);
    update_feed(FIELD_TIMERS, b"86397\x1f5 10 min");
    assert_eq!(timer_wait_ms(false), 7_000);
    uptime(16_000);
    assert_eq!(timer_rings().as_deref(), Some("10 min"));
    assert_eq!((timer(), timer_wait_ms(false)), (None, u32::MAX));
    // The phone's clock got there first and it names the timer no more: it still rings here. One
    // dropped with longer to go was cancelled, and does not.
    uptime(20_000);
    update_feed(FIELD_TIMERS, b"200\x1f210 rice\x1f260 bread");
    uptime(28_500);
    update_feed(FIELD_TIMERS, b"210");
    assert_eq!((timer(), timer_rings()), (Some((2, 1)), None));
    uptime(30_000);
    assert_eq!(timer_rings().as_deref(), Some("rice"));
    assert_eq!((timer_rings(), timer()), (None, None));
    // The clock the glasses count by may wrap round.
    uptime(u32::MAX - 500);
    update_feed(FIELD_TIMERS, b"100\x1f102 egg");
    assert_eq!(timer(), Some((2, 1)));
    uptime(1_499);
    assert_eq!(timer_rings().as_deref(), Some("egg"));
}

#[test]
fn a_route_puts_the_map_data_on_the_board_and_bad_data_is_dropped() {
    let _glasses = Glasses::new();
    assert_eq!(board().nav(), "");
    update_feed(FIELD_NAV, b"670 ft\x1fTurn left\x1f2.7 mi\x1f\x1fto Costco\x1fleft");
    update_feed(FIELD_NAV_POSE, b"8090007f");
    assert_eq!(board().pose(), Some(Pose { at: (0x80, 0x90), cos: 0, sin: 127 }));
    update_feed(FIELD_NAV_POSE, b"80zz007f");
    assert_eq!(board().pose(), None, "a pose that is not hex is no pose");
    update_feed(FIELD_NAV_ROUTE, b"80808090ff00zzzz1234");
    assert_eq!(board().route(), [(0x80, 0x80), (0x80, 0x90), (0xff, 0x00)], "stops at the first bad point");
    rows(FIELD_NAV_ROAD, 1, &["080809080", "3101020", "9"]);
    let roads = board().roads();
    assert_eq!(roads.len(), 3);
    assert_eq!((roads[0].kind, roads[0].points.as_slice()), (0, &[(0x80, 0x80), (0x90, 0x80)][..]));
    assert_eq!((roads[1].kind, roads[1].points.len()), (3, 1));
    assert_eq!((roads[2].kind, roads[2].points.len()), (3, 0), "an unknown size counts as the smallest");
    update(FIELD_NAV_ROAD, 0, 0, 2, b"");
    assert!(board().roads().is_empty());
}

#[test]
fn the_weather_icon_follows_the_words_and_the_time_of_day() {
    for (words, hour, sky) in [
        ("Clear", 12, Sky::Sun),
        ("Clear", 23, Sky::Moon),
        ("Mostly Clear", 5, Sky::PartCloud),
        ("Partly Cloudy", 12, Sky::PartCloud),
        ("Mostly Cloudy", 12, Sky::Cloud),
        ("Heavy Rain", 12, Sky::Rain),
        ("Rain in 12 min", 12, Sky::Rain),
        ("Thunderstorms", 12, Sky::Storm),
        ("Snow", 12, Sky::Snow),
        ("Foggy", 12, Sky::Fog),
        ("", 12, Sky::Sun),
    ] {
        assert_eq!(Sky::of(words, hour), sky, "{words} at {hour}");
    }
}

#[test]
fn opening_the_app_asks_the_phone_for_everything_once_it_is_connected() {
    let mut glasses = Glasses::new();
    glasses.sys.ble_connected = false;
    glasses.app.on_enter(&glasses.sys);
    assert_eq!(glasses.passano(100), []);
    glasses.sys.ble_connected = true;
    assert_eq!(glasses.passano(100), [action(Kind::Refresh, 0, 0, 0)]);
}

fn at(glasses: &mut Glasses, hour: u8, minute: u8) -> home::Home {
    glasses.sys.hour = hour;
    glasses.sys.minute = minute;
    home::home(board(), &glasses.sys)
}

#[test]
fn the_home_screen_counts_down_to_the_next_meeting_from_its_own_clock() {
    let mut glasses = Glasses::new();
    glasses.sys.battery_left_pct = 80;
    glasses.sys.battery_right_pct = 80;
    update_feed(FIELD_AGENDA, b"870 900 - Standup\n960 1020 935 Roadmap review\nnot an entry\n1100 1130 - Late one");
    update_feed(FIELD_MODE, b"REC 12m");

    let home = at(&mut glasses, 15, 4);
    assert_eq!((home.clock.as_str(), home.half), ("15:04", ""));
    assert_eq!((home.label, home.title.as_str()), ("DOPO", "Roadmap review"));
    assert_eq!(home.sub, "tra 56 min - parti entro le 15:35");
    assert!((home.progress.unwrap() - 4.0 / 60.0).abs() < 0.001);
    assert_eq!(home.corner, "REC 12m");
    // The working day runs 8 to 6: 3:04 is 424 of its 600 minutes, and the meetings are marked.
    assert!((home.day.unwrap() - 424.0 / 600.0).abs() < 0.001);
    assert_eq!(home.ticks.len(), 2);

    assert_eq!(at(&mut glasses, 15, 40).sub, "tra 20 min - parti ora");
    assert_eq!(at(&mut glasses, 14, 40).label, "ORA");
    let home = at(&mut glasses, 14, 52);
    assert_eq!((home.label, home.title.as_str(), home.sub.as_str()), ("ORA", "Standup", "finisce tra 8 min - poi Roadmap review"));
    assert!((home.progress.unwrap() - 22.0 / 30.0).abs() < 0.001);
    let home = at(&mut glasses, 17, 10);
    assert_eq!((home.title.as_str(), home.sub.as_str(), home.progress), ("Late one", "tra 1h 10m - alle 18:20", None));

    // After the last one, the phone's own line (which may be about tomorrow), then nothing.
    update_feed(FIELD_NEXT_EVENT, "Next: Dentist \u{b7} Wed 9:00 AM".as_bytes());
    let home = at(&mut glasses, 19, 0);
    assert_eq!((home.label, home.title.as_str(), home.sub.as_str(), home.day), ("DOPO", "Dentist", "Wed 9:00 AM", None));
    update_feed(FIELD_NEXT_EVENT, b"");
    assert_eq!(at(&mut glasses, 19, 0).title, "Nessun impegno");
    glasses.sys.ble_connected = false;
    assert_eq!(at(&mut glasses, 19, 0).title, "Non collegato");
}

#[test]
fn the_home_screen_leaves_out_what_is_as_usual() {
    let mut glasses = Glasses::new();
    glasses.sys.battery_left_pct = 80;
    glasses.sys.battery_right_pct = 15;
    update_feed(FIELD_MODE, b"REC 12m");
    update_feed(FIELD_WEATHER, "64\u{b0}F Clear \u{b7} H 68\u{b0} L 54\u{b0}".as_bytes());
    update_feed(FIELD_SUN, b"991");
    update_feed(FIELD_PLACE, "Z\u{fc}rich".as_bytes());
    let home = at(&mut glasses, 15, 4);
    assert_eq!(home.place, "Zürich");
    // A low battery takes the corner from what the phone is doing.
    assert_eq!((home.corner.as_str(), home.corner_bright), ("Batteria 15%", true));
    assert_eq!((home.degrees.as_str(), home.sky.as_str(), home.range.as_str()), ("64", "sereno", "H 68 L 54"));
    assert_eq!((home.rain.clone(), home.sunset.as_str()), (None, "Tramonto 16:31"));
    assert_eq!(at(&mut glasses, 17, 0).sunset, "");
    assert!(home.rows.is_empty() && home.foot.is_empty());

    // Rain: forecast at 2:50 for the hour after. By 3:04 two slots of it have gone by.
    update_feed(FIELD_WEATHER, "Rain in 20 min \u{b7} 58\u{b0}F".as_bytes());
    update_feed(FIELD_RAIN, b"890 000000257986");
    let home = at(&mut glasses, 15, 4);
    let rain = home.rain.unwrap();
    assert_eq!((home.degrees.as_str(), rain.words.as_str()), ("58", "Pioggia tra 20 min"));
    // The same line with the mark turned into a dash, as an older Lens sends it.
    update_feed(FIELD_WEATHER, "Rain in 20 min - 58\u{b0}F".as_bytes());
    assert_eq!(at(&mut glasses, 15, 4).degrees.as_str(), "58");
    assert_eq!(rain.bars, [0, 0, 0, 0, 2, 5, 7, 9, 8, 6, 0, 0]);
    assert_eq!(at(&mut glasses, 15, 31).rain.unwrap().words, "Pioggia per 20 min");
    assert_eq!(at(&mut glasses, 16, 0).rain, None);
}

// --- Claude -----------------------------------------------------------------------------------------

/// Claude sopra una pagina, col telefono che fa quello che gli si dice.
struct Chiamata {
    glasses: Glasses,
    claude: Assistente,
    ora_s: f32,
}

impl Chiamata {
    fn nuova() -> Self {
        let mut chiamata = Self { glasses: Glasses::new(), claude: Assistente::new(), ora_s: 0.0 };
        let mut cmds = ShellCmdQueue::new();
        chiamata.claude.chiama(&chiamata.glasses.sys, &mut cmds);
        assert_eq!(azioni(&cmds), [action(Kind::Listen, 0, 0, 0)]);
        chiamata
    }

    fn passano(&mut self, s: f32) -> Vec<DashboardAction> {
        let mut cmds = ShellCmdQueue::new();
        for _ in 0..(s * 60.0) as usize {
            self.glasses.sys.now_ms += 17;
            self.claude.tick(1.0 / 60.0, &self.glasses.sys, &mut cmds);
            self.ora_s += 1.0 / 60.0;
        }
        azioni(&cmds)
    }

    fn foglio(&mut self) -> Foglio {
        let claude = &self.claude;
        Foglio::di(|p| claude.render(p))
    }

    fn gesto(&mut self, input: AppInput) -> Vec<DashboardAction> {
        let mut cmds = ShellCmdQueue::new();
        self.claude.gesto(input, &mut cmds);
        azioni(&cmds)
    }
}

const CLAUDE: Regole = Regole { alta: 26.0, bassa: 12.0, contorni: 1, segni_liberi: true };

/// Quello che voleva: due clic, parlo, smetto, e risponde. Senza un clic in più, con le mie parole che compaiono.
#[test]
fn due_clic_parlo_e_risponde_senza_toccare_piu_niente() {
    let mut c = Chiamata::nuova();
    update_feed(FIELD_VOICE, b"listening");
    assert_eq!(c.passano(0.5), []);
    assert!(c.foglio().ha("Ciao, parla pure"));
    for detto in ["Qual è", "Qual è il numero", "Qual è il numero atomico dell'ossigeno?"] {
        update_feed(FIELD_DRAFT, detto.as_bytes());
        assert_eq!(c.passano(0.4), []);
        let foglio = c.foglio();
        foglio.giusto("mentre parla", CLAUDE);
        assert!(foglio.ha(detto), "le parole compaiono mentre si dicono: {:?}", foglio.testi());
    }
    // Smette: il telefono manda da solo.
    update_feed(FIELD_VOICE, b"");
    update_feed(FIELD_DRAFT, b"");
    update_feed(FIELD_STATUS, "Ci penso...".as_bytes());
    assert_eq!(c.passano(1.0), []);
    assert!(c.foglio().ha("Qual è il numero atomico dell'ossigeno?"), "la domanda resta");
    update_feed(FIELD_LAST_ANSWER, b"Otto.");
    update_feed(FIELD_STATUS, b"");
    assert_eq!(c.passano(1.0), []);
    let foglio = c.foglio();
    foglio.giusto("la risposta", CLAUDE);
    assert!(foglio.ha("Otto."));
    // E se ne va da sola.
    assert_eq!(c.passano(6.0), []);
    assert!(!c.claude.aperta() && c.claude.alta() == 0.0 && c.foglio().scritte.is_empty());
}

#[test]
fn se_il_telefono_lascia_la_domanda_li_la_si_manda_da_qui_una_volta_sola() {
    let mut c = Chiamata::nuova();
    update_feed(FIELD_VOICE, b"listening");
    c.passano(0.5);
    update_feed(FIELD_VOICE, b"");
    update_feed(FIELD_DRAFT, b"Che ore sono?");
    assert_eq!(c.passano(3.0), [action(Kind::SendDraft, 0, 0, 0)]);
}

/// La risposta di prima non torna mai, né chiedendo di nuovo né aspettando.
#[test]
fn la_risposta_di_prima_non_ricompare_mai() {
    let mut c = Chiamata::nuova();
    let mai = |c: &mut Chiamata, s: f32| {
        for _ in 0..(s * 10.0) as usize {
            assert_eq!(c.passano(0.1).iter().filter(|a| a.kind == Kind::SendDraft).count(), 0);
            assert!(!c.foglio().ha("Otto") && !c.foglio().ha("ossigeno"), "{:?}", c.foglio().testi());
        }
    };
    // Chiusa con una risposta già arrivata, il telefono la rimanda (si è ricollegato).
    update_feed(FIELD_LAST_QUESTION, "Il numero dell'ossigeno?".as_bytes());
    update_feed(FIELD_LAST_ANSWER, b"Otto.");
    c.claude.spegni();
    update_feed(FIELD_LAST_ANSWER, b"Otto.");
    mai(&mut c, 3.0);
    assert!(!c.claude.aperta());
    // Una bozza rimasta da prima non è l'inizio di quella nuova.
    update_feed(FIELD_DRAFT, "Il numero dell'ossigeno?".as_bytes());
    let mut cmds = ShellCmdQueue::new();
    c.claude.chiama(&c.glasses.sys, &mut cmds);
    update_feed(FIELD_VOICE, b"listening");
    mai(&mut c, 4.0);
    update_feed(FIELD_VOICE, b"");
    mai(&mut c, 10.0);
}

#[test]
fn chi_non_dice_niente_o_e_senza_telefono_lo_sa_e_il_riquadro_se_ne_va() {
    let mut c = Chiamata::nuova();
    update_feed(FIELD_VOICE, b"listening");
    c.passano(3.0);
    update_feed(FIELD_VOICE, b"");
    c.passano(1.5);
    assert!(c.foglio().ha("Non ho sentito niente."));
    c.passano(6.0);
    assert!(!c.claude.aperta());

    let mut cmds = ShellCmdQueue::new();
    c.claude.chiama(&c.glasses.sys, &mut cmds);
    c.passano(5.0);
    assert!(c.foglio().ha("Il telefono non risponde."));
    c.passano(6.0);
    c.glasses.sys.ble_connected = false;
    c.claude.chiama(&c.glasses.sys, &mut cmds);
    c.passano(0.6);
    assert!(c.foglio().ha("Telefono non collegato."));
}

#[test]
fn una_risposta_lunga_sta_nel_riquadro_e_si_scorre() {
    for strada in [false, true] {
        let mut c = Chiamata::nuova();
        if strada {
            update_feed(FIELD_NAV, "120 m\u{1f}Gira\u{1f}2 km\u{1f}\u{1f}Casa\u{1f}right".as_bytes());
            let mut cmds = ShellCmdQueue::new();
            c.claude.chiama(&c.glasses.sys, &mut cmds);
        }
        update_feed(FIELD_VOICE, b"listening");
        c.passano(0.5);
        update_feed(FIELD_DRAFT, &LUNGA.as_bytes()[..80]);
        c.passano(0.5);
        update_feed(FIELD_VOICE, b"");
        update_feed(FIELD_DRAFT, b"");
        update_feed(FIELD_STATUS, "Ci penso...".as_bytes());
        c.passano(0.7);
        update_feed(FIELD_LAST_ANSWER, format!("{LUNGA}. {LUNGA}. Fine.").as_bytes());
        update_feed(FIELD_STATUS, b"");
        for _ in 0..60 {
            c.passano(0.05);
            let foglio = c.foglio();
            foglio.giusto("scrive", CLAUDE);
            assert!(c.claude.alta() <= if strada { 110.0 } else { 170.0 }, "non è mai una pagina intera: {}", c.claude.alta());
        }
        for passi in [-1, -5, 1, 1, 1, 9, 9] {
            c.gesto(AppInput::CrownRotate(passi));
            for _ in 0..20 {
                c.passano(1.0 / 60.0);
                c.foglio().giusto("scorre", CLAUDE);
            }
        }
        c.passano(1.0);
        assert!(c.foglio().ha("Fine."));
        c.gesto(AppInput::CrownPress);
        c.passano(1.0);
        assert!(!c.claude.aperta());
    }
}

#[test]
fn girare_mentre_ascolta_butta_via_e_un_clic_chiude_la_frase() {
    let mut c = Chiamata::nuova();
    update_feed(FIELD_VOICE, b"listening");
    c.passano(0.5);
    assert_eq!(c.gesto(AppInput::CrownPress), [action(Kind::StopListening, 0, 0, 0)]);
    assert_eq!(c.gesto(AppInput::CrownRotate(1)), [action(Kind::DiscardDraft, 0, 0, 0)]);
    c.passano(1.0);
    assert!(!c.claude.aperta());
}

#[test]
fn una_strada_chiesta_a_voce_apre_il_navigatore() {
    let mut c = Chiamata::nuova();
    update_feed(FIELD_NAV, "120 m\u{1f}Gira\u{1f}2 km\u{1f}\u{1f}Casa\u{1f}right".as_bytes());
    let mut cmds = ShellCmdQueue::new();
    c.claude.tick(0.016, &c.glasses.sys, &mut cmds);
    assert!(cmds.iter().any(|cmd| matches!(cmd, ShellCmd::OpenApp { app: AppId::Nav, .. })));
}

// --- Quanto costa al chip ---------------------------------------------------------------------------

/// Draw the current view through the glasses' own command encoder and report how many of the
/// command buffer's words one eye takes, and whether it ran out.
fn encoded(glasses: &mut Glasses, font: &[u8]) -> (usize, bool) {
    use io_local_font::{GlyphAtlas, TtfFont};
    use io_local_gpu::cmdbuf::{CommandBuffer, StereoTrack, TessConfig};
    use io_local_gpu::{GPU_CMD_WORDS, GPU_GRAD_SLOTS, GPU_L8_STRIDE, GPU_VIEWPORT_H, GPU_VIEWPORT_W, Gpu25DRecorder, SurfaceDesc, TargetFormat};
    use io_local_gpu_backend::{Gc265Backend, GpuMaskTextures};
    let ttf = TtfFont::parse(font).unwrap();
    let mut cmd_buf = Box::new(CommandBuffer::<GPU_CMD_WORDS>::new());
    let mut ramps = [[0u8; 256]; GPU_GRAD_SLOTS];
    let mut atlas = Box::new(GlyphAtlas::<512, 512, 512>::new());
    let masks = Box::new(GpuMaskTextures::new_populated());
    let mut stereo = StereoTrack::new();
    stereo.reset(true);
    let tess = TessConfig::for_dimensions(GPU_VIEWPORT_W as u16, GPU_VIEWPORT_H as u16);
    let target = SurfaceDesc {
        bus_addr: 0x2110_0000,
        width: GPU_VIEWPORT_W as u16,
        height: GPU_VIEWPORT_H as u16,
        stride: GPU_L8_STRIDE as u32,
        format: TargetFormat::L8,
    };
    let addrs: [u32; GPU_GRAD_SLOTS] = core::array::from_fn(|i| 0x2113_0000 + (i as u32) * 0x100);
    let mut rec = Gpu25DRecorder::new(&mut cmd_buf, &mut ramps, addrs, target, tess).with_stereo_track(&mut stereo);
    rec.begin_frame(0.0, 0.0);
    let overflow = {
        // As on the glasses: small letters are copied from the sheet, not drawn from their outlines.
        let mut lettere = Box::new(io_local_gpu_backend::FoglioLettere::new());
        let mut backend = Gc265Backend::new(
            &mut rec,
            &mut atlas,
            0x2114_0000,
            masks.radial.source_desc(0x2118_0000),
            masks.edge_fade.source_desc(0x2118_1000),
        )
        .with_font(&ttf, font)
        .with_lettere(&mut lettere, 0x2119_0000);
        backend.clear(0);
        {
            let mut painter = StereoPainter::new(&mut backend);
            let mut hits = HitTable::<32>::new();
            glasses.app.render(&mut painter, &glasses.sys, &mut glasses.anim, &mut hits);
        }
        backend.had_overflow()
    };
    let _ = rec.finish_commands();
    (rec.cmd_buf().len_words(), overflow)
}

/// Ogni pagina piena, col disegnatore vero: sta nell'elenco dei comandi del chip, con posto per Claude sopra.
#[test]
fn every_view_at_its_fullest_fits_the_glasses_command_buffer() {
    let Some(font) = std::env::var_os("IO_LOCAL_TEST_FONT").and_then(|path| std::fs::read(path).ok()) else {
        eprintln!("skipped: set IO_LOCAL_TEST_FONT to a .ttf file");
        return;
    };
    let mut glasses = Glasses::new();
    piena();
    update_feed(FIELD_VOICE, b"translating");
    glasses.sys.battery_left_pct = 9;
    let mut misura = |glasses: &mut Glasses, nome: &str| {
        let (words, overflow) = encoded(glasses, &font);
        eprintln!("{nome}: {words} di {} parole", io_local_gpu::GPU_CMD_WORDS);
        assert!(!overflow && words < io_local_gpu::GPU_CMD_WORDS * 3 / 5, "{nome}: {words}");
    };
    for accanto in 0..3 {
        glasses.sys.accanto = accanto;
        glasses.home();
        misura(&mut glasses, &format!("Home, accanto {accanto}"));
    }
    for view in PAGINE {
        glasses.apri(view);
        misura(&mut glasses, &format!("{view:?}"));
        if view == DashboardView::Live {
            for at in [0, 1] {
                glasses.app.at = at;
                glasses.app.aperto = true;
                glasses.passano(400);
                misura(&mut glasses, &format!("{view:?} dentro {at}"));
            }
        }
    }
}
