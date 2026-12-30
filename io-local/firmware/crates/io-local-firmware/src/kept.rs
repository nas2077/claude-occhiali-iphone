//! The wearer's own switches that the phone does not keep for the glasses: held in one word of
//! the memory that survives a restart and an update, so that they come back as they were left.
//! That memory is lost only when the glasses lose power altogether; the switches are then as
//! the storage chip has them saved (`saved`), or as they come on a new pair.

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use io_local_pac::{mem, read32, write32};

/// One word of retained RAM that nothing else uses (the audio store's are at +0x1800, the
/// backup's at +0x180C, the folded trial's at +0x1810, the radio's at +0x1860, the last run's from
/// +0x1900 to +0x1993, and at +0x1840 the made dashboard's, `dash.rs`).
const WORD: u32 = mem::BOOT_RECORD_ADDR + 0x1850;
/// "KPT" above the switches: any other word there counts as none switched on.
const MAGIC: u32 = 0x4B50_5400;
/// "Look around" is on.
const LOOK_AROUND: u32 = 1;

/// What was last written, so that the word is written only when a switch changes.
static LAST: AtomicU32 = AtomicU32::new(u32::MAX);

fn bits() -> u32 {
    // SAFETY: one word of retained RAM kept for this.
    let word = unsafe { read32(WORD) };
    if word & !0xFF == MAGIC { word & 0xFF } else { 0 }
}

/// At the start: whether "Look around" was on when the glasses last ran. `otherwise` is what
/// it is when this memory says nothing (the glasses lost power altogether, or the switch has
/// never been changed): the value saved on the storage chip, or on as it comes.
pub fn look_around(otherwise: bool) -> bool {
    // SAFETY: one word of retained RAM kept for this.
    let said = unsafe { read32(WORD) } & !0xFF == MAGIC;
    if !said {
        // Nothing is written until the switch is changed from this.
        LAST.store(if otherwise { LOOK_AROUND } else { 0 }, Relaxed);
        return otherwise;
    }
    let bits = bits();
    LAST.store(bits, Relaxed);
    bits & LOOK_AROUND != 0
}

/// Each round of the display task: note the switch if it has changed.
pub fn keep(look_around: bool) {
    let bits = if look_around { LOOK_AROUND } else { 0 };
    if LAST.swap(bits, Relaxed) != bits {
        // SAFETY: one word of retained RAM kept for this.
        unsafe { write32(WORD, MAGIC | bits) };
    }
}
