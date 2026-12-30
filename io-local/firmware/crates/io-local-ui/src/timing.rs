//! How quickly the glasses answer: from a press, a wake or an app opening to the picture, and
//! what one frame costs. Times only; nothing of what is shown.
//!
//! The caller says when something began and when a frame was put together and shown, and is
//! given what to write to the log: a line for a first frame, one a second at most, and once a
//! minute how many there were, the middle one and the worst.

use core::fmt;

/// What the time is taken of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Of {
    /// The end of a press to the first frame after it.
    Press = 0,
    /// What turned the display on to its first frame.
    Wake = 1,
    /// Another app in front to its first frame that is whole and at rest.
    Open = 2,
}

const KINDS: usize = 3;
/// Something that has led to no frame for this long is not going to.
const STALE_US: u64 = 2_000_000;
const LINE_GAP_US: u64 = 1_000_000;
const MINUTE_US: u64 = 60_000_000;

/// Where one frame's time went, in microseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Parts {
    /// Putting the page together: measuring, placing, and writing the drawing commands.
    pub layout: u32,
    /// New letters read and drawn, and how many.
    pub glyphs: u32,
    pub new_glyphs: u16,
    pub gpu: u32,
    pub pack: u32,
    /// Both panels.
    pub send: u32,
    /// The copy for the phone, while the mirror is on; after the panels.
    pub mirror: u32,
}

impl Parts {
    pub const fn total(&self) -> u32 {
        self.layout.saturating_add(self.glyphs).saturating_add(self.gpu).saturating_add(self.pack).saturating_add(self.send).saturating_add(self.mirror)
    }
}

/// Tenths of a millisecond.
struct Ms(u32);

impl fmt::Display for Ms {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.0 / 1_000, self.0 % 1_000 / 100)
    }
}

/// How many are kept to find the middle one of.
const KEPT: usize = 32;

/// How many, the middle one of the last [`KEPT`], and the worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Spread {
    count: u16,
    worst: u16,
    /// Milliseconds.
    kept: [u16; KEPT],
}

impl Spread {
    const NONE: Self = Self { count: 0, worst: 0, kept: [0; KEPT] };

    fn add(&mut self, us: u64) {
        let ms = (us / 1_000).min(u16::MAX as u64) as u16;
        self.kept[self.count as usize % KEPT] = ms;
        self.count = self.count.saturating_add(1);
        self.worst = self.worst.max(ms);
    }

    fn middle(&self) -> u16 {
        let mut kept = self.kept;
        let kept = &mut kept[..(self.count as usize).min(KEPT)];
        kept.sort_unstable();
        kept.get(kept.len() / 2).copied().unwrap_or(0)
    }
}

impl fmt::Display for Spread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}/{}", self.count, self.middle(), self.worst)
    }
}

/// What a frame was the first of, with the times each began.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct First([Option<u64>; KINDS]);

/// A line about a first frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    took_ms: [Option<u16>; KINDS],
    parts: Parts,
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, took) in ["press", "wake", "open"].iter().zip(self.took_ms) {
            if let Some(ms) = took {
                write!(f, "{name}={ms}ms ")?;
            }
        }
        let p = &self.parts;
        write!(f, "| layout={} glyphs={}({}) gpu={} pack={} send={}", Ms(p.layout), Ms(p.glyphs), p.new_glyphs, Ms(p.gpu), Ms(p.pack), Ms(p.send))?;
        if p.mirror > 0 { write!(f, " mirror={}", Ms(p.mirror)) } else { Ok(()) }
    }
}

/// The line once a minute: for each, how many / the middle one / the worst, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Minute {
    of: [Spread; KINDS],
    frames: Spread,
    made: Spread,
}

impl fmt::Display for Minute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "count/median/worst ms: press={} wake={} open={} frame={}", self.of[0], self.of[1], self.of[2], self.frames)?;
        if self.made.count > 0 {
            write!(f, " made={}", self.made)?;
        }
        Ok(())
    }
}

/// See the module.
#[derive(Debug, Clone)]
pub struct Timing {
    began: [Option<u64>; KINDS],
    of: [Spread; KINDS],
    frames: Spread,
    /// Putting together one eye's picture of a dashboard made in Lens.
    made: Spread,
    line_at: Option<u64>,
    minute_at: u64,
}

impl Default for Timing {
    fn default() -> Self {
        Self::new()
    }
}

impl Timing {
    pub const fn new() -> Self {
        Self { began: [None; KINDS], of: [Spread::NONE; KINDS], frames: Spread::NONE, made: Spread::NONE, line_at: None, minute_at: 0 }
    }

    /// It began at `at_us`. The first of several that no frame has followed yet counts.
    pub fn began(&mut self, of: Of, at_us: u64) {
        let began = &mut self.began[of as usize];
        if began.is_none_or(|was| at_us.saturating_sub(was) > STALE_US) {
            *began = Some(at_us);
        }
    }

    /// A frame has been put together, and shows all that began before. It is still to be
    /// shown; give what is returned to [`Self::shown`] then. `whole`: nothing moves in it and
    /// no letter is missing from it.
    pub fn drawn(&mut self, whole: bool) -> First {
        let mut first = First::default();
        for of in [Of::Press, Of::Wake, Of::Open] {
            if whole || of != Of::Open {
                first.0[of as usize] = self.began[of as usize].take();
            }
        }
        first
    }

    /// The frame is on the display. The line to write, if it was the first of something.
    pub fn shown(&mut self, first: First, now_us: u64, parts: Parts) -> Option<Line> {
        self.frames.add(parts.total() as u64);
        let mut took_ms = [None; KINDS];
        for ((took, began), spread) in took_ms.iter_mut().zip(first.0).zip(&mut self.of) {
            let Some(us) = began.map(|at| now_us.saturating_sub(at)).filter(|us| *us <= STALE_US) else { continue };
            spread.add(us);
            *took = Some((us / 1_000) as u16);
        }
        let quiet = self.line_at.is_none_or(|at| now_us.saturating_sub(at) >= LINE_GAP_US);
        if !quiet || took_ms == [None; KINDS] {
            return None;
        }
        self.line_at = Some(now_us);
        Some(Line { took_ms, parts })
    }

    /// The frame was a dashboard made in Lens, and putting one eye's picture together took this.
    pub fn made(&mut self, layout_us: u32) {
        self.made.add(layout_us as u64);
    }

    /// Once a minute, if a frame was drawn in it: how the minute went. Asked whenever the
    /// caller comes round; it is no reason to come round.
    pub fn minute(&mut self, now_us: u64) -> Option<Minute> {
        if self.frames.count == 0 {
            // The minute is counted from its first frame.
            self.minute_at = now_us;
            return None;
        }
        if now_us.saturating_sub(self.minute_at) < MINUTE_US {
            return None;
        }
        let minute = Minute { of: self.of, frames: self.frames, made: self.made };
        self.of = [Spread::NONE; KINDS];
        self.frames = Spread::NONE;
        self.made = Spread::NONE;
        self.minute_at = now_us;
        Some(minute)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    const PARTS: Parts = Parts { layout: 24_130, glyphs: 8_050, new_glyphs: 2, gpu: 5_000, pack: 2_700, send: 10_240, mirror: 0 };

    #[test]
    fn a_press_is_timed_to_the_first_frame_put_together_after_it() {
        let mut timing = Timing::new();
        assert_eq!(timing.minute(0), None);
        // A frame put together before the press is not its answer.
        let before = timing.drawn(true);
        timing.began(Of::Press, 1_000_000);
        timing.began(Of::Open, 1_001_000);
        assert_eq!(timing.shown(before, 1_020_000, PARTS), None);
        // The next is; the app is still coming in, so it is not yet open.
        let first = timing.drawn(false);
        let line = timing.shown(first, 1_071_900, PARTS).unwrap();
        assert_eq!(line.to_string(), "press=71ms | layout=24.1 glyphs=8.0(2) gpu=5.0 pack=2.7 send=10.2");
        let mirrored = Line { parts: Parts { mirror: 1_250, ..PARTS }, ..line };
        assert_eq!(mirrored.to_string(), format!("{line} mirror=1.2"));
        let first = timing.drawn(true);
        // One line a second at most; it is counted all the same.
        assert_eq!(timing.shown(first, 1_201_000, PARTS), None);
        let minute = timing.minute(61_000_001).unwrap();
        assert_eq!(minute.to_string(), "count/median/worst ms: press=1/71/71 wake=0/0/0 open=1/200/200 frame=3/50/50");
        // Said once, and not again for a minute with nothing drawn.
        assert_eq!(timing.minute(130_000_000), None);
    }

    #[test]
    fn the_middle_and_the_worst_are_right_and_what_led_to_no_frame_is_left_out() {
        let mut timing = Timing::new();
        for (n, ms) in [50u64, 90, 60, 300, 70].into_iter().enumerate() {
            let at = n as u64 * 5_000_000;
            timing.began(Of::Wake, at);
            let first = timing.drawn(true);
            assert!(timing.shown(first, at + ms * 1_000, PARTS).is_some());
        }
        timing.began(Of::Press, 30_000_000);
        let first = timing.drawn(true);
        assert_eq!(timing.shown(first, 40_000_000, PARTS), None);
        let minute = timing.minute(61_000_000).unwrap().to_string();
        assert!(minute.contains("press=0/0/0 wake=5/70/300") && !minute.contains("made"), "{minute}");
        // Frames of a made dashboard are told of beside the others.
        timing.made(9_400);
        timing.made(12_000);
        timing.shown(First::default(), 62_000_000, PARTS);
        assert!(timing.minute(130_000_000).unwrap().to_string().ends_with("frame=1/50/50 made=2/12/12"));
    }
}
