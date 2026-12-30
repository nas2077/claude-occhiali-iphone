//! Trials for folded glasses, switched from the phone (Lens, Maintenance) and off at every
//! start. Folded is where the glasses spend most of a day, and the rest they take there
//! (`rest.rs`) still draws about 6 mA.
//!
//! What stock does, read from 1.0.8.22 (`sm_monitor.c`, `state_machine.c`): folded, it goes
//! from RUNNING to SLEEP (knob, motion, voice and apps disabled); folded longer (its events
//! are "fold 15min" and "fold 12h") to DEEP_SLEEP, where it disables Bluetooth altogether;
//! and whenever nothing holds a wake lock its idle loop stops the processor's clock
//! (`hal_cmu_lpu_sleep`, file offset 0x399f2). Opening them is a hinge interrupt and a
//! change of state in firmware that never stopped running: a resume, not a start.
//!
//! The trials, each its own switch:
//!
//! 1. **Deeper folded rest** (`"dfr"`): while resting folded, the radio's controller may
//!    sleep between its events (stock's own command, as the "radio asleep" trial sends it),
//!    the processor runs at half pace, and the phone is asked to let thirty connection events
//!    in a row be skipped. Nothing is written that the two older trials do not write.
//! 2. **Deep sleep** (`"dsl"`: minutes folded, `"dsd"`: depth). Depth 1 puts the link away as
//!    stock does: the phone is told the link is ending and advertising stops, so the radio has
//!    nothing to wake for. Depth 2 also asks the chip for its deep sleep in the idle loop
//!    ([`idle`]): the wake-up masks are written as stock writes them and the processor waits
//!    with SLEEPDEEP set. Stock's own switching of the clock word, the PLLs and the
//!    oscillator is NOT done: those are shared with the flash both processors run from and
//!    with the radio's core, and have not been tried on a device.
//!
//! Nothing acts before [`READY_AFTER_MS`], nor until the boot switcher has been told to start
//! io-local again, nor on a charger, nor during an update. A word in the memory that survives a
//! restart says a trial is acting; a start that finds it there says so in the log and to the
//! phone, and the trials stay off (as at every start) until the phone switches one on again.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use io_local_hal::log_println;
use io_local_pac::{base, cmu, read32, write32};

use crate::{power_log, rest};

/// Nothing is tried before this long after the start.
pub const READY_AFTER_MS: u32 = 90_000;
/// How long the link has been away before the clock may stop (depth 2).
const LINK_SETTLE_MS: u32 = 5_000;
/// The gauges' smoothed current still holds what went before: readings this early in a rest
/// are left out of its average.
const SKIP_READINGS_MS: u32 = 120_000;
/// How long after a trial stopped acting its mark is kept (opening is part of the trial).
const MARK_KEPT_MS: u32 = 30_000;

/// The mark that survives a restart: `TRYING | stage` while a trial acts.
const MARK: u32 = io_local_pac::mem::BOOT_RECORD_ADDR + 0x1810;
const MARK_TRYING: u32 = 0x4450_5400; // "DPT" + stage

static DEEPER: AtomicBool = AtomicBool::new(false);
/// Minutes folded before deep sleep; 0 is off.
static DEEP_MIN: AtomicU32 = AtomicU32::new(0);
static DEPTH: AtomicU8 = AtomicU8::new(1);
/// The last start found a trial's mark: it was cut short.
static CUT: AtomicBool = AtomicBool::new(false);
/// A trial rests the glasses deeper now (stage 1 and up).
static ACTING: AtomicBool = AtomicBool::new(false);
/// The link is to be put away (stage 2 and up); it is away; and since when.
static AWAY_WANTED: AtomicBool = AtomicBool::new(false);
static AWAY: AtomicBool = AtomicBool::new(false);
static AWAY_SINCE_MS: AtomicU32 = AtomicU32::new(0);
/// The idle loop may ask for the chip's deep sleep (stage 3, link away and settled).
static CLOCK: AtomicBool = AtomicBool::new(false);
/// The watchdog's interrupt would not clear after a deep sleep: depth 2 is not used again.
static CLOCK_GAVE_UP: AtomicBool = AtomicBool::new(false);
/// What [`idle`] has seen: time the 6 MHz counter stood still (ms, and the microseconds not
/// yet a whole one), how many deep waits, and how many of them the watchdog ended.
static STOPPED_MS: AtomicU32 = AtomicU32::new(0);
static STOPPED_REST_US: AtomicU32 = AtomicU32::new(0);
static DEEP_WAITS: AtomicU32 = AtomicU32::new(0);
static WATCHDOG_WAKES: AtomicU32 = AtomicU32::new(0);
/// The last folded rest, kept so that every minute's line repeats it: the line said at the
/// opening is gone from the log within a minute.
static LAST_REST_S: AtomicU32 = AtomicU32::new(0);
static LAST_REST_TENTH_MA: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);
static LAST_REST_READINGS: AtomicU32 = AtomicU32::new(0);
static LAST_REST_STOPPED_S: AtomicU32 = AtomicU32::new(0);

/// Say the last folded rest again, if there was one since the start.
pub fn say_last_rest() {
    let rested_s = LAST_REST_S.load(Relaxed);
    if rested_s == 0 {
        return;
    }
    let readings = LAST_REST_READINGS.load(Relaxed);
    if readings == 0 {
        log_println!("[PWR] the last folded rest: {} s, too short for a reading of the batteries", rested_s);
    } else {
        log_println!(
            "[PWR] the last folded rest: {} s, batteries averaged {} mA together over {} readings; the 6 MHz counter stood still {} s",
            rested_s,
            power_log::Tenths(LAST_REST_TENTH_MA.load(Relaxed)),
            readings,
            LAST_REST_STOPPED_S.load(Relaxed)
        );
    }
}
/// The ship mode test: 0 none, 1 wanted, 2 refused (no charger), 3 asked of the batteries,
/// 4 over without the glasses going off (the bit taken back out).
static SHIP: AtomicU8 = AtomicU8::new(0);
/// Wakes the Bluetooth task when what is wanted of the link changes.
static LINK_NUDGE: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// The phone names the trials (each only if it was named).
pub fn phone(deeper: Option<bool>, deep_min: Option<u32>, depth: Option<u32>, ship_test: bool) {
    if let Some(on) = deeper
        && DEEPER.swap(on, Relaxed) != on
    {
        CUT.store(false, Relaxed);
        log_println!("[PWR] folded trial: the phone {} the deeper folded rest", if on { "allows" } else { "forbids" });
    }
    if let Some(depth) = depth {
        DEPTH.store(depth.clamp(1, 2) as u8, Relaxed);
    }
    if let Some(min) = deep_min {
        let min = min.min(24 * 60);
        if DEEP_MIN.swap(min, Relaxed) != min {
            CUT.store(false, Relaxed);
            if min == 0 {
                log_println!("[PWR] folded trial: the phone forbids deep sleep");
            } else {
                log_println!(
                    "[PWR] folded trial: the phone allows deep sleep after {} min folded, depth {} ({})",
                    min,
                    DEPTH.load(Relaxed),
                    if DEPTH.load(Relaxed) >= 2 { "link put away, the chip's deep sleep asked for" } else { "link put away" }
                );
            }
        }
    }
    if ship_test && SHIP.load(Relaxed) != 1 {
        SHIP.store(1, Relaxed);
        log_println!("[PWR] ship mode test: asked for by the phone");
    }
}

/// For the phone, beside `pace::flags`: 32 deeper rest allowed, 64 deep sleep allowed, 128 a
/// trial acts now, 256 the last start cut a trial short, 512 the chip's deep sleep given up;
/// the ship mode test: 1024 refused for want of a charger, 2048 asked of the batteries, 4096
/// over without the glasses going off.
pub fn flags() -> u32 {
    let ship = SHIP.load(Relaxed);
    (DEEPER.load(Relaxed) as u32) << 5
        | ((DEEP_MIN.load(Relaxed) != 0) as u32) << 6
        | (ACTING.load(Relaxed) as u32) << 7
        | (CUT.load(Relaxed) as u32) << 8
        | (CLOCK_GAVE_UP.load(Relaxed) as u32) << 9
        | ((ship == 2) as u32) << 10
        | ((ship == 3) as u32) << 11
        | ((ship == 4) as u32) << 12
}

/// Whether a trial rests the glasses deeper now: the radio's controller may then sleep, the
/// processor goes at half pace, and the phone is asked to let more events be skipped.
#[inline]
pub fn radio_may_sleep() -> bool {
    ACTING.load(Relaxed)
}

#[inline]
pub fn slow_wanted() -> bool {
    ACTING.load(Relaxed)
}

#[inline]
pub fn long_rest() -> bool {
    ACTING.load(Relaxed)
}

/// Whether the link is to be put away now (the Bluetooth task does it).
#[inline]
pub fn link_off_wanted() -> bool {
    AWAY_WANTED.load(Relaxed)
}

/// Whether the Bluetooth task has said the link is away.
#[inline]
pub fn link_is_off() -> bool {
    AWAY.load(Relaxed)
}

/// The Bluetooth task: how the link stands.
pub fn link_stands(away: bool) {
    if AWAY.swap(away, Relaxed) != away {
        AWAY_SINCE_MS.store(io_local_hal::time::now_ms() as u32, Relaxed);
        if !away {
            CLOCK.store(false, Relaxed);
        }
    }
}

/// The Bluetooth task is to look at how things stand.
pub fn nudge_link() {
    LINK_NUDGE.signal(());
}

/// Returns when what is wanted of the link has changed.
pub async fn link_nudged() {
    LINK_NUDGE.wait().await;
}

/// The battery task takes the request for a ship mode test, once.
pub fn take_ship_test() -> bool {
    SHIP.compare_exchange(1, 0, Relaxed, Relaxed).is_ok()
}

/// The battery task says how the test went (2 refused, 3 asked, 4 over; see [`flags`]).
pub fn ship_test_went(how: u8) {
    SHIP.store(how, Relaxed);
}

/// Whether the idle loop should use [`idle`] in place of its usual wait.
#[inline]
pub fn clock_may_stop() -> bool {
    CLOCK.load(Relaxed)
}

fn stage_word(stage: u8) -> &'static str {
    match stage {
        0 => "none",
        1 => "deeper rest (radio may sleep, half pace, more events skipped)",
        2 => "deep sleep, link put away",
        _ => "deep sleep, link put away, the chip's deep sleep asked for",
    }
}

/// What the sensors task keeps between its rounds.
pub struct Watch {
    stage: u8,
    /// Highest stage this rest reached.
    reached: u8,
    resting: bool,
    /// The batteries' current in this rest: readings added up, how many, and the last seen.
    sum_tenth_ma: i32,
    readings: u32,
    last_reading: u32,
    /// Where [`idle`]'s counts stood when the rest began.
    stopped_ms: u32,
    waits: u32,
    wakes: u32,
    /// When the mark may go, once no trial acts.
    unmark_at_ms: Option<u32>,
    said_given_up: bool,
}

impl Watch {
    /// At the start: a mark left by the run before says a trial was cut short.
    pub fn new() -> Self {
        // SAFETY: one word of the RAM that survives a restart, between the boot records and
        // the log, that nothing else uses (the audio store and the backup use the words below).
        let mark = unsafe { read32(MARK) };
        if mark & !0xFF == MARK_TRYING {
            unsafe { write32(MARK, 0) };
            CUT.store(true, Relaxed);
            log_println!(
                "[PWR] folded trial: the glasses restarted while a trial was acting ({}); the trials are off until the phone switches one on again",
                stage_word(mark as u8)
            );
        }
        Self {
            stage: 0,
            reached: 0,
            resting: false,
            sum_tenth_ma: 0,
            readings: 0,
            last_reading: power_log::battery_reading().0,
            stopped_ms: 0,
            waits: 0,
            wakes: 0,
            unmark_at_ms: None,
            said_given_up: false,
        }
    }

    /// Each round of the sensors task, after `rest::step`: `power` a charger is connected,
    /// `update` an update is being received.
    pub fn step(&mut self, now_ms: u32, power: bool, update: bool) {
        let folded_ms = rest::folded_for_ms(now_ms);
        self.rest_log(now_ms, folded_ms, power);
        if CLOCK_GAVE_UP.load(Relaxed) && !self.said_given_up {
            self.said_given_up = true;
            log_println!(
                "[PWR] folded trial: the watchdog's interrupt would not clear after a deep wait; its interrupt is off until the glasses restart (its reset stays) and the chip's deep sleep is not asked for again"
            );
        }

        let wanted = DEEPER.load(Relaxed) || DEEP_MIN.load(Relaxed) != 0;
        let ok = wanted
            && !power
            && !update
            && now_ms >= READY_AFTER_MS
            // A restart must find the boot switcher told to start io-local again.
            && io_local_boot::boot_latch_armed() != Some(false);
        let deep_ms = DEEP_MIN.load(Relaxed).saturating_mul(60_000);
        let stage = match folded_ms {
            Some(ms) if ok && deep_ms != 0 && ms >= deep_ms => {
                if DEPTH.load(Relaxed) >= 2 && !CLOCK_GAVE_UP.load(Relaxed) { 3 } else { 2 }
            }
            Some(_) if ok && DEEPER.load(Relaxed) => 1,
            _ => 0,
        };
        if stage != self.stage {
            if stage > self.stage {
                // The mark first, then the change.
                // SAFETY: as in `new`.
                unsafe { write32(MARK, MARK_TRYING | stage as u32) };
                self.unmark_at_ms = None;
            } else if stage == 0 {
                self.unmark_at_ms = Some(now_ms.wrapping_add(MARK_KEPT_MS));
            }
            log_println!("[PWR] folded trial: {} at {} s (was: {})", stage_word(stage), now_ms / 1000, stage_word(self.stage));
            self.stage = stage;
            self.reached = self.reached.max(stage);
            if stage < 3 {
                CLOCK.store(false, Relaxed);
            }
            ACTING.store(stage >= 1, Relaxed);
            AWAY_WANTED.store(stage >= 2, Relaxed);
            LINK_NUDGE.signal(());
        }
        if stage == 3
            && !CLOCK.load(Relaxed)
            && AWAY.load(Relaxed)
            && now_ms.wrapping_sub(AWAY_SINCE_MS.load(Relaxed)) >= LINK_SETTLE_MS
        {
            log_println!("[PWR] folded trial: the link is away; the idle loop asks for the chip's deep sleep from {} s", now_ms / 1000);
            CLOCK.store(true, Relaxed);
        }
        if let Some(at) = self.unmark_at_ms
            && now_ms.wrapping_sub(at) as i32 >= 0
        {
            self.unmark_at_ms = None;
            // SAFETY: as in `new`.
            unsafe { write32(MARK, 0) };
        }
    }

    /// One line for each folded rest, trial or not, so that rests can be set side by side.
    fn rest_log(&mut self, now_ms: u32, folded_ms: Option<u32>, power: bool) {
        match folded_ms {
            Some(ms) => {
                if !self.resting {
                    self.resting = true;
                    self.reached = 0;
                    (self.sum_tenth_ma, self.readings) = (0, 0);
                    self.stopped_ms = STOPPED_MS.load(Relaxed);
                    self.waits = DEEP_WAITS.load(Relaxed);
                    self.wakes = WATCHDOG_WAKES.load(Relaxed);
                }
                let (reading, tenth_ma) = power_log::battery_reading();
                if reading != self.last_reading {
                    self.last_reading = reading;
                    if ms >= SKIP_READINGS_MS && !power {
                        self.sum_tenth_ma += tenth_ma;
                        self.readings += 1;
                    }
                }
            }
            None if self.resting => {
                self.resting = false;
                let rested_s = now_ms.wrapping_sub(rest::last_rest_began_ms()) / 1000;
                let stopped_s = STOPPED_MS.load(Relaxed).wrapping_sub(self.stopped_ms) / 1000;
                LAST_REST_S.store(rested_s.max(1), Relaxed);
                LAST_REST_READINGS.store(self.readings as u32, Relaxed);
                LAST_REST_STOPPED_S.store(stopped_s, Relaxed);
                if self.readings != 0 {
                    LAST_REST_TENTH_MA.store(self.sum_tenth_ma / self.readings as i32, Relaxed);
                }
                if self.readings == 0 {
                    log_println!(
                        "[PWR] folded rest of {} s: too short for a reading of the batteries; deepest trial stage: {}",
                        rested_s,
                        stage_word(self.reached)
                    );
                } else {
                    log_println!(
                        "[PWR] folded rest of {} s: batteries averaged {} mA together over {} readings a minute apart (below zero is out of the battery; the first two minutes left out); deepest trial stage: {}; the 6 MHz counter stood still {} s in {} deep waits, {} ended by the watchdog",
                        rested_s,
                        power_log::Tenths(self.sum_tenth_ma / self.readings as i32),
                        self.readings,
                        stage_word(self.reached),
                        stopped_s,
                        DEEP_WAITS.load(Relaxed).wrapping_sub(self.waits),
                        WATCHDOG_WAKES.load(Relaxed).wrapping_sub(self.wakes)
                    );
                }
            }
            None => {}
        }
    }
}

/// The idle loop's wait, asked of the chip as its deep sleep. Returns the milliseconds the
/// 6 MHz counter stood still, which the caller counts as sleep (time itself is moved on here).
///
/// As stock does before its own (`hal_cmu_lpu_sleep`, file offsets 0x39af0 to 0x39b78): every
/// interrupt that is enabled is named in the chip's four wake-up masks, SLEEPDEEP is set, and
/// the processor waits. Stock then also switches the clock word, the PLLs and the oscillator
/// by hand; that is left out (see the top of this file), so what this saves is whatever the
/// chip does by itself when the processor says "deep".
///
/// Interrupts are held off from before the masks are written until everything is as it was:
/// what ends the wait is then looked at here before any handler runs. That matters for one
/// interrupt. io-local's timers stand still with the clock, so nothing feeds the watchdog, and
/// its first expiry (8 s) is what ends a long wait; its handler would treat that as a hang and
/// send the next start to stock. So the watchdog is fed on the way in and, if it has expired,
/// on the way out, and its interrupt is cleared before interrupts are let through again. If
/// the chip never comes back the watchdog's second expiry restarts the glasses (into io-local:
/// no fault ran), and the mark says what was being tried.
pub fn idle() -> u32 {
    const SCR: u32 = 0xE000_ED10;
    const SLEEPDEEP: u32 = 1 << 2;
    /// A newly pending interrupt ends `wfe` even with interrupts held off.
    const SEVONPEND: u32 = 1 << 4;
    const NVIC_ISER: u32 = 0xE000_E100;
    const NVIC_ICER: u32 = 0xE000_E180;
    const NVIC_ISPR: u32 = 0xE000_E200;
    const NVIC_ICPR: u32 = 0xE000_E280;
    /// The chip's wake-up masks, one bit an interrupt, in the order of the NVIC's words.
    const WAKE_MASKS: [u32; 4] = [0x084, 0x088, 0x1D4, 0x21C];
    /// The SP805's masked interrupt status.
    const WDT_MIS: u32 = base::WDT_SP805 + 0x14;
    const WATCHDOG_BIT: u32 = 1 << io_local_pac::irq::WATCHDOG;
    const SLOW_TICKS: u32 = base::AON_CMU + cmu::AON_SLOW_TICKS;

    cortex_m::interrupt::disable();
    io_local_boot::watchdog_feed();
    // SAFETY: the chip's own wake-up masks, which io-local does not otherwise use, written with
    // what the NVIC holds; the system control register's two sleep bits, put back below; and
    // reads of two counters. Interrupts are off throughout.
    let (fast, slow) = unsafe {
        for (word, mask) in WAKE_MASKS.iter().enumerate() {
            write32(base::CMU + mask, read32(NVIC_ISER + 4 * word as u32));
        }
        let before = (io_local_hal::time::fast_ticks_low(), read32(SLOW_TICKS));
        write32(SCR, SLEEPDEEP | SEVONPEND);
        cortex_m::asm::dsb();
        // A wake-up that came first is remembered by the processor and ends the wait at once.
        core::arch::asm!("wfe", options(nomem, nostack, preserves_flags));
        write32(SCR, 0);
        cortex_m::asm::dsb();
        (
            io_local_hal::time::fast_ticks_low().wrapping_sub(before.0),
            read32(SLOW_TICKS).wrapping_sub(before.1),
        )
    };
    DEEP_WAITS.fetch_add(1, Relaxed);

    // The watchdog's first expiry: feed it, and let its interrupt go before any handler may run.
    // SAFETY: reads of the NVIC and the watchdog, and the NVIC's clear-pending word.
    if unsafe { read32(NVIC_ISPR) } & WATCHDOG_BIT != 0 {
        WATCHDOG_WAKES.fetch_add(1, Relaxed);
        let mut cleared = false;
        for _ in 0..40 {
            io_local_boot::watchdog_feed();
            // The watchdog runs on a 16 kHz clock: its line takes a tick or two to drop.
            io_local_hal::time::delay_us(250);
            unsafe { write32(NVIC_ICPR, WATCHDOG_BIT) };
            io_local_hal::time::delay_us(250);
            if unsafe { read32(WDT_MIS) } & 1 == 0 && unsafe { read32(NVIC_ISPR) } & WATCHDOG_BIT == 0 {
                cleared = true;
                break;
            }
        }
        if !cleared {
            // Never let it through as it stands: its handler would send the next start to
            // stock. Without the interrupt a hang still ends in the watchdog's reset.
            unsafe { write32(NVIC_ICER, WATCHDOG_BIT) };
            CLOCK.store(false, Relaxed);
            CLOCK_GAVE_UP.store(true, Relaxed);
        }
    }

    // Time: the slow counter (16,384 a second) kept going; what the 6 MHz counter missed is
    // added to io-local's time. Anything over 20 s is not a sleep this could have taken.
    let slow_us = slow as u64 * 15_625 / 256;
    let fast_us = fast as u64 / 6;
    let mut stopped_ms = 0;
    if slow_us > fast_us + 3_000 && slow_us - fast_us <= 20_000_000 {
        let us = (slow_us - fast_us) as u32 + STOPPED_REST_US.load(Relaxed);
        stopped_ms = us / 1_000;
        STOPPED_REST_US.store(us % 1_000, Relaxed);
        STOPPED_MS.fetch_add(stopped_ms, Relaxed);
        io_local_hal::time::stopped(stopped_ms);
    }
    // SAFETY: interrupts were on when this was called (the executor's own loop).
    unsafe { cortex_m::interrupt::enable() };
    stopped_ms
}
