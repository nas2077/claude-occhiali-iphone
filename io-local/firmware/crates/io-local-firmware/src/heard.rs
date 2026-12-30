//! Whether the microphone hears speech now, and how loud: for the dashboard's listening mark.
//!
//! The listening task notes each 20 ms frame its gate takes for speech ([`note`]: one store,
//! nothing else); the display's loop reads it ([`level`], [`lately`]). Nothing here touches
//! the microphone, and nothing of what is said is kept: only that something was, and its
//! loudness as one byte.

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// The last speech frame: the time in milliseconds (low 24 bits) and its loudness (top 8).
/// 0: none yet.
static LAST: AtomicU32 = AtomicU32::new(0);

/// Speech older than this is no longer "now".
const NOW_MS: u32 = 300;
const TIME: u32 = 0x00FF_FFFF;

/// A frame the gate took for speech, with its loudness (rms out of 32768).
#[inline]
pub fn note(rms: u32) {
    let level = (rms >> 3).clamp(1, 255);
    let now = io_local_hal::time::now_ms() as u32;
    LAST.store(level << 24 | (now & TIME).max(1), Relaxed);
}

fn age_ms(last: u32, now_ms: u32) -> u32 {
    (now_ms & TIME).wrapping_sub(last & TIME) & TIME
}

/// How loud the speech heard now is, 1 to 255; 0 when there is none.
pub fn level(now_ms: u32) -> u8 {
    let last = LAST.load(Relaxed);
    if last != 0 && age_ms(last, now_ms) < NOW_MS { (last >> 24) as u8 } else { 0 }
}

/// Whether speech was heard within `within_ms`: while it was, the listening mark may still
/// have something to draw.
pub fn lately(now_ms: u32, within_ms: u32) -> bool {
    let last = LAST.load(Relaxed);
    last != 0 && age_ms(last, now_ms) < within_ms
}
