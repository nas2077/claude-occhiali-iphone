//! "Read radio and battery values" in Lens's Maintenance, the batteries' half: what each
//! MAX17335 holds, read and logged. The words it stores for good (0x180 to 0x1EF: its charging
//! profile and protection) are at the chip's second address, 0x0B on the left and 0x4B on the
//! right; the rest at 0x36 and 0x76. Nothing here can write: protection is not lifted.

use core::fmt::Write as _;

use heapless::String;

use crate::care::Gauge;

/// The registers of the first page that are read.
pub const MAIN: [u16; 11] = [0x00, 0x01, 0x02, 0x03, 0x0B, 0x28, 0x2A, 0xAB, 0xAC, 0xAF, 0xD9];
/// The stored words.
pub const STORED: core::ops::Range<u16> = 0x180..0x1F0;
const PER_LINE: usize = 16;

/// A [`Gauge`] that can only be read.
struct ReadOnly<'a, G: Gauge>(&'a mut G);

impl<G: Gauge> ReadOnly<'_, G> {
    fn read(&mut self, reg: u16) -> Option<u16> {
        self.0.read(reg).ok()
    }
}

fn put(line: &mut String<120>, word: Option<u16>) {
    let _ = match word {
        Some(word) => write!(line, " {word:04X}"),
        None => line.push_str(" ----").map_err(|_| core::fmt::Error),
    };
}

/// Read one battery's chip and give each line to `say`; how many lines.
pub fn read(side: &str, gauge: &mut impl Gauge, mut say: impl FnMut(&str)) -> u32 {
    let mut gauge = ReadOnly(gauge);
    let mut line = String::<120>::new();
    let _ = write!(line, "[PROBE] {side}");
    for reg in MAIN {
        let _ = write!(line, " {reg:02X}=");
        match gauge.read(reg) {
            Some(word) => {
                let _ = write!(line, "{word:04X}");
            }
            None => {
                let _ = line.push_str("----");
            }
        }
    }
    say(&line);
    let mut lines = 1;
    for from in STORED.step_by(PER_LINE) {
        line.clear();
        let _ = write!(line, "[PROBE] {side} {from:03X}:");
        for reg in from..from + PER_LINE as u16 {
            put(&mut line, gauge.read(reg));
        }
        say(&line);
        lines += 1;
    }
    lines
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::string::{String as Text, ToString};
    use std::vec::Vec;

    #[derive(Default)]
    struct Chip {
        read: Vec<u16>,
        writes: usize,
        dead: Option<u16>,
    }

    impl Gauge for Chip {
        fn read(&mut self, reg: u16) -> Result<u16, ()> {
            self.read.push(reg);
            if self.dead == Some(reg) { Err(()) } else { Ok(reg | 0x5000) }
        }

        fn write(&mut self, _reg: u16, _value: u16) -> Result<(), ()> {
            self.writes += 1;
            Ok(())
        }
    }

    #[test]
    fn it_reads_the_listed_registers_once_each_and_writes_nothing() {
        let mut chip = Chip::default();
        let mut said: Vec<Text> = Vec::new();
        assert_eq!(read("L", &mut chip, |line| said.push(line.to_string())), 8);
        assert_eq!(chip.writes, 0);
        let want: Vec<u16> = MAIN.into_iter().chain(STORED).collect();
        assert_eq!(chip.read, want);
        assert_eq!(chip.read.len(), 11 + 112);
        assert!(said[0].starts_with("[PROBE] L 00=5000 01=5001"), "{}", said[0]);
        assert!(said[0].ends_with("D9=50D9"));
        assert!(said[1].starts_with("[PROBE] L 180: 5180 5181"));
        assert!(said[7].ends_with(" 51EF"));
        assert!(said.iter().all(|line| line.len() <= 110));
    }

    #[test]
    fn a_word_that_does_not_answer_is_left_open() {
        let mut chip = Chip { dead: Some(0x1D0), ..Default::default() };
        let mut said: Vec<Text> = Vec::new();
        read("R", &mut chip, |line| said.push(line.to_string()));
        assert!(said[6].starts_with("[PROBE] R 1D0: ---- 51D1"), "{}", said[6]);
        assert_eq!(chip.writes, 0);
    }
}
