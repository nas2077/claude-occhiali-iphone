//! How the last run ended, for the next one to say (`[LAST]` lines of the log).
//! `io_local_bt::black_box` has the list and what may be in it; this is where it is kept:
//!
//! - in retained RAM, written at every event. It is still there after a warm restart: a fault,
//!   the watchdog, an update, a restart the glasses chose. The ten-second hold of the crown
//!   and an empty battery take it (the boot record beside it was gone after such a hold);
//! - on the storage chip, as one of the saved settings, seldom (`ChipPace`) and through the
//!   saved store alone, which refuses during an update and in the first 75 s. That is still
//!   there after anything, but may miss the last minute.
//!
//! There is no timer here: the watchdog's own beat comes by ([`beat`]).

use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use io_local_bt::black_box::{ChipPace, Event, Events, MOST, VALUE_BYTES, WORDS, What};
use io_local_hal::{log_println, time};
use io_local_pac::{mem, read32, write32};
use io_local_storage::saved_log::key;

/// The list, and after it four words: how long the run has lasted, the writes the chip has
/// left, and the restarts for the radio's sake and for the picture's. Nothing else uses them (`kept` has the list).
const LIST: u32 = mem::BOOT_RECORD_ADDR + 0x1900;
const LASTED: u32 = LIST + 4 * WORDS as u32;
const LEFT: u32 = LASTED + 4;
const RESTARTS: u32 = LASTED + 8;
/// E i riavvii per l'immagine senza che sia mai tornata bene.
const RESTARTS_PICTURE: u32 = LASTED + 12;
const _: () = assert!(RESTARTS_PICTURE + 4 <= mem::RAM_LOG_ADDR);
/// Above a small number in each of these; anything else there counts as nothing said.
const SMALL: u32 = 0x4C00_0000;

fn small(addr: u32) -> Option<u32> {
    // SAFETY: a word of retained RAM kept for this.
    let word = unsafe { read32(addr) };
    (word & 0xFF00_0000 == SMALL).then_some(word & 0x00FF_FFFF)
}

fn set_small(addr: u32, value: u32) {
    // SAFETY: as above.
    unsafe { write32(addr, SMALL | value.min(0x00FF_FFFF)) };
}

struct State {
    now: Events,
    before: Events,
    /// How long the run before lasted, in seconds, if it is known.
    lasted_s: Option<u32>,
    pace: ChipPace,
}

static STATE: Mutex<CriticalSectionRawMutex, RefCell<State>> =
    Mutex::new(RefCell::new(State { now: Events::new(), before: Events::new(), lasted_s: None, pace: ChipPace::new(MOST) }));
static SAID_TO_PHONE: AtomicBool = AtomicBool::new(false);

fn now_s() -> u32 {
    (time::now_ms() / 1_000) as u32
}

fn keep(events: &Events) {
    for (i, word) in events.to_words().iter().enumerate() {
        // SAFETY: retained RAM kept for this.
        unsafe { write32(LIST + 4 * i as u32, *word) };
    }
    cortex_m::asm::dsb();
}

/// Before any task runs: what the run before left in memory, and the first event of this one.
pub fn start() {
    let mut words = [0u32; WORDS];
    for (i, word) in words.iter_mut().enumerate() {
        // SAFETY: as above.
        *word = unsafe { read32(LIST + 4 * i as u32) };
    }
    let before = Events::from_words(&words);
    // The boot switcher's record of the run before is in the same memory.
    let why = io_local_boot::read_boot_records().1.map_or(0xFF, |record| record.reason.min(0xFE) as u8);
    STATE.lock(|state| {
        let mut state = state.borrow_mut();
        if let Some(before) = before {
            state.lasted_s = small(LASTED);
            state.pace = ChipPace::new(small(LEFT).map_or(MOST, |left| left.min(MOST as u32) as u8));
            state.now.carry(&before);
            state.before = before;
        } else {
            set_small(RESTARTS, 0);
            set_small(RESTARTS_PICTURE, 0);
        }
    });
    set_small(LASTED, 0);
    note(What::Started, why);
}

/// Something happened.
pub fn note(what: What, more: u8) {
    let event = Event::new(now_s(), what, more);
    STATE.lock(|state| {
        let mut state = state.borrow_mut();
        state.now.push(event);
        state.pace.noted(event);
        keep(&state.now);
    });
}

/// Something happened that the next start must know of whatever becomes of this one: on the
/// storage chip before this returns. For the few seconds before something that may hang.
pub fn note_at_once(what: What, more: u8) {
    note(what, more);
    let value = STATE.lock(|state| state.borrow().now.to_value());
    crate::saved::set_bytes(key::LAST_RUN, &value);
    crate::saved::flush("the extra memory");
}

/// Un guasto dell'immagine: in memoria sempre, e sul chip subito, finché le scritture contate lo permettono. È una pagina
/// sola, un paio di millesimi, e l'immagine in quel momento è già ferma.
pub fn note_picture(what: What, more: u8) {
    note(what, more);
    let now = now_s();
    let value = STATE.lock(|state| {
        let mut state = state.borrow_mut();
        (!crate::FAST_OTA_ACTIVE.load(Relaxed) && state.pace.subito(now)).then(|| {
            set_small(LEFT, state.pace.left() as u32);
            state.now.to_value()
        })
    });
    if let Some(value) = value {
        crate::saved::set_bytes(key::LAST_RUN, &value);
        crate::saved::flush("an image error");
    }
}

fn say() {
    let (before, lasted_s) = STATE.lock(|state| {
        let state = state.borrow();
        (state.before, state.lasted_s)
    });
    if before.is_empty() {
        log_println!("[LAST] nothing is known of the run before");
        return;
    }
    match lasted_s {
        Some(s) => log_println!("[LAST] the run before lasted {} s and ended without losing its memory; its last events:", s),
        None => log_println!("[LAST] the run before ended with its memory lost (a full reset, or no power); the last it saved:"),
    }
    before.say(|line| log_println!("{}", line));
}

/// Once the saved settings can be read: what the storage chip has, if memory had nothing; and
/// the lines.
pub fn tell() {
    if STATE.lock(|state| state.borrow().before.is_empty()) {
        let mut value = [0u8; VALUE_BYTES];
        if crate::saved::get_bytes(key::LAST_RUN, &mut value) == Some(VALUE_BYTES)
            && let Some(before) = Events::from_value(&value)
        {
            STATE.lock(|state| {
                let mut state = state.borrow_mut();
                state.now.carry(&before);
                state.before = before;
                keep(&state.now);
            });
        }
    }
    say();
}

/// The first phone since the start: the lines again, for it to find near the end of the log.
pub fn phone_came() {
    if !SAID_TO_PHONE.swap(true, Relaxed) {
        say();
    }
}

/// Each beat of the watchdog's task (twice a second, whatever else goes on).
pub fn beat(updating: bool) {
    let now = now_s();
    set_small(LASTED, now);
    if updating {
        return;
    }
    let value = STATE.lock(|state| {
        let mut state = state.borrow_mut();
        state.pace.due(now).then(|| {
            set_small(LEFT, state.pace.left() as u32);
            state.now.to_value()
        })
    });
    if let Some(value) = value {
        crate::saved::set_bytes(key::LAST_RUN, &value);
    }
}

/// Restarts for the radio's sake with no good link since. A crown hold or an empty battery
/// begins the count again: someone was there.
pub fn radio_restarts() -> u8 {
    small(RESTARTS).unwrap_or(0).min(0xFF) as u8
}

pub fn set_radio_restarts(count: u8) {
    if radio_restarts() != count {
        set_small(RESTARTS, count as u32);
        cortex_m::asm::dsb();
    }
}

/// Riavvii per l'immagine, senza che sia più tornata bene. Come quelli per la radio.
pub fn picture_restarts() -> u8 {
    small(RESTARTS_PICTURE).unwrap_or(0).min(0xFF) as u8
}

pub fn set_picture_restarts(count: u8) {
    if picture_restarts() != count {
        set_small(RESTARTS_PICTURE, count as u32);
        cortex_m::asm::dsb();
    }
}
