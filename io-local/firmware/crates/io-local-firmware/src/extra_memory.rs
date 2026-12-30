//! The extra memory (PSRAM, 64 MiB in the map): the setting "Extra memory", which keeps its
//! clock on once it has been checked, and the trial, a step at a time, each asked for by hand
//! from Lens's Maintenance (diagnostics kind 38). What may be touched, when, and what a result means
//! are in `io_local_hal::psram_keep` (the setting) and `psram_trial` (the checks and the steps); this
//! is the glasses' side: the real registers and memory, the conditions, and the log (`[XMEM]` lines).
//!
//! Nothing uses the memory yet. What will has to ask [`available`].
//!
//! On 27 December 2026 an earlier trial hung the glasses, and only the crown held for ten seconds
//! brought them back. The likely reason: the memory's clock comes from PLL1, which io-local
//! switches off whenever neither the display nor the GPU draws, and a read of the memory then never
//! ends. So its clock is held first (step 2), and looked at right before every touch.

use core::cell::Cell;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

use critical_section::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_futures::select::{Either3, select3};
use embassy_time::{Duration, Timer};
use io_local_bt::black_box::What;
use io_local_protocol::system::{OwnSettings, SystemMessage};
use io_local_hal::psram_keep::{self, Act, Around, Keep};
use io_local_hal::psram_trial::{
    self, Bad, CHECK_NOW, CMU, Changed, Conditions, FIRST_TOUCH, Found, FullTest, Memory, OffWait, Outcome, PLL1_ON, Retention, Step, Trial, Values,
    Why, Wrong,
};
use io_local_hal::{log_println, silicon, time};
use io_local_storage::saved_log::key;

const _: () = assert!(psram_trial::QUIET_MS >= crate::mic_capture::CHANGE_AFTER_MS);

/// How long the display is given to draw the banner, and then to come to rest.
const DRAWS_WITHIN_MS: u64 = 6_000;
const RESTS_WITHIN_MS: u64 = 30_000;
/// After the step's name has left for the phone and the storage chip, before the memory.
const BEFORE_TOUCH_MS: u64 = 1_000;
/// One piece of step 4, and the pause after it for everything else.
const PIECE_US: u64 = 2_000;
const PAUSE_MS: u64 = 4;
/// Step 5: words written or read in one piece.
const RETAIN_PIECE: u32 = 2_048;
/// How long the controller may take to come to rest before the clock is kept after all.
const AT_REST_WITHIN_US: u64 = 1_000;

static TRIAL: Mutex<Cell<Trial>> = Mutex::new(Cell::new(Trial::new()));
static FOUND: Mutex<Cell<Found>> =
    Mutex::new(Cell::new(Found { pct: 0, kib: 0, wrote: 0, read: 0, bad: None, changed: Changed { words: 0, bits: 0 }, off_s: 0, want_s: 0 }));
static ASKED: Signal<CriticalSectionRawMutex, Step> = Signal::new();
static KEEP: Mutex<Cell<Keep>> = Mutex::new(Cell::new(Keep::new()));
/// Step 5's pattern: how long it is to lie, and has lain; and that it is to be read back.
static PATTERN: Mutex<Cell<OffWait>> = Mutex::new(Cell::new(OffWait::new(0)));
static DUE: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static CHECK: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// Whether PLL1 is held for the memory, by the setting or by the trial: one hold for both.
static HOLDING: AtomicBool = AtomicBool::new(false);

fn with<R>(change: impl FnOnce(&mut Trial) -> R) -> R {
    critical_section::with(|cs| {
        let cell = TRIAL.borrow(cs);
        let mut trial = cell.get();
        let result = change(&mut trial);
        cell.set(trial);
        result
    })
}

fn keep<R>(change: impl FnOnce(&mut Keep) -> R) -> R {
    critical_section::with(|cs| {
        let cell = KEEP.borrow(cs);
        let mut keep = cell.get();
        let result = change(&mut keep);
        cell.set(keep);
        result
    })
}

/// When the setting has the clock on: `false`, all the time while the glasses are open; `true`, only
/// around each access and for [`LINGER_MS`] after it. This one line decides, for [`touch`] is the
/// only way to the memory. It stays `false` until step 5 has shown that the contents last.
const AROUND_ACCESS: bool = false;
const LINGER_MS: u64 = 5;
/// With [`AROUND_ACCESS`]: an access goes on, or ended less than [`LINGER_MS`] ago.
static ACCESSED: AtomicBool = AtomicBool::new(false);
static LET_GO: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// The controller does not come to rest, and the clock was kept for it; logged once.
static KEPT_BUSY: AtomicBool = AtomicBool::new(false);

/// Hold the clock, or let it go, as the setting and the trial now want it. Let go only once the
/// controller is seen at rest; otherwise the next look tries again.
fn settle_hold() {
    let setting = keep(|keep| keep.held()) && (!AROUND_ACCESS || ACCESSED.load(Relaxed));
    let want = setting || with(|trial| trial.holds());
    if want == HOLDING.load(Relaxed) {
        return;
    }
    if want {
        silicon::hold_memory_clock();
    } else if at_rest() {
        silicon::release_memory_clock();
        KEPT_BUSY.store(false, Relaxed);
    } else {
        if !KEPT_BUSY.swap(true, Relaxed) {
            look_at("not at rest, so the clock is kept");
        }
        return;
    }
    HOLDING.store(want, Relaxed);
}

/// Whether the controller has written all it was given and the memory refreshes itself: it does so
/// 10 us after the last access.
fn at_rest() -> bool {
    cortex_m::asm::dsb();
    let since = time::now_us();
    loop {
        if Values::read(io_local_boot::probe_read32).quiet() {
            return true;
        }
        if time::now_us() - since > AT_REST_WITHIN_US {
            return false;
        }
        time::delay_us(10);
    }
}

/// The only way to the memory: `work` gets it with the clock held and seen on at this moment, and
/// cannot await with it. With the clock off a read never ends, so then nothing is touched.
fn touch<R>(work: impl FnOnce(&mut Access) -> R) -> Result<R, Why> {
    if AROUND_ACCESS {
        ACCESSED.store(true, Relaxed);
        settle_hold();
    }
    let result = if !HOLDING.load(Relaxed) {
        Err(Why::NotHeld)
    } else if pll() & PLL1_ON != PLL1_ON {
        Err(Why::PllOff)
    } else {
        let result = work(&mut Access(()));
        cortex_m::asm::dsb();
        Ok(result)
    };
    if AROUND_ACCESS {
        LET_GO.signal(());
    }
    if matches!(result, Err(Why::PllOff)) && keep(|keep| keep.held()) {
        unavailable(Why::PllOff);
    }
    result
}

fn found(change: impl FnOnce(&mut Found)) {
    critical_section::with(|cs| {
        let cell = FOUND.borrow(cs);
        let mut found = cell.get();
        change(&mut found);
        cell.set(found);
    });
}

fn conditions() -> Conditions {
    // The word in the flash chip itself, not that it was written.
    Conditions { latch: io_local_boot::boot_latch_armed(), ..standing() }
}

/// The same without the latch, which has to be read from the flash chip.
fn standing() -> Conditions {
    Conditions {
        since_start_ms: time::now_ms().min(io_local_boot::guard::trial_elapsed_ms()),
        latch: None,
        updating: crate::FAST_OTA_ACTIVE.load(Relaxed),
        folded: !crate::events::TEMPLE_OPEN_ATOMIC.load(Relaxed) || crate::rest::resting(),
        battery_pct: crate::events::snapshot_diag().min_battery_pct(),
        warm: crate::battery_care::warm(),
        kept: keep(|keep| keep.ready()),
    }
}

/// At the start, with the saved settings: whether the setting is on.
pub fn load() -> bool {
    let saved = saved_setting();
    let cut = keep(|keep| keep.start(saved));
    if cut {
        crate::saved::set_u8(key::EXTRA_MEMORY, psram_keep::CUT);
        tell_cut();
    }
    keep(|keep| keep.on())
}

fn saved_setting() -> Option<u8> {
    let mut value = [0u8; 1];
    (crate::saved::get_bytes(key::EXTRA_MEMORY, &mut value) == Some(1)).then_some(value[0])
}

fn tell_cut() {
    log_println!("[XMEM] the last check of the memory never ended: it is not tried again, and the setting is off");
    crate::battery_care::tell("Extra memory is off", "Its last check did not finish");
}

/// The setting was changed, on the glasses or from the phone.
pub fn switched(on: bool) {
    let value = keep(|keep| keep.switched(on));
    crate::saved::set_u8(key::EXTRA_MEMORY, value);
    look();
}

/// How it stands, for the settings list and the phone ([`Keep::note`]).
pub fn note() -> u8 {
    match keep(|keep| keep.note()) {
        // Step 5's pattern lies in it.
        2 if with(|trial| trial.parted()) => 4,
        note => note,
    }
}

/// The extra memory, while it may be used: its size in bytes. `Some` only when it was checked since
/// the start, its clock is held and seen on, and no step of the trial is under way (steps 4
/// and 5 write over it). It is reached through [`with_memory`] alone. For whoever uses it:
///
/// - It is not there while the glasses are folded or rest, during an update, with a low battery
///   or at a bad temperature: have something to fall back on.
/// - What was written is not to be counted on after such a time, nor after a restart, until step 5
///   of the trial has shown that it lasts without the clock.
/// - It is not cached, and the first 2 MiB are BOOT2's at every start.
#[allow(dead_code)]
pub fn available() -> Option<u32> {
    let ready = keep(|keep| keep.ready())
        && with(|trial| trial.going().is_none())
        && (AROUND_ACCESS || (HOLDING.load(Relaxed) && pll() & PLL1_ON == PLL1_ON));
    ready.then_some(psram_trial::ROOM)
}

/// Do `work` with the memory if it is [`available`]; `None`, and nothing done, if not.
#[allow(dead_code)]
pub fn with_memory<R>(work: impl FnOnce(&mut Access) -> R) -> Option<R> {
    available()?;
    touch(work).ok()
}

fn unavailable(why: Why) {
    keep(|keep| keep.fail(why));
    settle_hold();
    log_println!("[XMEM] the extra memory is not available until the next start: {}", why.word());
    crate::events::post_os_event(crate::events::OsEvent::TimerTick);
}

/// Each round of the sensors task, after `rest::step`, and when something it depends on has
/// changed: takes the clock for the setting, or lets it go. Awaits nothing.
pub fn look() {
    watch_pattern();
    let around = Around { now: standing(), stop: crate::battery_care::microphone_off() };
    let trial = with(|trial| *trial);
    match keep(|keep| keep.look(&around, &trial)) {
        // Should the controller not have been at rest the last time.
        Act::Nothing => settle_hold(),
        Act::Check => CHECK.signal(()),
        Act::Drop => {
            settle_hold();
            log_println!("[XMEM] the setting lets the clock go; CMU E4={:08X}", pll());
        }
        Act::Take => {
            // It was checked in this start; that it is still set up the same is looked at each time.
            match psram_keep::as_tested(&Values::read(io_local_boot::probe_read32)).and_then(|()| take()) {
                Ok(()) => log_println!("[XMEM] the setting holds the clock again; CMU E4={:08X}", pll()),
                Err(why) => unavailable(why),
            }
        }
    }
}

/// Hold the clock for the setting, and see it on.
fn take() -> Result<(), Why> {
    keep(|keep| keep.take());
    settle_hold();
    if AROUND_ACCESS || pll() & PLL1_ON == PLL1_ON { Ok(()) } else { Err(Why::PllOff) }
}

/// The check that comes once in a start, before the memory counts as there.
async fn check() {
    // The chip may not have been readable when the settings were loaded: a value that is not
    // "on" is then seen only now. (A change since then would have been noted as "on".)
    let saved = saved_setting();
    if matches!(saved, Some(psram_keep::OFF | psram_keep::TRYING | psram_keep::CUT)) {
        keep(|keep| keep.cut_short());
        if saved == Some(psram_keep::OFF) {
            keep(|keep| keep.start(saved));
        } else {
            tell_cut();
        }
        // Through the shell, which has the switch; `switched` then saves it.
        let off = OwnSettings { extra_memory: Some(false), ..OwnSettings::default() };
        crate::events::post_os_event(crate::events::OsEvent::SystemMsg(SystemMessage::OwnSettings(off)));
        return;
    }
    match may_check() {
        Ok(()) => {}
        Err(Why::Latch) => return unavailable(Why::Latch),
        Err(_) => return,
    }
    if let Err(why) = psram_keep::as_tested(&look_at("by itself")).and_then(|()| take()) {
        return unavailable(why);
    }
    // Before the first touch, and on the chip itself: a read that never ends must not come
    // again at every start.
    if !crate::saved::save_now(key::EXTRA_MEMORY, &[psram_keep::TRYING]) {
        crate::saved::set_u8(key::EXTRA_MEMORY, keep(|keep| keep.to_save()));
        return unavailable(Why::NoMark);
    }
    let step = (Step::SixWords as u8) << 4;
    crate::black_box::note_at_once(What::Memory, step | 1);
    Timer::after(Duration::from_millis(BEFORE_TOUCH_MS)).await;
    let result = six_words_by_itself();
    // Unless the wearer switched it meanwhile, which has written over the marker.
    end_touch();
    crate::black_box::note_at_once(What::Memory, step | match result { Ok(true) => 2, Ok(false) => 4, Err(_) => 3 });
    match result {
        Ok(true) => {
            keep(|keep| keep.passed());
            log_println!("[XMEM] the extra memory is checked and its clock held: 64 MB ready");
            crate::events::post_os_event(crate::events::OsEvent::TimerTick);
        }
        Ok(false) => {
            if !keep(|keep| keep.put_off()) {
                return unavailable(Why::Busy);
            }
            settle_hold();
            log_println!("[XMEM] the check is put off: the glasses were folded, switched or updated meanwhile");
        }
        Err(why) => unavailable(why),
    }
}

fn may_check() -> Result<(), Why> {
    let now = conditions();
    keep(|keep| keep.may_check(&now))
}

/// Everything looked at once more, then the six words. Nothing awaits in here. `false`: not
/// touched, for something that passes.
fn six_words_by_itself() -> Result<bool, Why> {
    match may_check() {
        Ok(()) => {}
        Err(Why::Latch) => return Err(Why::Latch),
        Err(_) => return Ok(false),
    }
    // Let go meanwhile, or the marker written over by the switch.
    if !keep(|keep| keep.held()) || saved_setting() != Some(psram_keep::TRYING) {
        return Ok(false);
    }
    let values = look_at("before the touch");
    psram_keep::as_tested(&values)?;
    match touch(psram_trial::six_words)? {
        Ok(_) => Ok(true),
        Err(bad) => {
            log_println!("[XMEM] the word at {:08X} read {:08X}, not {:08X}", bad.addr, bad.read, bad.want);
            Err(Why::Word)
        }
    }
}

/// A message from the phone, and the answer to it.
pub fn answer(step: Option<u32>, release: bool, json: &mut heapless::String<192>) {
    let mut refused = None;
    if release {
        match with(Trial::let_go) {
            Ok(true) => {
                settle_hold();
                log_println!("[XMEM] the trial lets the clock go; CMU E4={:08X}", pll());
            }
            Ok(false) => {}
            Err(why) => refused = Some(why),
        }
    } else if step == Some(CHECK_NOW) {
        refused = check_now().err();
    } else if let Some(number) = step {
        let free = if keep(|keep| keep.checking()) { Err(Why::Busy) } else { Ok(()) };
        let now = conditions();
        match free.and(Step::from_number(number).ok_or(Why::Order)).and_then(|step| with(|trial| trial.ask(step, &now)).map(|()| step)) {
            Ok(step) => {
                found(|found| if step == Step::All { *found = Found::default() } else { found.bad = None });
                if let Some(want_ms) = psram_trial::off_time_ms(number) {
                    critical_section::with(|cs| PATTERN.borrow(cs).set(OffWait::new(want_ms)));
                    found(|found| (found.off_s, found.want_s) = (0, (want_ms / 1_000) as u32));
                }
                ASKED.signal(step);
            }
            Err(why) => {
                log_println!("[XMEM] step {} refused: {}", number, why.word());
                refused = Some(why);
            }
        }
    }
    let (trial, found) = critical_section::with(|cs| (TRIAL.borrow(cs).get(), FOUND.borrow(cs).get()));
    let _ = trial.answer(&found, refused, json);
}

/// The phone wants step 5's pattern read back now: refused where the memory may not be touched, and
/// the pattern then goes on lying there.
fn check_now() -> Result<(), Why> {
    if !with(|trial| trial.parted()) {
        return Err(Why::Order);
    }
    conditions().against().map_or(Ok(()), Err)?;
    critical_section::with(|cs| {
        let cell = PATTERN.borrow(cs);
        let mut wait = cell.get();
        wait.check_now();
        cell.set(wait);
    });
    look();
    Ok(())
}

/// With the once-a-minute power line, while the clock is held: what that line's figure is of.
pub fn say_again() {
    if HOLDING.load(Relaxed) {
        log_println!("[XMEM] the clock has been held for this [PWR] line; CMU E4={:08X}", pll());
    }
}

/// PLL1's word. Its block is read all the time, and always answers.
fn pll() -> u32 {
    // SAFETY: a read without effect.
    unsafe { io_local_pac::read32(CMU + 0xE4) }
}

/// The memory in its uncached range, given out by [`touch`] alone.
pub struct Access(());

impl Memory for Access {
    fn read(&mut self, addr: u32) -> u32 {
        // SAFETY: inside the memory's uncached range, which the MPU maps (region 11), with its
        // clock seen on (`touch`). Nothing of io-local's is there.
        unsafe { io_local_pac::read32(addr) }
    }
    fn write(&mut self, addr: u32, value: u32) {
        // SAFETY: as above.
        unsafe { io_local_pac::write32(addr, value) }
    }
    fn settle(&mut self) {
        cortex_m::asm::dsb();
    }
}

struct Word(Option<u32>);

impl core::fmt::Display for Word {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(word) => write!(f, "{word:08X}"),
            None => f.write_str("fault"),
        }
    }
}

/// Read and log step 1's registers. Nothing awaits in here: what was true before is true after.
fn look_at(when: &str) -> Values {
    let values = Values::read(io_local_boot::probe_read32);
    let [choice, gate_a, on, reset, gate_b] = values.aon.map(Word);
    let [power_a, power_b] = values.power.map(Word);
    log_println!(
        "[XMEM] {}: CMU E4={} 180={}; AON 4C={} 150={} 184={} 188={} 1A8={}; PSC D0={} 17C={}",
        when, Word(values.pll), Word(values.resets), choice, gate_a, on, reset, gate_b, power_a, power_b
    );
    match values.control {
        Some(control) => {
            let [a, b, c, d, e] = control.map(Word);
            log_println!("[XMEM] {}: controller 00={} 24={} A4={} E8={} 404={}", when, a, b, c, d, e);
        }
        None => log_println!("[XMEM] {}: controller not read, its clock is not seen on", when),
    }
    values
}

fn may_go_on(step: Step) -> Result<(), Why> {
    let now = conditions();
    with(|trial| trial.go_on(step, &now))
}

/// Step 1. A banner makes the display draw; when it stands still PLL1 goes off by itself.
async fn read() -> Result<(), Outcome> {
    crate::battery_care::tell("Extra memory", "Reading its values");
    let drawing = wait_for(DRAWS_WITHIN_MS, 2, || silicon::pll1_in_use().0).await.map(|()| look_at("drawing"))?;
    let resting = wait_for(RESTS_WITHIN_MS, 20, || !silicon::pll1_in_use().1).await.map(|()| look_at("idle"))?;
    psram_trial::judge(&drawing, &resting).map_err(Outcome::Failed)
}

/// Until `seen`, looking every few milliseconds. What was seen still holds when this returns.
async fn wait_for(most_ms: u64, every_ms: u64, seen: impl Fn() -> bool) -> Result<(), Outcome> {
    let since = time::now_ms();
    loop {
        may_go_on(Step::Read).map_err(Outcome::Stopped)?;
        if seen() {
            return Ok(());
        }
        if time::now_ms() - since > most_ms {
            return Err(Outcome::Stopped(Why::NotSeen));
        }
        Timer::after(Duration::from_millis(every_ms)).await;
    }
}

/// Step 2.
fn hold() -> Result<(), Outcome> {
    may_go_on(Step::Hold).map_err(Outcome::Stopped)?;
    let before = pll();
    with(Trial::hold);
    settle_hold();
    let after = pll();
    log_println!("[XMEM] holding the clock: CMU E4 was {:08X}, is {:08X}", before, after);
    if after & PLL1_ON != PLL1_ON {
        with(Trial::undo_hold);
        settle_hold();
        return Err(Outcome::Failed(Why::PllOff));
    }
    Ok(())
}

/// Right before the first touch of a step: everything looked at once more, the controller too.
/// Nothing awaits between this and the touch.
fn ready(step: Step) -> Result<(), Outcome> {
    may_go_on(step).map_err(Outcome::Stopped)?;
    let values = look_at("before the touch");
    values.set_up().map_err(Outcome::Failed)?;
    if values.pll_on() { Ok(()) } else { Err(Outcome::Failed(Why::PllOff)) }
}

fn say_bad(step: u32, bad: Bad) -> Outcome {
    log_println!("[XMEM] step {}: the word at {:08X} read {:08X}, not {:08X}", step, bad.addr, bad.read, bad.want);
    found(|found| found.bad = Some(bad.addr));
    Outcome::Failed(Why::Word)
}

/// Step 3.
fn six_words() -> Result<(), Outcome> {
    ready(Step::SixWords)?;
    let start = time::now_us();
    let first = touch(|memory| memory.read(FIRST_TOUCH)).map_err(Outcome::Failed)?;
    log_println!("[XMEM] step 3: the first word answered: {:08X}, in {} us", first, time::now_us() - start);
    let held = touch(psram_trial::six_words).map_err(Outcome::Failed)?.map_err(|bad| say_bad(3, bad))?;
    log_println!("[XMEM] step 3: six words written twice, read back and put back; they held {:08X?}", held);
    Ok(())
}

/// Step 4.
async fn all() -> Result<(), Outcome> {
    ready(Step::All)?;
    let mut test = touch(FullTest::begin).map_err(Outcome::Failed)?.map_err(|bad| say_bad(4, bad))?;
    let size = test.size();
    found(|found| found.kib = size >> 10);
    log_println!(
        "[XMEM] step 4: {} KiB answer{}; testing all of it",
        size >> 10,
        if size == psram_trial::ROOM { "" } else { ", and the addresses above them are the same words again" }
    );
    let since = time::now_ms();
    // Time spent writing and reading alone, for the speeds.
    let mut busy_us = [0u64; 2];
    let mut said = 0;
    loop {
        may_go_on(Step::All).map_err(Outcome::Stopped)?;
        let kind = test.pass() as usize & 1;
        let start = time::now_us();
        let piece = touch(|memory| {
            loop {
                // A piece may end a pass, and then the next piece is of the other kind.
                match test.step(memory, 256) {
                    Ok(more) if !more || test.pass() as usize & 1 != kind || time::now_us() - start >= PIECE_US => return Ok(more),
                    Ok(_) => {}
                    Err(wrong) => return Err(wrong),
                }
            }
        });
        let more = match piece.map_err(Outcome::Failed)? {
            Ok(more) => more,
            Err(Wrong::Word(bad)) => return Err(say_bad(4, bad)),
            Err(Wrong::Shared { bad, apart }) => {
                log_println!("[XMEM] step 4: two addresses {} KiB apart are the same word", apart >> 10);
                return Err(say_bad(4, bad));
            }
        };
        busy_us[kind] += time::now_us() - start;
        let done = test.done_pct();
        found(|found| found.pct = done);
        if done / 10 != said {
            said = done / 10;
            log_println!("[XMEM] step 4: {}%", done);
        }
        if !more {
            break;
        }
        Timer::after(Duration::from_millis(PAUSE_MS)).await;
    }
    // Each kind went over the whole twice.
    let rate = |us: u64| (2 * u64::from(size >> 10) * 1_000_000 / us.max(1)) as u32;
    let (wrote, read) = (rate(busy_us[0]), rate(busy_us[1]));
    found(|found| (found.wrote, found.read) = (wrote, read));
    log_println!(
        "[XMEM] step 4: {} MiB, every word its own address and then turned over, read back whole; {} KiB/s written, {} KiB/s read; {} s",
        size >> 20, wrote, read, (time::now_ms() - since) / 1_000
    );
    Ok(())
}

/// Step 5 wants the clock on or off, whatever the setting and step 2 hold.
fn part(on: bool) {
    with(|trial| trial.part(Some(on)));
    look();
    settle_hold();
}

/// While step 5's pattern lies there, at every look: count the time without the clock, and have it
/// read back once that is due and the memory may be touched. Until then it waits, folded or not.
fn watch_pattern() {
    if !with(|trial| trial.parted()) {
        return;
    }
    let (due, off_ms) = critical_section::with(|cs| {
        let cell = PATTERN.borrow(cs);
        let mut wait = cell.get();
        let due = wait.look(time::now_ms(), pll(), silicon::pll1_in_use().1, silicon::pll1_starts());
        cell.set(wait);
        (due, wait.off_ms)
    });
    found(|found| found.off_s = (off_ms / 1_000) as u32);
    if due && (Conditions { latch: Some(true), ..standing() }).against().is_none() {
        DUE.signal(());
    }
}

/// Step 5. The wait costs nothing: the sensors task's own rounds count it.
async fn retain() -> Result<(), Outcome> {
    let test = Retention::new(time::now_us() as u32);
    part(true);
    begin_touch(Step::Retain).await;
    let written = write_pattern(test).await;
    end_touch();
    written?;
    DUE.reset();
    part(false);
    crate::black_box::note_at_once(What::Memory, (Step::Retain as u8) << 4 | 5);
    log_println!("[XMEM] step 5: 1 MiB written; it now lies there with the clock let go; CMU E4={:08X}", pll());
    loop {
        DUE.wait().await;
        part(true);
        begin_touch(Step::Retain).await;
        let read = read_pattern(test).await;
        end_touch();
        match read {
            Ok(changed) => {
                found(|found| found.changed = changed);
                log_println!(
                    "[XMEM] step 5: {} of {} words changed ({} bits) after {} s with the clock off",
                    changed.words, Retention::WORDS, changed.bits, critical_section::with(|cs| FOUND.borrow(cs).get().off_s)
                );
                return Ok(());
            }
            // Folded again, or the like: the pattern is still there, and is read another time.
            Err(Outcome::Stopped(why)) if why != Why::Latch => {
                log_println!("[XMEM] step 5: not read back yet: {}", why.word());
                DUE.reset();
                part(false);
            }
            Err(outcome) => return Err(outcome),
        }
    }
}

async fn write_pattern(test: Retention) -> Result<(), Outcome> {
    ready(Step::Retain)?;
    for from in (0..Retention::WORDS).step_by(RETAIN_PIECE as usize) {
        may_go_on(Step::Retain).map_err(Outcome::Stopped)?;
        touch(|memory| test.write(memory, from, RETAIN_PIECE)).map_err(Outcome::Failed)?.map_err(|bad| say_bad(5, bad))?;
        Timer::after(Duration::from_millis(PAUSE_MS)).await;
    }
    Ok(())
}

async fn read_pattern(test: Retention) -> Result<Changed, Outcome> {
    ready(Step::Retain)?;
    let mut changed = Changed::default();
    for from in (0..Retention::WORDS).step_by(RETAIN_PIECE as usize) {
        may_go_on(Step::Retain).map_err(Outcome::Stopped)?;
        touch(|memory| test.compare(memory, from, RETAIN_PIECE, &mut changed)).map_err(Outcome::Failed)?;
        Timer::after(Duration::from_millis(PAUSE_MS)).await;
    }
    Ok(changed)
}

/// Before a step touches the memory. Should it hang: the next start says at which step, even after
/// the crown was held; and with the setting on, that start does not make its own check.
async fn begin_touch(step: Step) {
    if keep(|keep| keep.on()) {
        crate::saved::save_now(key::EXTRA_MEMORY, &[psram_keep::TRYING]);
    }
    crate::black_box::note_at_once(What::Memory, (step as u8) << 4 | 1);
    Timer::after(Duration::from_millis(BEFORE_TOUCH_MS)).await;
}

/// It did not hang: the marker goes at once, or a restart soon after would be taken for a hang. Also
/// before an update, which nothing is written during and which ends in a restart.
pub fn end_touch() {
    if saved_setting() == Some(psram_keep::TRYING) {
        crate::saved::save_now(key::EXTRA_MEMORY, &[keep(|keep| keep.to_save())]);
    }
}

async fn make(step: Step) -> Result<(), Outcome> {
    let result = match step {
        Step::Read => return read().await,
        Step::Hold => return hold(),
        Step::Retain => retain().await,
        Step::SixWords | Step::All => {
            begin_touch(step).await;
            let result = if step == Step::All { all().await } else { six_words() };
            end_touch();
            result
        }
    };
    let end = match result {
        Ok(()) if step == Step::Retain && critical_section::with(|cs| FOUND.borrow(cs).get().changed.words) > 0 => 6,
        Ok(()) => 2,
        Err(outcome) => outcome.number(),
    };
    crate::black_box::note_at_once(What::Memory, (step as u8) << 4 | end);
    result
}

/// Asleep until a step is asked for, and makes that one, once; or until the setting's check is due.
#[embassy_executor::task]
pub async fn task() {
    loop {
        let step = match select3(ASKED.wait(), CHECK.wait(), LET_GO.wait()).await {
            Either3::First(step) => step,
            Either3::Second(()) => {
                check().await;
                continue;
            }
            Either3::Third(()) => {
                Timer::after(Duration::from_millis(LINGER_MS)).await;
                // Accessed again meanwhile, the time begins again.
                if !LET_GO.signaled() {
                    ACCESSED.store(false, Relaxed);
                    settle_hold();
                }
                continue;
            }
        };
        // Step 1 has to see the clock go off with the display.
        look();
        log_println!("[XMEM] step {} begun, as the phone asked", step as u32);
        let outcome = make(step).await.err().unwrap_or(Outcome::Passed);
        with(|trial| trial.finish(step, outcome));
        settle_hold();
        look();
        match outcome.why() {
            None => log_println!("[XMEM] step {} PASSED", step as u32),
            Some(why) if outcome.number() == 3 => log_println!("[XMEM] step {} FAILED: {}", step as u32, why.word()),
            Some(why) => log_println!("[XMEM] step {} STOPPED: {}", step as u32, why.word()),
        }
    }
}
