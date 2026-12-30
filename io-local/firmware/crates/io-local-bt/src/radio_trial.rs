//! Two of stock's radio settings that io-local leaves different, each to be tried by itself.
//!
//! Lens's Maintenance chooses them (diagnostics kind 37). Both take effect only as the radio's
//! controller starts, and only once: the choice is one note in the memory that survives a warm
//! restart, it is wiped before it is acted on, and it is never in the storage chip. So a value
//! that turns out bad is gone at the next restart, whatever caused that.
//!
//! 1. The scheduler's lead: bytes 6 and 7 of vendor command FC71 as stock sends them (`03 02`)
//!    rather than io-local's (`A3 01`).
//! 2. Receive gain: stock's three threshold tables, written into the controller's memory, and
//!    its gain-recovery block, by vendor command FCC2.

/// The settings chosen, or in use.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Choice {
    pub lead: bool,
    pub gain: bool,
}

impl Choice {
    pub const fn any(self) -> bool {
        self.lead || self.gain
    }

    /// 1 the lead, 2 the gain.
    pub const fn bits(self) -> u8 {
        self.lead as u8 | (self.gain as u8) << 1
    }

    const fn of(bits: u32) -> Self {
        Self { lead: bits & 1 != 0, gain: bits & 2 != 0 }
    }
}

/// The two words of retained memory the note is kept in.
pub trait Note {
    fn get(&self) -> [u32; 2];
    fn set(&mut self, words: [u32; 2]);
}

/// "RTL" above the choice; the second word is the first one's opposite, so that whatever a
/// cold start leaves in this memory is not taken for a choice.
const MAGIC: u32 = 0x5254_4C00;

/// What the next start is to use.
pub fn chosen(note: &impl Note) -> Choice {
    let [word, check] = note.get();
    if word & !3 == MAGIC && check == !word { Choice::of(word) } else { Choice::default() }
}

/// Choose for the next start; a setting not named stays as it was chosen.
pub fn choose(note: &mut impl Note, lead: Option<bool>, gain: Option<bool>) -> Choice {
    let was = chosen(note);
    let now = Choice { lead: lead.unwrap_or(was.lead), gain: gain.unwrap_or(was.gain) };
    if now != was {
        let word = MAGIC | now.bits() as u32;
        note.set(if now.any() { [word, !word] } else { [0, 0] });
    }
    now
}

/// At the start: the choice, already wiped when this returns.
pub fn take(note: &mut impl Note) -> Choice {
    let choice = chosen(note);
    if note.get() != [0, 0] {
        note.set([0, 0]);
    }
    choice
}

/// Vendor command FC71 and what io-local sends with it.
pub const LEAD_COMMAND: u16 = 0xFC71;

/// FC71's parameters with stock's bytes 6 and 7.
pub fn stock_lead(ours: &[u8]) -> Option<[u8; 16]> {
    let mut params: [u8; 16] = ours.try_into().ok()?;
    params[6] = 0x03;
    params[7] = 0x02;
    Some(params)
}

/// The three tables: where, and stock's values for each (1M, 2M, coded).
pub const GAIN_TABLES: [(&str, u32, [u8; 30]); 3] = [
    ("1M", 0x6800_4706, table([0xAC, 0xAC, 0xB0, 0xB0, 0xB4, 0xB4, 0xB8, 0xB8, 0xBA, 0xBA, 0xC1, 0xC1, 0xC5, 0xC5, 0xE7, 0x7F])),
    ("2M", 0x6800_4724, table([0xB3, 0xB3, 0xB7, 0xB7, 0xBB, 0xBB, 0xBD, 0xBD, 0xC0, 0xC0, 0xC7, 0xC7, 0xCC, 0xCC, 0xE7, 0x7F])),
    ("coded", 0x6800_46E8, table([0xA4, 0xA4, 0xAC, 0xAC, 0xB5, 0xB5, 0xBA, 0xBA, 0xC2, 0xC2, 0xD1, 0xD1, 0xDB, 0xDB, 0xE7, 0x7F])),
];

/// What this controller image starts with in all three.
pub const GAIN_AS_IT_COMES: [u8; 30] =
    table([0xBC, 0xBF, 0xC4, 0xC7, 0xCC, 0xCF, 0xD3, 0xD7, 0xDC, 0xDF, 0xE4, 0xE7, 0xEB, 0xEE, 0xF2, 0xF5]);

const fn table(steps: [u8; 16]) -> [u8; 30] {
    let mut whole = [0x7F; 30];
    let mut at = 0;
    while at < 16 {
        whole[at] = steps[at];
        at += 1;
    }
    whole
}

/// Vendor command FCC2 takes the gain-recovery block as the controller keeps it, there.
pub const RECOVERY_COMMAND: u16 = 0xFCC2;
pub const RECOVERY_AT: u32 = 0x6800_8DC0;
pub const RECOVERY_BLOCK: [u8; 0x32] = [
    0x01, 0, 0, 0, // +00
    0x50, 0, 0, 0, // +04
    0x64, 0, 0, 0, // +08
    0x05, 0, 0, 0, // +0C
    0x60, 0x01, 0, 0, // +10
    0x03, 0x03, 0x9C, 0x9C, // +14
    0, 0, 0, 0, // +18
    0x50, 0, 0, 0, // +1C
    0x64, 0, 0, 0, // +20
    0x03, 0x9C, 0, 0xA6, // +24
    0x50, 0, 0xC8, 0, // +28
    0x01, 0xA6, 20, 0, // +2C
    0x20, 0x03, // +30
];

/// The controller's memory, a byte at a time.
pub trait Memory {
    fn read(&self, at: u32) -> u8;
    fn write(&mut self, at: u32, byte: u8);
}

fn holds(memory: &impl Memory, at: u32, want: &[u8]) -> bool {
    want.iter().enumerate().all(|(i, byte)| memory.read(at + i as u32) == *byte)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gain {
    /// All three tables hold stock's values.
    Written,
    /// The table named does not hold what this controller image starts with. Nothing was written.
    NotAsExpected(&'static str),
    /// The table named did not read back.
    NotTaken(&'static str),
}

/// Write stock's three tables, only if all three hold what they start with.
pub fn write_gain(memory: &mut impl Memory) -> Gain {
    if let Some((name, ..)) = GAIN_TABLES.iter().find(|(_, at, _)| !holds(memory, *at, &GAIN_AS_IT_COMES)) {
        return Gain::NotAsExpected(name);
    }
    for (_, at, values) in &GAIN_TABLES {
        for (i, byte) in values.iter().enumerate() {
            memory.write(at + i as u32, *byte);
        }
    }
    match GAIN_TABLES.iter().find(|(_, at, values)| !holds(memory, *at, values)) {
        Some((name, ..)) => Gain::NotTaken(name),
        None => Gain::Written,
    }
}

/// The controller's memory itself.
pub struct ControllerMemory;

impl Memory for ControllerMemory {
    fn read(&self, at: u32) -> u8 {
        // SAFETY: only addresses in the tables above, in the controller's data memory.
        unsafe { io_local_pac::read8(at) }
    }

    fn write(&mut self, at: u32, byte: u8) {
        // SAFETY: as above.
        unsafe { io_local_pac::write8(at, byte) }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::collections::BTreeMap;
    use std::vec::Vec;

    struct Words([u32; 2], usize);

    impl Note for Words {
        fn get(&self) -> [u32; 2] {
            self.0
        }
        fn set(&mut self, words: [u32; 2]) {
            self.0 = words;
            self.1 += 1;
        }
    }

    #[test]
    fn a_choice_is_used_by_one_start_only() {
        let mut note = Words([0, 0], 0);
        assert_eq!(take(&mut note), Choice::default());
        assert_eq!(choose(&mut note, Some(true), None), Choice { lead: true, gain: false });
        // The first restart uses it; it is gone before anything acts on it.
        assert_eq!(take(&mut note), Choice { lead: true, gain: false });
        assert_eq!(note.0, [0, 0]);
        // The second does not.
        assert_eq!(take(&mut note), Choice::default());
    }

    #[test]
    fn the_two_are_chosen_apart() {
        let mut note = Words([0, 0], 0);
        choose(&mut note, None, Some(true));
        assert_eq!(chosen(&note), Choice { lead: false, gain: true });
        choose(&mut note, Some(true), None);
        assert_eq!(chosen(&note).bits(), 3);
        choose(&mut note, None, Some(false));
        assert_eq!(chosen(&note), Choice { lead: true, gain: false });
        choose(&mut note, Some(false), None);
        assert_eq!(note.0, [0, 0]);
        let writes = note.1;
        choose(&mut note, None, None);
        choose(&mut note, Some(false), Some(false));
        assert_eq!(note.1, writes, "nothing written when nothing changes");
    }

    #[test]
    fn what_a_cold_start_leaves_there_is_not_a_choice() {
        for words in [[u32::MAX; 2], [MAGIC | 3, 0], [MAGIC | 3, MAGIC | 3], [MAGIC | 7, !(MAGIC | 7)], [3, !3]] {
            let mut note = Words(words, 0);
            assert_eq!(take(&mut note), Choice::default(), "{words:08X?}");
            assert_eq!(note.0, [0, 0]);
        }
    }

    #[test]
    fn stocks_lead_changes_two_bytes_only() {
        let ours = crate::rf_init::vendor_params(LEAD_COMMAND).unwrap();
        assert_eq!(ours[6..8], [0xA3, 0x01]);
        let stock = stock_lead(ours).unwrap();
        assert_eq!(stock, [0x3C, 0, 0x3C, 0, 0x3C, 0, 0x03, 0x02, 0x2C, 0, 0x02, 0, 0x04, 0, 0, 0]);
        assert_eq!(stock_lead(&ours[..15]), None);
    }

    /// The controller's memory: what is there, and what was written.
    struct Ram {
        bytes: BTreeMap<u32, u8>,
        writes: Vec<u32>,
        deaf: bool,
    }

    impl Ram {
        fn fresh() -> Self {
            let mut bytes = BTreeMap::new();
            for (_, at, _) in GAIN_TABLES {
                for (i, byte) in GAIN_AS_IT_COMES.iter().enumerate() {
                    bytes.insert(at + i as u32, *byte);
                }
            }
            Self { bytes, writes: Vec::new(), deaf: false }
        }
    }

    impl Memory for Ram {
        fn read(&self, at: u32) -> u8 {
            self.bytes[&at]
        }
        fn write(&mut self, at: u32, byte: u8) {
            self.writes.push(at);
            if !self.deaf {
                self.bytes.insert(at, byte);
            }
        }
    }

    #[test]
    fn the_gain_tables_become_stocks_and_nothing_else_is_written() {
        let mut ram = Ram::fresh();
        assert_eq!(write_gain(&mut ram), Gain::Written);
        assert_eq!(ram.writes.len(), 90);
        for (_, at, values) in GAIN_TABLES {
            assert!(holds(&ram, at, &values));
            assert_eq!(values[14], 0xE7);
            assert!(values[15..].iter().all(|b| *b == 0x7F));
        }
        assert!(ram.writes.iter().all(|at| GAIN_TABLES.iter().any(|(_, from, _)| (*from..from + 30).contains(at))));
        // The first steps, in dBm, as the study read them.
        assert_eq!(GAIN_TABLES[0].2[0] as i8, -84);
        assert_eq!(GAIN_AS_IT_COMES[0] as i8, -68);
    }

    #[test]
    fn a_controller_that_is_not_the_one_expected_is_left_alone() {
        for (name, at, _) in GAIN_TABLES {
            let mut ram = Ram::fresh();
            ram.bytes.insert(at + 29, 0);
            assert_eq!(write_gain(&mut ram), Gain::NotAsExpected(name));
            assert!(ram.writes.is_empty());
        }
        let mut ram = Ram::fresh();
        ram.deaf = true;
        assert_eq!(write_gain(&mut ram), Gain::NotTaken("1M"));
    }

    #[test]
    fn the_recovery_block_is_stocks() {
        let b = &RECOVERY_BLOCK;
        let word = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let half = |at: usize| u16::from_le_bytes(b[at..at + 2].try_into().unwrap());
        assert_eq!((b[0], word(4), word(8), word(0xC), word(0x10)), (1, 0x50, 0x64, 5, 0x160));
        assert_eq!(b[0x14..0x19], [3, 3, 0x9C, 0x9C, 0]);
        assert_eq!((word(0x1C), word(0x20)), (0x50, 0x64));
        assert_eq!(b[0x24..0x28], [3, 0x9C, 0, 0xA6]);
        assert_eq!((half(0x28), half(0x2A), b[0x2C], b[0x2D], half(0x2E), half(0x30)), (0x50, 0xC8, 1, 0xA6, 20, 800));
    }
}
