//! What the battery-powered chips hold: the record of it through the settings store and back, the
//! compare at a start, and what a cut of the batteries does to charging.

use std::collections::HashMap;

use io_local_sensors::care::{self, Gauge};
use io_local_sensors::held::*;
use io_local_storage::audio_log::{AudioChip, ChipFault, PAGE, PAGES};
use io_local_storage::saved_log::{MAX_KEYS, Put, RESERVE_FIRST, RESERVE_LAST, Reserve, SavedLog, key};

const ALL: Reserve = Reserve { usable: [true; 4], held: [false; 4] };

/// The storage chip's four blocks. `broken`: it neither takes nor gives anything.
#[derive(Default)]
struct Nand {
    pages: HashMap<u32, Vec<u8>>,
    broken: bool,
    programs: u32,
}

impl AudioChip for Nand {
    fn erase(&mut self, block: u16) -> Result<(), ChipFault> {
        assert!((RESERVE_FIRST..=RESERVE_LAST).contains(&block));
        if self.broken {
            return Err(ChipFault::Failed);
        }
        self.pages.retain(|page, _| page / PAGES != block as u32);
        Ok(())
    }
    fn program(&mut self, page: u32, data: &[u8; PAGE]) -> Result<(), ChipFault> {
        assert!((RESERVE_FIRST as u32..=RESERVE_LAST as u32).contains(&(page / PAGES)));
        if self.broken {
            return Err(ChipFault::Failed);
        }
        self.programs += 1;
        assert!(self.pages.insert(page, data.to_vec()).is_none(), "written twice without an erase");
        Ok(())
    }
    fn read(&mut self, page: u32, col: u16, out: &mut [u8]) -> Result<bool, ChipFault> {
        if self.broken {
            return Err(ChipFault::Failed);
        }
        match self.pages.get(&page) {
            Some(data) => out.copy_from_slice(&data[col as usize..col as usize + out.len()]),
            None => out.fill(0xFF),
        }
        Ok(false)
    }
}

fn put(store: &mut SavedLog, nand: &mut Nand, key: u16, value: &[u8]) -> bool {
    let mut page = [0u8; PAGE];
    for _ in 0..200 {
        match store.put(nand, ALL, &mut page, key, value) {
            Ok(Put::More) => {}
            Ok(_) => return true,
            Err(_) => return false,
        }
    }
    false
}

fn save(store: &mut SavedLog, nand: &mut Nand, record: &mut Record) -> usize {
    let bytes = *record.sealed();
    bytes.chunks(PART).enumerate().filter(|(n, part)| put(store, nand, key::HELD + *n as u16, part)).count()
}

/// As after a restart: the store is looked for again.
fn load(nand: &mut Nand) -> Result<Record, Unusable> {
    let mut store = SavedLog::new();
    store.mount(nand, ALL);
    Record::from_parts(|n, part| store.get(nand, key::HELD + n as u16, part))
}

/// The chips of one pair.
#[derive(Clone)]
struct Chips {
    pmu: HashMap<u16, u16>,
    panel: Option<[u8; 0x15]>,
    boost: [u8; 8],
    sides: [Battery; 2],
}

/// One MAX17335: written only with its protection lifted, which takes the same value twice.
#[derive(Clone)]
struct Battery {
    regs: Vec<u16>,
    last_comm: Option<u16>,
    writes: u32,
}

impl Battery {
    /// As stock leaves it (this pair, before its batteries were cut off).
    fn under_stock() -> Self {
        let mut regs: Vec<u16> = (0..0x200).collect();
        for (reg, value) in GAUGE.into_iter().zip(GAUGE_UNDER_STOCK) {
            regs[reg as usize] = value;
        }
        regs[0x61] = 0x00F9;
        regs[0x1D7] = 0x3421;
        Self { regs, last_comm: None, writes: 0 }
    }

    /// Its battery cut off and put back: what it stores for good is there, the rest as it comes.
    fn cut(&mut self) {
        for reg in [0x01, 0x02, 0x03, 0xAC] {
            self.regs[reg] = 0x7F80;
        }
        self.regs[0x0B] = 0x7205;
        self.regs[0x28] = 0x0600;
        self.regs[0x2A] = 0xE100;
        self.regs[0x61] = 0x00FD;
    }
}

impl Gauge for Battery {
    fn read(&mut self, reg: u16) -> Result<u16, ()> {
        Ok(self.regs[reg as usize])
    }
    fn write(&mut self, reg: u16, value: u16) -> Result<(), ()> {
        assert!(reg < 0x100, "the stored page is never written");
        self.writes += 1;
        if reg == 0x61 {
            if self.last_comm.replace(value) == Some(value) {
                self.regs[0x61] = value;
            }
        } else {
            self.last_comm = None;
            assert_eq!(self.regs[0x61] & 0x00F9, 0, "written with protection on");
            self.regs[reg as usize] = value;
        }
        Ok(())
    }
}

impl Chips {
    fn new() -> Self {
        Self {
            pmu: PMU.into_iter().map(|reg| (reg, reg ^ 0x5A00)).collect(),
            panel: Some(core::array::from_fn(|reg| 0x80 + reg as u8)),
            boost: [0x05, 0x68, 0x0C, 0x06, 0x4A, 0x01, 0x20, 0x1F],
            sides: [Battery::under_stock(), Battery::under_stock()],
        }
    }

    fn record(&mut self) -> Record {
        let mut record = Record::new();
        for chip in 0..CHIPS.len() {
            record.read_chip(chip, &mut |place| match place {
                Place::Pmu(reg) => self.pmu.get(&reg).copied(),
                Place::Panel(reg) => self.panel.map(|regs| regs[reg as usize] as u16),
                Place::Boost(reg) => Some(self.boost[reg as usize] as u16),
                Place::Gauge(side, reg) => self.sides[side as usize].read(reg).ok(),
                Place::Stored(side) => stored_sum(&mut self.sides[side as usize]),
            });
        }
        record
    }
}

fn differences(kept: &Record, now: &Record) -> Vec<(Place, u16, u16)> {
    let mut found = Vec::new();
    kept.compare(now, &mut |place, was, is| found.push((place, was, is)));
    found
}

#[test]
fn a_record_comes_back_from_the_store_as_it_was_taken() {
    let mut nand = Nand::default();
    assert_eq!(load(&mut nand), Err(Unusable::Nothing));
    let mut store = SavedLog::new();
    store.mount(&mut nand, ALL);
    // Other settings are there too, and stay.
    assert!(put(&mut store, &mut nand, key::LOOK_AROUND, &[1]));
    let mut record = Chips::new().record();
    assert!(record.whole());
    let before = nand.programs;
    assert_eq!(save(&mut store, &mut nand, &mut record), PARTS);
    assert_eq!(nand.programs - before, PARTS as u32, "a page each, once");
    let back = load(&mut nand).unwrap();
    assert_eq!(back, record);
    assert_eq!(back.gauge(1), GAUGE_UNDER_STOCK);
    // The same again writes nothing.
    assert_eq!(save(&mut store, &mut nand, &mut record), PARTS);
    assert_eq!(nand.programs - before, PARTS as u32);
    let mut one = [0u8; 1];
    assert_eq!(store.get(&mut nand, key::LOOK_AROUND, &mut one), Some(1));
}

#[test]
fn parts_that_do_not_belong_together_are_not_taken_for_a_record() {
    let mut chips = Chips::new();
    let old = *chips.record().sealed();
    chips.boost[2] = 0x0F;
    chips.pmu.insert(0x047, 1);
    let new = *chips.record().sealed();
    let from = |bytes: &[u8]| Record::from_parts(|n, part| { part.copy_from_slice(&bytes[n * PART..][..PART]); Some(PART) });
    assert!(from(&old).is_ok() && from(&new).is_ok());
    // The power went after the first part of the new one.
    let mut torn = old;
    torn[..PART].copy_from_slice(&new[..PART]);
    assert_eq!(from(&torn), Err(Unusable::Damaged));
    // Any one bit, anywhere but in the version and the byte beside it.
    for bit in 16..BYTES * 8 {
        let mut bad = old;
        bad[bit / 8] ^= 1 << (bit % 8);
        assert_eq!(from(&bad), Err(Unusable::Damaged), "bit {bit}");
    }
    let mut other = old;
    other[0] = 9;
    assert_eq!(from(&other), Err(Unusable::OtherVersion(9)));
    // One part missing, or short.
    for gone in 0..PARTS {
        let some = Record::from_parts(|n, part| (n != gone).then(|| { part.copy_from_slice(&old[n * PART..][..PART]); PART }));
        assert_eq!(some, Err(Unusable::Damaged));
    }
}

#[test]
fn a_store_that_is_full_or_does_not_read_gives_no_record_and_harms_nothing() {
    let mut nand = Nand::default();
    let mut store = SavedLog::new();
    store.mount(&mut nand, ALL);
    // Every other key there can be: three do not fit any more.
    let full = 100 + (MAX_KEYS - PARTS + 1) as u16;
    for other in 100..full {
        assert!(put(&mut store, &mut nand, other, &[7]));
    }
    let mut record = Chips::new().record();
    assert!(save(&mut store, &mut nand, &mut record) < PARTS);
    assert_eq!(load(&mut nand), Err(Unusable::Damaged));
    let mut one = [0u8; 1];
    for other in 100..full {
        assert_eq!(store.get(&mut nand, other, &mut one), Some(1));
    }
    // The block runs full with ordinary changes: the record goes along into the next.
    let mut nand = Nand::default();
    let mut store = SavedLog::new();
    store.mount(&mut nand, ALL);
    save(&mut store, &mut nand, &mut record);
    for n in 0..200u8 {
        assert!(put(&mut store, &mut nand, key::CROWN_LEVEL, &[n]));
    }
    assert_eq!(load(&mut nand).unwrap(), record);
    // It does not answer.
    nand.broken = true;
    assert_eq!(load(&mut nand), Err(Unusable::Nothing));
    assert_eq!(save(&mut SavedLog::new(), &mut nand, &mut record), 0);
}

#[test]
fn what_moves_by_itself_is_not_said_and_a_word_that_differs_is() {
    let mut chips = Chips::new();
    let kept = chips.record();
    assert_eq!(differences(&kept, &chips.record()), []);
    assert_eq!(Compared(&kept, &chips.record()).to_string(), "0 of 89 differ from what was kept (chips read 1F)");
    // The radio's rail, the sensor rail's upper bits, how the panel supply is doing, ship mode's bit.
    chips.pmu.insert(0x073, 0xFFFF);
    *chips.pmu.get_mut(&0x008).unwrap() ^= 0xC0FF;
    *chips.pmu.get_mut(&0x085).unwrap() ^= 0xFE00;
    chips.panel.as_mut().unwrap()[1] = 0;
    chips.sides[0].regs[0x0B] |= 0x80;
    assert_eq!(differences(&kept, &chips.record()), []);
    // A rail level, the boost converter's floor, a stored word.
    chips.pmu.insert(0x047, 0x1234);
    chips.boost[2] = 0x0F;
    chips.sides[1].regs[0x1CC] ^= 1;
    let now = chips.record();
    let found = differences(&kept, &now);
    assert_eq!(found.len(), 3);
    assert!(found.contains(&(Place::Pmu(0x047), 0x047 ^ 0x5A00, 0x1234)));
    assert!(found.contains(&(Place::Boost(2), 0x0C, 0x0F)));
    assert!(found.iter().any(|(place, ..)| *place == Place::Stored(1)));
    let line = Compared(&kept, &now).to_string();
    assert!(line.starts_with("75:02 was 000C now 000F; R:1FF was "), "{line}");
    assert!(line.ends_with("; PMU:47 was 5A47 now 1234; 3 of 89 differ from what was kept (chips read 1F)"), "{line}");
}

#[test]
fn a_chip_that_does_not_answer_is_left_out_and_nothing_is_kept_without_it() {
    let mut chips = Chips::new();
    let kept = chips.record();
    chips.panel = None;
    let mut now = chips.record();
    assert!(!now.whole());
    assert_eq!(differences(&kept, &now), []);
    assert!(Compared(&kept, &now).to_string() == "0 of 80 differ from what was kept (chips read 1E)");
    // It is asked once, not twenty-one times.
    let mut asked = 0;
    now.read_chip(0, &mut |_| { asked += 1; None });
    assert_eq!(asked, 1);
}

#[test]
fn many_differences_are_one_line_of_bounded_length() {
    let mut chips = Chips::new();
    let kept = chips.record();
    chips.pmu.values_mut().for_each(|word| *word = !*word);
    let line = Compared(&kept, &chips.record()).to_string();
    assert!(line.matches(" was ").count() == 11 && line.contains("56 of 89 differ") && line.len() < 360, "{} {line}", line.len());
}

#[test]
fn a_battery_cut_is_seen_in_the_compare() {
    let mut chips = Chips::new();
    let kept = chips.record();
    chips.sides.iter_mut().for_each(Battery::cut);
    let found = differences(&kept, &chips.record());
    // The four alert limits and Config on each side. The charge current and voltage are the
    // chip's own from now on, so they are not compared; what it stores for good is the same.
    assert_eq!(found.len(), 10);
    assert!(found.contains(&(Place::Gauge(0, 0x0B), 0xF205, 0x7205)));
    assert!(found.contains(&(Place::Gauge(1, 0x01), 0xED8E, 0x7F80)));
}

/// 72 mA to 4530 mV was stock's, not io-local's: after a cut nothing in io-local puts it back. What
/// io-local does do goes on as before from what it finds: gentler when hot, then as found.
#[test]
fn after_a_battery_cut_charge_care_still_works_and_charging_is_as_the_chip_is_set() {
    let mut battery = Battery::under_stock();
    let found = care::read_found(&mut battery).unwrap();
    assert!(found.manual_charge());
    assert_eq!(care::charge_raw_to_ma(found.charging_current), 72);

    battery.cut();
    // The next start looks again, and writes nothing in the ordinary range.
    let found = care::read_found(&mut battery).unwrap();
    assert_eq!(battery.writes, 0);
    assert!(!found.manual_charge());
    assert_eq!((care::charge_raw_to_ma(found.charging_current), care::charge_raw_to_mv(found.charging_voltage)), (120, 4500));
    // Hot: stock's gentler figures, never more than was found.
    let (voltage, current) = care::enter_hot(&mut battery, &found).unwrap();
    assert_eq!((care::charge_raw_to_mv(voltage), care::charge_raw_to_ma(current)), (4300, 120));
    assert_eq!(battery.regs[0x0B], 0xF205);
    // Cool: the chip's own profile again.
    care::leave_hot(&mut battery, &found).unwrap();
    assert_eq!(battery.regs[0x0B], 0x7205);
    assert_eq!(battery.regs[0x61] & 0x00F9, 0x00F9);
}

#[test]
fn it_looks_once_a_start_well_after_the_first_minute_with_the_display_on() {
    // A record is there: one compare.
    let mut watch = Watch::new();
    let mut loads = Vec::new();
    for ms in (0..600_000).step_by(500) {
        // The display is on from 100 s.
        match watch.due(ms, ms >= 100_000, false) {
            Due::Load => {
                loads.push(ms);
                watch.loaded(ms, Some(true));
            }
            Due::Keep => panic!("nothing is written while there is a record"),
            Due::Nothing => {}
        }
    }
    assert_eq!(loads, [102_000]);
    assert_eq!(watch.due(600_000, true, true), Due::Keep, "but for the owner asking");

    // None yet: taken once, after three minutes; and tried three times if a chip is silent.
    for (answers, times) in [(true, vec![180_000]), (false, vec![180_000, 190_000, 200_000])] {
        let mut watch = Watch::new();
        let mut keeps = Vec::new();
        for ms in (0..600_000).step_by(500) {
            match watch.due(ms, true, false) {
                Due::Load => {
                    assert_eq!(ms, 90_000);
                    watch.loaded(ms, Some(false));
                }
                Due::Keep => {
                    keeps.push(ms);
                    assert_eq!(watch.kept(ms, answers), answers || keeps.len() == 3);
                }
                Due::Nothing => {}
            }
        }
        assert_eq!(keeps, times);
    }

    // The store never reads: three looks, and nothing is taken in its place.
    let mut watch = Watch::new();
    let mut looks = 0;
    for ms in (0..600_000).step_by(500) {
        match watch.due(ms, true, false) {
            Due::Load => {
                looks += 1;
                watch.loaded(ms, None);
            }
            Due::Keep => panic!(),
            Due::Nothing => {}
        }
    }
    assert_eq!(looks, 3);
    // Asked before the first look: it waits for it, and gives up in the end if a chip is silent.
    let mut watch = Watch::new();
    assert_eq!(watch.due(10_000, true, true), Due::Nothing);
    assert_eq!(watch.due(90_000, true, true), Due::Keep);
    assert!(!watch.kept(90_000, false));
    assert_eq!(watch.due(90_500, true, true), Due::Nothing);
}
