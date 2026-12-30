//! Battery care: what the stock firmware does for the two batteries beyond telling them to
//! carry on charging. The rules and their stock evidence are in `io_local_sensors::care`; here
//! they are applied, a step at a time, from the sensors task.
//!
//! - At start each MAX17335 is read and what it holds is logged (`[CHG] L found ...`): its
//!   charge voltage and current, its Config, and its stored protection settings. That is what
//!   the chip enforces by itself, and charging is never made stronger than it.
//! - In the ordinary range nothing is written: a battery is charged as its chip was found set.
//!   (72 mA to 4530 mV, seen until the ship mode test of 2026-12-29, was stock's setting still in
//!   the chips, not one of io-local's: once the batteries have been cut off it does not come back.)
//! - Hot (45 to 60 degrees, on a charger): stock's gentler voltage and current. Hotter than
//!   that, or under freezing: charging is switched off where the chip allows it, and the battery
//!   is no longer fed (`charge_feed`), after which its chip stops by itself. Back in the
//!   ordinary range: what was found is put back.
//! - Over voltage, or a gauge that makes no sense: not fed either.
//! - From 50 degrees the wearer is told. From 55, or at -15 and under (where stock powers the
//!   glasses off), they are told, and after a few seconds the display goes dark, the
//!   microphone is closed, nothing is charged and the glasses rest as if folded, until the
//!   batteries are back within bounds. `io_local_sensors::safety` has the figures.
//! - Empty (a cell at or under 2850 mV, three readings running, no charger): the microphone is
//!   closed, and after a few seconds both batteries are put into ship mode, as stock does.

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

use io_local_hal::log_println;
use io_local_app_sdk::OWN_TOAST_ID;
use io_local_protocol::notify::{NotificationToast, NotifyAppKind, NotifyMessage};
use io_local_sensors::care::{self, CareError, EmptyWatch, Found, Heat, SIDES};
use io_local_sensors::safety::{BalanceWatch, Climate, ClimateWatch, FeedWatch, Hold};
use io_local_sensors::{DualBatteryStatus, SensorHub};

/// What to do once the batteries are empty.
///
/// `true`, stock's behaviour: both batteries are put into ship mode (`max17335_enter_ship_mode`
/// in stock: Config 0x0B |= 0x80 with write protection lifted). Each chip then disconnects its
/// battery and the glasses are without power: nothing lights, no button does anything. They
/// come back only when power is connected (the charging cable or the case), and then start
/// as from cold.
///
/// `false`: nothing is written. The glasses stay in their lowest idle (display off, microphone
/// closed) until the chips' own protection cuts the batteries off.
pub const SHIP_MODE_AT_EMPTY: bool = false;

/// How long after "empty" before ship mode, for the microphone to close and the store to settle.
const SETTLE_MS: u64 = 5_000;
/// How many times running a change is tried before it is given up until things change.
const TRIES: u8 = 3;

/// How long the wearer has to read why, before the display goes dark.
const TELL_MS: u64 = 8_000;

/// For what must not run on hot batteries: 0 not read yet, 1 fine, 2 at the banner's level.
static WARM: AtomicU8 = AtomicU8::new(0);
static EMPTY: AtomicBool = AtomicBool::new(false);
/// Too hot or too cold to stay on.
static EXTREME: AtomicBool = AtomicBool::new(false);
/// The same, once the wearer has been told.
static DARK: AtomicBool = AtomicBool::new(false);

/// Whether the batteries are empty: nothing may be recorded, and nothing started.
#[inline]
pub fn empty() -> bool {
    EMPTY.load(Relaxed)
}

/// Whether the batteries are as warm as the wearer is told of, or worse (or too cold): `None`
/// until they have been read.
pub fn warm() -> Option<bool> {
    match WARM.load(Relaxed) {
        0 => None,
        warm => Some(warm == 2),
    }
}

/// Whether the microphone must stay closed: the batteries are empty, too hot or too cold.
#[inline]
pub fn microphone_off() -> bool {
    empty() || EXTREME.load(Relaxed)
}

/// Whether the glasses must rest, with the display dark: the batteries are too hot or too cold.
#[inline]
pub fn must_rest() -> bool {
    DARK.load(Relaxed)
}

/// A banner of the glasses' own. It wakes the display.
pub(crate) fn tell(title: &str, words: &str) {
    let mut toast = NotificationToast {
        id: OWN_TOAST_ID,
        app: NotifyAppKind::Calendar,
        ttl_ms: 10_000,
        sender: heapless::String::new(),
        preview: heapless::String::new(),
        icon_16x16: None,
    };
    let _ = toast.sender.push_str(title);
    let _ = toast.preview.push_str(words);
    crate::events::post_os_event(crate::events::OsEvent::NotifyMsg(NotifyMessage::Toast(toast)));
}

pub struct Care {
    found: [Option<Found>; 2],
    heat: [Heat; 2],
    /// Stock's hot voltage and current are in the chip.
    gentle: [bool; 2],
    /// Charging is switched off in the chip.
    off: [bool; 2],
    /// Changes that failed, running.
    failed: [u8; 2],
    watch: EmptyWatch,
    empty_since_ms: u64,
    shipped: bool,
    climate: ClimateWatch,
    extreme_since_ms: u64,
    feed: [FeedWatch; 2],
    held: [Option<Hold>; 2],
    balance: BalanceWatch,
    told_imbalance: bool,
    /// The ship mode test (Lens, Maintenance): when the batteries were asked, and since when
    /// the charger has been away with the glasses still running.
    ship_test_ms: Option<u64>,
    ship_unplugged_ms: Option<u64>,
}

impl Care {
    /// Read and log what each chip holds. Nothing is written.
    pub fn start(hub: &mut SensorHub) -> Self {
        let mut found = [None, None];
        for side in 0..2 {
            found[side] = hub.with_gauge(side, |g| care::read_found(g));
            match &found[side] {
                Some(f) => {
                    log_println!(
                        "[CHG] {} found: config={:04X} (manual charge {}) charge {} mA to {} mV (raw {:04X} {:04X}) comm={:04X} host may switch charging off: {}",
                        SIDES[side],
                        f.config,
                        if f.manual_charge() { "on" } else { "off" },
                        care::charge_raw_to_ma(f.charging_current),
                        care::charge_raw_to_mv(f.charging_voltage),
                        f.charging_current,
                        f.charging_voltage,
                        f.comm,
                        if f.host_override() { "yes" } else { "no" }
                    );
                    let p = &f.protection;
                    log_println!(
                        "[CHG] {} stored protection 1D0: {:04X} {:04X} {:04X} {:04X} {:04X} {:04X} {:04X} {:04X}",
                        SIDES[side], p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7]
                    );
                    log_println!(
                        "[CHG] {} stored protection 1D8: {:04X} {:04X} {:04X} {:04X} {:04X} {:04X} {:04X} {:04X}",
                        SIDES[side], p[8], p[9], p[10], p[11], p[12], p[13], p[14], p[15]
                    );
                }
                None => log_println!("[CHG] {} found: the chip did not answer; it will be left alone", SIDES[side]),
            }
        }
        Self {
            found,
            heat: [Heat::Normal; 2],
            gentle: [false; 2],
            off: [false; 2],
            failed: [0; 2],
            watch: EmptyWatch::new(),
            empty_since_ms: 0,
            shipped: false,
            climate: ClimateWatch::new(),
            extreme_since_ms: 0,
            feed: [FeedWatch::new(); 2],
            held: [None; 2],
            balance: BalanceWatch::new(),
            told_imbalance: false,
            ship_test_ms: None,
            ship_unplugged_ms: None,
        }
    }

    /// The ship mode test, asked for from Lens: what `SHIP_MODE_AT_EMPTY` would do, done once
    /// by hand and only with a charger connected, so that the glasses cannot be left dead.
    ///
    /// Ship mode is the battery chip disconnecting its battery (stock's
    /// `max17335_enter_ship_mode`, which stock follows with a power-off). Only power on the
    /// charging contacts brings the chip back, and the glasses then start from cold; the boot
    /// switcher starts io-local, as after any restart once io-local has run a minute. On a charger
    /// the glasses run from the charger, so the test shows three things: whether each chip
    /// takes the bit (Config read back), whether the glasses go off when the charger is then
    /// taken away, and whether putting it back starts them. If they are still running a
    /// minute after the charger went, or ten minutes after the asking with the charger never
    /// taken away, the bit is taken back out so that it cannot act later.
    fn ship_test(&mut self, hub: &mut SensorHub, power: bool, now_ms: u64) {
        if crate::deep::take_ship_test() {
            if !power {
                log_println!("[PWR] ship mode test REFUSED: no charger is connected; nothing was written");
                crate::deep::ship_test_went(2);
                return;
            }
            log_println!("[PWR] ship mode test: asking both batteries for ship mode with the charger connected; take the charger away to see whether the glasses go off, and put it back to start them");
            for side in 0..2 {
                match hub.with_gauge(side, |g| care::enter_ship(g)) {
                    Ok(config) => log_println!("[PWR] ship mode test: {} asked, config reads {:04X}", SIDES[side], config),
                    Err(error) => log_println!("[PWR] ship mode test: {} not taken ({:?})", SIDES[side], error),
                }
            }
            self.ship_test_ms = Some(now_ms);
            self.ship_unplugged_ms = None;
            crate::deep::ship_test_went(3);
            return;
        }
        let Some(asked_ms) = self.ship_test_ms else {
            return;
        };
        if power {
            self.ship_unplugged_ms = None;
        }
        let unplugged_ms = if power { 0 } else { now_ms.saturating_sub(*self.ship_unplugged_ms.get_or_insert(now_ms)) };
        if unplugged_ms >= 60_000 || (power && now_ms.saturating_sub(asked_ms) >= 600_000) {
            self.ship_test_ms = None;
            log_println!(
                "[PWR] ship mode test over: the glasses are still running {}; taking the bit back out",
                if power { "ten minutes after the asking, on the charger" } else { "a minute after the charger was taken away, so ship mode was NOT entered" }
            );
            for side in 0..2 {
                match hub.with_gauge(side, |g| care::leave_ship(g)) {
                    Ok(config) => log_println!("[PWR] ship mode test: {} config reads {:04X}", SIDES[side], config),
                    Err(error) => log_println!("[PWR] ship mode test: {} bit NOT taken back out ({:?})", SIDES[side], error),
                }
            }
            crate::deep::ship_test_went(4);
        }
    }

    /// Whether something has been seen that must be seen again before it is acted on: the next
    /// look should not wait its usual time.
    pub fn in_doubt(&self) -> bool {
        self.climate.in_doubt() || self.feed.iter().any(FeedWatch::in_doubt)
    }

    /// Whether charging is as it was found, so that what the chips hold is their usual settings.
    pub fn as_found(&self) -> bool {
        self.heat == [Heat::Normal; 2] && self.gentle == [false; 2] && self.off == [false; 2] && self.ship_test_ms.is_none()
    }

    /// One look at the batteries, with `power` saying whether a charger is connected.
    pub fn step(&mut self, hub: &mut SensorHub, power: bool, batteries: &DualBatteryStatus, now_ms: u64) {
        self.climate_step(batteries, now_ms);
        let both = [batteries.left, batteries.right];
        for (side, battery) in both.iter().enumerate() {
            let hold = self.feed[side].step(battery);
            if hold != self.held[side] {
                self.held[side] = hold;
                log_println!(
                    "[CHG] {} at {} C, {} mV: {}",
                    SIDES[side],
                    battery.temp_c,
                    battery.voltage_mv,
                    match hold {
                        None => "may charge again",
                        Some(Hold::Temperature) => "not charged, for its temperature",
                        Some(Hold::OverVoltage) => "not charged, over voltage",
                        Some(Hold::Senseless) => "not charged, its gauge makes no sense",
                    }
                );
                if hold == Some(Hold::OverVoltage) {
                    tell("Ricarica fermata", if side == 0 { "Batteria sinistra: tensione alta" } else { "Batteria destra: tensione alta" });
                }
            }
        }
        // Before the chip is written to, so that a feeding cannot undo it.
        let extreme = self.climate.now().extreme();
        crate::charge_feed::hold(self.held.map(|hold| extreme || hold.is_some()));
        for (side, battery) in both.iter().enumerate() {
            if battery.present {
                self.heat_step(hub, side, power, battery.temp_c);
            }
        }
        self.empty_step(hub, power, batteries, now_ms);
        self.ship_test(hub, power, now_ms);
        // Off the charger, as stock looks. Both go on being fed: holding back would keep the
        // weaker one empty.
        if !power && let Some(diff) = self.balance.step(batteries) {
            log_println!(
                "[CHG] the batteries differ by {} mV (L {} mV, R {} mV)",
                diff,
                batteries.left.voltage_mv,
                batteries.right.voltage_mv
            );
            // Told once a start; the log has every time.
            if !self.told_imbalance {
                self.told_imbalance = true;
                tell("Batterie diverse", if batteries.left.voltage_mv < batteries.right.voltage_mv { "La sinistra è molto più scarica" } else { "La destra è molto più scarica" });
            }
        }
    }

    fn climate_step(&mut self, batteries: &DualBatteryStatus, now_ms: u64) {
        if let Some(climate) = self.climate.step(batteries) {
            log_println!("[PWR] batteries at L {} C, R {} C: {:?}", batteries.left.temp_c, batteries.right.temp_c, climate);
            match climate {
                Climate::Fine => {}
                // Coming down from too hot, they need not be told that it is warm.
                Climate::Warm if EXTREME.load(Relaxed) => {}
                Climate::Warm => tell("Batterie calde", "Fai raffreddare gli occhiali"),
                Climate::TooHot => tell("Troppo caldi", "Mi fermo finché si raffreddano"),
                Climate::TooCold => tell("Troppo freddi", "Mi fermo finché si scaldano"),
            }
            if climate.extreme() != EXTREME.load(Relaxed) {
                EXTREME.store(climate.extreme(), Relaxed);
                self.extreme_since_ms = now_ms;
            }
        }
        // One reading at that level is enough here, though the banner waits for three.
        let hottest = [&batteries.left, &batteries.right].into_iter().filter(|b| b.present && b.temp_c > -40).map(|b| b.temp_c).max();
        if let Some(hottest) = hottest {
            let warm = self.climate.now() != Climate::Fine || hottest >= io_local_sensors::safety::WARM_C;
            WARM.store(if warm { 2 } else { 1 }, Relaxed);
        }
        let dark = EXTREME.load(Relaxed) && now_ms.saturating_sub(self.extreme_since_ms) >= TELL_MS;
        if dark != DARK.load(Relaxed) {
            DARK.store(dark, Relaxed);
            log_println!("[PWR] {}", if dark { "resting for the batteries' temperature: display dark, microphone closed, not charging" } else { "the batteries are within bounds: no longer resting for them" });
            if dark {
                // Whatever switch was changed last is kept if the batteries give out.
                crate::saved::flush("battery temperature");
            }
            // The display task looks again.
            crate::events::post_os_event(crate::events::OsEvent::TimerTick);
        }
    }

    fn heat_step(&mut self, hub: &mut SensorHub, side: usize, power: bool, temp_c: i8) {
        let Some(found) = self.found[side] else { return };
        // Off the charger there is nothing to be careful with: the chip goes back as found.
        let heat = if !power {
            Heat::Normal
        } else if self.climate.now().extreme() {
            Heat::Stopped
        } else {
            care::next_heat(self.heat[side], temp_c)
        };
        if heat != self.heat[side] {
            log_println!("[CHG] {} battery at {} C: {:?} -> {:?}", SIDES[side], temp_c, self.heat[side], heat);
            self.heat[side] = heat;
            self.failed[side] = 0;
        }
        if self.failed[side] >= TRIES {
            return;
        }
        // Gentle while hot, and left gentle while stopped if it already was.
        let want_gentle = heat == Heat::Hot || (heat == Heat::Stopped && self.gentle[side]);
        let want_off = heat == Heat::Stopped;
        let mut result: Result<(), CareError> = Ok(());
        if want_gentle && !self.gentle[side] {
            result = hub.with_gauge(side, |g| care::enter_hot(g, &found)).map(|(v, i)| {
                self.gentle[side] = true;
                log_println!(
                    "[CHG] {} hot: charging at {} mA to {} mV (found {} mA to {} mV), read back",
                    SIDES[side],
                    care::charge_raw_to_ma(i),
                    care::charge_raw_to_mv(v),
                    care::charge_raw_to_ma(found.charging_current),
                    care::charge_raw_to_mv(found.charging_voltage)
                );
            });
        } else if !want_gentle && self.gentle[side] {
            result = hub.with_gauge(side, |g| care::leave_hot(g, &found)).map(|()| {
                self.gentle[side] = false;
                log_println!("[CHG] {} charging put back as found, read back", SIDES[side]);
            });
        }
        if result.is_ok() && want_off && !self.off[side] {
            result = hub.with_gauge(side, |g| care::stop_charging(g, &found)).map(|()| {
                self.off[side] = true;
                log_println!("[CHG] {} charging switched off at {} C, read back", SIDES[side], temp_c);
            });
            if result == Err(CareError::NotAllowed) {
                // The chip's own protection is what stops it; nothing more is tried.
                self.failed[side] = TRIES;
                log_println!(
                    "[CHG] {} at {} C: this chip does not let the host switch charging off; it is not fed, and stops by itself",
                    SIDES[side],
                    temp_c
                );
                return;
            }
        } else if result.is_ok() && !want_off && self.off[side] {
            // The feeding, no longer held back, clears the bit.
            self.off[side] = false;
            log_println!("[CHG] {} charging allowed again at {} C", SIDES[side], temp_c);
        }
        match result {
            Ok(()) => self.failed[side] = 0,
            Err(error) => {
                self.failed[side] += 1;
                log_println!(
                    "[CHG] {} change not made ({:?}, try {} of {}): the chip is left as it is",
                    SIDES[side],
                    error,
                    self.failed[side],
                    TRIES
                );
            }
        }
    }

    fn empty_step(&mut self, hub: &mut SensorHub, power: bool, batteries: &DualBatteryStatus, now_ms: u64) {
        if empty() {
            if power {
                EMPTY.store(false, Relaxed);
                self.shipped = false;
                self.watch = EmptyWatch::new();
                log_println!("[PWR] power is back: no longer empty");
            } else if !self.shipped && now_ms.saturating_sub(self.empty_since_ms) >= SETTLE_MS {
                self.shipped = true;
                if !SHIP_MODE_AT_EMPTY {
                    log_println!("[PWR] empty: ship mode is switched off in this build; staying idle");
                    return;
                }
                log_println!("[PWR] empty: putting both batteries into ship mode; power on a charger brings them back");
                for side in 0..2 {
                    match hub.with_gauge(side, |g| care::enter_ship(g)) {
                        Ok(config) => log_println!("[PWR] {} ship mode asked for, config reads {:04X}", SIDES[side], config),
                        Err(error) => log_println!("[PWR] {} ship mode not taken ({:?})", SIDES[side], error),
                    }
                }
            }
        } else if self.watch.step(batteries, power) {
            EMPTY.store(true, Relaxed);
            self.empty_since_ms = now_ms;
            log_println!(
                "[PWR] empty: L {} mV, R {} mV, at or under {} mV with no charger; the microphone is closed",
                batteries.left.voltage_mv,
                batteries.right.voltage_mv,
                care::EMPTY_MV
            );
        }
    }
}
