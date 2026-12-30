//! A look at the microphone side of the chip.
//!
//! The look itself only reads. The words that may not be there at all (a part of the chip that is
//! switched off answers a read with a bus fault) are read by `io_local_boot::probe_read32`, which
//! turns that fault into `None`; this module holds what goes with it: the note that survives a
//! reset, the interrupt-controller and pad readers, and how a value is written in the log.
//!
//! The capture that follows the look (`mic`) does change things; what it needs of the hardware
//! is at the end of this file: one register change on the internal SPI, the pads' pulls, and the
//! journal of what it changed, kept beside the note.

use core::fmt;

use io_local_pac::{mem, read32};

use crate::mic::{self, Journal, SpiStep};
use crate::{ispi, silicon};

/// Where the note is kept: in the RAM that survives a warm reset, between the boot records
/// (`0x202E_0000`, `0x202E_0800`) and the log (`0x202E_2000`), where nothing else lives.
pub const MARKER_ADDR: u32 = mem::BOOT_RECORD_ADDR + 0x1000;
/// A probe has started and has not finished.
pub const MARKER_RUNNING: u32 = 0x4D49_4350; // "MICP"
/// A probe once started and never finished: do not try again.
pub const MARKER_BLOCKED: u32 = 0x4D49_4358; // "MICX"
/// The last probe finished.
pub const MARKER_FINISHED: u32 = 0x4D49_434B; // "MICK"
/// The look finished; the capture has not begun (it waits until io-local has asked to be started
/// again). A reset now says nothing against the probe.
pub const MARKER_LOOKED: u32 = 0x4D49_434C; // "MICL"
/// A capture has started changing things and has not finished putting them back.
pub const MARKER_CAPTURING: u32 = 0x4D49_4343; // "MICC"
/// A capture once started and never finished: do not look or capture again.
pub const MARKER_CAPTURE_BLOCKED: u32 = 0x4D49_4359; // "MICY"
/// How many starts in a row found the microphone cut short in its first minute: a word beside
/// the note, with its own mark so that whatever else was in that memory counts as none.
const CUT_COUNT_ADDR: u32 = MARKER_ADDR + 8;
const CUT_COUNT_MARK: u32 = 0x4D43_5300;

/// Pack and unpack the count: `None` for a word that is not one.
pub const fn cut_count_unpack(word: u32) -> Option<u8> {
    if word & 0xFFFF_FF00 == CUT_COUNT_MARK { Some(word as u8) } else { None }
}

pub fn cut_count_read() -> u8 {
    cut_count_unpack(unsafe { read32(CUT_COUNT_ADDR) }).unwrap_or(0)
}

pub fn cut_count_write(count: u8) {
    unsafe { core::ptr::write_volatile(CUT_COUNT_ADDR as *mut u32, CUT_COUNT_MARK | count as u32) }
}

/// What became of trying the DMA unit for the microphone (`mic_dma::Tried`): the word between
/// the count and the journal.
const DMA_TRIED_ADDR: u32 = MARKER_ADDR + 12;

pub fn dma_tried_read() -> crate::mic_dma::Tried {
    crate::mic_dma::Tried::unpack(unsafe { read32(DMA_TRIED_ADDR) })
}

pub fn dma_tried_write(tried: crate::mic_dma::Tried) {
    unsafe { core::ptr::write_volatile(DMA_TRIED_ADDR as *mut u32, tried.pack()) }
}

/// The microphone has been open and read for a minute: a reset from here on is not taken to be
/// the microphone's doing. What it had changed is still put back on the next start.
pub const MARKER_STEADY: u32 = 0x4D49_4353; // "MICS"

/// Given the note found at boot, whether to probe, and the note to leave before starting.
///
/// A note that says "running" means the last look was cut short by a reset, and one that says
/// "capturing" that the last capture was; from then on the probe stays off for as long as the
/// note survives, so it cannot cut a boot short twice. The two are kept apart so that the log
/// can say which it was, and so that what a capture changed can be put back (`marker_cut_short`).
pub const fn marker_decide(found: u32) -> (bool, u32) {
    match found {
        MARKER_RUNNING | MARKER_BLOCKED => (false, MARKER_BLOCKED),
        MARKER_CAPTURING | MARKER_CAPTURE_BLOCKED => (false, MARKER_CAPTURE_BLOCKED),
        _ => (true, MARKER_RUNNING),
    }
}

/// What a note found at boot says was cut short, if anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutShort {
    /// The read-only look.
    Look,
    /// The capture, on the boot just before this one: what it changed may still be changed.
    CaptureJustNow,
    /// The capture, some boots ago; what it changed was put back then.
    CaptureEarlier,
}

pub const fn marker_cut_short(found: u32) -> Option<CutShort> {
    match found {
        MARKER_RUNNING | MARKER_BLOCKED => Some(CutShort::Look),
        MARKER_CAPTURING => Some(CutShort::CaptureJustNow),
        MARKER_CAPTURE_BLOCKED => Some(CutShort::CaptureEarlier),
        _ => None,
    }
}

/// The note as it stands.
pub fn marker_read() -> u32 {
    unsafe { read32(MARKER_ADDR) }
}

/// Leave a note. Plain RAM; not a hardware register and not flash.
pub fn marker_write(value: u32) {
    unsafe { core::ptr::write_volatile(MARKER_ADDR as *mut u32, value) }
}

/// A probed word in the log: eight hex digits, or `fault`.
pub struct Word(pub Option<u32>);

impl fmt::Display for Word {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(v) => write!(f, "{:08X}", v),
            None => f.write_str("fault"),
        }
    }
}

/// A 16-bit register read over the internal SPI: four hex digits, or `none` if there was no
/// answer in time (another core held the lock, or the transfer timed out).
pub struct Reg(pub Option<u16>);

impl fmt::Display for Reg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(v) => write!(f, "{:04X}", v),
            None => f.write_str("none"),
        }
    }
}

/// The eight identification words of a PrimeCell-style block, in the log.
pub struct Ident(pub [Option<u32>; 8]);

impl fmt::Display for Ident {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, word) in self.0.iter().enumerate() {
            if i != 0 {
                f.write_str(" ")?;
            }
            // An identification word is one byte; show more only if more is there.
            match word {
                Some(v) if *v <= 0xFF => write!(f, "{:02X}", v)?,
                other => write!(f, "{}", Word(*other))?,
            }
        }
        Ok(())
    }
}

/// How many of these words faulted.
pub fn faults(words: &[Option<u32>]) -> u32 {
    words.iter().filter(|w| w.is_none()).count() as u32
}

/// The word and bit that hold interrupt `irq` in an interrupt-controller register bank.
pub const fn nvic_slot(irq: u16) -> (u32, u32) {
    (((irq / 32) as u32) * 4, 1u32 << (irq % 32))
}

/// Whether interrupt `irq` is enabled and whether it is pending. Reads only (ISER and ISPR
/// read back the current state).
pub fn nvic_state(irq: u16) -> (bool, bool) {
    const NVIC_ISER0: u32 = 0xE000_E100;
    const NVIC_ISPR0: u32 = 0xE000_E200;
    let (offset, bit) = nvic_slot(irq);
    unsafe {
        (
            (read32(NVIC_ISER0 + offset) & bit) != 0,
            (read32(NVIC_ISPR0 + offset) & bit) != 0,
        )
    }
}

/// The function selected for a pad. Reads only.
pub fn pad_function(pin: u8) -> u8 {
    silicon::pad_function(pin)
}

/// Read one 16-bit register of an internal-SPI slave, the way every other reader here does:
/// one read frame under the PMU lock. Nothing is written to the slave.
pub fn spi_reg(slave: u8, reg: u16) -> Reg {
    Reg(ispi::try_read_reg(slave, reg))
}

// ----------------------------------------------------------------------------------------------
// For the capture: the only places it reaches hardware other than the codec's own words
// ----------------------------------------------------------------------------------------------

/// Where the capture's journal is kept: beside the note, in the same RAM that survives a reset.
pub const JOURNAL_ADDR: u32 = MARKER_ADDR + 0x10;

/// The journal as it stands, or `None` if there is none.
pub fn journal_read() -> Option<Journal> {
    let mut words = [0u32; mic::JOURNAL_WORDS];
    for (i, word) in words.iter_mut().enumerate() {
        *word = unsafe { read32(JOURNAL_ADDR + 4 * i as u32) };
    }
    Journal::unpack(&words)
}

/// Keep the journal. Plain RAM; not a hardware register and not flash.
pub fn journal_write(journal: &Journal) {
    for (i, word) in journal.pack().iter().enumerate() {
        unsafe { core::ptr::write_volatile((JOURNAL_ADDR + 4 * i as u32) as *mut u32, *word) }
    }
}

/// Make one register change on an internal-SPI slave: read, then write `(old & !clear) | set`,
/// under the same semaphore every other user of that bus takes. Returns the value read and the
/// value written; `None`, with nothing written, if the read did not come.
pub fn spi_change(step: SpiStep) -> Option<(u16, u16)> {
    ispi::try_modify_reg(step.slave, step.reg, step.clear, step.set)
}

/// Put back the bits a change touched, to what they were before it; every other bit stays as
/// it is now. Returns the value read and the value written.
pub fn spi_put_back(step: SpiStep, before: u16) -> Option<(u16, u16)> {
    let touched = step.touched();
    ispi::try_modify_reg(step.slave, step.reg, touched, before & touched)
}

/// Whether a pad's pull-up and pull-down are on. Reads only.
pub fn pad_pulls(pin: u8) -> (bool, bool) {
    silicon::pad_pulls(pin)
}

/// Select a pad's function, and its pulls as given: `(up, down)`.
pub fn pad_set(pin: u8, function: u8, pulls: (bool, bool)) {
    let pull = match pulls {
        (false, false) => silicon::PinPull::None,
        (false, true) => silicon::PinPull::Down,
        // Both at once is not a state the pad code can make; up is what stock gives an idle pad.
        (true, _) => silicon::PinPull::Up,
    };
    silicon::configure_pad(pin, function, pull);
}

/// How a pin is now: pad function, pulls, direction, output latch. Reads only.
pub fn pin_before(pin: u8) -> mic::PinBefore {
    let (pull_up, pull_down) = silicon::pad_pulls(pin);
    let (output, high) = crate::gpio::read_dir_out(pin);
    mic::PinBefore { function: pad_function(pin), pull_up, pull_down, output, high }
}

/// The level on a pin now. Reads only.
pub fn pin_level(pin: u8) -> bool {
    crate::gpio::read_pin(pin)
}

/// The levels of pins 0x40 to 0x5F, one bit each. Reads only.
pub fn pin_levels_bank2() -> u32 {
    crate::gpio::read_bank_levels(2)
}

/// The output latch, direction and level words of the GPIO bank a pin is in. Reads only.
pub fn pin_bank_words(pin: u8) -> [u32; 3] {
    crate::gpio::read_bank_words(pin)
}

/// Make a pin a GPIO output driving high, with its pull-up on: what stock does with the pin
/// that switches the microphones' regulator on.
pub fn pin_drive_high(pin: u8) {
    silicon::configure_pad(pin, 0, silicon::PinPull::Up);
    crate::gpio::set_output(pin, true);
}

/// Put a pin back as `pin_before` found it.
pub fn pin_put_back(pin: u8, before: mic::PinBefore) {
    if before.output {
        crate::gpio::set_output(pin, before.high);
    } else {
        crate::gpio::set_input(pin);
        // The latch too, so that nothing is left behind that a later output would pick up.
        crate::gpio::write_pin(pin, before.high);
    }
    pad_set(pin, before.function, (before.pull_up, before.pull_down));
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::format;

    #[test]
    fn the_count_of_cut_short_starts_is_only_believed_with_its_mark() {
        assert_eq!(cut_count_unpack(0), None);
        assert_eq!(cut_count_unpack(0xFFFF_FFFF), None);
        assert_eq!(cut_count_unpack(CUT_COUNT_MARK), Some(0));
        assert_eq!(cut_count_unpack(CUT_COUNT_MARK | 2), Some(2));
        // The count's word is not the note's, nor inside the journal that follows.
        assert!(CUT_COUNT_ADDR > MARKER_ADDR && CUT_COUNT_ADDR + 4 <= JOURNAL_ADDR);
        assert!(DMA_TRIED_ADDR == CUT_COUNT_ADDR + 4 && DMA_TRIED_ADDR + 4 <= JOURNAL_ADDR);
    }

    #[test]
    fn a_fresh_note_lets_the_probe_run_and_marks_it_running() {
        assert_eq!(marker_decide(0), (true, MARKER_RUNNING));
        assert_eq!(marker_decide(0xFFFF_FFFF), (true, MARKER_RUNNING));
        assert_eq!(marker_decide(0xDEAD_BEEF), (true, MARKER_RUNNING));
    }

    #[test]
    fn a_finished_probe_runs_again_next_boot() {
        assert_eq!(marker_decide(MARKER_FINISHED), (true, MARKER_RUNNING));
    }

    #[test]
    fn a_probe_cut_short_is_not_tried_again() {
        assert_eq!(marker_decide(MARKER_RUNNING), (false, MARKER_BLOCKED));
        // ...and not on the boot after that either.
        assert_eq!(marker_decide(MARKER_BLOCKED), (false, MARKER_BLOCKED));
    }

    #[test]
    fn the_notes_all_differ() {
        let notes = [
            MARKER_RUNNING,
            MARKER_BLOCKED,
            MARKER_FINISHED,
            MARKER_LOOKED,
            MARKER_CAPTURING,
            MARKER_CAPTURE_BLOCKED,
        ];
        for (i, a) in notes.iter().enumerate() {
            for b in &notes[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn a_look_that_finished_lets_the_next_boot_probe_whatever_reset_it() {
        // Between the look and the capture the note says "looked": a reset then (the user's, a
        // crash elsewhere) is not held against the probe.
        assert_eq!(marker_decide(MARKER_LOOKED), (true, MARKER_RUNNING));
        assert_eq!(marker_cut_short(MARKER_LOOKED), None);
        assert_eq!(marker_cut_short(MARKER_FINISHED), None);
        assert_eq!(marker_cut_short(0), None);
    }

    #[test]
    fn a_capture_cut_short_is_not_tried_again_and_is_told_apart() {
        assert_eq!(marker_decide(MARKER_CAPTURING), (false, MARKER_CAPTURE_BLOCKED));
        assert_eq!(marker_decide(MARKER_CAPTURE_BLOCKED), (false, MARKER_CAPTURE_BLOCKED));
        // The boot right after puts things back; later boots only skip.
        assert_eq!(marker_cut_short(MARKER_CAPTURING), Some(CutShort::CaptureJustNow));
        assert_eq!(marker_cut_short(MARKER_CAPTURE_BLOCKED), Some(CutShort::CaptureEarlier));
        assert_eq!(marker_cut_short(MARKER_RUNNING), Some(CutShort::Look));
        assert_eq!(marker_cut_short(MARKER_BLOCKED), Some(CutShort::Look));
    }

    #[test]
    fn the_whole_run_of_notes_ends_where_the_next_boot_may_probe() {
        // Boot: found nothing -> running; look done -> looked; capture -> capturing; done -> finished.
        let (run, note) = marker_decide(0);
        assert!(run);
        assert_eq!(note, MARKER_RUNNING);
        for after in [MARKER_LOOKED, MARKER_FINISHED] {
            assert!(marker_decide(after).0);
        }
        // Cut short at either of the two stages that can hang: never again.
        for during in [MARKER_RUNNING, MARKER_CAPTURING] {
            let (run, note) = marker_decide(during);
            assert!(!run);
            assert!(!marker_decide(note).0);
            assert_eq!(marker_decide(note).1, note);
        }
    }

    #[test]
    fn the_journal_sits_beside_the_note_and_clear_of_the_log() {
        assert_eq!(JOURNAL_ADDR, 0x202E_1010);
        assert!(JOURNAL_ADDR >= MARKER_ADDR + 4);
        assert!(JOURNAL_ADDR + 4 * mic::JOURNAL_WORDS as u32 <= mem::RAM_LOG_ADDR);
    }

    #[test]
    fn the_note_sits_clear_of_the_boot_records_and_the_log() {
        assert_eq!(MARKER_ADDR, 0x202E_1000);
        assert!(MARKER_ADDR >= mem::BOOT_RECORD_PREV_ADDR + 0x100);
        assert!(MARKER_ADDR + 4 <= mem::RAM_LOG_ADDR);
    }

    #[test]
    fn a_word_is_eight_digits_or_fault() {
        assert_eq!(format!("{}", Word(Some(0x8000))), "00008000");
        assert_eq!(format!("{}", Word(Some(0xFFFF_FFFF))), "FFFFFFFF");
        assert_eq!(format!("{}", Word(None)), "fault");
    }

    #[test]
    fn a_register_is_four_digits_or_none() {
        assert_eq!(format!("{}", Reg(Some(0x18F0))), "18F0");
        assert_eq!(format!("{}", Reg(Some(0))), "0000");
        assert_eq!(format!("{}", Reg(None)), "none");
    }

    #[test]
    fn an_identification_is_eight_bytes() {
        // The PL080's identification, as its manual gives it.
        let pl080 = [0x80, 0x10, 0x04, 0x0A, 0x0D, 0xF0, 0x05, 0xB1].map(Some);
        assert_eq!(format!("{}", Ident(pl080)), "80 10 04 0A 0D F0 05 B1");
        assert_eq!(
            format!("{}", Ident([None; 8])),
            "fault fault fault fault fault fault fault fault"
        );
        let mut odd = pl080;
        odd[1] = Some(0x1234_5678);
        assert_eq!(format!("{}", Ident(odd)), "80 12345678 04 0A 0D F0 05 B1");
    }

    #[test]
    fn the_longest_lines_stay_short() {
        let worst = [Some(0x1234_5678u32); 8];
        let line = format!("[MIC] dma2 cfg={} id={}", Word(Some(0x1234_5678)), Ident(worst));
        assert!(line.len() <= 120, "{}", line.len());
    }

    #[test]
    fn faults_are_counted() {
        assert_eq!(faults(&[Some(1), None, Some(0), None]), 2);
        assert_eq!(faults(&[]), 0);
    }

    #[test]
    fn an_interrupt_is_found_in_its_word() {
        assert_eq!(nvic_slot(38), (4, 1 << 6));
        assert_eq!(nvic_slot(76), (8, 1 << 12));
        assert_eq!(nvic_slot(79), (8, 1 << 15));
        assert_eq!(nvic_slot(102), (12, 1 << 6));
        assert_eq!(nvic_slot(104), (12, 1 << 8));
    }

    #[test]
    fn a_pad_function_is_its_nibble() {
        // Pins 0x40..=0x47 share one word, four bits each, lowest pin lowest.
        let word = 0x7654_3210;
        for pin in 0x40u8..=0x47 {
            assert_eq!(silicon::pad_function_in_word(word, pin), pin - 0x40);
        }
        assert_eq!(silicon::pad_function_in_word(0xF000_0000, 0x47), 0xF);
        assert_eq!(silicon::pad_function_in_word(0xF000_0000, 0x46), 0);
    }
}
