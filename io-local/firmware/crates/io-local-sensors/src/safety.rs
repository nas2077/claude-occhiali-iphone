//! What must be decided about the batteries for safety, from readings already taken. No register
//! is named here: the firmware's `battery_care` and `charge_feed` act on the answers.
//!
//! Stock's figures (Strix OS 1.0.8.22, `nuttx_ap.bin`, file offsets):
//! - `max17335_request_shutdown` (0x46ea60) powers the glasses off at 55 degrees and above
//!   (0x46ec26) and at -15 and under (0x46eb28), after one confirming reading, on a charger or not;
//! - `max17335_batt_report_clear_ovp` (0x6b3d90) takes a battery that was over voltage to be
//!   well again at or under 4399 mV;
//! - it calls the two batteries unbalanced above 200 mV (0x6b4084).

use crate::care::{Heat, imbalance_mv, next_heat};
use crate::power::{BatteryReading, CHARGE_FEED_PERIOD_MS, DualBatteryStatus};

/// How many readings running must say the same before anything is done about it.
pub const READINGS: u8 = 3;

/// Too hot to stay on: stock's figure, and where it is over.
pub const TOO_HOT_C: i8 = 55;
pub const TOO_HOT_OVER_C: i8 = 50;
/// Too cold to stay on: stock's figure, and where it is over.
pub const TOO_COLD_C: i8 = -15;
pub const TOO_COLD_OVER_C: i8 = -10;
/// The wearer is told from here on, before anything is switched off.
pub const WARM_C: i8 = 50;
pub const WARM_OVER_C: i8 = 46;
/// Outside this a reading is not a temperature a working battery can have.
const PLAUSIBLE_C: core::ops::RangeInclusive<i8> = -40..=100;

/// No longer fed at or above this: 70 mV over the 4530 mV these batteries are charged to.
pub const OVER_MV: u16 = 4600;
/// Fed again at or under this (stock's figure).
pub const OVER_CLEARED_MV: u16 = 4399;
/// Above this, or nought, the gauge is not reporting a cell at all.
const SENSELESS_ABOVE_MV: u16 = 5000;

/// How the batteries' temperature stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Climate {
    #[default]
    Fine,
    /// Warm enough to tell the wearer.
    Warm,
    TooHot,
    TooCold,
}

impl Climate {
    /// The glasses must rest until it is over.
    pub const fn extreme(self) -> bool {
        matches!(self, Climate::TooHot | Climate::TooCold)
    }
}

/// Follows the temperature of both batteries. A change is believed after [`READINGS`] readings
/// running that ask for the same one.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClimateWatch {
    now: Climate,
    next: Climate,
    said: u8,
}

impl ClimateWatch {
    pub const fn new() -> Self {
        Self { now: Climate::Fine, next: Climate::Fine, said: 0 }
    }

    pub const fn now(&self) -> Climate {
        self.now
    }

    /// Whether a change has been seen but is not yet believed: worth another look soon.
    pub const fn in_doubt(&self) -> bool {
        self.said > 0
    }

    /// Take one reading of both. The new state when it has just changed.
    pub fn step(&mut self, batteries: &DualBatteryStatus) -> Option<Climate> {
        let (mut hottest, mut coldest) = (i8::MIN, i8::MAX);
        for b in [&batteries.left, &batteries.right] {
            if b.present && PLAUSIBLE_C.contains(&b.temp_c) {
                hottest = hottest.max(b.temp_c);
                coldest = coldest.min(b.temp_c);
            }
        }
        if hottest < coldest {
            // Neither said anything to go by: as it was.
            self.said = 0;
            return None;
        }
        let wanted = if hottest >= TOO_HOT_C || (self.now == Climate::TooHot && hottest > TOO_HOT_OVER_C) {
            Climate::TooHot
        } else if coldest <= TOO_COLD_C || (self.now == Climate::TooCold && coldest < TOO_COLD_OVER_C) {
            Climate::TooCold
        } else if hottest >= WARM_C || (self.now != Climate::Fine && hottest > WARM_OVER_C) {
            Climate::Warm
        } else {
            Climate::Fine
        };
        if wanted == self.now {
            self.said = 0;
            return None;
        }
        self.said = if wanted == self.next { self.said + 1 } else { 1 };
        self.next = wanted;
        if self.said < READINGS {
            return None;
        }
        self.said = 0;
        self.now = wanted;
        Some(wanted)
    }
}

/// Why a battery is not to be told to carry on charging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// Under freezing or over 60 degrees.
    Temperature,
    OverVoltage,
    /// Its gauge reports what no battery has.
    Senseless,
}

/// Decides for one battery whether its charger may be fed. Without being fed the MAX17335 stops
/// charging by itself, so holding back is safe whatever state the chip is in. It goes by the
/// battery alone: power that comes and goes, as the cable's does every half minute, changes nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct FeedWatch {
    heat: Heat,
    over: bool,
    high: u8,
    senseless: u8,
}

impl FeedWatch {
    pub const fn new() -> Self {
        Self { heat: Heat::Normal, over: false, high: 0, senseless: 0 }
    }

    pub const fn in_doubt(&self) -> bool {
        (self.high > 0 && !self.over) || (self.senseless > 0 && self.senseless < READINGS)
    }

    /// Take one reading. A battery that did not answer leaves things as they are.
    pub fn step(&mut self, b: &BatteryReading) -> Option<Hold> {
        if b.present {
            // One reading is enough to stop for temperature: stopping is the harmless side.
            self.heat = next_heat(self.heat, b.temp_c);
            if b.voltage_mv == 0 || b.voltage_mv > SENSELESS_ABOVE_MV {
                self.senseless = (self.senseless + 1).min(READINGS);
            } else {
                self.senseless = 0;
                self.high = if b.voltage_mv >= OVER_MV { (self.high + 1).min(READINGS) } else { 0 };
                if self.high == READINGS {
                    self.over = true;
                } else if b.voltage_mv <= OVER_CLEARED_MV {
                    self.over = false;
                }
            }
        }
        if self.over {
            Some(Hold::OverVoltage)
        } else if self.senseless == READINGS {
            Some(Hold::Senseless)
        } else if self.heat == Heat::Stopped {
            Some(Hold::Temperature)
        } else {
            None
        }
    }
}

/// Follows the difference between the two batteries' voltages.
#[derive(Debug, Clone, Copy, Default)]
pub struct BalanceWatch {
    out: bool,
    said: u8,
}

impl BalanceWatch {
    /// Under this they are taken to be even again.
    pub const EVEN_MV: u16 = 150;

    pub const fn new() -> Self {
        Self { out: false, said: 0 }
    }

    /// Take one reading, off the charger. The difference, once, when they have just gone out of balance.
    pub fn step(&mut self, batteries: &DualBatteryStatus) -> Option<u16> {
        if !batteries.both_present() {
            return None;
        }
        match imbalance_mv(batteries) {
            Some(diff) if !self.out => {
                self.said += 1;
                if self.said >= READINGS {
                    self.out = true;
                    return Some(diff);
                }
            }
            Some(_) => {}
            None => {
                self.said = 0;
                if batteries.left.voltage_mv.abs_diff(batteries.right.voltage_mv) < Self::EVEN_MV {
                    self.out = false;
                }
            }
        }
        None
    }
}

/// When the chargers are next to be fed, and how late that has been. Times are milliseconds
/// since the start and may wrap.
#[derive(Debug, Clone, Copy, Default)]
pub struct FeedClock {
    last_ms: Option<u32>,
    /// The longest time between two feedings with power there each time it was looked at (one
    /// that a chip did not take counts as a feeding too: `charge_feed::last` tells those).
    pub longest_ms: u32,
    /// How many times it was longer than stock calls late.
    pub late: u32,
}

impl FeedClock {
    /// Stock counts a longer gap as late. The chips' own limit is not known here.
    pub const LATE_MS: u32 = 1_400;
    /// A timer that fires a little early still counts.
    const DUE_MS: u32 = CHARGE_FEED_PERIOD_MS as u32 - 50;

    pub const fn new() -> Self {
        Self { last_ms: None, longest_ms: 0, late: 0 }
    }

    /// Whether to feed now. Says yes at once when power has just come.
    pub fn due(&mut self, power: bool, now_ms: u32) -> bool {
        if !power {
            self.last_ms = None;
            return false;
        }
        if let Some(last) = self.last_ms {
            let gap = now_ms.wrapping_sub(last);
            if gap < Self::DUE_MS {
                return false;
            }
            self.longest_ms = self.longest_ms.max(gap);
            self.late += (gap > Self::LATE_MS) as u32;
        }
        self.last_ms = Some(now_ms);
        true
    }

    /// How long to wait before the next feeding: what is left of the half second since the
    /// last one. Whoever is woken in between and finds it not yet time must not wait a whole
    /// half second again from there: that made gaps of 0.8 s after every word with the clip.
    pub fn wait_ms(&self, now_ms: u32) -> u32 {
        let period = CHARGE_FEED_PERIOD_MS as u32;
        self.last_ms.map_or(period, |last| period.saturating_sub(now_ms.wrapping_sub(last)).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(temp_c: i8, voltage_mv: u16) -> BatteryReading {
        BatteryReading { soc_pct: 50, voltage_mv, pack_voltage_mv: voltage_mv, temp_c, present: true }
    }

    fn both(left: i8, right: i8) -> DualBatteryStatus {
        DualBatteryStatus { left: at(left, 3900), right: at(right, 3900) }
    }

    fn volts(left: u16, right: u16) -> DualBatteryStatus {
        DualBatteryStatus { left: at(25, left), right: at(25, right) }
    }

    fn settle(watch: &mut ClimateWatch, status: DualBatteryStatus) -> Climate {
        for _ in 0..READINGS {
            watch.step(&status);
        }
        watch.now()
    }

    #[test]
    fn heat_warns_first_then_switches_off_and_comes_back() {
        let mut w = ClimateWatch::new();
        assert_eq!(settle(&mut w, both(49, 25)), Climate::Fine);
        assert_eq!(settle(&mut w, both(50, 25)), Climate::Warm);
        assert_eq!(settle(&mut w, both(54, 25)), Climate::Warm);
        assert_eq!(settle(&mut w, both(25, 55)), Climate::TooHot);
        // It takes five degrees to be over, and warm is told after it, not fine.
        assert_eq!(settle(&mut w, both(51, 51)), Climate::TooHot);
        assert_eq!(settle(&mut w, both(50, 50)), Climate::Warm);
        assert_eq!(settle(&mut w, both(47, 40)), Climate::Warm);
        assert_eq!(settle(&mut w, both(46, 40)), Climate::Fine);
    }

    #[test]
    fn cold_switches_off_at_stocks_figure() {
        let mut w = ClimateWatch::new();
        assert_eq!(settle(&mut w, both(-14, 5)), Climate::Fine);
        assert_eq!(settle(&mut w, both(5, -15)), Climate::TooCold);
        assert_eq!(settle(&mut w, both(-11, -11)), Climate::TooCold);
        assert_eq!(settle(&mut w, both(-10, -10)), Climate::Fine);
        // Straight from one end to the other.
        assert_eq!(settle(&mut w, both(-20, -20)), Climate::TooCold);
        assert_eq!(settle(&mut w, both(60, 60)), Climate::TooHot);
    }

    #[test]
    fn one_or_two_bad_readings_change_nothing() {
        let mut w = ClimateWatch::new();
        for _ in 0..20 {
            assert_eq!(w.step(&both(70, 25)), None);
            assert!(w.in_doubt());
            assert_eq!(w.step(&both(70, 25)), None);
            assert_eq!(w.step(&both(25, 25)), None);
            assert!(!w.in_doubt());
        }
        // Three that do not agree on what is wrong are not three running.
        assert_eq!(w.step(&both(70, 25)), None);
        assert_eq!(w.step(&both(-30, 25)), None);
        assert_eq!(w.step(&both(70, 25)), None);
        assert_eq!(w.now(), Climate::Fine);
        assert_eq!(w.step(&both(70, 25)), None);
        assert_eq!(w.step(&both(70, 25)), Some(Climate::TooHot));
        assert_eq!(w.step(&both(70, 25)), None);
    }

    #[test]
    fn what_cannot_be_a_temperature_is_not_believed() {
        let mut w = ClimateWatch::new();
        for t in [-128i8, -41, 101, 127] {
            assert_eq!(settle(&mut w, both(t, 25)), Climate::Fine);
            assert_eq!(settle(&mut w, both(t, t)), Climate::Fine);
        }
        // A battery that does not answer reads nought degrees here; it says nothing.
        assert_eq!(settle(&mut w, DualBatteryStatus::default()), Climate::Fine);
        // Once too hot, silence does not bring the glasses back.
        assert_eq!(settle(&mut w, both(60, 60)), Climate::TooHot);
        assert_eq!(settle(&mut w, DualBatteryStatus::default()), Climate::TooHot);
    }

    #[test]
    fn feeding_stops_outside_the_charging_range() {
        let mut w = FeedWatch::new();
        assert_eq!(w.step(&at(0, 3900)), None);
        assert_eq!(w.step(&at(-1, 3900)), Some(Hold::Temperature));
        assert_eq!(w.step(&at(1, 3900)), Some(Hold::Temperature));
        assert_eq!(w.step(&at(2, 3900)), None);
        assert_eq!(w.step(&at(60, 3900)), None);
        assert_eq!(w.step(&at(61, 3900)), Some(Hold::Temperature));
        // Gone quiet: still held.
        assert_eq!(w.step(&BatteryReading::default()), Some(Hold::Temperature));
        assert_eq!(w.step(&at(58, 3900)), None);
    }

    #[test]
    fn feeding_stops_over_voltage_until_stocks_figure() {
        let mut w = FeedWatch::new();
        for _ in 0..10 {
            assert_eq!(w.step(&at(25, 4530)), None);
            assert_eq!(w.step(&at(25, 4599)), None);
        }
        assert_eq!(w.step(&at(25, 4600)), None);
        assert!(w.in_doubt());
        assert_eq!(w.step(&at(25, 4600)), None);
        assert_eq!(w.step(&at(25, 4600)), Some(Hold::OverVoltage));
        assert!(!w.in_doubt());
        assert_eq!(w.step(&at(25, 4400)), Some(Hold::OverVoltage));
        assert_eq!(w.step(&at(25, 4399)), None);
    }

    #[test]
    fn feeding_stops_when_the_gauge_makes_no_sense_and_an_empty_battery_is_fed() {
        let mut w = FeedWatch::new();
        for mv in [0u16, 5001] {
            assert_eq!(w.step(&at(25, mv)), None);
            assert_eq!(w.step(&at(25, mv)), None);
            assert_eq!(w.step(&at(25, mv)), Some(Hold::Senseless));
            assert_eq!(w.step(&at(25, 4500)), None);
        }
        for _ in 0..10 {
            assert_eq!(w.step(&at(25, 1500)), None);
        }
    }

    #[test]
    fn imbalance_is_told_once_until_even_again() {
        let mut w = BalanceWatch::new();
        assert_eq!(w.step(&volts(3900, 3650)), None);
        assert_eq!(w.step(&volts(3900, 3650)), None);
        assert_eq!(w.step(&volts(3900, 3800)), None);
        assert_eq!(w.step(&volts(3900, 3650)), None);
        assert_eq!(w.step(&volts(3900, 3650)), None);
        assert_eq!(w.step(&volts(3900, 3650)), Some(250));
        for diff in [250u16, 160, 250, 190, 250, 250] {
            assert_eq!(w.step(&volts(3900, 3900 - diff)), None);
        }
        assert_eq!(w.step(&volts(3900, 3800)), None);
        assert_eq!(w.step(&volts(3600, 3900)), None);
        assert_eq!(w.step(&volts(3600, 3900)), None);
        assert_eq!(w.step(&volts(3600, 3900)), Some(300));
    }

    #[test]
    fn being_woken_in_between_does_not_put_the_next_feeding_off() {
        // As the feeding task goes: woken 324 ms after a feeding by the clip's task.
        let mut clock = FeedClock::new();
        assert!(clock.due(true, 1_000));
        assert_eq!(clock.wait_ms(1_000), 500);
        assert!(!clock.due(true, 1_324));
        assert_eq!(clock.wait_ms(1_324), 176);
        assert!(clock.due(true, 1_500));
        // However often it is woken, the gap stays at the half second.
        let (mut now, mut next) = (1_500u32, 2_000u32);
        while now < 60_000 {
            now = next.min(now + 130);
            clock.due(true, now);
            next = now + clock.wait_ms(now);
        }
        assert!(clock.longest_ms <= 500, "{}", clock.longest_ms);
        assert_eq!(clock.late, 0);
        // Overdue, and across the wrap of the clock, it is never nothing at all.
        assert_eq!(clock.wait_ms(now + 5_000), 1);
        let mut clock = FeedClock::new();
        assert!(clock.due(true, u32::MAX - 99));
        assert_eq!(clock.wait_ms(100), 300);
        // Without power it is looked at twice a second.
        clock.due(false, 200);
        assert_eq!(clock.wait_ms(300), 500);
    }

    #[test]
    fn the_feed_is_due_at_once_and_then_every_half_second() {
        let mut c = FeedClock::new();
        assert!(!c.due(false, 5));
        assert!(c.due(true, 10));
        assert!(!c.due(true, 11));
        assert!(!c.due(true, 459));
        assert!(c.due(true, 510));
        assert_eq!((c.longest_ms, c.late), (500, 0));
        assert!(c.due(true, 510 + 1_400));
        assert_eq!((c.longest_ms, c.late), (1_400, 0));
        assert!(c.due(true, 510 + 1_400 + 1_401));
        assert_eq!((c.longest_ms, c.late), (1_401, 1));
        // Time without power is not a gap, and its return is acted on at once.
        assert!(!c.due(false, 4_000));
        assert!(c.due(true, 60_000));
        assert_eq!((c.longest_ms, c.late), (1_401, 1));
        // Over the wrap of the clock.
        let mut c = FeedClock::new();
        assert!(c.due(true, u32::MAX - 100));
        assert!(!c.due(true, 200));
        assert!(c.due(true, 400));
        assert_eq!(c.longest_ms, 501);
    }
}
