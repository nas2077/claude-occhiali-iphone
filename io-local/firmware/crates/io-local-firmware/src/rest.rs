//! Rest while nobody is wearing the glasses. There are two ways to know that.
//!
//! Folded for [`SETTLE_MS`], they are in a case, a pocket or on a table. The microphone is
//! closed, the motion sensor put to sleep, and the small clocks that look at things slowed.
//! Opening them takes all of it back at once.
//!
//! Open but lying completely still for ten minutes (`io_local_imu::stillness`: no head is
//! that still), they have been put down. The same rest, except that the accelerometer stays
//! on and is read twice a second, and the first reading that says they were moved ends it.
//!
//! Either way listening starts again by itself. These are the only things besides Pause that
//! stop listening.
//!
//! The sensors task says how the hinge stands ([`step`]) and the motion task how still they
//! lie ([`still`], [`moved`]); everything else asks [`resting`], or waits for the end of it
//! ([`motion_woken`], [`microphone_woken`], [`nudged`]).

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use io_local_hal::log_println;

/// How long folded before resting. Long enough that folding them to wipe the lenses, or to
/// carry them across a room, stops nothing.
pub const SETTLE_MS: u32 = 20_000;

static RESTING: AtomicBool = AtomicBool::new(false);
/// When they were folded, in ms since the start (never 0 while folded); 0 while open.
static FOLDED_AT_MS: AtomicU32 = AtomicU32::new(0);
/// When the rest began, in ms since the start.
static RESTING_SINCE_MS: AtomicU32 = AtomicU32::new(0);
static MOTION_WAKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static MICROPHONE_WAKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// Wakes the sensors task from its wait, which is long while resting.
static SENSORS_NUDGE: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// Set while the rest is for lying still and not for being folded.
static FOR_STILLNESS: AtomicBool = AtomicBool::new(false);

/// Whether the glasses are resting: folded or lying still, and for long enough.
#[inline]
pub fn resting() -> bool {
    RESTING.load(Relaxed)
}

/// Whether they rest because they lie still, open: the accelerometer is then kept on.
#[inline]
pub fn resting_still() -> bool {
    RESTING.load(Relaxed) && FOR_STILLNESS.load(Relaxed)
}

/// How long they have rested folded, in ms; `None` when they do not, or rest for stillness.
pub fn folded_for_ms(now_ms: u32) -> Option<u32> {
    (RESTING.load(Relaxed) && !FOR_STILLNESS.load(Relaxed)).then(|| now_ms.wrapping_sub(RESTING_SINCE_MS.load(Relaxed)))
}

/// When the last rest began, in ms since the start.
pub fn last_rest_began_ms() -> u32 {
    RESTING_SINCE_MS.load(Relaxed)
}

/// Why they rest, as a word for the phone.
pub fn word() -> &'static str {
    if FOR_STILLNESS.load(Relaxed) { "still" } else { "folded" }
}

fn begin(now_ms: u32) {
    RESTING_SINCE_MS.store(now_ms, Relaxed);
    MOTION_WAKE.reset();
    MICROPHONE_WAKE.reset();
    RESTING.store(true, Relaxed);
    SENSORS_NUDGE.signal(());
    // The radio's controller may sleep now, and must not once they are opened.
    crate::deep::nudge_link();
    crate::black_box::note(io_local_bt::black_box::What::Resting, 0);
}

fn end(now_ms: u32) -> u32 {
    MOTION_WAKE.signal(());
    MICROPHONE_WAKE.signal(());
    SENSORS_NUDGE.signal(());
    crate::deep::nudge_link();
    crate::black_box::note(io_local_bt::black_box::What::Awake, 0);
    now_ms.wrapping_sub(RESTING_SINCE_MS.load(Relaxed)) / 1000
}

/// The motion task: the glasses, open, have lain still for long enough. The rest begins.
pub fn still(now_ms: u32, still_s: u32) {
    if RESTING.load(Relaxed) {
        return;
    }
    FOR_STILLNESS.store(true, Relaxed);
    begin(now_ms);
    log_println!(
        "[PWR] resting: still for {} s, resting from {} s (microphone closed, accelerometer watching)",
        still_s,
        now_ms / 1000
    );
}

/// The motion task: resting for stillness, they were moved, by `mg`. Everything comes back.
pub fn moved(now_ms: u32, mg: u32) {
    if FOR_STILLNESS.load(Relaxed) && RESTING.swap(false, Relaxed) {
        FOR_STILLNESS.store(false, Relaxed);
        let rested_s = end(now_ms);
        log_println!("[PWR] awake: moved by {} mg at {} s, after resting {} s", mg, now_ms / 1000, rested_s);
    }
}

/// Wake the sensors task now rather than when its wait runs out (it shows the recording
/// light, which must not lag the microphone).
pub fn nudge() {
    SENSORS_NUDGE.signal(());
}

/// Returns when the sensors task has something to look at.
pub async fn nudged() {
    SENSORS_NUDGE.wait().await;
}

/// What [`step`] found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Change {
    None,
    /// The rest has just begun.
    Resting,
    /// They have just been opened after resting.
    Awake,
}

/// How the hinge stands now. Called by the sensors task each time it comes round and on
/// every hinge event, so opening is acted on at once and resting within a second or two of
/// [`SETTLE_MS`].
pub fn step(folded: bool, now_ms: u32) -> Change {
    if !folded {
        FOLDED_AT_MS.store(0, Relaxed);
        // Open and resting for stillness: that rest is the motion task's to end.
        if !FOR_STILLNESS.load(Relaxed) && RESTING.swap(false, Relaxed) {
            let rested_s = end(now_ms);
            log_println!("[PWR] awake: opened at {} s, after resting {} s", now_ms / 1000, rested_s);
            return Change::Awake;
        }
        return Change::None;
    }
    let since = FOLDED_AT_MS.load(Relaxed);
    if since == 0 {
        FOLDED_AT_MS.store(now_ms.max(1), Relaxed);
        if FOR_STILLNESS.swap(false, Relaxed) && RESTING.load(Relaxed) {
            // Folded while resting for stillness: it is the folded rest from here on, with
            // the motion sensor asleep, and opening them ends it.
            log_println!("[PWR] resting: folded at {} s while resting still (motion sensor asleep)", now_ms / 1000);
        }
    } else if !RESTING.load(Relaxed) && now_ms.wrapping_sub(since) >= SETTLE_MS {
        FOR_STILLNESS.store(false, Relaxed);
        begin(now_ms);
        log_println!(
            "[PWR] resting: folded at {} s, resting from {} s (microphone closed, motion sensor asleep)",
            since / 1000,
            now_ms / 1000
        );
        return Change::Resting;
    }
    Change::None
}

/// Returns when the rest ends (the motion task's wait while folded).
pub async fn motion_woken() {
    MOTION_WAKE.wait().await;
}

/// Returns when the rest ends: opened, or moved (the microphone task's wait).
pub async fn microphone_woken() {
    MICROPHONE_WAKE.wait().await;
}
