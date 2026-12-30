//! "Read radio and battery values" in Lens's Maintenance, the radio's half: what the radio's
//! controller and the factory record hold, read and logged. Nothing here can write: the one
//! thing it is given ([`Peek`]) only reads.

use core::fmt::Write as _;

use heapless::String;

use crate::radio_trial::{GAIN_TABLES, RECOVERY_AT, RECOVERY_BLOCK};

/// A line of the log.
pub type Line = String<160>;

/// Reads, and nothing else.
pub trait Peek {
    /// The word at `addr` (a multiple of four), `None` if nothing answered there.
    fn word(&mut self, addr: u32) -> Option<u32>;
    /// A register of the power chip.
    fn pmu(&mut self, reg: u16) -> Option<u16>;
}

/// The factory record: which version, and where its own crystal trim is in versions 1 and 2.
const FACTORY: u32 = io_local_pac::mem::FACTORY_CALIB_BASE;
/// A second trim, and the byte that is 1 when stock uses it.
const TRIM_2: u32 = FACTORY + 0x80E;
const TRIM_2_FLAG: u32 = FACTORY + 0x819;
/// The scheduler's lead (byte 6 of command FC71) and where the controller keeps byte 7.
pub const LEAD_AT: u32 = 0x6800_997C;
pub const LEAD_BYTE_7_AT: u32 = 0x6800_9D78;
const MODEM_WORD: u32 = 0x6D04_0C7C;
/// The slow crystal's trim.
const PMU_SLOW_TRIM: u16 = 0x6F;

fn byte(peek: &mut impl Peek, at: u32) -> Option<u8> {
    peek.word(at & !3).map(|word| word.to_le_bytes()[(at & 3) as usize])
}

fn half(peek: &mut impl Peek, at: u32) -> Option<u16> {
    Some(u16::from_le_bytes([byte(peek, at)?, byte(peek, at + 1)?]))
}

fn bytes(peek: &mut impl Peek, name: &str, at: u32, count: u32, line: &mut Line) {
    line.clear();
    let _ = write!(line, "[PROBE] {name} {at:08X}:");
    let mut held = None;
    for addr in at..at + count {
        if held.is_none_or(|(from, _)| from != addr & !3) {
            held = Some((addr & !3, peek.word(addr & !3)));
        }
        match held.and_then(|(_, word)| word) {
            Some(word) => {
                let _ = write!(line, "{}{:02X}", if (addr - at) % 4 == 0 { " " } else { "" }, word.to_le_bytes()[(addr & 3) as usize]);
            }
            None => {
                let _ = line.push_str(" not readable");
                return;
            }
        }
    }
}

/// Read everything and give each line to `say`; how many lines. `asleep`: the controller may
/// be asleep, and its memory is then not touched.
pub fn read(peek: &mut impl Peek, asleep: bool, mut say: impl FnMut(&str)) -> u32 {
    let mut line = Line::new();
    let mut lines = 0;
    let mut tell = |line: &str| {
        lines += 1;
        say(line);
    };

    // The record is also what the pairing keys are made from: what the trims are is not said,
    // only which there are and whether they agree.
    let trim_at = match peek.word(FACTORY) {
        Some(0x0001_BA80) => Some(FACTORY + 0x124),
        Some(0x0002_BA80) => Some(FACTORY + 0x250),
        _ => None,
    };
    let first = trim_at.and_then(|at| half(peek, at)).filter(|trim| *trim != 0 && *trim != 0xFFFF);
    let second = half(peek, TRIM_2);
    let flag = byte(peek, TRIM_2_FLAG);
    let _ = write!(
        line,
        "[PROBE] crystal trim: record's own {}, second one's flag {}, the two {}",
        if first.is_some() { "there" } else { "missing" },
        match flag {
            Some(1) => "set",
            Some(_) => "not set",
            None => "not readable",
        },
        match (first, second) {
            (Some(first), Some(second)) if first & 0x1FF == second & 0x1FF => "same",
            (Some(_), Some(_)) => "different",
            _ => "not compared",
        }
    );
    tell(&line);

    line.clear();
    let _ = match peek.pmu(PMU_SLOW_TRIM) {
        Some(trim) => write!(line, "[PROBE] slow crystal trim PMU 6F: {trim:04X}"),
        None => write!(line, "[PROBE] slow crystal trim PMU 6F: not readable"),
    };
    tell(&line);

    if asleep {
        tell("[PROBE] controller memory: skipped, the controller may be asleep");
    } else {
        for (name, at, _) in GAIN_TABLES {
            bytes(peek, name, at, 30, &mut line);
            tell(&line);
        }
        bytes(peek, "recovery", RECOVERY_AT, RECOVERY_BLOCK.len() as u32, &mut line);
        tell(&line);
        bytes(peek, "FC71 byte 6", LEAD_AT, 1, &mut line);
        tell(&line);
        bytes(peek, "FC71 byte 7", LEAD_BYTE_7_AT, 1, &mut line);
        tell(&line);
        bytes(peek, "modem", MODEM_WORD, 4, &mut line);
        tell(&line);
    }
    tell("[PROBE] skipped, as reading them needs a write: efuse trim, RF 3010 102F 1047");
    lines
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::string::{String as Text, ToString};
    use std::vec::Vec;

    /// `Peek` has no way to write; this keeps the list of what was read.
    #[derive(Default)]
    struct Chip {
        read: Vec<u32>,
        pmu: Vec<u16>,
        gone: Option<u32>,
        flag: u8,
        second: u16,
    }

    impl Peek for Chip {
        fn word(&mut self, addr: u32) -> Option<u32> {
            assert_eq!(addr & 3, 0);
            self.read.push(addr);
            if self.gone == Some(addr) {
                return None;
            }
            Some(match addr {
                0x30FF_C000 => 0x0002_BA80,
                0x30FF_C250 => 0x0000_0123,
                // +0x80E is the word's upper half; +0x819 its second byte.
                0x30FF_C80C => (self.second as u32) << 16,
                0x30FF_C818 => (self.flag as u32) << 8,
                0x6800_997C => 0xEEEE_EEA3,
                _ => 0x0302_0100,
            })
        }

        fn pmu(&mut self, reg: u16) -> Option<u16> {
            self.pmu.push(reg);
            Some(0x0080)
        }
    }

    fn run(chip: &mut Chip, asleep: bool) -> Vec<Text> {
        let mut said = Vec::new();
        let lines = read(chip, asleep, |line| said.push(line.to_string()));
        assert_eq!(lines as usize, said.len());
        for line in &said {
            assert!(line.starts_with("[PROBE] "), "{line}");
        }
        said
    }

    #[test]
    fn it_reads_what_the_study_lists_and_nothing_else() {
        let mut chip = Chip { flag: 1, second: 0x0123, ..Default::default() };
        let said = run(&mut chip, false);
        let mut want: Vec<u32> = std::vec![0x30FF_C000, 0x30FF_C250, 0x30FF_C80C, 0x30FF_C818, 0x6800_997C, 0x6800_9D78, 0x6D04_0C7C];
        for (at, size) in [(0x6800_4706u32, 30u32), (0x6800_4724, 30), (0x6800_46E8, 30), (0x6800_8DC0, 0x32)] {
            want.extend((at..at + size).map(|a| a & !3));
        }
        want.sort();
        want.dedup();
        chip.read.sort();
        chip.read.dedup();
        assert_eq!(chip.read, want);
        assert_eq!(chip.pmu, [0x6F]);
        assert_eq!(said[0], "[PROBE] crystal trim: record's own there, second one's flag set, the two same");
        // The table begins in the middle of a word.
        assert!(said[2].starts_with("[PROBE] 1M 68004706: 02030001 02030001"), "{}", said[2]);
        assert_eq!(said[6], "[PROBE] FC71 byte 6 6800997C: A3");
        assert!(said.iter().all(|line| !line.contains("0123")), "the record's values are not said");
    }

    #[test]
    fn a_sleeping_controller_is_not_touched() {
        let mut chip = Chip::default();
        let said = run(&mut chip, true);
        assert!(chip.read.iter().all(|at| *at >> 24 == 0x30));
        assert!(said.iter().any(|line| line.contains("asleep")));
        assert!(said[0].contains("flag not set, the two different"));
    }

    #[test]
    fn what_does_not_answer_is_said() {
        let mut chip = Chip { gone: Some(0x6800_8DC0), ..Default::default() };
        let said = run(&mut chip, false);
        assert!(said.iter().any(|line| line == "[PROBE] recovery 68008DC0: not readable"));
        let mut chip = Chip { gone: Some(0x30FF_C000), ..Default::default() };
        assert!(run(&mut chip, false)[0].contains("missing"));
    }

    #[test]
    fn the_longest_line_is_whole() {
        let mut line = Line::new();
        bytes(&mut Chip::default(), "recovery", RECOVERY_AT, 0x32, &mut line);
        assert_eq!(line.len(), "[PROBE] recovery 68008DC0:".len() + 100 + 13);
    }
}
