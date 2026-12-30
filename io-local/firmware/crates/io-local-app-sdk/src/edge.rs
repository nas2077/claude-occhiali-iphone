//! Leaving a screen by turning the crown past the end of it, so that it cannot happen by going
//! a little too far. Every list or page that is left that way asks [`EdgeGuard`].
//!
//! At the end the list stops, and the rest of that turn does nothing. Only a new turn, begun
//! after the crown has rested for [`REST_MS`], shows [`HINT`]; and only another new turn the
//! same way, within [`ASK_MS`] of it, leaves. A turn the other way, a press or time ends it.

/// The crown has stopped when it has not moved for this long: the next click is a new turn.
pub const REST_MS: u32 = 400;
/// How long after the last click of the turn that brought the hint up it can be answered.
pub const ASK_MS: u32 = 2_000;
/// The words, for the line at the bottom that says what the crown does.
pub const HINT: &str = "Gira ancora per tornare";

/// What a click of the crown past the end comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// Nothing: the list has stopped.
    Stop,
    /// The hint is to be shown (or still is).
    Ask,
    /// Leave.
    Leave,
}

/// Times are in milliseconds of `SystemSnapshot::now_ms`, which may come round again.
#[derive(Debug, Clone, Copy, Default)]
pub struct EdgeGuard {
    /// When the crown last moved, as far as is known.
    moved: Option<u32>,
    /// The hint is up: for a turn back (true) or on, and since when it has been waiting.
    asked: Option<(bool, u32)>,
}

impl EdgeGuard {
    pub const fn new() -> Self {
        Self { moved: None, asked: None }
    }

    /// A screen has just come up. The crown may still be on its way from the one before, or
    /// from waking the display: it has to rest first here too.
    pub fn entered(&mut self, now_ms: u32) {
        *self = Self { moved: Some(now_ms), asked: None };
    }

    /// The crown is known to have moved then, though not on this screen.
    pub fn seen(&mut self, moved_ms: Option<u32>) {
        self.moved = moved_ms.or(self.moved);
    }

    /// Whether a click now begins a new turn.
    pub fn rested(&self, now_ms: u32) -> bool {
        self.moved.is_none_or(|moved| now_ms.wrapping_sub(moved) >= REST_MS)
    }

    /// The crown was turned and stayed on the screen: up or down the list.
    pub fn moved(&mut self, now_ms: u32) {
        *self = Self { moved: Some(now_ms), asked: None };
    }

    /// The crown was turned past the end, `back` or on.
    pub fn past(&mut self, back: bool, now_ms: u32) -> Edge {
        self.tick(now_ms);
        let new_turn = self.rested(now_ms);
        self.moved = Some(now_ms);
        match self.asked {
            Some((way, _)) if way != back => {
                self.asked = None;
                Edge::Stop
            }
            Some(_) if new_turn => {
                self.asked = None;
                Edge::Leave
            }
            None if !new_turn => Edge::Stop,
            // The first click of the turn that asks, and the rest of that same turn.
            _ => {
                self.asked = Some((back, now_ms));
                Edge::Ask
            }
        }
    }

    /// Something else was done, a press for one: the hint goes.
    pub fn cancel(&mut self) {
        self.asked = None;
    }

    /// Time has passed. True when the hint has just run out.
    pub fn tick(&mut self, now_ms: u32) -> bool {
        let over = self.asked.is_some_and(|(_, since)| now_ms.wrapping_sub(since) >= ASK_MS);
        if over {
            self.asked = None;
        }
        over
    }

    /// The hint, while it is up.
    pub const fn hint(&self) -> Option<&'static str> {
        if self.asked.is_some() { Some(HINT) } else { None }
    }

    /// How soon to look again so that the hint goes in time; `None` while there is none.
    pub fn look_in_ms(&self, now_ms: u32) -> Option<u32> {
        self.asked.map(|(_, since)| ASK_MS.saturating_sub(now_ms.wrapping_sub(since)).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_long_turn_never_leaves() {
        for start in [0, 5_000, u32::MAX - 300] {
            let mut guard = EdgeGuard::new();
            guard.moved(start);
            for click in 1..200u32 {
                assert_eq!(guard.past(true, start.wrapping_add(click * (REST_MS - 1))), Edge::Stop);
                assert_eq!(guard.hint(), None);
            }
        }
    }

    #[test]
    fn a_rest_and_a_turn_ask_and_a_second_turn_leaves() {
        let mut guard = EdgeGuard::new();
        guard.moved(1_000);
        assert_eq!(guard.past(true, 1_000 + REST_MS), Edge::Ask);
        assert_eq!(guard.hint(), Some(HINT));
        // The rest of that turn, however long, only keeps the hint up.
        let mut now = 1_000 + REST_MS;
        for _ in 0..20 {
            now += 150;
            assert_eq!(guard.past(true, now), Edge::Ask);
        }
        assert_eq!(guard.past(true, now + REST_MS), Edge::Leave);
        assert_eq!(guard.hint(), None);
        // Left: the same turn does not ask again in the screen that follows.
        assert_eq!(guard.past(true, now + REST_MS + 50), Edge::Stop);
    }

    #[test]
    fn the_other_way_a_press_and_time_each_end_it() {
        let asked = || {
            let mut guard = EdgeGuard::new();
            assert_eq!(guard.past(true, 0), Edge::Ask);
            guard
        };
        let mut guard = asked();
        guard.moved(500);
        assert_eq!(guard.hint(), None);
        assert_eq!(guard.past(true, 1_000), Edge::Ask, "it begins again");
        // A page that is left both ways: the other way cancels, and does not leave.
        let mut guard = asked();
        assert_eq!(guard.past(false, 500), Edge::Stop);
        assert_eq!(guard.hint(), None);
        let mut guard = asked();
        guard.cancel();
        assert_eq!(guard.past(true, 500), Edge::Ask);
        let mut guard = asked();
        assert!(!guard.tick(ASK_MS - 1));
        assert_eq!(guard.look_in_ms(ASK_MS - 1), Some(1));
        assert!(guard.tick(ASK_MS));
        assert_eq!((guard.hint(), guard.look_in_ms(ASK_MS)), (None, None));
        // Late, with no tick between: it asks again instead of leaving.
        let mut guard = asked();
        assert_eq!(guard.past(true, ASK_MS), Edge::Ask);
        assert_eq!(guard.past(true, 2 * ASK_MS - 1), Edge::Leave);
    }

    #[test]
    fn a_screen_that_has_just_come_up_waits_for_a_rest() {
        let mut guard = EdgeGuard::new();
        guard.entered(9_000);
        assert_eq!(guard.past(true, 9_100), Edge::Stop);
        assert_eq!(guard.past(true, 9_100 + REST_MS), Edge::Ask);
    }
}
