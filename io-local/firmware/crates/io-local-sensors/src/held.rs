//! What the chips that keep their settings on battery power hold: one record of it, taken at a
//! good moment and kept, and a compare with it at each start. A cut of the batteries (ship mode)
//! puts those chips back to how they come, and nothing else would say so.
//!
//! Only ever read. What differs is said and never put back from here.
//!
//! The record, [`BYTES`] bytes, all words little-endian. Version 1:
//!
//! | From | What |
//! |---|---|
//! | 0 | the version, one byte, and a nought |
//! | 2 | CRC-16 (CCITT, from FFFF) of everything from byte 4 on, the version put in first |
//! | 4 | the PMU's words [`PMU`], in that order |
//! | 126 | the panels' supply (MAX77713, chip 70), registers 00 to 14, a byte each |
//! | 147 | the boost converter (chip 75), registers 00 to 07, a byte each, and a nought |
//! | 156 | the left battery's MAX17335: its words [`GAUGE`], then [`stored_sum`] |
//! | 174 | the right one's |
//!
//! A change of what is in it, or where, is a new version.

use core::fmt;

use crate::care::{CONFIG_MANUAL_CHARGE, CONFIG_SHIP, Gauge, REG_CHARGING_CURRENT, REG_CHARGING_VOLTAGE, REG_CONFIG, SIDES};

pub const VERSION: u8 = 1;
pub const BYTES: usize = 192;
/// It is kept as this many values of the settings store, each as long as one may be.
pub const PARTS: usize = 3;
pub const PART: usize = BYTES / PARTS;

/// The PMU's words that stock sets at a start with its second routine (AP 0x2d90), less those that
/// are the same as a neighbour's, belong to interrupts or the converter, or that BOOT2 sets at
/// every start; and the sensor rail's levels.
pub const PMU: [u16; 61] = [
    0x003, 0x008, 0x009, 0x00A, 0x00C, 0x015, 0x01B, 0x020, 0x03B, 0x043, 0x044, 0x046, 0x047, 0x048, 0x04A, 0x050, 0x063, 0x066,
    0x067, 0x06B, 0x070, 0x072, 0x073, 0x074, 0x075, 0x07B, 0x07C, 0x084, 0x085, 0x086, 0x087, 0x08A, 0x08B, 0x094, 0x095, 0x115,
    0x116, 0x11A, 0x11C, 0x11D, 0x11F, 0x122, 0x130, 0x131, 0x132, 0x136, 0x137, 0x138, 0x1BF, 0x1D1, 0x1D2, 0x1D4, 0x1D5, 0x1D6,
    0x1DA, 0x1E1, 0x1E3, 0x1E4, 0x1E5, 0x1E6, 0x1EA,
];
/// Each battery chip's alert limits (01 voltage, 02 temperature, 03 charge, AC current), Config
/// and its second word, and the charge current and voltage.
pub const GAUGE: [u16; 8] = [0x01, 0x02, 0x03, REG_CONFIG, 0xAB, 0xAC, REG_CHARGING_CURRENT, REG_CHARGING_VOLTAGE];
/// What this pair's two chips held in those while stock's settings were still in them (Lens's
/// reading of battery values, 2026-12-29 06:08 UTC, the same on both). Said in the log beside what
/// is there now; never written.
pub const GAUGE_UNDER_STOCK: [u16; 8] = [0xED8E, 0x37F1, 0xFF00, 0xF205, 0x00D8, 0x64CE, 0x039A, 0xE280];

const PANEL_REGS: usize = 0x15;
const BOOST_REGS: usize = 8;
const PER_GAUGE: usize = GAUGE.len() + 1;
const PANEL_AT: usize = PMU.len();
const BOOST_AT: usize = PANEL_AT + PANEL_REGS;
const LEFT_AT: usize = BOOST_AT + BOOST_REGS;
const RIGHT_AT: usize = LEFT_AT + PER_GAUGE;
/// How many registers there are in a record.
const COUNT: usize = RIGHT_AT + PER_GAUGE;

const HEAD: usize = 4;
const PANEL_BYTE: usize = HEAD + 2 * PMU.len();
/// One byte is left over after the two chips of byte registers.
const GAUGE_BYTE: usize = PANEL_BYTE + PANEL_REGS + BOOST_REGS + 1;
const _: () = assert!(GAUGE_BYTE + 4 * PER_GAUGE == BYTES && PART * PARTS == BYTES);

/// The chips one after another: each is read in one go, with other tasks running in between.
/// The panels' supply first, because it answers only while the display is on.
pub const CHIPS: [core::ops::Range<usize>; 5] =
    [PANEL_AT..BOOST_AT, BOOST_AT..LEFT_AT, LEFT_AT..RIGHT_AT, RIGHT_AT..COUNT, 0..PANEL_AT];

/// One register, or the sum over a battery chip's stored words. In the log "PMU:47", "70:10" (the
/// panels' supply), "75:02" (the boost converter), "L:0B" and, for the sum, "L:1FF".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Pmu(u16),
    Panel(u8),
    Boost(u8),
    Gauge(u8, u16),
    Stored(u8),
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (chip, reg) = match *self {
            Place::Pmu(reg) => ("PMU", reg),
            Place::Panel(reg) => ("70", reg as u16),
            Place::Boost(reg) => ("75", reg as u16),
            Place::Gauge(side, reg) => (SIDES[side as usize], reg),
            // Its own number is no register's.
            Place::Stored(side) => (SIDES[side as usize], 0x1FF),
        };
        write!(f, "{chip}:{reg:02X}")
    }
}

fn place(n: usize) -> Place {
    if n < PANEL_AT {
        Place::Pmu(PMU[n])
    } else if n < BOOST_AT {
        Place::Panel((n - PANEL_AT) as u8)
    } else if n < LEFT_AT {
        Place::Boost((n - BOOST_AT) as u8)
    } else {
        let (side, at) = ((n - LEFT_AT) / PER_GAUGE, (n - LEFT_AT) % PER_GAUGE);
        GAUGE.get(at).map_or(Place::Stored(side as u8), |&reg| Place::Gauge(side as u8, reg))
    }
}

/// Where the value is in the record, and whether it is a word.
fn spot(n: usize) -> (usize, bool) {
    if n < PANEL_AT {
        (HEAD + 2 * n, true)
    } else if n < LEFT_AT {
        (PANEL_BYTE + n - PANEL_AT, false)
    } else {
        (GAUGE_BYTE + 2 * (n - LEFT_AT), true)
    }
}

/// The bits that should be the same at every start. The rest is kept in the record, but it moves
/// by itself or is changed by io-local as it runs.
fn steady(place: Place) -> u16 {
    match place {
        // Switched by the radio's start.
        Place::Pmu(0x00C | 0x06B | 0x073 | 0x08A | 0x08B) => 0,
        // The sensor rail: its switches, and its three levels.
        Place::Pmu(0x008) => 0x3F00,
        Place::Pmu(0x085..=0x087) => 0x01FF,
        Place::Pmu(_) | Place::Stored(_) => 0xFFFF,
        // Settings from 0C up; what is before them may be how the chip is doing (not decoded).
        Place::Panel(reg) => if reg >= 0x0C { 0xFF } else { 0 },
        Place::Boost(reg) => if reg >= 0x02 { 0xFF } else { 0 },
        // The ship mode test sets this bit for a while.
        Place::Gauge(_, REG_CONFIG) => !CONFIG_SHIP,
        Place::Gauge(..) => 0xFFFF,
    }
}

fn crc16(mut crc: u16, bytes: &[u8]) -> u16 {
    for &byte in bytes {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

/// One sum over what a battery chip stores for good about charging and protection: 1B0 and 1C8 to
/// 1DF. The rest of that page has words the chip learns. `None` if one did not answer.
pub fn stored_sum(gauge: &mut impl Gauge) -> Option<u16> {
    let mut crc = 0xFFFF;
    for reg in core::iter::once(0x1B0).chain(0x1C8..=0x1DF) {
        crc = crc16(crc, &gauge.read(reg).ok()?.to_le_bytes());
    }
    Some(crc)
}

/// Whether a kept record can be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unusable {
    /// There is none.
    Nothing,
    /// Part of it is missing, or its parts are not of one record.
    Damaged,
    /// Written by a firmware whose record is laid out in another way.
    OtherVersion(u8),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Record {
    bytes: [u8; BYTES],
    /// The chips (places in [`CHIPS`], a bit each) that have been read whole.
    read: u8,
}

impl Record {
    pub const fn new() -> Self {
        Self { bytes: [0; BYTES], read: 0 }
    }

    /// Read one of [`CHIPS`], and no further than the first register that does not answer: one that
    /// does not can cost its bus's whole time limit.
    pub fn read_chip(&mut self, chip: usize, read: &mut dyn FnMut(Place) -> Option<u16>) {
        for n in CHIPS[chip].clone() {
            let Some(value) = read(place(n)) else { return };
            let (at, wide) = spot(n);
            self.bytes[at] = value as u8;
            if wide {
                self.bytes[at + 1] = (value >> 8) as u8;
            }
        }
        self.read |= 1 << chip;
    }

    /// Whether every chip answered: only then is it worth keeping.
    pub fn whole(&self) -> bool {
        self.read == (1 << CHIPS.len()) - 1
    }

    fn sum(&self, version: u8) -> [u8; 2] {
        crc16(crc16(0xFFFF, &[version]), &self.bytes[HEAD..]).to_le_bytes()
    }

    /// As it is kept.
    pub fn sealed(&mut self) -> &[u8; BYTES] {
        self.bytes[0] = VERSION;
        self.bytes[1] = 0;
        let sum = self.sum(VERSION);
        self.bytes[2..HEAD].copy_from_slice(&sum);
        &self.bytes
    }

    /// Put together from its parts: `part` gives the length of the one asked for, if there is one.
    pub fn from_parts(mut part: impl FnMut(usize, &mut [u8]) -> Option<usize>) -> Result<Self, Unusable> {
        let mut record = Self::new();
        let mut have = 0;
        for (n, bytes) in record.bytes.chunks_exact_mut(PART).enumerate() {
            have += (part(n, bytes) == Some(PART)) as usize;
        }
        match have {
            0 => Err(Unusable::Nothing),
            PARTS if record.bytes[0] != VERSION => Err(Unusable::OtherVersion(record.bytes[0])),
            PARTS if record.bytes[2..HEAD] == record.sum(VERSION) => {
                record.read = (1 << CHIPS.len()) - 1;
                Ok(record)
            }
            _ => Err(Unusable::Damaged),
        }
    }

    fn value(&self, n: usize) -> u16 {
        let (at, wide) = spot(n);
        self.bytes[at] as u16 | if wide { (self.bytes[at + 1] as u16) << 8 } else { 0 }
    }

    /// The words [`GAUGE`] of the left (0) or right (1) battery's chip.
    pub fn gauge(&self, side: usize) -> [u16; GAUGE.len()] {
        core::array::from_fn(|at| self.value(LEFT_AT + side * PER_GAUGE + at))
    }

    /// Compare what the chips hold `now` with this: `each` is given every register that differs in
    /// the bits that should not, with its whole value kept and now. How many were compared. A chip
    /// that was not read is left out.
    pub fn compare(&self, now: &Record, each: &mut dyn FnMut(Place, u16, u16)) -> u32 {
        let mut compared = 0;
        for (chip, range) in CHIPS.iter().enumerate() {
            if self.read & now.read & (1 << chip) == 0 {
                continue;
            }
            for n in range.clone() {
                let place = place(n);
                let mut mask = steady(place);
                // Unless the host has set them, the chip works these two out as it goes.
                if let Place::Gauge(side, REG_CHARGING_CURRENT | REG_CHARGING_VOLTAGE) = place {
                    let set = |record: &Record| record.gauge(side as usize)[3] & CONFIG_MANUAL_CHARGE != 0;
                    if !(set(self) && set(now)) {
                        mask = 0;
                    }
                }
                if mask == 0 {
                    continue;
                }
                compared += 1;
                let (was, is) = (self.value(n), now.value(n));
                if (was ^ is) & mask != 0 {
                    each(place, was, is);
                }
            }
        }
        compared
    }

    /// How many differ.
    pub fn differing(&self, now: &Record) -> u32 {
        let mut differ = 0;
        self.compare(now, &mut |_, _, _| differ += 1);
        differ
    }
}

impl Default for Record {
    fn default() -> Self {
        Self::new()
    }
}

/// The compare in one line: `(kept, now)`.
pub struct Compared<'a>(pub &'a Record, pub &'a Record);

impl fmt::Display for Compared<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        /// The log is small: this many are said, and how many there are in all.
        const SAID: u32 = 10;
        let Self(kept, now) = *self;
        let differ = kept.differing(now);
        let mut said = 0;
        let compared = kept.compare(now, &mut |place, was, is| {
            said += 1;
            if said <= SAID {
                let _ = write!(f, "{place} was {was:04X} now {is:04X}; ");
            }
        });
        // 1F: every chip answered.
        write!(f, "{differ} of {compared} differ from what was kept (chips read {:02X})", now.read)
    }
}

/// What to do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    Nothing,
    /// Load the kept record, and compare if there is one ([`Watch::loaded`]).
    Load,
    /// Read the chips and keep what they hold ([`Watch::kept`]).
    Keep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Load,
    Keep,
    Done,
}

/// When to look: once in a start, well after its first minute, with the display on and the
/// batteries charging or not as they were found.
pub struct Watch {
    stage: Stage,
    on_since_ms: Option<u64>,
    not_before_ms: u64,
    failed: u8,
}

/// The compare: after the boot guard has settled (about 60 s) and the settings may be written (75).
pub const LOOK_MS: u64 = 90_000;
/// The first record of a pair: after some minutes of ordinary running.
pub const KEEP_MS: u64 = 180_000;
/// The panels' supply is still being set just after the display comes on.
const ON_FOR_MS: u64 = 2_000;
const AGAIN_MS: u64 = 10_000;
const TRIES: u8 = 3;

impl Watch {
    pub const fn new() -> Self {
        Self { stage: Stage::Load, on_since_ms: None, not_before_ms: LOOK_MS, failed: 0 }
    }

    /// `good`: the display is on and nothing special is going on. `asked`: the owner wants what
    /// the chips hold now to be kept.
    pub fn due(&mut self, now_ms: u64, good: bool, asked: bool) -> Due {
        if !good {
            self.on_since_ms = None;
            return Due::Nothing;
        }
        let on_since_ms = *self.on_since_ms.get_or_insert(now_ms);
        if now_ms < self.not_before_ms || now_ms - on_since_ms < ON_FOR_MS {
            return Due::Nothing;
        }
        if asked {
            return Due::Keep;
        }
        match self.stage {
            Stage::Load => Due::Load,
            Stage::Keep => Due::Keep,
            Stage::Done => Due::Nothing,
        }
    }

    /// The store was looked in. `None`: it could not be read just now.
    pub fn loaded(&mut self, now_ms: u64, there_is_one: Option<bool>) {
        match there_is_one {
            Some(true) => self.stage = Stage::Done,
            Some(false) => {
                self.stage = Stage::Keep;
                self.not_before_ms = KEEP_MS;
                self.failed = 0;
            }
            None => {
                self.fail(now_ms);
            }
        }
    }

    /// A record was taken and handed to the store, or it was not. `true`: it is over, one way or
    /// the other.
    pub fn kept(&mut self, now_ms: u64, taken: bool) -> bool {
        if taken {
            self.stage = Stage::Done;
            self.failed = 0;
        }
        taken || self.fail(now_ms)
    }

    /// Again in ten seconds, three times in all. `true`: that was the last.
    fn fail(&mut self, now_ms: u64) -> bool {
        self.failed += 1;
        self.not_before_ms = now_ms + AGAIN_MS;
        let last = self.failed >= TRIES;
        if last {
            self.stage = Stage::Done;
            self.failed = 0;
        }
        last
    }
}

impl Default for Watch {
    fn default() -> Self {
        Self::new()
    }
}
