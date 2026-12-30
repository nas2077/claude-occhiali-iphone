//! A look for a compass (MEMSIC MMC5603NJ), once at the start. It only reads.
//!
//! Stock looks for the chip beside the motion sensor: I2C port 1, address `0x30`, register
//! `0x39` (the product ID) must read `0x10`. A published teardown of this hardware lists no
//! compass, so the answer expected here is "none"; the look is to be sure of it on the device.
//!
//! Nothing is written to any register. Reading a register puts its number on the bus and then
//! reads one byte back; a chip that is not there does not answer its address (`Nack`), and the
//! bus gives up on its own within about 12 ms (`Timeout`).

use io_local_hal::i2c::{I2cBus, I2cError};

/// The only bus the look may use: the one the motion sensor is on, where stock looks too.
/// Never bus 0: there the status light's driver (AW21104) answers at the same address `0x30`,
/// and it is not a compass.
pub const MAG_PROBE_BUS: I2cBus = I2cBus::Bus1;
/// The MMC5603NJ's 7-bit address.
pub const MAG_ADDR_MMC5603NJ: u8 = 0x30;
/// Product ID register; an MMC5603NJ reads `0x10` here.
pub const MAG_REG_PRODUCT_ID: u8 = 0x39;
/// Status register (read only).
pub const MAG_REG_STATUS: u8 = 0x18;
/// What an MMC5603NJ's product ID register reads.
pub const MAG_PRODUCT_ID_MMC5603NJ: u8 = 0x10;

/// What the look found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MagProbe {
    /// Something answered at the address. `status` is `None` if the second read failed.
    Answered { id: u8, status: Option<u8> },
    /// Nothing answered its address.
    Nack,
    /// The bus gave up waiting.
    Timeout,
    /// The bus could not be used at all.
    BusError,
}

impl MagProbe {
    /// Look once. `read_reg(register)` reads one register of the chip at [`MAG_ADDR_MMC5603NJ`]
    /// on [`MAG_PROBE_BUS`]. The ID is asked for at most twice (one more try after a failure);
    /// only if it is answered is the status read, once.
    pub fn look(mut read_reg: impl FnMut(u8) -> Result<u8, I2cError>) -> Self {
        let id = match read_reg(MAG_REG_PRODUCT_ID) {
            Ok(id) => Ok(id),
            Err(_) => read_reg(MAG_REG_PRODUCT_ID),
        };
        match id {
            Ok(id) => MagProbe::Answered { id, status: read_reg(MAG_REG_STATUS).ok() },
            Err(I2cError::Nack) => MagProbe::Nack,
            Err(I2cError::Timeout) => MagProbe::Timeout,
            Err(_) => MagProbe::BusError,
        }
    }

    /// As one number that is never 0, to be kept in an atomic (0 there: not looked yet).
    pub const fn to_bits(self) -> u32 {
        match self {
            MagProbe::Answered { id, status: Some(status) } => 0x0100_0000 | (id as u32) << 8 | status as u32,
            MagProbe::Answered { id, status: None } => 0x0200_0000 | (id as u32) << 8,
            MagProbe::Nack => 0x0300_0000,
            MagProbe::Timeout => 0x0400_0000,
            MagProbe::BusError => 0x0500_0000,
        }
    }

    /// Back from [`Self::to_bits`]; `None` for 0 or anything else it never gives.
    pub const fn from_bits(bits: u32) -> Option<Self> {
        let id = (bits >> 8) as u8;
        match bits >> 24 {
            1 => Some(MagProbe::Answered { id, status: Some(bits as u8) }),
            2 => Some(MagProbe::Answered { id, status: None }),
            3 => Some(MagProbe::Nack),
            4 => Some(MagProbe::Timeout),
            5 => Some(MagProbe::BusError),
            _ => None,
        }
    }
}

impl core::fmt::Display for MagProbe {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            MagProbe::Answered { id, status: Some(status) } => {
                write!(f, "[MAG] 0x{:02X} id=0x{:02X} status=0x{:02X}", MAG_ADDR_MMC5603NJ, id, status)
            }
            MagProbe::Answered { id, status: None } => {
                write!(f, "[MAG] 0x{:02X} id=0x{:02X} status=not read", MAG_ADDR_MMC5603NJ, id)
            }
            MagProbe::Nack => f.write_str("[MAG] none (Nack)"),
            MagProbe::Timeout => f.write_str("[MAG] none (Timeout)"),
            MagProbe::BusError => f.write_str("[MAG] none (bus error)"),
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::format;
    use std::vec::Vec;

    use super::*;

    /// Looks with the given answers in turn and returns what was found and the registers asked for.
    fn look(answers: &[Result<u8, I2cError>]) -> (MagProbe, Vec<u8>) {
        let mut asked = Vec::new();
        let mut answers = answers.iter();
        let found = MagProbe::look(|reg| {
            asked.push(reg);
            *answers.next().expect("asked more often than allowed")
        });
        (found, asked)
    }

    #[test]
    fn the_look_is_on_the_motion_sensors_bus_and_never_the_status_lights() {
        assert_eq!(MAG_PROBE_BUS, I2cBus::Bus1);
        assert_ne!(MAG_PROBE_BUS, I2cBus::Bus0);
    }

    #[test]
    fn a_chip_that_answers_is_asked_its_id_then_its_status() {
        let (found, asked) = look(&[Ok(0x10), Ok(0x50)]);
        assert_eq!(found, MagProbe::Answered { id: MAG_PRODUCT_ID_MMC5603NJ, status: Some(0x50) });
        assert_eq!(asked, [0x39, 0x18]);
        assert_eq!(format!("{found}"), "[MAG] 0x30 id=0x10 status=0x50");
    }

    #[test]
    fn no_chip_is_asked_twice_and_no_more() {
        let (found, asked) = look(&[Err(I2cError::Nack), Err(I2cError::Nack)]);
        assert_eq!(found, MagProbe::Nack);
        assert_eq!(asked, [0x39, 0x39]);
        assert_eq!(format!("{found}"), "[MAG] none (Nack)");

        let (found, asked) = look(&[Err(I2cError::Timeout), Err(I2cError::Timeout)]);
        assert_eq!(found, MagProbe::Timeout);
        assert_eq!(asked, [0x39, 0x39]);
        assert_eq!(format!("{found}"), "[MAG] none (Timeout)");
    }

    #[test]
    fn an_answer_on_the_second_try_counts_and_a_lost_status_is_said() {
        let (found, asked) = look(&[Err(I2cError::Timeout), Ok(0x10), Err(I2cError::Nack)]);
        assert_eq!(found, MagProbe::Answered { id: 0x10, status: None });
        assert_eq!(asked, [0x39, 0x39, 0x18]);
        assert_eq!(format!("{found}"), "[MAG] 0x30 id=0x10 status=not read");
    }

    #[test]
    fn what_was_found_survives_being_kept_as_a_number() {
        for found in [
            MagProbe::Answered { id: 0x10, status: Some(0x00) },
            MagProbe::Answered { id: 0x00, status: Some(0xFF) },
            MagProbe::Answered { id: 0x10, status: None },
            MagProbe::Nack,
            MagProbe::Timeout,
            MagProbe::BusError,
        ] {
            assert_ne!(found.to_bits(), 0);
            assert_eq!(MagProbe::from_bits(found.to_bits()), Some(found));
        }
        assert_eq!(MagProbe::from_bits(0), None);
    }
}
