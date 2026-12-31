//! Getting the common letters ready before they are wanted.
//!
//! A letter is read from the storage chip and drawn once for each size, about four
//! milliseconds each, and then kept. A page seen for the first time therefore used to fill in
//! over several frames. Here the letters, digits and signs of ASCII are gone through once, one
//! at a time, while the display is on and nothing is happening. What decides when is here;
//! the drawing itself, and where the letters are kept, is the caller's.

/// The text sizes of the system: captions, body and titles.
pub const SIZES: [u8; 3] = [19, 16, 22];
/// Prima di tutte, le lettere del rullo (menu, elenchi, impostazioni) alla misura delle voci che non sono al centro: al
/// primo scatto della corona ne entrano una decina in un colpo. Stanno in uno scaffale solo del foglio delle lettere
/// piccole, che ha posto per gli altri.
pub const ROLL_H: f32 = 30.0;
const ROLL: &[u8] = b"aeiorntlscumpgdvzbHILMNAC";

const FIRST: u8 = b'!';
const LAST: u8 = b'~';
const LETTERS: u16 = (LAST - FIRST + 1) as u16;

/// How many letters are got ready in all.
pub const COUNT: u16 = LETTERS * SIZES.len() as u16;

/// Nothing is done before this long after the start: the first page and the link come first.
pub const START_MS: u64 = 4_000;
/// Nor before the display has stood still for this long.
pub const REST_MS: u64 = 500;

/// The rest between two letters, for everything else there is to do.
pub const GAP_MS: u64 = 12;

/// New letters drawn in one frame while something moves: more would be seen as a stutter.
pub const MOVING: u16 = 4;
/// And while nothing does. A page is then whole sooner, for fewer frames are sent.
pub const STILL: u16 = 8;

/// How many new letters one frame may draw from the storage chip.
pub const fn per_frame(moving: bool) -> u16 {
    if moving { MOVING } else { STILL }
}

/// Which letter is next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WarmUp {
    next: u16,
    roll: u8,
}

impl WarmUp {
    pub const fn new() -> Self {
        Self { next: 0, roll: 0 }
    }

    /// Whether there is anything left to do, now or later.
    pub const fn left(&self) -> bool {
        self.next < COUNT || (self.roll as usize) < ROLL.len()
    }

    /// La prossima lettera del rullo, da preparare alta [`ROLL_H`]. Vale come fatta.
    pub fn take_roll(&mut self) -> Option<char> {
        let ch = *ROLL.get(self.roll as usize)?;
        self.roll += 1;
        Some(ch as char)
    }

    /// Whether to do one letter now: late enough after the start, the display (last drawn at
    /// `drawn_ms`) at rest, no update being received, and no input waiting.
    pub const fn due(&self, now_ms: u64, drawn_ms: u64, updating: bool, input_waits: bool) -> bool {
        match self.in_ms(now_ms, drawn_ms) {
            Some(0) => !updating && !input_waits,
            _ => false,
        }
    }

    /// How long until the next letter may be done, for the display's wait to end by then;
    /// `None` when all are.
    pub const fn in_ms(&self, now_ms: u64, drawn_ms: u64) -> Option<u64> {
        if !self.left() {
            return None;
        }
        let rested = drawn_ms + REST_MS;
        let from = if rested > START_MS { rested } else { START_MS };
        Some(from.saturating_sub(now_ms))
    }

    /// The next letter and its size. It counts as done.
    pub fn take(&mut self) -> Option<(char, u8)> {
        if self.next >= COUNT {
            return None;
        }
        let at = self.next;
        self.next += 1;
        Some(((FIRST + (at % LETTERS) as u8) as char, SIZES[(at / LETTERS) as usize]))
    }

    /// There is no room for more, or no font: that is all. (Le lettere del rullo non vengono dal carattere: restano.)
    pub fn stop(&mut self) {
        self.next = COUNT;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_got_ready_in_the_first_seconds_during_an_update_or_with_input_waiting() {
        let warm = WarmUp::new();
        assert!(!warm.due(0, 0, false, false));
        assert!(!warm.due(3_999, 2_000, false, false));
        assert!(warm.due(4_000, 2_000, false, false));
        assert!(!warm.due(80_000, 2_000, true, false), "an update");
        assert!(!warm.due(80_000, 2_000, false, true), "input");
    }

    #[test]
    fn only_a_display_at_rest_has_letters_got_ready_and_the_wait_ends_for_them() {
        let mut warm = WarmUp::new();
        assert!(!warm.due(10_499, 10_000, false, false));
        assert!(warm.due(10_500, 10_000, false, false));
        assert_eq!((warm.in_ms(1_000, 900), warm.in_ms(10_100, 10_000)), (Some(3_000), Some(400)));
        assert_eq!(warm.in_ms(60_000, 10_000), Some(0));
        warm.stop();
        while warm.take_roll().is_some() {}
        assert_eq!(warm.in_ms(60_000, 10_000), None);
    }

    #[test]
    fn every_letter_comes_once_at_each_size_and_then_it_is_over() {
        let mut warm = WarmUp::new();
        warm.stop();
        assert!(warm.left(), "il rullo si prepara anche senza carattere");
        let rullo: std::string::String = core::iter::from_fn(|| warm.take_roll()).collect();
        assert!(rullo.len() == ROLL.len() && !warm.left());
        // Uno scaffale solo, coi due punti vuoti fra una lettera e l'altra.
        let largo = crate::grande::larga(&rullo, crate::grande::Cifre::Alte, ROLL_H);
        assert!(largo + rullo.len() as f32 * 3.0 < 512.0, "{largo}");
        let mut warm = WarmUp::new();
        while warm.take_roll().is_some() {}
        let mut seen = std::collections::BTreeSet::new();
        while let Some(one) = warm.take() {
            assert!(one.0.is_ascii_graphic() && [16, 19, 22].contains(&one.1));
            assert!(seen.insert(one));
        }
        assert_eq!((seen.len(), COUNT), (282, 282));
        assert!(!warm.left() && !warm.due(1_000_000, 0, false, false));
        let mut warm = WarmUp::new();
        warm.stop();
        assert_eq!(warm.take(), None);
    }

    #[test]
    fn a_page_at_rest_may_draw_more_new_letters_in_a_frame_than_one_that_moves() {
        assert_eq!((per_frame(true), per_frame(false)), (4, 8));
    }
}
