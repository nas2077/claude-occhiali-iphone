//! The compass (MEMSIC MMC5603NJ): start it, and take one reading at a time.
//!
//! The chip sits beside the motion sensor: I2C port 1, address `0x30` (see `mag_probe`, which
//! found it). Never port 0: there the status light's driver answers at the same address.
//!
//! Only four things are ever written to it, the same ones the maker's firmware writes, and
//! each is a constant below:
//!
//! - `0x1C = 0x80`: start again from nothing (software reset), once, then a 20 ms wait;
//! - `0x1C = 0x02`: how long a reading takes (2 ms an axis; "bandwidth");
//! - `0x1D = 0x00`: no readings on its own (continuous mode off);
//! - `0x1B = 0x21`: take one reading now, with the chip's own set/reset, once per reading.
//!
//! Everything else is read: the status (`0x18`, bit `0x40` says the reading is done), the six
//! bytes of the reading from `0x00` and the product ID (`0x39`). No self-test, no continuous
//! mode, no set or reset by hand. The numbers are those of the MMC5603NJ datasheet (rev. B):
//! each axis is 16 bits, unsigned, high byte first; 32768 is no field; 1024 counts are one gauss.
//!
//! The waits are given by the caller (`wait(ms)`), so that the firmware can let other tasks run
//! and the tests need no clock.

use core::future::Future;

use io_local_hal::i2c::{BesI2c, I2cError};

use crate::mag_probe::{
    MAG_ADDR_MMC5603NJ, MAG_PROBE_BUS, MAG_PRODUCT_ID_MMC5603NJ, MAG_REG_PRODUCT_ID, MAG_REG_STATUS,
};

/// First of the six bytes of a reading: X high, X low, Y high, Y low, Z high, Z low.
pub const MAG_REG_DATA: u8 = 0x00;
/// Control register 0 (written only to ask for a reading).
pub const MAG_REG_CONTROL0: u8 = 0x1B;
/// Control register 1 (reset, and how long a reading takes).
pub const MAG_REG_CONTROL1: u8 = 0x1C;
/// Control register 2 (continuous mode).
pub const MAG_REG_CONTROL2: u8 = 0x1D;

/// To control 1: start again from nothing.
pub const MAG_CONTROL1_RESET: u8 = 0x80;
/// To control 1: 2 ms an axis.
pub const MAG_CONTROL1_BANDWIDTH: u8 = 0x02;
/// To control 2: continuous mode off.
pub const MAG_CONTROL2_ONE_SHOT: u8 = 0x00;
/// To control 0: take one reading of the field (`0x01`) with automatic set/reset (`0x20`).
pub const MAG_CONTROL0_MEASURE: u8 = 0x21;
/// In the status: the reading of the field is done.
pub const MAG_STATUS_DONE: u8 = 0x40;

/// How long the chip needs after the reset before it is spoken to again.
pub const MAG_RESET_WAIT_MS: u32 = 20;
/// The status is asked for this often while a reading is awaited,
pub const MAG_POLL_MS: u32 = 1;
/// and this many times before the reading is given up.
pub const MAG_POLLS: u32 = 20;

/// Microtesla in one count: 1/1024 gauss.
pub const MAG_UT_PER_COUNT: f32 = 100.0 / 1024.0;
/// What an axis reads with no field on it.
pub const MAG_ZERO_COUNT: i32 = 32768;

/// What the driver needs of the bus. The address and the port are the bus's business, so that
/// the driver cannot name another chip.
pub trait MagBus {
    /// Write one register.
    fn write_reg(&mut self, reg: u8, value: u8) -> Result<(), I2cError>;
    /// Read one register.
    fn read_reg(&mut self, reg: u8) -> Result<u8, I2cError>;
    /// Read `out.len()` registers starting at `reg`.
    fn read_regs(&mut self, reg: u8, out: &mut [u8]) -> Result<(), I2cError>;
}

/// The compass on the glasses: port 1, address `0x30`, and no way to ask for anything else.
pub struct Mmc5603Bus(BesI2c);

impl Mmc5603Bus {
    /// The port is not set up again if it is already up (the motion sensor's driver did that).
    pub fn new() -> Self {
        Self(BesI2c::new(MAG_PROBE_BUS))
    }
}

impl Default for Mmc5603Bus {
    fn default() -> Self {
        Self::new()
    }
}

impl MagBus for Mmc5603Bus {
    fn write_reg(&mut self, reg: u8, value: u8) -> Result<(), I2cError> {
        self.0.write_reg(MAG_ADDR_MMC5603NJ, reg, value)
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, I2cError> {
        self.0.read_reg(MAG_ADDR_MMC5603NJ, reg)
    }

    fn read_regs(&mut self, reg: u8, out: &mut [u8]) -> Result<(), I2cError> {
        self.0.write_read(MAG_ADDR_MMC5603NJ, &[reg], out)
    }
}

/// Why the compass did not do what was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MagError {
    /// The bus failed (the chip did not answer, or the bus gave up).
    Bus(I2cError),
    /// After the reset the chip did not say it is an MMC5603NJ; this is what it said.
    WrongId(u8),
    /// The reading was not done in time.
    NotDone,
}

impl MagError {
    /// In a few words, for the log.
    pub const fn as_str(self) -> &'static str {
        match self {
            MagError::Bus(I2cError::Nack) => "no answer (Nack)",
            MagError::Bus(I2cError::Timeout) => "the bus gave up (Timeout)",
            MagError::Bus(_) => "bus error",
            MagError::WrongId(_) => "wrong product ID after the reset",
            MagError::NotDone => "the reading was not done in 20 ms",
        }
    }
}

impl From<I2cError> for MagError {
    fn from(error: I2cError) -> Self {
        MagError::Bus(error)
    }
}

/// One reading, in the chip's own axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MagReading {
    /// X, Y, Z as the chip gives them: 32768 is no field, 1024 counts a gauss.
    pub counts: [u16; 3],
}

impl MagReading {
    /// From the six bytes at register `0x00`.
    pub const fn from_bytes(bytes: [u8; 6]) -> Self {
        Self {
            counts: [
                u16::from_be_bytes([bytes[0], bytes[1]]),
                u16::from_be_bytes([bytes[2], bytes[3]]),
                u16::from_be_bytes([bytes[4], bytes[5]]),
            ],
        }
    }

    /// The field in microtesla, X, Y, Z, in the chip's own axes.
    pub fn microtesla(self) -> [f32; 3] {
        self.counts.map(|count| (count as i32 - MAG_ZERO_COUNT) as f32 * MAG_UT_PER_COUNT)
    }
}

/// Start the chip, once: reset, wait, and set it to take readings only when asked. Three
/// writes. The product ID is read after the reset to see that the chip came back.
pub async fn init<B, W, F>(bus: &mut B, mut wait: W) -> Result<(), MagError>
where
    B: MagBus,
    W: FnMut(u32) -> F,
    F: Future<Output = ()>,
{
    bus.write_reg(MAG_REG_CONTROL1, MAG_CONTROL1_RESET)?;
    wait(MAG_RESET_WAIT_MS).await;
    let id = bus.read_reg(MAG_REG_PRODUCT_ID)?;
    if id != MAG_PRODUCT_ID_MMC5603NJ {
        return Err(MagError::WrongId(id));
    }
    bus.write_reg(MAG_REG_CONTROL1, MAG_CONTROL1_BANDWIDTH)?;
    bus.write_reg(MAG_REG_CONTROL2, MAG_CONTROL2_ONE_SHOT)?;
    Ok(())
}

/// Take one reading: one write, then the status every millisecond until it says done (twenty
/// times at most), then the six bytes.
pub async fn measure<B, W, F>(bus: &mut B, mut wait: W) -> Result<MagReading, MagError>
where
    B: MagBus,
    W: FnMut(u32) -> F,
    F: Future<Output = ()>,
{
    bus.write_reg(MAG_REG_CONTROL0, MAG_CONTROL0_MEASURE)?;
    for _ in 0..MAG_POLLS {
        wait(MAG_POLL_MS).await;
        if bus.read_reg(MAG_REG_STATUS)? & MAG_STATUS_DONE != 0 {
            let mut bytes = [0u8; 6];
            bus.read_regs(MAG_REG_DATA, &mut bytes)?;
            return Ok(MagReading::from_bytes(bytes));
        }
    }
    Err(MagError::NotDone)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use core::cell::RefCell;
    use core::pin::pin;
    use core::task::{Context, Poll, Waker};
    use std::vec;
    use std::vec::Vec;

    use super::*;

    /// A chip that is not there: it remembers everything written to it and asked of it.
    struct MockBus {
        /// Every write, in order: (register, value).
        writes: Vec<(u8, u8)>,
        /// Every read, in order: (register, how many bytes).
        reads: Vec<(u8, usize)>,
        /// What the product ID register reads.
        id: u8,
        /// The status says done from this many status reads after a reading was asked for.
        done_after: u32,
        status_reads: u32,
        /// The six bytes of the reading.
        data: [u8; 6],
        /// The transaction with this number (counted from 0, writes and reads together) fails.
        fail_at: Option<(usize, I2cError)>,
    }

    impl MockBus {
        fn new() -> Self {
            Self {
                writes: Vec::new(),
                reads: Vec::new(),
                id: 0x10,
                done_after: 3,
                status_reads: 0,
                data: [0x80, 0x00, 0x80, 0x00, 0x80, 0x00],
                fail_at: None,
            }
        }

        fn fails_now(&self) -> Result<(), I2cError> {
            match self.fail_at {
                Some((at, error)) if at == self.writes.len() + self.reads.len() => Err(error),
                _ => Ok(()),
            }
        }
    }

    impl MagBus for MockBus {
        fn write_reg(&mut self, reg: u8, value: u8) -> Result<(), I2cError> {
            let failed = self.fails_now();
            self.writes.push((reg, value));
            if (reg, value) == (MAG_REG_CONTROL0, MAG_CONTROL0_MEASURE) {
                self.status_reads = 0;
            }
            failed
        }

        fn read_reg(&mut self, reg: u8) -> Result<u8, I2cError> {
            let failed = self.fails_now();
            self.reads.push((reg, 1));
            failed?;
            Ok(match reg {
                MAG_REG_PRODUCT_ID => self.id,
                MAG_REG_STATUS => {
                    self.status_reads += 1;
                    // 0x10: the chip has read its own settings, as seen on the device.
                    if self.status_reads >= self.done_after { 0x50 } else { 0x10 }
                }
                _ => panic!("register 0x{reg:02X} is never read one at a time"),
            })
        }

        fn read_regs(&mut self, reg: u8, out: &mut [u8]) -> Result<(), I2cError> {
            let failed = self.fails_now();
            self.reads.push((reg, out.len()));
            failed?;
            assert_eq!((reg, out.len()), (MAG_REG_DATA, 6), "only the reading is read in one go");
            out.copy_from_slice(&self.data);
            Ok(())
        }
    }

    /// Runs a future that never really waits.
    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = pin!(future);
        match future.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("the future waited for something"),
        }
    }

    /// The only writes the owner allowed, as (register, value).
    const ALLOWED: [(u8, u8); 4] = [(0x1C, 0x80), (0x1C, 0x02), (0x1D, 0x00), (0x1B, 0x21)];

    #[test]
    fn the_constants_are_the_allowed_writes() {
        assert_eq!(
            [
                (MAG_REG_CONTROL1, MAG_CONTROL1_RESET),
                (MAG_REG_CONTROL1, MAG_CONTROL1_BANDWIDTH),
                (MAG_REG_CONTROL2, MAG_CONTROL2_ONE_SHOT),
                (MAG_REG_CONTROL0, MAG_CONTROL0_MEASURE),
            ],
            ALLOWED
        );
        assert_eq!(MAG_REG_STATUS, 0x18);
        assert_eq!(MAG_STATUS_DONE, 0x40);
        assert_eq!(MAG_REG_DATA, 0x00);
    }

    #[test]
    fn the_start_writes_reset_bandwidth_and_one_shot_and_waits_20_ms_after_the_reset() {
        let mut bus = MockBus::new();
        let waits = RefCell::new(Vec::new());
        assert_eq!(run(init(&mut bus, |ms| {
            waits.borrow_mut().push(ms);
            async {}
        })), Ok(()));
        assert_eq!(bus.writes, vec![(0x1C, 0x80), (0x1C, 0x02), (0x1D, 0x00)]);
        assert_eq!(bus.reads, vec![(0x39, 1)]);
        assert_eq!(*waits.borrow(), vec![20]);
    }

    #[test]
    fn nothing_is_written_between_the_reset_and_the_end_of_its_wait() {
        // The writes are counted outside the bus, so that the wait can see how many there
        // had been when it was asked for.
        let mut bus = MockBus::new();
        let seen = RefCell::new(0usize);
        let counted = RefCell::new(0usize);
        struct Counting<'a>(&'a mut MockBus, &'a RefCell<usize>);
        impl MagBus for Counting<'_> {
            fn write_reg(&mut self, reg: u8, value: u8) -> Result<(), I2cError> {
                *self.1.borrow_mut() += 1;
                self.0.write_reg(reg, value)
            }
            fn read_reg(&mut self, reg: u8) -> Result<u8, I2cError> {
                self.0.read_reg(reg)
            }
            fn read_regs(&mut self, reg: u8, out: &mut [u8]) -> Result<(), I2cError> {
                self.0.read_regs(reg, out)
            }
        }
        let mut counting = Counting(&mut bus, &counted);
        run(init(&mut counting, |_| {
            *seen.borrow_mut() = *counted.borrow();
            async {}
        }))
        .unwrap();
        assert_eq!(*seen.borrow(), 1, "the wait came right after the reset");
        assert_eq!(*counted.borrow(), 3);
    }

    #[test]
    fn a_chip_that_is_something_else_after_the_reset_is_left_alone() {
        let mut bus = MockBus::new();
        bus.id = 0x23;
        assert_eq!(run(init(&mut bus, |_| async {})), Err(MagError::WrongId(0x23)));
        assert_eq!(bus.writes, vec![(0x1C, 0x80)]);
    }

    #[test]
    fn a_reading_is_one_write_then_the_status_each_millisecond_then_six_bytes() {
        let mut bus = MockBus::new();
        bus.data = [0x80, 0x00, 0x84, 0x00, 0x7C, 0x00];
        let waits = RefCell::new(Vec::new());
        let reading = run(measure(&mut bus, |ms| {
            waits.borrow_mut().push(ms);
            async {}
        }))
        .unwrap();
        assert_eq!(bus.writes, vec![(0x1B, 0x21)]);
        assert_eq!(bus.reads, vec![(0x18, 1), (0x18, 1), (0x18, 1), (0x00, 6)]);
        assert_eq!(*waits.borrow(), vec![1, 1, 1]);
        assert_eq!(reading.counts, [0x8000, 0x8400, 0x7C00]);
        // 1024 counts are one gauss, which is 100 microtesla.
        assert_eq!(reading.microtesla(), [0.0, 100.0, -100.0]);
    }

    #[test]
    fn the_bytes_are_high_first_and_one_count_is_a_1024th_of_a_gauss() {
        let reading = MagReading::from_bytes([0x80, 0x01, 0x7F, 0xFF, 0x00, 0x00]);
        assert_eq!(reading.counts, [32769, 32767, 0]);
        assert_eq!(reading.microtesla(), [0.09765625, -0.09765625, -3200.0]);
        assert_eq!(MagReading::from_bytes([0xFF; 6]).microtesla()[0], 32767.0 * 0.09765625);
    }

    #[test]
    fn a_reading_that_is_never_done_is_given_up_after_twenty_looks() {
        let mut bus = MockBus::new();
        bus.done_after = u32::MAX;
        let waited = RefCell::new(0u32);
        let result = run(measure(&mut bus, |ms| {
            *waited.borrow_mut() += ms;
            async {}
        }));
        assert_eq!(result, Err(MagError::NotDone));
        assert_eq!(bus.writes, vec![(0x1B, 0x21)]);
        assert_eq!(bus.reads, vec![(0x18, 1); 20]);
        assert_eq!(*waited.borrow(), 20);
    }

    #[test]
    fn a_bus_failure_stops_at_once_and_is_said() {
        // The start: failing at each of its four transactions in turn.
        for at in 0..4 {
            let mut bus = MockBus::new();
            bus.fail_at = Some((at, I2cError::Nack));
            assert_eq!(run(init(&mut bus, |_| async {})), Err(MagError::Bus(I2cError::Nack)));
            assert_eq!(bus.writes.len() + bus.reads.len(), at + 1, "nothing after the failure");
        }
        // A reading: the write, a status read, the six bytes.
        for at in 0..5 {
            let mut bus = MockBus::new();
            bus.fail_at = Some((at, I2cError::Timeout));
            assert_eq!(run(measure(&mut bus, |_| async {})), Err(MagError::Bus(I2cError::Timeout)));
            assert_eq!(bus.writes.len() + bus.reads.len(), at + 1, "nothing after the failure");
        }
        assert_eq!(MagError::Bus(I2cError::Nack).as_str(), "no answer (Nack)");
    }

    #[test]
    fn whatever_happens_nothing_but_the_four_allowed_writes_is_made() {
        // Every mix of: which transaction fails (or none), how late the reading is done, and a
        // wrong ID. A start, then five readings, as the firmware does.
        for fail_at in (0..40).map(Some).chain([None]) {
            for done_after in [1, 2, 7, 20, 21, u32::MAX] {
                for id in [0x10, 0x00] {
                    let mut bus = MockBus::new();
                    bus.id = id;
                    bus.done_after = done_after;
                    bus.fail_at = fail_at.map(|at| (at, I2cError::Nack));
                    let started = run(init(&mut bus, |_| async {}));
                    if started.is_ok() {
                        assert_eq!(bus.writes, vec![(0x1C, 0x80), (0x1C, 0x02), (0x1D, 0x00)]);
                        for _ in 0..5 {
                            let _ = run(measure(&mut bus, |_| async {}));
                        }
                        assert_eq!(bus.writes.len(), 8);
                        assert!(bus.writes[3..].iter().all(|write| *write == (0x1B, 0x21)));
                    }
                    assert!(bus.writes.iter().all(|write| ALLOWED.contains(write)), "{:?}", bus.writes);
                    // The reset is the first write and is made once.
                    assert_eq!(bus.writes[0], (0x1C, 0x80));
                    assert_eq!(bus.writes.iter().filter(|write| **write == (0x1C, 0x80)).count(), 1);
                    // Only the status, the reading and the product ID are read.
                    assert!(bus.reads.iter().all(|read| [(0x18, 1), (0x00, 6), (0x39, 1)].contains(read)));
                }
            }
        }
    }
}
