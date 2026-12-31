//! Il tempo dato a quello che si muove, nell'ordine in cui lo dà `display_ui_task` di io-local-firmware.
//!
//! Ferma, la lente dorme anche mezzo secondo. Prima quel mezzo secondo veniva contato dopo lo scatto della corona che la
//! sveglia: il menu arrivava in fondo al primo fotogramma e i primi scatti sembravano senza animazione.

use io_local_app_sdk::{AppId, AppRegistry};
use io_local_desktop_sim::IoLocalAppSet;
use io_local_shell::{IoLocalShell, ShellInput};

const PASSO_S: f32 = 0.05;
const PASSO_FERMO_S: f32 = 0.30;

fn si_muove(shell: &IoLocalShell, apps: &IoLocalAppSet) -> bool {
    shell.has_active_animations() || apps.capabilities(shell.active_app()).continuous_render
}

fn passa(shell: &mut IoLocalShell, apps: &mut IoLocalAppSet, da_s: f32, massimo_s: f32) {
    let dt_s = da_s.clamp(0.0, massimo_s);
    if da_s > dt_s {
        shell.advance_clock(da_s - dt_s);
    }
    shell.tick(dt_s, apps);
}

/// `passa_il_tempo_fermo` del firmware.
fn passa_fermo(shell: &mut IoLocalShell, apps: &mut IoLocalAppSet, mut resta_s: f32) {
    if si_muove(shell, apps) {
        return;
    }
    for _ in 0..20 {
        if resta_s <= 0.0 || si_muove(shell, apps) {
            break;
        }
        let dt_s = resta_s.min(PASSO_FERMO_S);
        shell.tick(dt_s, apps);
        resta_s -= dt_s;
    }
    shell.advance_clock(resta_s);
}

/// Quanti fotogrammi diversi si vedono dopo uno scatto, con la lente ferma da mezzo secondo e il primo fotogramma che
/// impiega `lento_s`. `prima`: con l'ordine di una volta.
fn fotogrammi(shell: &mut IoLocalShell, apps: &mut IoLocalAppSet, lento_s: f32, prima: bool) -> u32 {
    let scatto = ShellInput::CrownRotate(1);
    if prima {
        shell.handle_input(scatto, apps);
        passa(shell, apps, 0.5, PASSO_FERMO_S);
    } else {
        assert!(!si_muove(shell, apps));
        passa_fermo(shell, apps, 0.5);
        shell.handle_input(scatto, apps);
        passa(shell, apps, 0.000_1, PASSO_S);
    }
    let (mut visti, mut ultimo) = (0, None);
    for n in 0..200 {
        let ora = shell.compute_state_hash(apps);
        if ultimo != Some(ora) {
            (visti, ultimo) = (visti + 1, Some(ora));
        } else if !si_muove(shell, apps) {
            break;
        }
        let dt = if n == 0 { lento_s } else { 0.012 };
        passa(shell, apps, dt, if prima { PASSO_FERMO_S } else { PASSO_S });
        shell.finish_frame(apps);
    }
    visti
}

fn menu() -> (IoLocalShell, IoLocalAppSet) {
    let mut apps = IoLocalAppSet::new();
    let mut shell = IoLocalShell::new_active(&mut apps);
    shell.set_home(AppId::Hub, &mut apps);
    for _ in 0..200 {
        passa(&mut shell, &mut apps, 0.016, PASSO_S);
        shell.finish_frame(&apps);
    }
    (shell, apps)
}

#[test]
fn ogni_scatto_del_menu_si_vede_muovere_anche_il_primo_e_anche_se_il_fotogramma_e_lento() {
    let (mut shell, mut apps) = menu();
    for scatto in 0..5 {
        for lento in [0.012, 0.25] {
            let visti = fotogrammi(&mut shell, &mut apps, lento, false);
            println!("scatto {scatto}, primo fotogramma {lento} s: {visti} fotogrammi");
            assert!(visti >= 10, "scatto {scatto}, {lento}: {visti}");
        }
    }
}

/// Un avviso fermo da leggere: la lente dorme fino a quando è ora di toglierlo. Prima di quel tempo ne contava 0,3 secondi
/// a volta, e l'avviso restava lì molte volte più del dovuto.
#[test]
fn un_avviso_resta_quanto_deve() {
    use io_local_protocol::notify::{NotificationToast, NotifyAppKind, NotifyMessage};
    let (mut shell, mut apps) = menu();
    shell.on_notify_message(NotifyMessage::Toast(NotificationToast {
        id: 7,
        app: NotifyAppKind::Calendar,
        ttl_ms: 4_000,
        sender: "Prova".try_into().unwrap(),
        preview: "Un avviso".try_into().unwrap(),
        icon_16x16: None,
    }));
    let mut passati = 0.0;
    while shell.toast().is_visible() && passati < 60.0 {
        let da_s = if si_muove(&shell, &apps) { 0.016 } else { (shell.recommended_sleep_ms() as f32 / 1_000.0).max(0.016) };
        passa_fermo(&mut shell, &mut apps, da_s);
        if si_muove(&shell, &apps) {
            passa(&mut shell, &mut apps, 0.016, PASSO_S);
        }
        shell.finish_frame(&apps);
        passati += da_s;
    }
    println!("avviso di 4 s: {passati} s");
    assert!((3.5..6.5).contains(&passati), "{passati}");
}

#[test]
fn l_orologio_non_resta_indietro() {
    let (mut shell, mut apps) = menu();
    let prima = shell.uptime_secs();
    for _ in 0..100 {
        let ferma = !si_muove(&shell, &apps);
        passa_fermo(&mut shell, &mut apps, 0.5);
        if !ferma {
            passa(&mut shell, &mut apps, 0.5, PASSO_S);
        }
        shell.handle_input(ShellInput::CrownRotate(1), &mut apps);
        passa(&mut shell, &mut apps, 0.0, PASSO_S);
        passa(&mut shell, &mut apps, 0.5, PASSO_S);
    }
    let passati = shell.uptime_secs() - prima;
    assert!((99..=101).contains(&passati), "{passati}");
}

#[test]
fn meglio_dell_ordine_di_una_volta() {
    let (mut shell, mut apps) = menu();
    let prima = fotogrammi(&mut shell, &mut apps, 0.25, true);
    let (mut shell, mut apps) = menu();
    let adesso = fotogrammi(&mut shell, &mut apps, 0.25, false);
    println!("prima {prima}, adesso {adesso}");
    assert!(adesso >= prima && adesso >= 10, "prima {prima}, adesso {adesso}");
}
