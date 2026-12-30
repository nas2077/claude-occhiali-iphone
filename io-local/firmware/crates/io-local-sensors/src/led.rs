//! The status light: an `AW21104` on I2C bus 0, driven the way the stock firmware drives it.
//!
//! Read out of Strix OS 1.0.8.22 (`aw21104_init` and its "apply effect" routine). The chip is
//! not a plain four-channel dimmer: a small program engine sets the brightness, and the colour
//! comes from one current register per channel.
//!
//! - `0x01` bit 0 switches the chip on. Stock also sets bit 1.
//! - `0x02` and `0x03` stop, load and start the engine; `0x04 = 0x55` puts all four outputs on it.
//! - `0x11..=0x14` are the currents, in the order blue, green, red, white.
//! - `0x20..` holds the engine's program. `40 FF 00 00` is "full, and stay there", a steady
//!   light; `40 00 00 00` is off. Stock's breathing lights are longer programs in the same place.
//! - Pin `0x50` powers the chip and is driven high first.
//!
//! The boot loader leaves a white breathing program loaded. Switching the chip on without
//! loading another one plays it again, so every colour here loads its own program.

use io_local_hal::i2c::{BesI2c, I2cError};
use io_local_pac::i2c_addr;

pub const EXPECTED_CHIP_ID: u8 = 0x40;

const REG_CHIP_ID: u8 = 0x00;
const REG_ENABLE: u8 = 0x01;
const REG_ENGINE_RUN: u8 = 0x02;
const REG_ENGINE_MODE: u8 = 0x03;
const REG_LED_MAP: u8 = 0x04;
const REG_CURRENTS: u8 = 0x11;
const REG_RESET: u8 = 0x16;
const REG_PROGRAM: u8 = 0x20;

const ENABLE_ON: u8 = 0x01;
const ENABLE_AT_START: u8 = 0x03;
const MAP_ALL_TO_ENGINE: u8 = 0x55;
const MODE_LOAD: u8 = 0x15;
const MODE_RUN: u8 = 0x20;
const RUN_ENGINE: u8 = 0x20;
const POWER_PIN: u8 = 0x50;

/// Amber, as stock shows while charging (its middle brightness), as red, green, blue currents.
pub const AMBER: (u8, u8, u8) = (29, 17, 0);
/// Green, as stock shows when the batteries are full.
pub const GREEN: (u8, u8, u8) = (0, 17, 0);
/// The recording light: the white light alone, steady, as stock shows while it records
/// (its effect 4). This is the one number that sets how bright it is and what it costs.
///
/// Stock has six levels for it, chosen by the wearer or from the light around: 3, 5, 10, 27,
/// 35, 50. Each unit is 0.1 mA through the light (the chip's data sheet), so stock's dimmest,
/// used here, is 0.3 mA; the chip itself takes about 0.8 mA more whenever any light is on
/// (0.3 to 1.2), and about a microamp when none is. 0 here means no recording light.
pub const RECORDING_WHITE: u8 = 0;

trait LedBus {
    fn read_reg(&self, addr: u8, reg: u8) -> Result<u8, I2cError>;
    fn write(&self, addr: u8, bytes: &[u8]) -> Result<(), I2cError>;
    fn power_on(&self);
    fn pause_us(&self, us: u32);
}

impl LedBus for BesI2c {
    #[inline]
    fn read_reg(&self, addr: u8, reg: u8) -> Result<u8, I2cError> {
        BesI2c::read_reg(self, addr, reg)
    }

    #[inline]
    fn write(&self, addr: u8, bytes: &[u8]) -> Result<(), I2cError> {
        BesI2c::write(self, addr, bytes)
    }

    #[inline]
    fn power_on(&self) {
        io_local_hal::gpio::set_output(POWER_PIN, true);
    }

    #[inline]
    fn pause_us(&self, us: u32) {
        io_local_hal::time::delay_us(us);
    }
}

pub struct StatusLed {
    addr: u8,
    chip_id: u8,
    enabled: bool,
    /// Red, green, blue, white.
    channels: [u8; 4],
}

impl StatusLed {
    pub fn init(i2c: &BesI2c) -> Result<Self, I2cError> {
        Self::init_with(i2c)
    }

    fn init_with<B: LedBus>(i2c: &B) -> Result<Self, I2cError> {
        let addr = i2c_addr::STATUS_LED_AW21104;
        i2c.power_on();
        i2c.pause_us(2_000);
        let chip_id = i2c.read_reg(addr, REG_CHIP_ID)?;
        if chip_id != EXPECTED_CHIP_ID {
            return Err(I2cError::Nack);
        }
        // Stock's start: reset, switch on, then three settings it changes from their defaults.
        i2c.write(addr, &[REG_RESET, 0xFF])?;
        i2c.pause_us(2_000);
        let on = i2c.read_reg(addr, REG_ENABLE)?;
        i2c.write(addr, &[REG_ENABLE, on | ENABLE_AT_START])?;
        i2c.pause_us(2_000);
        let v = i2c.read_reg(addr, 0x07)?;
        i2c.write(addr, &[0x07, v | 0x1F])?;
        let v = i2c.read_reg(addr, 0x05)?;
        i2c.write(addr, &[0x05, (v & !0x03) | 0x01])?;
        let v = i2c.read_reg(addr, 0x06)?;
        i2c.write(addr, &[0x06, (v & !0x07) | 0x20])?;

        let mut led = Self {
            addr,
            chip_id,
            enabled: true,
            channels: [0; 4],
        };
        led.set_rgbw_with(i2c, 0, 0, 0, 0)?;
        Ok(led)
    }

    #[inline]
    pub const fn chip_id(&self) -> u8 {
        self.chip_id
    }

    /// Whether the chip is switched on. It is switched off whenever the light is dark.
    #[inline]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    #[inline]
    pub const fn current_rgb(&self) -> (u8, u8, u8) {
        (self.channels[0], self.channels[1], self.channels[2])
    }

    /// A steady colour. Each value is that channel's current, in stock's units; stock uses 3 to 50.
    pub fn set_rgb(&mut self, i2c: &BesI2c, r: u8, g: u8, b: u8) -> Result<(), I2cError> {
        self.set_rgbw_with(i2c, r, g, b, 0)
    }

    /// A steady colour with the fourth, white, light as well.
    pub fn set_rgbw(&mut self, i2c: &BesI2c, r: u8, g: u8, b: u8, w: u8) -> Result<(), I2cError> {
        self.set_rgbw_with(i2c, r, g, b, w)
    }

    pub fn off(&mut self, i2c: &BesI2c) -> Result<(), I2cError> {
        self.set_rgbw_with(i2c, 0, 0, 0, 0)
    }

    fn set_rgbw_with<B: LedBus>(&mut self, i2c: &B, r: u8, g: u8, b: u8, w: u8) -> Result<(), I2cError> {
        let addr = self.addr;
        let dark = [r, g, b, w] == [0; 4];
        if !self.enabled {
            if dark {
                return Ok(());
            }
            let on = i2c.read_reg(addr, REG_ENABLE)?;
            i2c.write(addr, &[REG_ENABLE, on | ENABLE_ON])?;
            i2c.pause_us(2_000);
            self.enabled = true;
        }

        // Stop the engine, set the currents, load a program that holds one level, start it.
        i2c.write(addr, &[REG_ENGINE_RUN, 0x00])?;
        i2c.write(addr, &[REG_ENGINE_MODE, 0x00])?;
        i2c.write(addr, &[REG_LED_MAP, MAP_ALL_TO_ENGINE])?;
        i2c.write(addr, &[REG_CURRENTS, b, g, r, w])?;
        i2c.write(addr, &[REG_ENGINE_RUN, 0x00])?;
        i2c.write(addr, &[REG_ENGINE_MODE, 0x00])?;
        i2c.write(addr, &[REG_ENGINE_MODE, MODE_LOAD])?;
        i2c.pause_us(300);
        let level = if dark { 0x00 } else { 0xFF };
        i2c.write(addr, &[REG_PROGRAM, 0x40, level, 0x00, 0x00])?;
        i2c.write(addr, &[REG_ENGINE_MODE, MODE_RUN])?;
        i2c.pause_us(300);
        i2c.write(addr, &[REG_ENGINE_RUN, RUN_ENGINE])?;
        self.channels = [r, g, b, w];

        if dark {
            let on = i2c.read_reg(addr, REG_ENABLE)?;
            i2c.write(addr, &[REG_ENABLE, on & !ENABLE_ON])?;
            self.enabled = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use core::cell::RefCell;
    use std::vec::Vec;

    /// A chip that remembers its registers and every write, in order.
    struct Chip {
        id: u8,
        regs: RefCell<[u8; 256]>,
        writes: RefCell<Vec<Vec<u8>>>,
        powered: RefCell<bool>,
    }

    impl Chip {
        fn new(id: u8) -> Self {
            Self {
                id,
                regs: RefCell::new([0; 256]),
                writes: RefCell::new(Vec::new()),
                powered: RefCell::new(false),
            }
        }

        fn take(&self) -> Vec<Vec<u8>> {
            core::mem::take(&mut *self.writes.borrow_mut())
        }

        fn reg(&self, reg: u8) -> u8 {
            self.regs.borrow()[reg as usize]
        }
    }

    impl LedBus for Chip {
        fn read_reg(&self, addr: u8, reg: u8) -> Result<u8, I2cError> {
            assert_eq!(addr, i2c_addr::STATUS_LED_AW21104);
            assert!(*self.powered.borrow(), "read before the chip was powered");
            Ok(if reg == REG_CHIP_ID { self.id } else { self.reg(reg) })
        }

        fn write(&self, addr: u8, bytes: &[u8]) -> Result<(), I2cError> {
            assert_eq!(addr, i2c_addr::STATUS_LED_AW21104);
            let mut regs = self.regs.borrow_mut();
            for (i, value) in bytes[1..].iter().enumerate() {
                regs[bytes[0] as usize + i] = *value;
            }
            self.writes.borrow_mut().push(bytes.to_vec());
            Ok(())
        }

        fn power_on(&self) {
            *self.powered.borrow_mut() = true;
        }

        fn pause_us(&self, _us: u32) {}
    }

    #[test]
    fn another_chip_at_the_address_is_refused() {
        assert!(StatusLed::init_with(&Chip::new(0x12)).is_err());
    }

    #[test]
    fn starting_follows_stock_and_ends_dark_with_the_chip_off() {
        let chip = Chip::new(EXPECTED_CHIP_ID);
        let led = StatusLed::init_with(&chip).unwrap();
        let writes = chip.take();
        assert_eq!(writes[0], [REG_RESET, 0xFF]);
        assert_eq!(writes[1], [REG_ENABLE, 0x03]);
        assert_eq!(writes[2], [0x07, 0x1F]);
        assert_eq!(writes[3], [0x05, 0x01]);
        assert_eq!(writes[4], [0x06, 0x20]);
        assert!(!led.is_enabled());
        assert_eq!(chip.reg(REG_ENABLE) & ENABLE_ON, 0);
        assert_eq!(&chip.regs.borrow()[0x20..0x24], &[0x40, 0x00, 0x00, 0x00]);
    }

    #[test]
    fn a_colour_loads_a_steady_program_so_the_boot_loaders_breathing_cannot_play() {
        let chip = Chip::new(EXPECTED_CHIP_ID);
        let mut led = StatusLed::init_with(&chip).unwrap();
        chip.take();
        // What the boot loader leaves behind: a breathing program.
        chip.regs.borrow_mut()[0x20..0x24].copy_from_slice(&[0x40, 0x00, 0x02, 0x7F]);

        let (r, g, b) = AMBER;
        led.set_rgbw_with(&chip, r, g, b, 0).unwrap();
        assert_eq!(
            chip.take(),
            [
                std::vec![REG_ENABLE, 0x03],
                std::vec![REG_ENGINE_RUN, 0x00],
                std::vec![REG_ENGINE_MODE, 0x00],
                std::vec![REG_LED_MAP, 0x55],
                std::vec![REG_CURRENTS, 0, 17, 29, 0],
                std::vec![REG_ENGINE_RUN, 0x00],
                std::vec![REG_ENGINE_MODE, 0x00],
                std::vec![REG_ENGINE_MODE, 0x15],
                std::vec![REG_PROGRAM, 0x40, 0xFF, 0x00, 0x00],
                std::vec![REG_ENGINE_MODE, 0x20],
                std::vec![REG_ENGINE_RUN, 0x20],
            ]
        );
        assert!(led.is_enabled());
        assert_eq!(led.current_rgb(), AMBER);
    }

    #[test]
    fn the_recording_light_is_the_white_current_alone_and_dark_puts_the_chip_in_standby() {
        let chip = Chip::new(EXPECTED_CHIP_ID);
        let mut led = StatusLed::init_with(&chip).unwrap();
        led.set_rgbw_with(&chip, 0, 0, 0, 3).unwrap();
        // Blue, green, red, white: stock's effect 4 at its first level.
        assert_eq!(&chip.regs.borrow()[0x11..0x15], &[0, 0, 0, 3]);
        assert_eq!(&chip.regs.borrow()[0x20..0x24], &[0x40, 0xFF, 0x00, 0x00]);
        assert_eq!(chip.reg(REG_ENABLE) & ENABLE_ON, ENABLE_ON);

        // Stock's low power mode: the dark program, then the chip's enable bit cleared.
        led.set_rgbw_with(&chip, 0, 0, 0, 0).unwrap();
        assert_eq!(chip.reg(REG_ENABLE) & ENABLE_ON, 0);
        assert!(!led.is_enabled());
    }

    #[test]
    fn green_uses_only_the_green_current_and_dark_switches_the_chip_off() {
        let chip = Chip::new(EXPECTED_CHIP_ID);
        let mut led = StatusLed::init_with(&chip).unwrap();
        let (r, g, b) = GREEN;
        led.set_rgbw_with(&chip, r, g, b, 0).unwrap();
        assert_eq!(&chip.regs.borrow()[0x11..0x15], &[0, 17, 0, 0]);

        led.set_rgbw_with(&chip, 0, 0, 0, 0).unwrap();
        assert_eq!(&chip.regs.borrow()[0x11..0x15], &[0, 0, 0, 0]);
        assert_eq!(&chip.regs.borrow()[0x20..0x24], &[0x40, 0x00, 0x00, 0x00]);
        assert_eq!(chip.reg(REG_ENABLE) & ENABLE_ON, 0);
        assert!(!led.is_enabled());

        // Dark again while already dark touches nothing.
        chip.take();
        led.set_rgbw_with(&chip, 0, 0, 0, 0).unwrap();
        assert!(chip.take().is_empty());
    }
}
