//! When to try the panels again after they did not answer. Only counts and times: the tries
//! themselves are [`crate::DisplayController::start`].
//!
//! A try holds the processor for about half a second, so there is one at a time, with everything
//! else running in between. Both panels hang on the same supplies: when one is missing, both are
//! started again.

/// Waits after the first failed tries. A rail or a chip that is only slow is there within these.
const SOON_MS: [u32; 5] = [300, 600, 1_200, 2_400, 4_800];
/// Then this, doubled each time up to [`LONGEST_MS`], for as long as it takes.
const SLOW_MS: u32 = 30_000;
const LONGEST_MS: u32 = 300_000;
/// A wearer who wants the display gets a try at once, but no closer together than this.
const ASKED_GAP_MS: u64 = 2_000;

/// What follows from a try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// The panels answer, for the first time since the start: show the first picture.
    FirstPicture,
    /// The panels answer again.
    Back,
    /// No answer: again soon.
    Soon,
    /// No answer: the shell is to rest, so that the next press or card asks for the display anew.
    Rest,
}

/// Whether the panels answer, and if not, when they are tried next.
#[derive(Debug, Clone, Copy)]
pub struct PanelStart {
    up: bool,
    ever_up: bool,
    wanted: bool,
    tries: u32,
    last_ms: u64,
    next_ms: u64,
}

impl Default for PanelStart {
    fn default() -> Self {
        Self::new()
    }
}

impl PanelStart {
    pub const fn new() -> Self {
        // The display is wanted at the start: that is not yet somebody asking.
        Self { up: false, ever_up: false, wanted: true, tries: 0, last_ms: 0, next_ms: 0 }
    }

    /// The panels answered when last tried.
    pub const fn up(&self) -> bool {
        self.up
    }

    /// Tries since they last answered, with the one that did.
    pub const fn tries(&self) -> u32 {
        self.tries
    }

    /// Whether to try now. `wanted`: the shell would have the display on. When that begins, by a
    /// press, an opened temple or a card, the next try is brought forward.
    pub fn due(&mut self, now_ms: u64, wanted: bool) -> bool {
        let asked = wanted && !self.wanted;
        self.wanted = wanted;
        if self.up {
            return false;
        }
        if asked {
            self.next_ms = self.next_ms.min(self.last_ms + ASKED_GAP_MS);
        }
        now_ms >= self.next_ms
    }

    /// Time until the next try.
    pub const fn wait_ms(&self, now_ms: u64) -> u64 {
        self.next_ms.saturating_sub(now_ms)
    }

    /// A try, or a wake of panels that answered before, ended.
    pub fn tried(&mut self, now_ms: u64, answered: bool) -> After {
        if self.up {
            self.tries = 0;
        }
        self.tries = self.tries.saturating_add(1);
        self.last_ms = now_ms;
        self.up = answered;
        if answered {
            let first = !self.ever_up;
            self.ever_up = true;
            return if first { After::FirstPicture } else { After::Back };
        }
        let failed = self.tries as usize - 1;
        let wait = match SOON_MS.get(failed) {
            Some(&soon) => soon,
            None => (SLOW_MS << (failed - SOON_MS.len()).min(4)).min(LONGEST_MS),
        };
        self.next_ms = now_ms + u64::from(wait);
        if failed < SOON_MS.len() {
            return After::Soon;
        }
        // The shell now rests: whatever wants the display next is somebody asking.
        self.wanted = false;
        After::Rest
    }
}
