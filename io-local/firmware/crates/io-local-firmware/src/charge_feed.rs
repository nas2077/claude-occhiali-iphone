//! Keeps the batteries charging.
//!
//! Each MAX17335 stops charging unless it is told to carry on every half second (stock counts
//! more than 1.4 s as late). This does it, and only this: first of everything at the start
//! ([`first`]), then from a task of its own, and from inside the work that holds the processor
//! for long ([`poke`]), since everything here shares one thread. A battery that must not be
//! charged is left out (`battery_care` says which), and its chip then stops by itself.
//!
//! What cannot be reached: writing an update to flash and starting again (`fast_ota`), and the
//! start before [`first`], during which charging pauses.

use core::cell::Cell;
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};

use embassy_futures::select::select;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Timer};
use io_local_hal::i2c::{BesI2c, I2cBus};
use io_local_hal::{gpio, log_println, time};
use io_local_pac::i2c_addr::{GAUGE_LEFT_MAX17335, GAUGE_RIGHT_MAX17335};
use io_local_sensors::safety::{FeedClock, FeedWatch};
use io_local_sensors::{feed_charge_watchdog, read_fuel_gauge};

/// Low while power is connected.
const POWER_PIN: u8 = 0x54;
const ADDRS: [u8; 2] = [GAUGE_LEFT_MAX17335, GAUGE_RIGHT_MAX17335];
/// Rounds without power before the task sleeps until it is told of power. The cable takes power
/// away for a second and a half twice a minute; that is not worth sleeping for.
const QUIET_ROUNDS: u8 = 10;

static CLOCK: Mutex<CriticalSectionRawMutex, Cell<FeedClock>> = Mutex::new(Cell::new(FeedClock::new()));
/// Bit 0 the left, bit 1 the right: not to be fed.
static HELD: AtomicU8 = AtomicU8::new(0);
/// What came of the last feeding, a digit a side: 1 fed, 0 not taken, 2 held, 9 no answer.
static FED: [AtomicU8; 2] = [AtomicU8::new(9), AtomicU8::new(9)];
static POWER_CAME: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// Which sides must not be charged.
pub fn hold(sides: [bool; 2]) {
    HELD.store(sides[0] as u8 | (sides[1] as u8) << 1, Relaxed);
}

/// Whether neither may be charged.
pub fn both_held() -> bool {
    HELD.load(Relaxed) == 3
}

/// Power has just been seen: feed now.
pub fn power_came() {
    POWER_CAME.signal(());
}

/// What came of the last feeding, left and right.
pub fn last() -> [u8; 2] {
    [FED[0].load(Relaxed), FED[1].load(Relaxed)]
}

/// The longest gap in feeding while power was there, in ms, and how many were late.
pub fn gaps() -> (u32, u32) {
    let clock = CLOCK.lock(|c| c.get());
    (clock.longest_ms, clock.late)
}

/// Feed both batteries if power is there and it is time. Costs a look at a pin and a clock when
/// it is not. Returns whether power is there.
pub fn poke() -> bool {
    let power = !gpio::read_pin(POWER_PIN);
    let due = CLOCK.lock(|c| {
        let mut clock = c.get();
        let due = clock.due(power, time::now_ms() as u32);
        c.set(clock);
        due
    });
    if due {
        let i2c = BesI2c::new(I2cBus::Bus0);
        let held = HELD.load(Relaxed);
        for side in 0..2 {
            let went = if held & 1 << side != 0 {
                2
            } else {
                match feed_charge_watchdog(&i2c, ADDRS[side]) {
                    Ok(feed) => feed.fed as u8,
                    Err(_) => 9,
                }
            };
            FED[side].store(went, Relaxed);
        }
    }
    power
}

/// The first thing the firmware does. A battery too hot or too cold to charge is held from the
/// outset; for that each gauge is read once, as the sensors task does later.
pub fn first() {
    if !gpio::read_pin(POWER_PIN) {
        let i2c = BesI2c::new(I2cBus::Bus0);
        hold(ADDRS.map(|addr| read_fuel_gauge(&i2c, addr).is_ok_and(|b| FeedWatch::new().step(&b).is_some())));
        poke();
        let [left, right] = last();
        log_println!("[CHG] first feeding at {} ms: L={} R={}", time::now_ms(), left, right);
    }
}

#[embassy_executor::task]
pub async fn task() {
    let mut quiet = 0u8;
    loop {
        quiet = if poke() { 0 } else { quiet + 1 };
        if quiet < QUIET_ROUNDS {
            let wait_ms = CLOCK.lock(|c| c.get()).wait_ms(time::now_ms() as u32);
            select(Timer::after(Duration::from_millis(wait_ms as u64)), POWER_CAME.wait()).await;
        } else {
            POWER_CAME.wait().await;
            quiet = 0;
        }
    }
}
