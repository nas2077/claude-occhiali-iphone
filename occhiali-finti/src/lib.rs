//! Gli occhiali in una pagina web. Dentro c'è lo stesso codice che gira sugli occhiali: menu, rotella, schermate e
//! animazioni. La pagina fa da telefono e da schermo: manda tasti e parole, e riceve 540 per 220 punti di luce.

use std::cell::UnsafeCell;
use std::path::PathBuf;
use std::sync::Arc;

use io_local_app_dashboard as cruscotto;
use io_local_app_sdk::{AppId, DashboardActionKind};
use io_local_font::TtfFont;
use io_local_protocol::reader::{BookMeta, BookTextChunk, Lettura, Modo, ReaderMessage};
use io_local_protocol::{AppPayload, ClockSync, NotificationToast, NotifyAppKind, NotifyMessage, SystemMessage};
use io_local_shell::{IoLocalShell, ShellInput, ShellOutbound};
use io_local_ui::StereoPainter;

#[path = "../../io-local/firmware/crates/io-local-desktop-sim/src/app_set.rs"]
mod app_set;
#[allow(dead_code)]
#[path = "../../io-local/firmware/crates/io-local-desktop-sim/src/soft_backend.rs"]
mod soft_backend;

use app_set::IoLocalAppSet;
use soft_backend::{LoadedFont, SoftBackend};

static FONT: &[u8] = include_bytes!("occhiali.ttf");

struct Occhiali {
    shell: IoLocalShell,
    apps: IoLocalAppSet,
    schermo: SoftBackend,
    parole: Vec<u8>,
    azioni: Vec<u32>,
    ms: f64,
    avvisi: u32,
    acceso: bool,
    /// Il testo del leggio, che gli occhiali chiedono a pezzi.
    libro: String,
}

struct Uno(UnsafeCell<Option<Occhiali>>);
// Una pagina web ha un filo solo.
unsafe impl Sync for Uno {}
static UNO: Uno = Uno(UnsafeCell::new(None));

fn occhiali() -> &'static mut Occhiali {
    unsafe { (*UNO.0.get()).get_or_insert_with(Occhiali::nuovi) }
}

impl Occhiali {
    fn nuovi() -> Self {
        let font = TtfFont::parse(FONT).ok().map(|ttf| LoadedFont { ttf, data: Arc::new(FONT.to_vec()), optical_center_em: 0.38, path: PathBuf::new() });
        let mut apps = IoLocalAppSet::new();
        let mut shell = IoLocalShell::new_active(&mut apps);
        shell.set_home(AppId::Dashboard, &mut apps);
        let sys = shell.system_mut();
        sys.ble_connected = true;
        sys.battery_left_pct = 82;
        sys.battery_right_pct = 80;
        sys.font_ready = font.is_some();
        Self { shell, apps, schermo: SoftBackend::with_loaded_font(font), parole: vec![0; 4096], azioni: Vec::new(), ms: 0.0, avvisi: 0, acceso: true, libro: String::new() }
    }

    fn testo(&self, da: usize, a: usize) -> &str {
        std::str::from_utf8(self.parole.get(da..a).unwrap_or(&[])).unwrap_or("")
    }
}

fn corto<const N: usize>(testo: &str) -> heapless::String<N> {
    let mut out = heapless::String::new();
    for c in testo.chars() {
        if out.push(c).is_err() {
            break;
        }
    }
    out
}

/// Dove la pagina scrive le parole prima di mandarle.
#[unsafe(no_mangle)]
pub extern "C" fn parole() -> *mut u8 {
    occhiali().parole.as_mut_ptr()
}

/// I punti dello schermo, un byte di luce per ciascuno.
#[unsafe(no_mangle)]
pub extern "C" fn punti() -> *const u8 {
    occhiali().schermo.pixels().as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn orologio(anno: u32, mese: u32, giorno: u32, settimana: u32, ora: u32, minuto: u32, secondo: u32) {
    let o = occhiali();
    let adesso = ClockSync { year: anno as u16, month: mese as u8, day: giorno as u8, weekday: settimana as u8, hour: ora as u8, minute: minuto as u8, second: secondo as u8 };
    o.shell.on_system_message(SystemMessage::ClockSync(adesso), &mut o.apps);
    cruscotto::clock(ora as u8, minuto as u8);
}

/// Un valore del telefono, `lungo` byte già scritti in `parole`.
#[unsafe(no_mangle)]
pub extern "C" fn campo(quale: u32, riga: u32, quante: u32, giro: u32, lungo: usize) {
    let o = occhiali();
    cruscotto::update(quale as u8, riga as u8, quante as u8, giro as u8, o.parole.get(..lungo).unwrap_or(&[]));
}

/// Una notifica: app, chi scrive e testo, uno dopo l'altro in `parole`.
#[unsafe(no_mangle)]
pub extern "C" fn notifica(app: usize, chi: usize, testo: usize) {
    let o = occhiali();
    o.avvisi += 1;
    cruscotto::notified_now(o.testo(0, app), o.testo(app, app + chi), o.testo(app + chi, app + chi + testo));
    let toast = NotificationToast {
        id: o.avvisi,
        app: NotifyAppKind::Generic,
        ttl_ms: 5000,
        sender: corto(o.testo(app, app + chi)),
        preview: corto(o.testo(app + chi, app + chi + testo)),
        icon_16x16: None,
    };
    o.shell.on_notify_message(NotifyMessage::Toast(toast));
}

/// Un testo da leggere a `passo` parole al minuto, grande `carattere`, che va avanti da solo (0), a mano (1) o con la voce (2):
/// titolo e testo, uno dopo l'altro in `parole`.
#[unsafe(no_mangle)]
pub extern "C" fn leggio(titolo: usize, testo: usize, passo: u32, carattere: u32, modo: u32) {
    let o = occhiali();
    o.avvisi += 1;
    o.libro = o.testo(titolo, titolo + testo).to_owned();
    let meta = BookMeta {
        book_id: o.avvisi,
        total_bytes: o.libro.len() as u32,
        cur_offset: 0,
        title: corto(o.testo(0, titolo)),
        chapter: Default::default(),
        lettura: Some(Lettura { parole_min: passo as u16, carattere: carattere as u8, modo: Modo::da(modo as u8) }),
    };
    o.shell.on_app_payload(&AppPayload::Reader(ReaderMessage::Meta(meta)), &mut o.apps);
}

/// La voce di chi legge è arrivata al byte `offset`.
#[unsafe(no_mangle)]
pub extern "C" fn voce(offset: u32) {
    let o = occhiali();
    o.shell.on_app_payload(&AppPayload::Reader(ReaderMessage::Segui { book_id: o.avvisi, offset }), &mut o.apps);
}

/// Il telefono è vicino o no.
#[unsafe(no_mangle)]
pub extern "C" fn collegato(si: u32) {
    occhiali().shell.system_mut().ble_connected = si != 0;
}

/// 0 gira di `quanto`, 1 clic, 2 doppio clic, 3 pressione lunga giù, 4 su, 5 sveglia.
#[unsafe(no_mangle)]
pub extern "C" fn tasto(quale: u32, quanto: i32) {
    let o = occhiali();
    let input = match quale {
        0 => ShellInput::CrownRotate(quanto as i16),
        1 => ShellInput::CrownShortPress,
        2 => ShellInput::CrownDoubleClick,
        3 => ShellInput::CrownLongPressStart,
        4 => ShellInput::CrownLongPressEnd,
        _ => ShellInput::WakeGesture,
    };
    o.shell.handle_input(input, &mut o.apps);
}

/// Passano `dt` secondi. 0: niente di nuovo; 1: lo schermo è cambiato; 2: si è appena spento.
#[unsafe(no_mangle)]
pub extern "C" fn passo(dt: f32) -> u32 {
    let o = occhiali();
    o.ms += f64::from(dt) * 1000.0;
    cruscotto::uptime(o.ms as u32);
    if let Some(cosa) = cruscotto::timer_rings() {
        o.avvisi += 1;
        let toast = NotificationToast { id: o.avvisi, app: NotifyAppKind::Generic, ttl_ms: 8000, sender: corto("Timer finito"), preview: corto(&cosa), icon_16x16: None };
        o.shell.on_notify_message(NotifyMessage::Toast(toast));
    }
    o.shell.tick(dt, &mut o.apps);
    for detto in o.shell.drain_outbound() {
        if let ShellOutbound::RequestReaderChunk { book_id, offset } = detto {
            let da = offset as usize;
            let mut a = (da + 330).min(o.libro.len());
            while !o.libro.is_char_boundary(a) {
                a -= 1;
            }
            let text = corto(o.libro.get(da..a).unwrap_or(""));
            o.shell.on_app_payload(&AppPayload::Reader(ReaderMessage::Chunk(BookTextChunk { book_id, offset, text })), &mut o.apps);
            continue;
        }
        if let ShellOutbound::SendDashboardAction(a) = detto {
            let quale = match a.kind {
                DashboardActionKind::Refresh => 1,
                DashboardActionKind::TodoDone => 2,
                DashboardActionKind::Listen => 3,
                DashboardActionKind::StopListening => 4,
                DashboardActionKind::SendDraft => 5,
                DashboardActionKind::DiscardDraft => 6,
                DashboardActionKind::Translate => 7,
                DashboardActionKind::Pause => 8,
                DashboardActionKind::Testo => 9,
                DashboardActionKind::Mappa => 10,
            };
            o.azioni.push(quale | u32::from(a.index) << 8 | u32::from(a.arg) << 16);
        }
    }
    let acceso = o.shell.should_power_display();
    let prima = std::mem::replace(&mut o.acceso, acceso);
    if !acceso {
        return if prima { 2 } else { 0 };
    }
    if !o.shell.needs_render(&o.apps) && prima {
        return 0;
    }
    {
        let mut painter = StereoPainter::new(&mut o.schermo);
        o.shell.render_eye(&mut painter, 0.0, &mut o.apps);
    }
    o.shell.finish_frame(&o.apps);
    1
}

/// Col doppio clic il pannello rapido (1) o Claude (0), come lo sceglie il telefono.
#[unsafe(no_mangle)]
pub extern "C" fn pannello(si: u32) {
    use io_local_protocol::system::{Azione, Gesti};
    let o = occhiali();
    let scelti = Gesti { doppio: Some(if si == 1 { Azione::Pannello } else { Azione::Solito }), ..Default::default() };
    o.shell.on_system_message(SystemMessage::Gesti(scelti), &mut o.apps);
}

/// Il disegno dei numeri, come lo sceglie il telefono: 0 Alti, 1 Pieni, 2 Tondi.
#[unsafe(no_mangle)]
pub extern "C" fn cifre(quali: u32) {
    let o = occhiali();
    let scelta = io_local_protocol::system::OwnSettings { cifre: Some(quali.min(2) as u8), ..Default::default() };
    o.shell.on_system_message(SystemMessage::OwnSettings(scelta), &mut o.apps);
}

/// La prossima cosa che gli occhiali chiedono al telefono, o 0.
#[unsafe(no_mangle)]
pub extern "C" fn azione() -> u32 {
    let o = occhiali();
    if o.azioni.is_empty() { 0 } else { o.azioni.remove(0) }
}

// Quello che sugli occhiali dà il processore: qui non serve fermare nessuno.
#[unsafe(no_mangle)]
extern "C" fn _critical_section_1_0_acquire() -> bool {
    false
}
#[unsafe(no_mangle)]
extern "C" fn _critical_section_1_0_release(_: bool) {}
#[unsafe(no_mangle)]
extern "C" fn __embassy_time_queue_item_from_waker(_: usize) -> usize {
    panic!("qui nessuno aspetta il tempo in questo modo")
}
