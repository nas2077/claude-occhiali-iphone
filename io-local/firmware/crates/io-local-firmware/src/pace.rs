//! The processor's clock at half pace while the display is off, when the phone has switched
//! that on (Lens, Maintenance). Off at every start of the glasses. The clock goes back to full
//! pace before the display is used, during an update, when the phone switches it off, and by
//! itself when the processor turns out to be too busy at half pace or the microphone runs over.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use io_local_hal::{clock, log_println};

use crate::{mic_clip, power_log};

static ALLOWED: AtomicBool = AtomicBool::new(false);
/// Set when half pace was given up for being too slow: the phone is told.
static GAVE_UP: AtomicBool = AtomicBool::new(false);
static FULL_UNTIL_MS: AtomicU32 = AtomicU32::new(0);
/// The phone has named a switch since the start: only then does the answer carry `"pw"`, so
/// that a phone that knows nothing of the switches is answered byte for byte as before.
static NAMED: AtomicBool = AtomicBool::new(false);
/// The time kept its pace the first time the clock was halved (0 not looked at yet, 1 it did,
/// 2 it did not: half pace is not used again until the glasses restart).
static TIME_CHECK: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// The phone named a switch (on or off).
pub fn named() {
    NAMED.store(true, Relaxed);
}

/// Whether the answer to the phone says how the switches stand.
pub fn told() -> bool {
    NAMED.load(Relaxed)
}

/// An update begins: full pace before the first piece is taken.
#[inline]
pub fn update_begins() {
    go(false, "an update");
}

/// Whether io-local's time still runs at its own pace now that the processor's clock is halved:
/// five milliseconds of the 6 MHz counter against the slow counter (16 kHz: about 80 ticks).
/// Everything in io-local is timed from the 6 MHz counter; if it followed the processor's clock
/// every wait would double, the watchdog's feeding included.
fn time_keeps_pace() -> bool {
    const SLOW_TICKS: *const u32 = (io_local_pac::base::AON_CMU + io_local_pac::cmu::AON_SLOW_TICKS) as *const u32;
    // SAFETY: a read of a counter, with no side effect.
    let slow = || unsafe { SLOW_TICKS.read_volatile() };
    let (fast0, slow0) = (io_local_hal::time::read_fast_ticks_6mhz(), slow());
    while io_local_hal::time::read_fast_ticks_6mhz().wrapping_sub(fast0) < 30_000 {
        core::hint::spin_loop();
    }
    let moved = slow().wrapping_sub(slow0);
    let kept = (60..=110).contains(&moved);
    log_println!("[PWR] clock: at half pace 5 ms of io-local's time is {} ticks of the slow counter (about 80 if time keeps its pace){}", moved, if kept { "" } else { ": it does NOT; full pace until the glasses restart" });
    kept
}
/// The radio's controller: whether the phone lets it sleep, and whether that was given up.
static RADIO_SLEEP: AtomicBool = AtomicBool::new(false);
static RADIO_GAVE_UP: AtomicBool = AtomicBool::new(false);

/// The phone says whether the radio's controller may sleep between its events while the glasses
/// rest folded. Switching it off and on again does not undo a failure: only a restart does.
pub fn allow_radio_sleep(on: bool) {
    if RADIO_SLEEP.swap(on, Relaxed) != on {
        crate::deep::nudge_link();
        log_println!("[PWR] radio: the phone {} the controller sleeping", if on { "allows" } else { "forbids" });
    }
}

/// Whether the controller should be allowed to sleep now. `quiet`: a phone is connected, or the
/// link has been put away; never while the glasses only advertise.
pub fn radio_sleep_wanted(quiet: bool) -> bool {
    // Also while a folded trial (deep.rs) rests the glasses; given up for both alike.
    let folded = crate::rest::folded_for_ms(io_local_hal::time::now_ms() as u32).is_some();
    io_local_bt::radio_watch::sleep_allowed(
        RADIO_SLEEP.load(Relaxed) || crate::deep::radio_may_sleep(),
        folded,
        quiet,
        RADIO_GAVE_UP.load(Relaxed),
    )
}

/// Something went wrong with the controller asleep between events: keep it awake from here,
/// until the glasses restart. `reason`: a lost link's, or 0.
/// Returns whether this is the first time.
pub fn radio_sleep_gave_up(why: &str, reason: u8) -> bool {
    let first = !RADIO_GAVE_UP.swap(true, Relaxed);
    if first {
        crate::black_box::note(io_local_bt::black_box::What::SleepGivenUp, reason);
        log_println!("[PWR] radio: {} with the controller allowed to sleep: kept awake until the glasses restart", why);
    }
    first
}

/// How long the display must have been off, how often the load is looked at, and how long
/// full pace is kept after half pace proved too slow.
const DISPLAY_OFF_MS: u32 = 5_000;
const LOOK_EVERY_MS: u32 = 4_000;
const BACK_OFF_MS: u32 = 600_000;

fn go(slow: bool, why: &str) {
    if clock::pace().0 == slow {
        return;
    }
    if slow && TIME_CHECK.load(Relaxed) == 2 {
        return;
    }
    let done = clock::set_slow(slow);
    if slow && done && TIME_CHECK.load(Relaxed) == 0 {
        let kept = time_keeps_pace();
        TIME_CHECK.store(if kept { 1 } else { 2 }, Relaxed);
        if !kept {
            clock::set_slow(false);
            GAVE_UP.store(true, Relaxed);
            return;
        }
    }
    log_println!(
        "[PWR] clock: {} MHz, {}{} (clock word {:#010X})",
        clock::core_hz() / 1_000_000,
        why,
        if done { "" } else { ": NOT changed, the clock word is not one this knows" },
        clock::word()
    );
    if slow && !done {
        // Said once: half pace is not tried again until the glasses restart.
        TIME_CHECK.store(2, Relaxed);
        GAVE_UP.store(true, Relaxed);
    }
}

/// The phone says whether half pace is allowed.
pub fn allow(on: bool) {
    if ALLOWED.swap(on, Relaxed) != on {
        GAVE_UP.store(false, Relaxed);
        FULL_UNTIL_MS.store(0, Relaxed);
        log_println!("[PWR] clock: the phone {} half pace with the display off", if on { "allows" } else { "forbids" });
        if !on {
            go(false, "switched off by the phone");
        }
    }
}

/// The display is about to be used: full pace from here, before anything is started.
#[inline]
pub fn display_wanted() {
    go(false, "the display is wanted");
}

/// For the phone: 1 half pace allowed, 2 at half pace now, 4 given up as too slow; 8 the
/// radio's controller allowed to sleep, 16 that given up; from 32 up, the folded trials
/// (`deep::flags`).
pub fn flags() -> u32 {
    ALLOWED.load(Relaxed) as u32
        | (clock::pace().0 as u32) << 1
        | (GAVE_UP.load(Relaxed) as u32) << 2
        | (RADIO_SLEEP.load(Relaxed) as u32) << 3
        | (RADIO_GAVE_UP.load(Relaxed) as u32) << 4
        | crate::deep::flags()
}

/// What the sensors task keeps between its rounds.
pub struct Watch {
    off_since_ms: Option<u32>,
    looked_ms: u32,
    asleep_ticks: u32,
    overruns: u32,
}

impl Watch {
    pub fn new() -> Self {
        Self { off_since_ms: None, looked_ms: 0, asleep_ticks: power_log::mark().0, overruns: 0 }
    }

    /// Each round of the sensors task: decide the pace.
    pub fn step(&mut self, now_ms: u32, display_on: bool, update: bool) {
        let slow = clock::pace().0;
        // Half pace is also taken while a folded trial (deep.rs) rests the glasses.
        if !(ALLOWED.load(Relaxed) || crate::deep::slow_wanted()) || display_on || update {
            self.off_since_ms = None;
            if slow {
                go(false, if update { "an update" } else { "the display is on" });
            }
            return;
        }
        let off_since = *self.off_since_ms.get_or_insert(now_ms);
        let window = now_ms.wrapping_sub(self.looked_ms);
        if window < LOOK_EVERY_MS {
            return;
        }
        // How much of the time since the last look the processor was awake, in thousandths
        // (the sleep is counted in ticks of the 6 MHz counter).
        let asleep = power_log::mark().0;
        let asleep_ms = asleep.wrapping_sub(self.asleep_ticks) / 6_000;
        let awake = 1000u32.saturating_sub(asleep_ms.saturating_mul(1000) / window);
        let overruns = mic_clip::stream_counts()[0];
        let ran_over = overruns != self.overruns;
        (self.looked_ms, self.asleep_ticks, self.overruns) = (now_ms, asleep, overruns);
        if window > 4 * LOOK_EVERY_MS {
            // The first look after a long gap says nothing about now.
            return;
        }
        if slow {
            if awake > 600 || ran_over {
                GAVE_UP.store(true, Relaxed);
                FULL_UNTIL_MS.store(now_ms.wrapping_add(BACK_OFF_MS), Relaxed);
                go(false, if ran_over { "the microphone ran over at half pace" } else { "too busy at half pace" });
            }
        } else if now_ms.wrapping_sub(off_since) >= DISPLAY_OFF_MS
            && awake < 250
            && !ran_over
            && FULL_UNTIL_MS.load(Relaxed).wrapping_sub(now_ms) as i32 <= 0
        {
            go(true, "the display is off and the processor mostly asleep");
        }
    }
}
