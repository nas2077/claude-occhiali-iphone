//! Battery care, as the stock firmware does it (read out of Strix OS 1.0.8.22, `nuttx_ap.bin`).
//!
//! Each temple's MAX17335 is gauge, charger and protector in one. What it enforces by itself is
//! stored in the chip and is only read here ([`read_found`]). On top of that the stock firmware:
//!
//! - charges more gently while the battery is hot: between 45 and 60 degrees it switches the
//!   chip to "manual charge" (Config `0x0B` bit 15) and sets 4300 mV / 120 mA
//!   (`max17335_charge_handle_temp_for_battery`, file offset 0x6b528c; ChargingVoltage `0x2A`,
//!   ChargingCurrent `0x28`, `max17335_set_manual_charge` 0x46dd00);
//! - puts both batteries into ship mode when a cell is at or under 2850 mV and no charger is
//!   there (`max17335_enter_ship_mode`, 0x46dbd4: Config `0x0B` |= 0x80; threshold at 0x46e7fa).
//!
//! The rule here: io-local only ever makes charging more careful than what it found. It never
//! writes a voltage or current above what the chip held at start, nor above stock's figures;
//! every write is read back; and when a read or a write fails the chip is left as it is.

use crate::SensorHub;
use crate::power::{BatteryReading, DualBatteryStatus};
use io_local_hal::i2c::BesI2c;

/// Config: bit 15 is manual charge, bit 7 ship mode (the chip disconnects the battery).
pub const REG_CONFIG: u16 = 0x0B;
pub const REG_CHARGING_CURRENT: u16 = 0x28;
pub const REG_CHARGING_VOLTAGE: u16 = 0x2A;
pub const REG_COMM_STAT: u16 = 0x61;
/// Stored protection settings, 0x1D0..=0x1DF, at the chip's second address. Read only.
pub const REG_NV_PROTECTION: u16 = 0x1D0;
pub const REG_NV_PROT_CFG: u16 = 0x1D7;

pub const CONFIG_MANUAL_CHARGE: u16 = 0x8000;
pub const CONFIG_SHIP: u16 = 0x0080;
const COMM_WRITE_PROTECT: u16 = 0x00F9;
/// CommStat: charging switched off by the host. Stock clears it; it is honoured only when the
/// stored nProtCfg allows host override (bit 10, which stock checks before DISOff, 0x46dde8).
pub const COMM_CHARGE_OFF: u16 = 0x0100;
/// CommStat: discharging switched off by the host.
pub const COMM_DISCHARGE_OFF: u16 = 0x0200;
pub const NV_PROT_CFG_HOST_OVERRIDE: u16 = 0x0400;

/// Stock's figures for a hot battery.
pub const HOT_CHARGE_MV: u16 = 4300;
pub const HOT_CHARGE_MA: u16 = 120;
/// Stock's hot band, in degrees.
pub const HOT_FROM_C: i8 = 45;
pub const HOT_TO_C: i8 = 60;
/// Leaving the hot band takes this many degrees more than entering it.
pub const HYSTERESIS_C: i8 = 2;
/// Under this no lithium cell should be charged.
pub const COLD_STOP_C: i8 = 0;
/// Stock's "empty": a cell at or under this many millivolts.
pub const EMPTY_MV: u16 = 2850;
/// A reading under this is not a battery voltage at all.
const PLAUSIBLE_MV: u16 = 2000;
/// How many readings running must say "empty".
pub const EMPTY_READINGS: u8 = 3;
/// Stock logs the two batteries as out of balance above this difference.
pub const IMBALANCE_MV: u16 = 200;

/// ChargingVoltage for `mv`: a step is 78.125 microvolts (stock: `mv * 64 / 5`).
pub const fn charge_mv_to_raw(mv: u16) -> u16 {
    let raw = (mv as u32 * 64 + 2) / 5;
    if raw > 0xFFFF { 0xFFFF } else { raw as u16 }
}

pub const fn charge_raw_to_mv(raw: u16) -> u16 {
    ((raw as u32 * 5 + 32) / 64) as u16
}

/// ChargingCurrent for `ma` across the 20 milliohm sense resistor (a step is 1.5625 microvolts).
pub const fn charge_ma_to_raw(ma: u16) -> u16 {
    charge_mv_to_raw(ma)
}

pub const fn charge_raw_to_ma(raw: u16) -> u16 {
    charge_raw_to_mv(raw)
}

/// The percentage stock shows for a raw state of charge (1/256 percent): 95 percent and above
/// is 100, under that `raw * 99 / 0x5F00 + 1` (0x6b41a6..0x6b42de). Nought stays nought, which
/// everything here takes to mean "not known".
pub const fn stock_percent(raw_soc: u16) -> u8 {
    if raw_soc == 0 {
        0
    } else if raw_soc >= 0x5F00 {
        100
    } else {
        (raw_soc as u32 * 99 / 0x5F00 + 1) as u8
    }
}

/// One MAX17335: registers 0x000..=0x1FF, sixteen bits each.
pub trait Gauge {
    fn read(&mut self, reg: u16) -> Result<u16, ()>;
    /// Only 0x000..=0x0FF is ever written.
    fn write(&mut self, reg: u16, value: u16) -> Result<(), ()>;
}

/// What a chip held when io-local first looked. Charging is never made stronger than this.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Found {
    pub config: u16,
    pub charging_current: u16,
    pub charging_voltage: u16,
    pub comm: u16,
    /// The stored protection block 0x1D0..=0x1DF.
    pub protection: [u16; 16],
}

impl Found {
    pub const fn manual_charge(&self) -> bool {
        self.config & CONFIG_MANUAL_CHARGE != 0
    }

    pub const fn host_override(&self) -> bool {
        self.protection[(REG_NV_PROT_CFG - REG_NV_PROTECTION) as usize] & NV_PROT_CFG_HOST_OVERRIDE != 0
    }
}

/// Read what the chip holds. Nothing is written. `None` if any register did not answer.
pub fn read_found(g: &mut impl Gauge) -> Option<Found> {
    let mut found = Found {
        config: g.read(REG_CONFIG).ok()?,
        charging_current: g.read(REG_CHARGING_CURRENT).ok()?,
        charging_voltage: g.read(REG_CHARGING_VOLTAGE).ok()?,
        comm: g.read(REG_COMM_STAT).ok()?,
        protection: [0; 16],
    };
    for (i, word) in found.protection.iter_mut().enumerate() {
        *word = g.read(REG_NV_PROTECTION + i as u16).ok()?;
    }
    Some(found)
}

/// Why a change was not made. The chip is as it was, or as near as could be put back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CareError {
    /// A register did not answer.
    Bus,
    /// Write protection would not lift.
    Locked,
    /// A value read back was not the one written.
    NotTaken,
    /// The chip's stored settings do not let the host switch charging off.
    NotAllowed,
}

/// Run `f` with the chip's write protection lifted, and put it back whatever `f` did.
/// `keep` are CommStat bits to set, `drop` bits to clear, while it is being rewritten.
fn unlocked<R>(
    g: &mut impl Gauge,
    keep: u16,
    drop: u16,
    f: impl FnOnce(&mut dyn FnMut(u16) -> Result<u16, ()>, &mut dyn FnMut(u16, u16) -> Result<(), ()>) -> Result<R, CareError>,
) -> Result<R, CareError> {
    let comm = g.read(REG_COMM_STAT).map_err(|_| CareError::Bus)?;
    let open = ((comm & !COMM_WRITE_PROTECT) | keep) & !drop;
    // The chip takes a change of protection only when it is written twice running.
    g.write(REG_COMM_STAT, open).map_err(|_| CareError::Bus)?;
    g.write(REG_COMM_STAT, open).map_err(|_| CareError::Bus)?;
    let lifted = g.read(REG_COMM_STAT).is_ok_and(|now| now & COMM_WRITE_PROTECT == 0);
    let result = if lifted {
        // Two borrows of one chip, one after the other: a cell hands it to whichever is called.
        let chip = core::cell::RefCell::new(&mut *g);
        let mut read = |reg: u16| chip.borrow_mut().read(reg);
        let mut write = |reg: u16, value: u16| chip.borrow_mut().write(reg, value);
        f(&mut read, &mut write)
    } else {
        Err(CareError::Locked)
    };
    let locked = open | COMM_WRITE_PROTECT;
    let first = g.write(REG_COMM_STAT, locked);
    let second = g.write(REG_COMM_STAT, locked);
    if first.is_err() || second.is_err() {
        return result.and(Err(CareError::Bus));
    }
    result
}

/// The voltage and current (raw) for a hot battery: stock's, but never above what the chip held
/// at start nor above what it holds now.
pub fn hot_limits(found: &Found, now_voltage: u16, now_current: u16) -> (u16, u16) {
    (
        charge_mv_to_raw(HOT_CHARGE_MV).min(found.charging_voltage).min(now_voltage),
        charge_ma_to_raw(HOT_CHARGE_MA).min(found.charging_current).min(now_current),
    )
}

/// Charge gently: manual charge on, then the hot voltage and current, each read back.
/// Returns the (voltage, current) written, raw. On a failure what was found is put back.
pub fn enter_hot(g: &mut impl Gauge, found: &Found) -> Result<(u16, u16), CareError> {
    let now_voltage = g.read(REG_CHARGING_VOLTAGE).map_err(|_| CareError::Bus)?;
    let now_current = g.read(REG_CHARGING_CURRENT).map_err(|_| CareError::Bus)?;
    let (voltage, current) = hot_limits(found, now_voltage, now_current);
    let done = unlocked(g, 0, 0, |read, write| {
        let config = read(REG_CONFIG).map_err(|_| CareError::Bus)?;
        write(REG_CONFIG, config | CONFIG_MANUAL_CHARGE).map_err(|_| CareError::Bus)?;
        write(REG_CHARGING_VOLTAGE, voltage).map_err(|_| CareError::Bus)?;
        write(REG_CHARGING_CURRENT, current).map_err(|_| CareError::Bus)?;
        let taken = read(REG_CONFIG).map_err(|_| CareError::Bus)? & CONFIG_MANUAL_CHARGE != 0
            && read(REG_CHARGING_VOLTAGE).map_err(|_| CareError::Bus)? == voltage
            && read(REG_CHARGING_CURRENT).map_err(|_| CareError::Bus)? == current;
        if taken { Ok(()) } else { Err(CareError::NotTaken) }
    });
    match done {
        Ok(()) => Ok((voltage, current)),
        Err(error) => {
            let _ = leave_hot(g, found);
            Err(error)
        }
    }
}

/// Put charging back as it was found: the chip's own reckoning if that is how it was found,
/// else the voltage and current it held.
pub fn leave_hot(g: &mut impl Gauge, found: &Found) -> Result<(), CareError> {
    let found = *found;
    unlocked(g, 0, 0, |read, write| {
        let config = read(REG_CONFIG).map_err(|_| CareError::Bus)?;
        if found.manual_charge() {
            write(REG_CHARGING_VOLTAGE, found.charging_voltage).map_err(|_| CareError::Bus)?;
            write(REG_CHARGING_CURRENT, found.charging_current).map_err(|_| CareError::Bus)?;
            let taken = read(REG_CHARGING_VOLTAGE).map_err(|_| CareError::Bus)? == found.charging_voltage
                && read(REG_CHARGING_CURRENT).map_err(|_| CareError::Bus)? == found.charging_current;
            if taken { Ok(()) } else { Err(CareError::NotTaken) }
        } else {
            write(REG_CONFIG, config & !CONFIG_MANUAL_CHARGE).map_err(|_| CareError::Bus)?;
            let taken = read(REG_CONFIG).map_err(|_| CareError::Bus)? & CONFIG_MANUAL_CHARGE == 0;
            if taken { Ok(()) } else { Err(CareError::NotTaken) }
        }
    })
}

/// Switch charging off (CommStat's bit). Only where the chip's stored settings allow it.
pub fn stop_charging(g: &mut impl Gauge, found: &Found) -> Result<(), CareError> {
    if !found.host_override() {
        return Err(CareError::NotAllowed);
    }
    unlocked(g, COMM_CHARGE_OFF, 0, |_, _| Ok(()))?;
    match g.read(REG_COMM_STAT) {
        Ok(comm) if comm & COMM_CHARGE_OFF != 0 => Ok(()),
        Ok(_) => Err(CareError::NotTaken),
        Err(()) => Err(CareError::Bus),
    }
}

/// Ship mode, as `max17335_enter_ship_mode` does it: Config |= 0x80 with protection lifted.
/// The chip then disconnects its battery; a charger brings it back. Returns Config as read back.
pub fn enter_ship(g: &mut impl Gauge) -> Result<u16, CareError> {
    unlocked(g, 0, 0, |read, write| {
        let config = read(REG_CONFIG).map_err(|_| CareError::Bus)?;
        write(REG_CONFIG, config | CONFIG_SHIP).map_err(|_| CareError::Bus)?;
        read(REG_CONFIG).map_err(|_| CareError::Bus)
    })
}

/// Take the ship mode bit back out of Config (a test of ship mode the chip did not act on must
/// not leave it waiting there). Returns Config as read back.
pub fn leave_ship(g: &mut impl Gauge) -> Result<u16, CareError> {
    unlocked(g, 0, 0, |read, write| {
        let config = read(REG_CONFIG).map_err(|_| CareError::Bus)?;
        if config & CONFIG_SHIP != 0 {
            write(REG_CONFIG, config & !CONFIG_SHIP).map_err(|_| CareError::Bus)?;
        }
        read(REG_CONFIG).map_err(|_| CareError::Bus)
    })
}

/// How one battery is being charged.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Heat {
    /// As found.
    #[default]
    Normal,
    /// Hot: stock's gentler voltage and current.
    Hot,
    /// Too hot or too cold to charge at all.
    Stopped,
}

/// Where a battery at `temp_c` belongs, coming from `now`. Entering a more careful state takes
/// stock's figure; leaving it takes [`HYSTERESIS_C`] more.
pub const fn next_heat(now: Heat, temp_c: i8) -> Heat {
    let (hot_from, stop_above, stop_under) = match now {
        Heat::Normal => (HOT_FROM_C, HOT_TO_C, COLD_STOP_C),
        Heat::Hot => (HOT_FROM_C - HYSTERESIS_C, HOT_TO_C, COLD_STOP_C),
        Heat::Stopped => (HOT_FROM_C - HYSTERESIS_C, HOT_TO_C - HYSTERESIS_C, COLD_STOP_C + HYSTERESIS_C),
    };
    if temp_c > stop_above || temp_c < stop_under {
        Heat::Stopped
    } else if temp_c >= hot_from {
        Heat::Hot
    } else {
        Heat::Normal
    }
}

/// Watches for stock's "empty": a cell at or under 2850 mV, several readings running, and
/// never while a charger is connected.
#[derive(Debug, Clone, Copy, Default)]
pub struct EmptyWatch {
    low: u8,
}

impl EmptyWatch {
    pub const fn new() -> Self {
        Self { low: 0 }
    }

    /// Take one reading of both batteries. `true` once they have been empty long enough.
    pub fn step(&mut self, batteries: &DualBatteryStatus, charger: bool) -> bool {
        let low = |b: &BatteryReading| b.present && b.voltage_mv >= PLAUSIBLE_MV && b.voltage_mv <= EMPTY_MV;
        let sane = |b: &BatteryReading| !b.present || b.voltage_mv >= PLAUSIBLE_MV;
        let empty = !charger
            && (low(&batteries.left) || low(&batteries.right))
            && sane(&batteries.left)
            && sane(&batteries.right);
        self.low = if empty { self.low.saturating_add(1) } else { 0 };
        self.low >= EMPTY_READINGS
    }
}

/// The difference between the two batteries when stock would call them out of balance.
pub fn imbalance_mv(batteries: &DualBatteryStatus) -> Option<u16> {
    if !batteries.both_present() {
        return None;
    }
    let (l, r) = (batteries.left.voltage_mv, batteries.right.voltage_mv);
    if l < PLAUSIBLE_MV || r < PLAUSIBLE_MV {
        return None;
    }
    let diff = l.abs_diff(r);
    (diff > IMBALANCE_MV).then_some(diff)
}

/// A MAX17335 on the first bus: `addr` for registers under 0x100, `nv` for those above, as
/// stock addresses it (`max17335_read_reg`, 0x4702cc).
pub struct I2cGauge<'a> {
    pub i2c: &'a BesI2c,
    pub addr: u8,
    pub nv: u8,
}

impl Gauge for I2cGauge<'_> {
    fn read(&mut self, reg: u16) -> Result<u16, ()> {
        let addr = if reg > 0xFF { self.nv } else { self.addr };
        self.i2c.read_reg_u16_le(addr, reg as u8).map_err(|_| ())
    }

    fn write(&mut self, reg: u16, value: u16) -> Result<(), ()> {
        if reg > 0xFF {
            return Err(());
        }
        self.i2c.write(self.addr, &[reg as u8, value as u8, (value >> 8) as u8]).map_err(|_| ())
    }
}

/// Left (0) or right (1).
pub const SIDES: [&str; 2] = ["L", "R"];

impl SensorHub {
    /// Run `f` on the left (0) or right (1) battery's chip.
    pub fn with_gauge<R>(&mut self, side: usize, f: impl FnOnce(&mut I2cGauge<'_>) -> R) -> R {
        use io_local_pac::i2c_addr as a;
        let (addr, nv) = if side == 0 {
            (a::GAUGE_LEFT_MAX17335, a::GAUGE_LEFT_NV)
        } else {
            (a::GAUGE_RIGHT_MAX17335, a::GAUGE_RIGHT_NV)
        };
        f(&mut I2cGauge { i2c: &self.i2c0, addr, nv })
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    /// A MAX17335 as far as care goes: protection changes only when CommStat is written twice
    /// running with the same value, and nothing else can be written while it is on.
    struct Chip {
        regs: [u16; 512],
        last_comm: Option<u16>,
        writes: std::vec::Vec<(u16, u16)>,
        /// A register whose writes are silently dropped, to play a chip that does not take one.
        deaf: Option<u16>,
        /// Reads of this register fail.
        dead: Option<u16>,
    }

    impl Chip {
        fn new() -> Self {
            let mut regs = [0u16; 512];
            regs[0x0B] = 0x0204;
            regs[0x28] = charge_ma_to_raw(200);
            regs[0x2A] = charge_mv_to_raw(4480);
            regs[0x61] = 0x00F9;
            regs[0x1D7] = NV_PROT_CFG_HOST_OVERRIDE | 0x0003;
            Self { regs, last_comm: None, writes: std::vec::Vec::new(), deaf: None, dead: None }
        }
    }

    impl Gauge for Chip {
        fn read(&mut self, reg: u16) -> Result<u16, ()> {
            if self.dead == Some(reg) { Err(()) } else { Ok(self.regs[reg as usize]) }
        }

        fn write(&mut self, reg: u16, value: u16) -> Result<(), ()> {
            assert!(reg < 0x100, "only the first page is ever written");
            self.writes.push((reg, value));
            if reg == 0x61 {
                if self.last_comm == Some(value) {
                    self.regs[0x61] = value;
                }
                self.last_comm = Some(value);
            } else {
                self.last_comm = None;
                if self.regs[0x61] & 0x00F9 != 0 {
                    return Err(());
                }
                if self.deaf != Some(reg) {
                    self.regs[reg as usize] = value;
                }
            }
            Ok(())
        }
    }

    fn battery(mv: u16) -> BatteryReading {
        BatteryReading { soc_pct: 1, voltage_mv: mv, pack_voltage_mv: mv, temp_c: 25, present: true }
    }

    #[test]
    fn the_charge_registers_are_scaled_as_stock_scales_them() {
        // Stock's 72 mA is 0x039A in the register; 4300 mV is mv * 64 / 5.
        assert_eq!(charge_raw_to_ma(0x039A), 72);
        assert_eq!(charge_ma_to_raw(72), 0x039A);
        assert_eq!(charge_ma_to_raw(120), 1536);
        assert_eq!(charge_mv_to_raw(4300), 55040);
        assert_eq!(charge_raw_to_mv(charge_mv_to_raw(4530)), 4530);
    }

    #[test]
    fn the_percentage_is_stocks() {
        assert_eq!(stock_percent(0), 0);
        assert_eq!(stock_percent(1), 1);
        assert_eq!(stock_percent(50 << 8), 53);
        assert_eq!(stock_percent(0x5EFF), 99);
        assert_eq!(stock_percent(0x5F00), 100);
        assert_eq!(stock_percent(0xFFFF), 100);
    }

    #[test]
    fn the_hot_band_is_stocks_and_leaving_it_takes_two_degrees_more() {
        assert_eq!(next_heat(Heat::Normal, 44), Heat::Normal);
        assert_eq!(next_heat(Heat::Normal, 45), Heat::Hot);
        assert_eq!(next_heat(Heat::Normal, 60), Heat::Hot);
        assert_eq!(next_heat(Heat::Normal, 61), Heat::Stopped);
        assert_eq!(next_heat(Heat::Hot, 44), Heat::Hot);
        assert_eq!(next_heat(Heat::Hot, 43), Heat::Hot);
        assert_eq!(next_heat(Heat::Hot, 42), Heat::Normal);
        assert_eq!(next_heat(Heat::Hot, 61), Heat::Stopped);
        assert_eq!(next_heat(Heat::Stopped, 60), Heat::Stopped);
        assert_eq!(next_heat(Heat::Stopped, 59), Heat::Stopped);
        assert_eq!(next_heat(Heat::Stopped, 58), Heat::Hot);
        assert_eq!(next_heat(Heat::Normal, 0), Heat::Normal);
        assert_eq!(next_heat(Heat::Normal, -1), Heat::Stopped);
        assert_eq!(next_heat(Heat::Stopped, 1), Heat::Stopped);
        assert_eq!(next_heat(Heat::Stopped, 2), Heat::Normal);
        // Every temperature, from every state, lands somewhere, and a state never gets less
        // careful as the battery gets hotter.
        for now in [Heat::Normal, Heat::Hot, Heat::Stopped] {
            let rank = |h: Heat| match h {
                Heat::Normal => 0,
                Heat::Hot => 1,
                Heat::Stopped => 2,
            };
            let mut last = 0;
            for t in 10..=127i8 {
                let r = rank(next_heat(now, t));
                assert!(r >= last, "{now:?} at {t}");
                last = r;
            }
        }
    }

    #[test]
    fn charging_is_never_made_stronger_than_it_was_found() {
        // A chip found at stock's 72 mA and 4530 mV: hot, the current stays at 72, not 120.
        let found = Found {
            charging_current: charge_ma_to_raw(72),
            charging_voltage: charge_mv_to_raw(4530),
            ..Found::default()
        };
        let (v, i) = hot_limits(&found, found.charging_voltage, found.charging_current);
        assert_eq!((charge_raw_to_mv(v), charge_raw_to_ma(i)), (4300, 72));
        // Found weaker than stock's hot figures on both counts: nothing goes up.
        let weak = Found { charging_current: 500, charging_voltage: 50_000, ..Found::default() };
        assert_eq!(hot_limits(&weak, 60_000, 2_000), (50_000, 500));
        // The chip itself has since gone lower still: that is kept.
        assert_eq!(hot_limits(&weak, 40_000, 100), (40_000, 100));
        // Whatever was found and whatever is there now, never above stock's nor above either.
        for found_v in [0u16, 1, 40_000, 55_040, 57_984, 65_535] {
            for found_i in [0u16, 1, 921, 1_536, 5_000, 65_535] {
                for now in [0u16, 300, 55_040, 65_535] {
                    let f = Found { charging_current: found_i, charging_voltage: found_v, ..Found::default() };
                    let (v, i) = hot_limits(&f, now, now);
                    assert!(v <= found_v && v <= now && v <= charge_mv_to_raw(HOT_CHARGE_MV));
                    assert!(i <= found_i && i <= now && i <= charge_ma_to_raw(HOT_CHARGE_MA));
                }
            }
        }
    }

    #[test]
    fn a_hot_battery_is_charged_at_stocks_figures_and_put_back_as_found() {
        let mut chip = Chip::new();
        let found = read_found(&mut chip).unwrap();
        assert!(chip.writes.is_empty(), "looking writes nothing");
        assert!(!found.manual_charge() && found.host_override());

        let (v, i) = enter_hot(&mut chip, &found).unwrap();
        assert_eq!((charge_raw_to_mv(v), charge_raw_to_ma(i)), (4300, 120));
        assert_eq!(chip.regs[0x0B], 0x8204, "manual charge on, the rest of Config untouched");
        assert_eq!((chip.regs[0x2A], chip.regs[0x28]), (v, i));
        assert_eq!(chip.regs[0x61] & 0x00F9, 0x00F9, "write protection is back on");

        leave_hot(&mut chip, &found).unwrap();
        assert_eq!(chip.regs[0x0B], 0x0204);
        assert_eq!(chip.regs[0x61] & 0x00F9, 0x00F9);
        // Only Config, the two charge registers and CommStat were ever written.
        assert!(chip.writes.iter().all(|(reg, _)| [0x0B, 0x28, 0x2A, 0x61].contains(reg)));
    }

    #[test]
    fn a_chip_found_in_manual_charge_gets_its_own_figures_back() {
        let mut chip = Chip::new();
        chip.regs[0x0B] |= CONFIG_MANUAL_CHARGE;
        chip.regs[0x28] = charge_ma_to_raw(72);
        chip.regs[0x2A] = charge_mv_to_raw(4530);
        let found = read_found(&mut chip).unwrap();
        let (v, i) = enter_hot(&mut chip, &found).unwrap();
        assert_eq!((charge_raw_to_mv(v), charge_raw_to_ma(i)), (4300, 72));
        leave_hot(&mut chip, &found).unwrap();
        assert_eq!(chip.regs[0x0B] & CONFIG_MANUAL_CHARGE, CONFIG_MANUAL_CHARGE);
        assert_eq!((chip.regs[0x2A], chip.regs[0x28]), (found.charging_voltage, found.charging_current));
    }

    #[test]
    fn a_write_that_does_not_take_is_undone_and_reported() {
        let mut chip = Chip::new();
        let found = read_found(&mut chip).unwrap();
        chip.deaf = Some(0x2A);
        assert_eq!(enter_hot(&mut chip, &found), Err(CareError::NotTaken));
        assert_eq!(chip.regs[0x0B], 0x0204, "manual charge was taken back off");
        assert_eq!(chip.regs[0x61] & 0x00F9, 0x00F9);
    }

    #[test]
    fn a_chip_that_does_not_answer_is_left_alone() {
        let mut chip = Chip::new();
        let found = read_found(&mut chip).unwrap();
        chip.dead = Some(0x2A);
        assert_eq!(enter_hot(&mut chip, &found), Err(CareError::Bus));
        assert!(chip.writes.is_empty());
        chip.dead = Some(0x1D3);
        assert_eq!(read_found(&mut chip), None);
        // Protection that will not lift: nothing but CommStat is touched.
        let mut stuck = Chip::new();
        stuck.dead = None;
        let found = read_found(&mut stuck).unwrap();
        stuck.regs[0x61] = 0x00F9;
        struct Stuck(Chip);
        impl Gauge for Stuck {
            fn read(&mut self, reg: u16) -> Result<u16, ()> {
                self.0.read(reg)
            }
            fn write(&mut self, reg: u16, value: u16) -> Result<(), ()> {
                if reg == 0x61 {
                    self.0.writes.push((reg, value));
                    Ok(())
                } else {
                    self.0.write(reg, value)
                }
            }
        }
        let mut stuck = Stuck(stuck);
        assert_eq!(enter_hot(&mut stuck, &found), Err(CareError::Locked));
        assert!(stuck.0.writes.iter().all(|(reg, _)| *reg == 0x61));
    }

    #[test]
    fn charging_is_stopped_only_where_the_chip_allows_it() {
        let mut chip = Chip::new();
        let found = read_found(&mut chip).unwrap();
        stop_charging(&mut chip, &found).unwrap();
        assert_eq!(chip.regs[0x61] & (COMM_CHARGE_OFF | 0x00F9), COMM_CHARGE_OFF | 0x00F9);

        let mut chip = Chip::new();
        chip.regs[0x1D7] = 0;
        let found = read_found(&mut chip).unwrap();
        assert_eq!(stop_charging(&mut chip, &found), Err(CareError::NotAllowed));
        assert!(chip.writes.is_empty());
    }

    #[test]
    fn ship_mode_sets_one_bit_of_config_as_stock_does() {
        let mut chip = Chip::new();
        assert_eq!(enter_ship(&mut chip), Ok(0x0284));
        assert_eq!(chip.regs[0x61] & 0x00F9, 0x00F9);
        let config: std::vec::Vec<_> = chip.writes.iter().filter(|(reg, _)| *reg != 0x61).collect();
        assert_eq!(config, [&(0x0B, 0x0284)]);
    }

    #[test]
    fn the_ship_bit_is_taken_back_out_and_nothing_else_is_touched() {
        let mut chip = Chip::new();
        assert_eq!(enter_ship(&mut chip), Ok(0x0284));
        chip.writes.clear();
        assert_eq!(leave_ship(&mut chip), Ok(0x0204));
        let config: std::vec::Vec<_> = chip.writes.iter().filter(|(reg, _)| *reg != 0x61).collect();
        assert_eq!(config, [&(0x0B, 0x0204)]);
        // With the bit already out nothing is written to Config at all.
        chip.writes.clear();
        assert_eq!(leave_ship(&mut chip), Ok(0x0204));
        assert!(chip.writes.iter().all(|(reg, _)| *reg == 0x61));
    }

    #[test]
    fn empty_takes_three_low_readings_and_never_happens_on_a_charger() {
        let both = |l, r| DualBatteryStatus { left: battery(l), right: battery(r) };
        let mut watch = EmptyWatch::new();
        assert!(!watch.step(&both(2850, 3000), false));
        assert!(!watch.step(&both(2840, 3000), false));
        assert!(watch.step(&both(2800, 2900), false));
        // One good reading starts the count again.
        let mut watch = EmptyWatch::new();
        assert!(!watch.step(&both(2800, 2800), false));
        assert!(!watch.step(&both(2800, 2800), false));
        assert!(!watch.step(&both(2851, 2851), false));
        assert!(!watch.step(&both(2800, 2800), false));
        // A charger: never.
        let mut watch = EmptyWatch::new();
        for _ in 0..10 {
            assert!(!watch.step(&both(2500, 2500), true));
        }
        // A reading that is no battery voltage at all, or no battery answering: never.
        let mut watch = EmptyWatch::new();
        for _ in 0..10 {
            assert!(!watch.step(&both(0, 2800), false));
            assert!(!watch.step(&DualBatteryStatus::default(), false));
        }
        // One battery alone answering and empty: yes.
        let mut watch = EmptyWatch::new();
        let alone = DualBatteryStatus { left: battery(2700), right: BatteryReading::default() };
        assert!(!watch.step(&alone, false));
        assert!(!watch.step(&alone, false));
        assert!(watch.step(&alone, false));
    }

    #[test]
    fn imbalance_is_stocks_two_hundred_millivolts() {
        let both = |l, r| DualBatteryStatus { left: battery(l), right: battery(r) };
        assert_eq!(imbalance_mv(&both(4000, 3800)), None);
        assert_eq!(imbalance_mv(&both(4000, 3799)), Some(201));
        assert_eq!(imbalance_mv(&both(3700, 4000)), Some(300));
        assert_eq!(imbalance_mv(&both(0, 4000)), None);
    }
}
