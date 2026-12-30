//! The processor's clock at two paces. The boot loader leaves it at 48 MHz (the oscillator
//! doubled); the stock firmware runs at 24 MHz (the oscillator itself) whenever nothing asks
//! for more, and so can io-local while the display is off. Nothing else follows this clock: the
//! serial port, the I2C buses, both flash controllers and the timers have clocks of their own
//! from the oscillator, the alarm and the watchdog run from the slow clock.
//!
//! One bit is changed: "fast source" in the system clock word (`CMU+0x60` sets bits,
//! `CMU+0x64` clears them, `CMU+0x60` reads how they stand). It is the bit by which the stock
//! firmware's 24 MHz and 48 MHz settings differ (`hal_cmu_sys_set_freq`), and it is only
//! touched when the word reads as one of those two settings.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use io_local_pac::{base, read32, write32};

const SYS_CLK_SET: u32 = 0x60;
const SYS_CLK_CLEAR: u32 = 0x64;
/// The system clock's part of the word: divider reset, half and quarter oscillator, slow,
/// doubled, fast, PLL, divider bypass.
const SYSTEM_BITS: u32 = 0x1FE0;
const AT_48_MHZ: u32 = 0x0700;
const AT_24_MHZ: u32 = 0x0300;
const FAST_SOURCE: u32 = 0x0400;

static SLOW: AtomicBool = AtomicBool::new(false);
static CHANGES: AtomicU32 = AtomicU32::new(0);

/// The processor's clock now, in Hz.
#[inline]
pub fn core_hz() -> u32 {
    if SLOW.load(Relaxed) { 24_000_000 } else { 48_000_000 }
}

/// Whether the clock is at the slow pace, and how many times it has changed.
pub fn pace() -> (bool, u32) {
    (SLOW.load(Relaxed), CHANGES.load(Relaxed))
}

/// The system clock word as it reads now.
pub fn word() -> u32 {
    // SAFETY: a read of a clock register that has no side effect.
    unsafe { read32(base::CMU + SYS_CLK_SET) }
}

/// Go to 24 MHz, or back to 48 MHz. Returns whether the clock is now as asked; `false`, with
/// nothing written, if the word is not one of the two settings this knows (as in the emulator,
/// where it reads 0).
pub fn set_slow(slow: bool) -> bool {
    critical_section::with(|_| {
        let Some(write) = decide(slow, word()) else {
            return false;
        };
        if let Some(register) = write {
            // SAFETY: the one bit described above, in the register the stock firmware writes
            // it in, with interrupts off; the read after it lets the write land first.
            unsafe {
                write32(base::CMU + register, FAST_SOURCE);
                let _ = read32(base::CMU + SYS_CLK_SET);
            }
            cortex_m::asm::dsb();
            CHANGES.fetch_add(1, Relaxed);
        }
        SLOW.store(slow, Relaxed);
        true
    })
}

/// What to write to get to the pace asked for from the clock word as it reads: the register
/// to write the one bit to, `Some(None)` if the clock is there already, `None` if the word is
/// neither of the two settings this knows, when nothing may be written.
fn decide(slow: bool, word: u32) -> Option<Option<u32>> {
    match (slow, word & SYSTEM_BITS) {
        (true, AT_48_MHZ) => Some(Some(SYS_CLK_CLEAR)),
        (false, AT_24_MHZ) => Some(Some(SYS_CLK_SET)),
        (true, AT_24_MHZ) | (false, AT_48_MHZ) => Some(None),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_bit_is_written_and_only_between_the_two_settings_stock_uses() {
        // The boot loader's word (48 MHz) and the same with the fast source off (24 MHz).
        let (fast, slow) = (0x0001_E702, 0x0001_E302);
        assert_eq!(decide(true, fast), Some(Some(SYS_CLK_CLEAR)));
        assert_eq!(decide(false, slow), Some(Some(SYS_CLK_SET)));
        // Full pace asked for at full pace, which is every call while half pace is not
        // allowed: nothing is written.
        assert_eq!(decide(false, fast), Some(None));
        assert_eq!(decide(true, slow), Some(None));
        // Any other clock word (the emulator's 0, the PLL, the slow clock, a divider in use)
        // is left alone whichever way is asked.
        for word in [0, 0x1B00, 0x0500, 0x0200, 0x0720, 0x0F00, 0x1700, 0x0740] {
            assert_eq!((decide(true, word), decide(false, word)), (None, None), "{word:#X}");
        }
        assert_eq!(FAST_SOURCE, fast ^ slow);
        // At the start the clock is counted as full pace.
        assert_eq!((core_hz(), pace().0), (48_000_000, false));
    }
}
