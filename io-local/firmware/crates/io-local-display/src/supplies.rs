//! What the chips that supply the panels hold, for the log when the panels do not answer, or when
//! something differs from what was kept (`io_local_sensors::held`). Only ever reads.

use core::fmt;

use io_local_hal::i2c::{BesI2c, I2cBus};
use io_local_hal::{ispi, log_println};

/// The boost converter stock calls SC8315.
const BOOST: u8 = 0x75;
/// The first words of the PMU's lines: the switches of its rails, and their levels.
const PMU_LINES: [u16; 2] = [0x000, 0x080];
const PMU_LINE: usize = 16;

/// Values as read, in order; `--` from the first that did not answer.
struct Row<'a, T>(&'a [Option<T>]);

impl<T: fmt::UpperHex> fmt::Display for Row<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let width = core::mem::size_of::<T>() * 2;
        for value in self.0 {
            match value {
                Some(value) => write!(f, " {value:0width$X}")?,
                None => return f.write_str(" --"),
            }
        }
        Ok(())
    }
}

/// Read `N` in order, and no further than the first that does not answer: each one that does not
/// costs the bus's whole time limit.
fn row<T: Copy, const N: usize>(mut read: impl FnMut(u8) -> Option<T>) -> [Option<T>; N] {
    let mut out = [None; N];
    for (at, slot) in out.iter_mut().enumerate() {
        *slot = read(at as u8);
        if slot.is_none() {
            break;
        }
    }
    out
}

/// Three lines. The panels' own supply chip is left out: it answers only while its enable pin is
/// high, which it is not before the panels have answered.
pub fn tell() {
    let bus = BesI2c::new(I2cBus::Bus2);
    let boost: [Option<u8>; 8] = row(|reg| bus.read_reg(BOOST, reg).ok());
    log_println!("[HELD] chip 75 from 00:{}", Row(&boost));
    for from in PMU_LINES {
        let words: [Option<u16>; PMU_LINE] = row(|n| ispi::try_read_reg(ispi::SLAVE_PMU, from + u16::from(n)));
        log_println!("[HELD] PMU from {:03X}:{}", from, Row(&words));
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::string::ToString;

    #[test]
    fn reading_stops_at_the_first_that_does_not_answer() {
        let mut asked = 0;
        let bytes: [Option<u8>; 6] = row(|reg| {
            asked += 1;
            (reg < 2).then_some(reg + 9)
        });
        assert_eq!(asked, 3);
        assert_eq!(Row(&bytes).to_string(), " 09 0A --");
        assert_eq!(Row(&[Some(0x18F0u16), Some(7)]).to_string(), " 18F0 0007");
    }
}
