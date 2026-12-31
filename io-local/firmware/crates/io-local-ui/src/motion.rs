//! Motion: the few things on the display that move, and the rules that keep them cheap.
//!
//! Every effect here is a small value that is told the time (milliseconds that only go
//! forward) and answers with what to draw. None of them draws by itself, keeps a timer, or
//! can switch the display on. The rules are part of the types:
//!
//! - **A hard end.** An effect lasts at most [`ms::CAP`] (the hold ring: [`ms::RING_CAP`]).
//!   After its end [`Run::wants_frame`] is false for good, so a page that only holds finished
//!   effects is drawn no more often than a page with none.
//! - **One at a time in a place.** Each value holds one run; starting it again goes on from
//!   where it is. The clock has one value for both of its effects ([`ClockMotion`]).
//! - **Ask the policy, not the clock.** Every start takes a [`MotionPolicy`]. Under
//!   [`MotionPolicy::Reduced`] (walking, under 20 % battery, "Motion" switched off, display
//!   off) the change is made at once and no frame is asked for.
//! - **The last frame.** When `wants_frame` turns false the caller draws once more, at rest.
//!   [`Run::mark`] puts "still moving" into the state hash so that this happens by itself.

use io_local_anim::EaseKind;

use crate::backend::{RectF, RenderBackend, StereoPainter, TextAlign, VisualProps};
use crate::dirty::StateHasher;
use crate::stroke::{self, Stroke};

/// Milliseconds since the glasses started. Only ever goes forward.
pub type Ms = u64;

/// How long things take, in milliseconds.
pub mod ms {
    /// Something arrives or changes place: Apple's `.smooth(duration: 0.25)`, whole.
    pub const IN: u32 = 375;
    /// Something leaves: `.smooth(duration: 0.2)`.
    pub const OUT: u32 = 300;
    /// The clock writes itself when the display comes on.
    pub const DRAW_ON: u32 = 400;
    /// The edge hint brightens and settles when a card lands on that side.
    pub const EDGE_PULSE: u32 = 480;
    /// Brightness runs along the turn arrow.
    pub const TURN_SWEEP: u32 = 500;
    /// No effect lasts longer than this, whatever it is asked for.
    pub const CAP: u32 = 500;
    /// The hold ring alone may last this long: it counts a real hold.
    pub const RING_CAP: u32 = 850;
    /// The listening mark changes at most this often (10 a second).
    pub const LISTEN_STEP: u32 = 100;
    /// The wearer counts as silent when no speech was reported for this long.
    pub const LISTEN_STALE: u32 = 500;
}

/// The furthest anything travels, in pixels.
pub const TRAVEL_PX: f32 = 8.0;
/// How bright the page stays behind a banner.
pub const PAGE_DIM: f32 = 0.36;
/// The curve of everything that moves: Apple's spring with no bounce.
pub const EASE: EaseKind = EaseKind::Smooth;
/// A page sliding to the side in "Look around" moves the same way.
pub const PAGE_SLIDE_EASE: EaseKind = EASE;

/// How far a page has slid, 0 to 1, when `part` (0 to 1) of the slide's time has gone by.
#[inline]
pub fn page_slide(part: f32) -> f32 {
    PAGE_SLIDE_EASE.sample(part)
}

/// A page's slide, told how much time has gone by (seconds) rather than what time it is: for
/// code that is stepped. Once sent somewhere, where it is depends on time alone. Sent
/// elsewhere on the way, it goes on from where it is, without a jump.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slide {
    from: f32,
    to: f32,
    at: f32,
    /// How fast it was going when it was sent, and how fast it goes.
    sent_at: f32,
    speed: f32,
    gone_s: f32,
    length_s: f32,
}

impl Slide {
    pub const fn at(value: f32) -> Self {
        Self { from: value, to: value, at: value, sent_at: 0.0, speed: 0.0, gone_s: 0.0, length_s: 0.0 }
    }

    /// Go to `to` in `whole_s`, with the way it has: a change of mind bends the slide, as in iOS.
    pub fn send(&mut self, to: f32, whole_s: f32) {
        if to == self.to {
            return;
        }
        self.from = self.at;
        self.to = to;
        self.gone_s = 0.0;
        self.sent_at = self.speed;
        self.length_s = whole_s;
        if self.at == to || !(self.length_s > 0.0) {
            self.snap(to);
        }
    }

    /// Be at `value` at once.
    pub fn snap(&mut self, value: f32) {
        *self = Self::at(value);
    }

    /// Go on by `dt_s` seconds. Returns where it is.
    pub fn step(&mut self, dt_s: f32) -> f32 {
        if self.moving() {
            self.gone_s += io_local_anim::passo(dt_s, self.gone_s == 0.0);
            if self.gone_s >= self.length_s {
                self.snap(self.to);
            } else {
                let w = 2.0 * core::f32::consts::PI * EaseKind::SMOOTH_WINDOW / self.length_s;
                let (away, speed) = io_local_anim::after(self.from - self.to, self.sent_at, w * w, 2.0 * w, self.gone_s);
                (self.at, self.speed) = (self.to + away, speed);
            }
        }
        self.at
    }

    pub const fn value(&self) -> f32 {
        self.at
    }

    pub const fn target(&self) -> f32 {
        self.to
    }

    /// Whether another frame is needed: false once it has arrived.
    pub fn moving(&self) -> bool {
        self.at != self.to
    }
}

/// Whether the frame at rest has been drawn since something last moved.
///
/// An effect's last frame is drawn while it still moves, so one more is needed after its
/// end. This asks for frames while anything moves and until that one has been drawn, and
/// never otherwise: with nothing moving it changes nothing about when a page is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Settle {
    owed: bool,
}

impl Settle {
    pub const fn new() -> Self {
        Self { owed: false }
    }

    /// Call each tick with whether anything moves. Returns whether frames are wanted.
    pub fn wants(&mut self, moving: bool) -> bool {
        self.owed |= moving;
        self.owed
    }

    /// Call when a frame has been drawn, with whether anything moved in it.
    pub fn drew(&mut self, moving: bool) {
        self.owed = moving;
    }

    pub const fn owed(&self) -> bool {
        self.owed
    }
}

/// Whether the wearer is walking, from how the head pitches: it bobs. The same test as
/// "Look around" uses (its numbers), kept by the shell for the motion policy.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Walk {
    bob_dps: f32,
    pitch_dps: f32,
    since_s: f32,
    walking: bool,
    calm_s: f32,
}

impl Walk {
    pub const fn new() -> Self {
        Self { bob_dps: 0.0, pitch_dps: 0.0, since_s: 0.0, walking: false, calm_s: 0.0 }
    }

    pub const ON_DPS: f32 = 14.0;
    pub const OFF_DPS: f32 = 7.0;
    pub const CALM_S: f32 = 1.5;
    const TAU_S: f32 = 1.0;
    /// A reading older than this says nothing: the sensor only speaks when the head moves.
    const STALE_S: f32 = 0.12;

    /// A reading of how fast the head pitches.
    pub fn motion(&mut self, pitch_dps: f32) {
        if pitch_dps.is_finite() {
            self.pitch_dps = pitch_dps.abs();
            self.since_s = 0.0;
        }
    }

    /// Go on by `dt_s`. Returns whether the wearer is walking.
    pub fn tick(&mut self, dt_s: f32) -> bool {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return self.walking;
        }
        let mut left = dt_s.min(10.0);
        while left > 0.0 {
            let dt = left.min(0.05);
            left -= dt;
            self.since_s += dt;
            let pitching = if self.since_s > Self::STALE_S { 0.0 } else { self.pitch_dps };
            let x = dt / Self::TAU_S;
            self.bob_dps += (pitching - self.bob_dps) * (x / (1.0 + 0.5 * x + 0.125 * x * x)).min(1.0);
            if self.bob_dps > Self::ON_DPS {
                self.walking = true;
                self.calm_s = 0.0;
            } else if self.walking {
                self.calm_s = if self.bob_dps < Self::OFF_DPS { self.calm_s + dt } else { 0.0 };
                if self.calm_s >= Self::CALM_S {
                    self.walking = false;
                }
            }
        }
        self.walking
    }

    pub const fn walking(&self) -> bool {
        self.walking
    }
}

/// Whether things move or change at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MotionPolicy {
    #[default]
    Full,
    /// Every change is made at once; no effect asks for a frame.
    Reduced,
}

/// What decides the policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionInputs {
    /// The "Motion" setting: true is Full.
    pub setting_full: bool,
    pub walking: bool,
    pub battery_pct: u8,
    pub display_on: bool,
}

impl MotionPolicy {
    /// Under this much battery nothing moves.
    pub const LOW_BATTERY_PCT: u8 = 20;

    pub const fn resolve(inputs: MotionInputs) -> Self {
        if inputs.setting_full && !inputs.walking && inputs.battery_pct >= Self::LOW_BATTERY_PCT && inputs.display_on {
            Self::Full
        } else {
            Self::Reduced
        }
    }
}

/// One stretch of time in which something moves. The base of every effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    start: Ms,
    /// 0: nothing is moving.
    length: u16,
}

impl Default for Run {
    fn default() -> Self {
        Self::REST
    }
}

impl Run {
    pub const REST: Self = Self { start: 0, length: 0 };

    /// Start now and last `length` milliseconds, [`ms::CAP`] at most; not at all when reduced.
    pub fn begin(now: Ms, length: u32, policy: MotionPolicy) -> Self {
        Self::begin_capped(now, length, ms::CAP, policy)
    }

    fn begin_capped(now: Ms, length: u32, cap: u32, policy: MotionPolicy) -> Self {
        match policy {
            MotionPolicy::Full => Self { start: now, length: length.min(cap) as u16 },
            MotionPolicy::Reduced => Self::REST,
        }
    }

    /// Whether another frame is needed: true from the start until just before the end, and
    /// never again after it.
    #[inline]
    pub fn wants_frame(&self, now: Ms) -> bool {
        self.length != 0 && now >= self.start && now - self.start < self.length as Ms
    }

    /// How much of its time has gone by, 0 to 1. At rest, and after the end, 1.
    #[inline]
    pub fn part(&self, now: Ms) -> f32 {
        if self.wants_frame(now) { (now - self.start) as f32 / self.length as f32 } else { 1.0 }
    }

    /// [`Self::part`] through the arrival curve.
    #[inline]
    pub fn eased(&self, now: Ms) -> f32 {
        EASE.sample(self.part(now))
    }

    /// How long until the end, in milliseconds; 0 at rest.
    pub fn left(&self, now: Ms) -> u32 {
        if self.wants_frame(now) { (self.length as Ms - (now - self.start)) as u32 } else { 0 }
    }

    /// For the state hash: whether it is still moving. The hash changes once more when it
    /// stops, which is what draws the frame at rest.
    pub fn mark(&self, hasher: &mut StateHasher, now: Ms) {
        hasher.write_bool(self.wants_frame(now));
    }
}

/// A number that eases to wherever it is sent: the day line's marker, a progress line, a
/// timer's bar, how far a count has run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glide {
    from: f32,
    to: f32,
    /// How fast it was going when it was sent, a second: as in iOS, a change of mind bends the
    /// movement and does not stop it.
    speed: f32,
    run: Run,
}

/// Where Apple's `.smooth` spring is, `now` within `run`, and how fast it goes.
fn sprung(from: f32, to: f32, speed: f32, run: &Run, now: Ms) -> (f32, f32) {
    if !run.wants_frame(now) {
        return (to, 0.0);
    }
    let length_s = run.length as f32 / 1000.0;
    let w = 2.0 * core::f32::consts::PI * EaseKind::SMOOTH_WINDOW / length_s;
    let t = (now - run.start) as f32 / 1000.0;
    let (away, speed) = io_local_anim::after(from - to, speed, w * w, 2.0 * w, t);
    // At the end 0.08 % of the way is left, less than anyone can see: there it is in its place.
    (to + away, speed)
}

impl Glide {
    pub const fn at(value: f32) -> Self {
        Self { from: value, to: value, speed: 0.0, run: Run::REST }
    }

    /// Go to `to` in [`ms::IN`], from wherever it is now.
    pub fn set(&mut self, now: Ms, to: f32, policy: MotionPolicy) {
        self.set_in(now, to, ms::IN, policy);
    }

    /// Go to `to` in `length` milliseconds. Sending it where it is already going changes nothing.
    pub fn set_in(&mut self, now: Ms, to: f32, length: u32, policy: MotionPolicy) {
        if to == self.to {
            return;
        }
        (self.from, self.speed) = sprung(self.from, self.to, self.speed, &self.run, now);
        self.to = to;
        self.run = Run::begin(now, length, policy);
    }

    /// Fermo dov'è, cede di `quanto` e torna: oltre la fine non c'è altro.
    pub fn tira(&mut self, now: Ms, quanto: f32, policy: MotionPolicy) {
        let w = 2.0 * core::f32::consts::PI * EaseKind::SMOOTH_WINDOW / (ms::IN as f32 / 1000.0);
        self.from = self.value(now);
        self.speed = quanto * core::f32::consts::E * w;
        self.run = Run::begin(now, ms::IN, policy);
    }

    /// Be at `value`, without moving there.
    pub fn snap(&mut self, value: f32) {
        *self = Self::at(value);
    }

    pub fn value(&self, now: Ms) -> f32 {
        sprung(self.from, self.to, self.speed, &self.run, now).0
    }

    pub const fn target(&self) -> f32 {
        self.to
    }

    pub fn wants_frame(&self, now: Ms) -> bool {
        self.run.wants_frame(now)
    }

    pub const fn run(&self) -> &Run {
        &self.run
    }
}

/// The selection's brackets moving, and changing size, from one item to another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HighlightGlide {
    from: RectF,
    to: RectF,
    /// How fast each side was going when it was sent.
    speed: RectF,
    run: Run,
}

impl HighlightGlide {
    pub const fn at(rect: RectF) -> Self {
        Self { from: rect, to: rect, speed: RectF::new(0.0, 0.0, 0.0, 0.0), run: Run::REST }
    }

    pub fn move_to(&mut self, now: Ms, to: RectF, policy: MotionPolicy) {
        if to == self.to {
            return;
        }
        (self.from, self.speed) = self.sprung(now);
        self.to = to;
        self.run = Run::begin(now, ms::IN, policy);
    }

    pub fn snap(&mut self, rect: RectF) {
        *self = Self::at(rect);
    }

    pub fn rect(&self, now: Ms) -> RectF {
        self.sprung(now).0
    }

    fn sprung(&self, now: Ms) -> (RectF, RectF) {
        let one = |from, to, speed| sprung(from, to, speed, &self.run, now);
        let (x, y) = (one(self.from.x, self.to.x, self.speed.x), one(self.from.y, self.to.y, self.speed.y));
        let (w, h) = (one(self.from.w, self.to.w, self.speed.w), one(self.from.h, self.to.h, self.speed.h));
        (RectF::new(x.0, y.0, w.0, h.0), RectF::new(x.1, y.1, w.1, h.1))
    }

    pub fn wants_frame(&self, now: Ms) -> bool {
        self.run.wants_frame(now)
    }

    pub const fn run(&self) -> &Run {
        &self.run
    }
}

/// How the clock is drawn at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClockFrame {
    /// As always.
    Rest,
    /// This much of every numeral's strokes, 0 to 1.
    DrawOn(f32),
    /// The numerals that changed are on their way.
    Roll(Roll),
}

/// A changed numeral on its way: the old one leaves upward, the new one arrives from below.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Roll {
    pub old_dy: f32,
    pub old_alpha: f32,
    pub new_dy: f32,
    pub new_alpha: f32,
}

/// The clock's one effect at a time: it writes itself when the display comes on, and a
/// numeral rolls when the minute changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClockMotion {
    #[default]
    Rest,
    DrawOn(Run),
    Roll(Run),
}

impl ClockMotion {
    /// The display came on.
    pub fn wake(&mut self, now: Ms, policy: MotionPolicy) {
        *self = Self::DrawOn(Run::begin(now, ms::DRAW_ON, policy));
    }

    /// The minute changed. While the clock is still writing itself it goes on doing that,
    /// with the new numerals.
    pub fn minute(&mut self, now: Ms, policy: MotionPolicy) {
        if !matches!(self, Self::DrawOn(run) if run.wants_frame(now)) {
            *self = Self::Roll(Run::begin(now, ms::IN, policy));
        }
    }

    pub fn run(&self) -> Run {
        match *self {
            Self::Rest => Run::REST,
            Self::DrawOn(run) | Self::Roll(run) => run,
        }
    }

    pub fn wants_frame(&self, now: Ms) -> bool {
        self.run().wants_frame(now)
    }

    pub fn frame(&self, now: Ms) -> ClockFrame {
        match *self {
            Self::DrawOn(run) if run.wants_frame(now) => ClockFrame::DrawOn(run.eased(now)),
            Self::Roll(run) if run.wants_frame(now) => {
                let part = run.eased(now);
                ClockFrame::Roll(Roll { old_dy: -TRAVEL_PX * part, old_alpha: 1.0 - part, new_dy: TRAVEL_PX * (1.0 - part), new_alpha: part })
            }
            _ => ClockFrame::Rest,
        }
    }
}

/// The ring that fills while something is held (a dwell, a long press).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RingFill {
    run: Run,
    held: bool,
}

impl RingFill {
    /// The part of the hold over which the ring gathers speed.
    const LEAD: f32 = 0.2;

    /// A hold of `hold_ms` begins ([`ms::RING_CAP`] at most). Reduced: the ring is shown
    /// whole for as long as the hold lasts, and does not move.
    pub fn hold(&mut self, now: Ms, hold_ms: u32, policy: MotionPolicy) {
        self.run = Run::begin_capped(now, hold_ms, ms::RING_CAP, policy);
        self.held = true;
    }

    /// The hold ended or was given up.
    pub fn release(&mut self) {
        *self = Self::default();
    }

    /// Whether a ring is drawn at all.
    pub const fn shown(&self) -> bool {
        self.held
    }

    /// How much of the ring is filled, 0 to 1: gathering speed at first, then steady.
    pub fn filled(&self, now: Ms) -> f32 {
        if !self.held {
            return 0.0;
        }
        let part = self.run.part(now);
        let lead = Self::LEAD;
        let gone = if part < lead { part * part / (2.0 * lead) } else { part - lead * 0.5 };
        gone / (1.0 - lead * 0.5)
    }

    pub fn wants_frame(&self, now: Ms) -> bool {
        self.held && self.run.wants_frame(now)
    }

    pub const fn run(&self) -> &Run {
        &self.run
    }
}

/// How the banner and the page behind it are drawn at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BannerFrame {
    /// Whether the banner is drawn at all.
    pub visible: bool,
    /// Added to the banner's place: from [`TRAVEL_PX`] above it to 0.
    pub dy: f32,
    pub alpha: f32,
    /// The page's brightness behind it: 1 with no banner, [`PAGE_DIM`] with one.
    pub page: f32,
}

/// A banner arriving ([`ms::IN`]) and leaving ([`ms::OUT`]), the page dimming behind it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Banner {
    /// 0 gone, 1 there.
    there: Glide,
}

impl Default for Banner {
    fn default() -> Self {
        Self { there: Glide::at(0.0) }
    }
}

impl Banner {
    pub fn show(&mut self, now: Ms, policy: MotionPolicy) {
        self.there.set_in(now, 1.0, ms::IN, policy);
    }

    pub fn hide(&mut self, now: Ms, policy: MotionPolicy) {
        self.there.set_in(now, 0.0, ms::OUT, policy);
    }

    pub fn frame(&self, now: Ms) -> BannerFrame {
        let there = self.there.value(now);
        BannerFrame { visible: there > 0.0, dy: -TRAVEL_PX * (1.0 - there), alpha: there, page: 1.0 - (1.0 - PAGE_DIM) * there }
    }

    pub fn wants_frame(&self, now: Ms) -> bool {
        self.there.wants_frame(now)
    }

    pub const fn run(&self) -> &Run {
        self.there.run()
    }
}

/// The hint at an edge brightening once, and settling, when a card lands on that side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EdgePulse {
    run: Run,
}

impl EdgePulse {
    pub const fn new() -> Self {
        Self { run: Run::REST }
    }

    pub fn landed(&mut self, now: Ms, policy: MotionPolicy) {
        self.run = Run::begin(now, ms::EDGE_PULSE, policy);
    }

    /// How far above its resting brightness the hint is, 0 to 1: up in the first half, down
    /// in the second.
    pub fn level(&self, now: Ms) -> f32 {
        if !self.run.wants_frame(now) {
            return 0.0;
        }
        let part = self.run.part(now);
        if part < 0.5 { EASE.sample(part * 2.0) } else { 1.0 - EaseKind::EaseInOutCubic.sample(part * 2.0 - 1.0) }
    }

    /// The hint's brightness between `rest` and `peak`.
    pub fn tone(&self, now: Ms, rest: u8, peak: u8) -> u8 {
        (rest as f32 + (peak as f32 - rest as f32) * self.level(now) + 0.5) as u8
    }

    pub fn wants_frame(&self, now: Ms) -> bool {
        self.run.wants_frame(now)
    }

    pub const fn run(&self) -> &Run {
        &self.run
    }
}

/// Brightness running along the turn arrow, in the direction of the turn. Started twice
/// before a turn (far and near); each run ends by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TurnSweep {
    run: Run,
}

impl TurnSweep {
    pub const fn new() -> Self {
        Self { run: Run::REST }
    }

    pub fn sweep(&mut self, now: Ms, policy: MotionPolicy) {
        self.run = Run::begin(now, ms::TURN_SWEEP, policy);
    }

    /// How far along the arrow the bright part reaches, 0 to 1. At rest the whole arrow.
    pub fn head(&self, now: Ms) -> f32 {
        self.run.eased(now)
    }

    pub fn wants_frame(&self, now: Ms) -> bool {
        self.run.wants_frame(now)
    }

    pub const fn run(&self) -> &Run {
        &self.run
    }
}

/// The listening mark: three small bars that move only while the wearer speaks.
///
/// It is told of speech with [`Self::heard`]; with nothing heard for [`ms::LISTEN_STALE`]
/// the bars go back to rest and, once that is drawn, it asks for nothing. It changes at most
/// every [`ms::LISTEN_STEP`], and only the bars' small box changes ([`Self::bounds`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ListeningMark {
    heard: Option<Ms>,
    level: u8,
    drawn: [u8; 3],
}

impl ListeningMark {
    /// A bar's height at rest, in pixels.
    pub const REST: u8 = 2;
    /// A bar's greatest height, in pixels.
    pub const TALL: u8 = 10;
    /// From one bar to the next, in pixels.
    pub const PITCH: f32 = 5.0;
    const SHAPES: [[u8; 3]; 4] = [[5, 10, 6], [8, 6, 10], [4, 9, 5], [9, 5, 8]];

    /// Silent, and drawn so.
    pub const fn new() -> Self {
        Self { heard: None, level: 0, drawn: [Self::REST; 3] }
    }

    /// Whether the wearer is speaking, as far as it has been told.
    pub fn speaking_at(&self, now: Ms) -> bool {
        self.speaking(now)
    }

    /// The wearer is speaking now, this loud (0 to 255).
    pub fn heard(&mut self, now: Ms, level: u8) {
        self.heard = Some(now);
        self.level = level;
    }

    fn speaking(&self, now: Ms) -> bool {
        self.heard.is_some_and(|at| now >= at && now - at < ms::LISTEN_STALE as Ms)
    }

    /// The three bars' heights in pixels at this moment.
    pub fn bars(&self, now: Ms, policy: MotionPolicy) -> [u8; 3] {
        if !self.speaking(now) {
            return [Self::REST; 3];
        }
        let shape = match policy {
            MotionPolicy::Full => Self::SHAPES[(now / ms::LISTEN_STEP as Ms % 4) as usize],
            // Speaking is still shown, as one shape that does not move.
            MotionPolicy::Reduced => Self::SHAPES[0],
        };
        // Quiet speech moves the bars less: from 40 % of the shape to all of it.
        let scale = 102 + (self.level as u32) * 153 / 255;
        shape.map(|tall| ((tall as u32 * scale + 127) / 255).max(Self::REST as u32) as u8)
    }

    /// Whether the bars on the display are no longer the bars of this moment. Never true
    /// with the display off.
    pub fn wants_frame(&self, now: Ms, policy: MotionPolicy, display_on: bool) -> bool {
        display_on && self.bars(now, policy) != self.drawn
    }

    /// The bars were drawn as [`Self::bars`] gave them.
    pub fn drew(&mut self, bars: [u8; 3]) {
        self.drawn = bars;
    }

    /// How long until the bars can next change, in milliseconds; none while the wearer is
    /// silent (nothing to wait for).
    pub fn next_change(&self, now: Ms) -> Option<u32> {
        let at = self.heard.filter(|_| self.speaking(now))?;
        let step = ms::LISTEN_STEP as Ms;
        Some((step - now % step).min(at + ms::LISTEN_STALE as Ms - now) as u32)
    }

    /// The box the bars keep inside, centred on (`cx`, `cy`).
    pub fn bounds(cx: f32, cy: f32) -> RectF {
        RectF::from_center(cx, cy, 2.0 * Self::PITCH + 4.0, Self::TALL as f32 + 2.0)
    }

    /// Draw the bars centred on (`cx`, `cy`).
    pub fn draw<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, bars: [u8; 3], cx: f32, cy: f32, tone: u8) {
        for (at, tall) in bars.into_iter().enumerate() {
            let x = cx + (at as f32 - 1.0) * Self::PITCH;
            let half = tall as f32 * 0.5;
            painter.stroke_line(x, cy - half, x, cy + half, 2.0, false, tone, 255);
        }
    }
}

// ---------------------------------------------------------------------------------------
// Drawing: strokes shown in part, and numerals on their way.
// ---------------------------------------------------------------------------------------

/// How long a stroke is, in pixels, drawn at `scale`.
fn stroke_length(stroke: &Stroke<'_>, scale: f32) -> f32 {
    match *stroke {
        Stroke::Line(points) => points.windows(2).map(|pair| libm::hypotf(pair[1].0 - pair[0].0, pair[1].1 - pair[0].1)).sum::<f32>() * scale,
        Stroke::Arc { r, from, to, .. } => (to - from).abs().to_radians() * r * scale,
        Stroke::Round { min, max, .. } => 2.0 * ((max.0 - min.0) + (max.1 - min.1)) * scale,
        // A dot has no length: it appears when the line reaches it.
        Stroke::Dot { .. } | Stroke::Point { .. } => 0.0,
    }
}

/// Draw the first `reach` pixels of one stroke.
fn draw_stroke_reach<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, stroke: Stroke<'_>, origin: (f32, f32), scale: f32, width: f32, tone: u8, reach: f32) {
    let at = |p: (f32, f32)| (origin.0 + p.0 * scale, origin.1 + p.1 * scale);
    match stroke {
        Stroke::Line(points) => {
            let mut left = reach;
            for pair in points.windows(2) {
                if left <= 0.0 {
                    break;
                }
                let (from, to) = (at(pair[0]), at(pair[1]));
                let long = libm::hypotf(to.0 - from.0, to.1 - from.1);
                let part = if long > 0.0 { (left / long).min(1.0) } else { 1.0 };
                painter.stroke_line(from.0, from.1, from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part, width, true, tone, 255);
                left -= long;
            }
        }
        Stroke::Arc { c, r, from, to } => {
            let long = (to - from).abs().to_radians() * r * scale;
            let part = if long > 0.0 { (reach / long).min(1.0) } else { 1.0 };
            let c = at(c);
            if part >= 1.0 && to - from >= 360.0 {
                painter.stroke_circle(c.0, c.1, r * scale, width, tone, 255);
            } else if part > 0.0 {
                painter.stroke_arc(c.0, c.1, r * scale, from.to_radians(), (to - from).to_radians() * part, width, tone, 255);
            }
        }
        Stroke::Dot { c, r } => {
            let c = at(c);
            painter.fill_circle(c.0, c.1, r * scale, tone, 255);
        }
        Stroke::Point { c } => {
            let c = at(c);
            painter.fill_circle(c.0, c.1, width * 0.62, tone, 255);
        }
        Stroke::Round { min, max, r } => {
            // A box is not written: it appears whole.
            let (min, max) = (at(min), at(max));
            painter.stroke_rect(RectF::from_min_max(min.0, min.1, max.0, max.1), r * scale, width, tone, 255);
        }
    }
}

/// Draw the first `part` (0 to 1) of a shape, stroke after stroke in the order it gives them.
/// `shape` is called twice with a place to put its strokes: once to measure, once to draw.
/// Dots appear when the strokes before them are done; a shape of dots alone, at half.
pub fn draw_strokes_part<B: RenderBackend>(
    painter: &mut StereoPainter<'_, B>,
    shape: &dyn Fn(&mut dyn FnMut(Stroke<'_>)),
    origin: (f32, f32),
    scale: f32,
    width: f32,
    tone: u8,
    part: f32,
) {
    let mut whole = 0.0;
    shape(&mut |piece| whole += stroke_length(&piece, scale));
    let part = if part.is_finite() { part.clamp(0.0, 1.0) } else { 1.0 };
    if whole <= 0.0 {
        if part >= 0.5 {
            shape(&mut |piece| draw_stroke_reach(painter, piece, origin, scale, width, tone, 0.0));
        }
        return;
    }
    let mut left = whole * part;
    shape(&mut |piece| {
        let long = stroke_length(&piece, scale);
        // The last stroke is drawn whole at the end, whatever the sums rounded to.
        if left > 0.0 || part >= 1.0 {
            draw_stroke_reach(painter, piece, origin, scale, width, tone, if part >= 1.0 { long } else { left });
        }
        left -= long;
    });
}

/// [`stroke::draw_numerals`] with every numeral written to `part` (0 to 1) of its strokes, all
/// of them at the same time. At 1 it is `draw_numerals` itself. Returns how wide the text is.
#[allow(clippy::too_many_arguments)]
pub fn draw_numerals_part<B: RenderBackend>(
    painter: &mut StereoPainter<'_, B>,
    text: &str,
    x: f32,
    y: f32,
    height: f32,
    width: f32,
    tone: u8,
    align: TextAlign,
    part: f32,
) -> f32 {
    if part >= 1.0 || !part.is_finite() {
        return stroke::draw_numerals(painter, text, x, y, height, width, tone, align);
    }
    let wide = stroke::numerals_width(text, height);
    let mut left = left_of(x, wide, align);
    for ch in text.chars() {
        draw_strokes_part(painter, &|emit| stroke::numeral_strokes(ch, emit), (left, y), height, width, tone, part);
        left += (stroke::numeral_advance(ch) + stroke::NUMERAL_GAP) * height;
    }
    wide
}

/// A glyph of [`stroke`] with its strokes written to `part` (0 to 1): the turn arrow's sweep,
/// an icon that draws itself. Sized and placed as [`stroke::draw_glyph_stroked`].
#[allow(clippy::too_many_arguments)]
pub fn draw_glyph_part<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, glyph: stroke::Glyph, cx: f32, cy: f32, size: f32, width: f32, tone: u8, part: f32) {
    let origin = (cx - size * 0.5, cy - size * 0.5);
    draw_strokes_part(painter, &|emit| stroke::glyph_strokes(glyph, emit), origin, size / stroke::GLYPH_GRID, width, tone, part);
}

fn left_of(x: f32, wide: f32, align: TextAlign) -> f32 {
    match align {
        TextAlign::Left => x,
        TextAlign::Center => x - wide * 0.5,
        TextAlign::Right => x - wide,
    }
}

/// The numerals of a clock that has just changed from `old` to `new`: those that are the same
/// in the same place are drawn as always; from the first that differs, the old ones leave and
/// the new ones arrive as `roll` says, each cut off at its own box so that nothing is drawn
/// outside the clock's height. Returns how wide `new` is.
#[allow(clippy::too_many_arguments)]
pub fn draw_numerals_roll<B: RenderBackend>(
    painter: &mut StereoPainter<'_, B>,
    old: &str,
    new: &str,
    x: f32,
    y: f32,
    height: f32,
    width: f32,
    tone: u8,
    align: TextAlign,
    roll: Roll,
) -> f32 {
    let wide = stroke::numerals_width(new, height);
    // Numerals before the first that differs keep their place when the text starts at the left,
    // or when its width did not change.
    let keeps = matches!(align, TextAlign::Left) || stroke::numerals_width(old, height) == wide;
    let same = if keeps { old.chars().zip(new.chars()).take_while(|(a, b)| a == b).count() } else { 0 };
    let one = |painter: &mut StereoPainter<'_, B>, text: &str, skip: usize, dy: f32, alpha: f32| {
        let mut left = left_of(x, stroke::numerals_width(text, height), align);
        for (at, ch) in text.chars().enumerate() {
            let step = stroke::numeral_advance(ch) * height;
            if at >= skip && alpha > 0.0 {
                let mut buf = [0u8; 4];
                let text = ch.encode_utf8(&mut buf);
                if dy == 0.0 && alpha >= 1.0 {
                    stroke::draw_numerals(painter, text, left, y, height, width, tone, TextAlign::Left);
                } else {
                    painter.push_clip(RectF::new(left - width, y - width, step + 2.0 * width, height + 2.0 * width));
                    painter.with_layer(VisualProps::IDENTITY.with_offset(0.0, dy).with_opacity(alpha), |painter| {
                        stroke::draw_numerals(painter, text, left, y, height, width, tone, TextAlign::Left);
                    });
                    painter.pop_clip();
                }
            }
            left += step + stroke::NUMERAL_GAP * height;
        }
    };
    // The ones that stay.
    let mut left = left_of(x, wide, align);
    for ch in new.chars().take(same) {
        let mut buf = [0u8; 4];
        stroke::draw_numerals(painter, ch.encode_utf8(&mut buf), left, y, height, width, tone, TextAlign::Left);
        left += (stroke::numeral_advance(ch) + stroke::NUMERAL_GAP) * height;
    }
    one(painter, old, same, roll.old_dy, roll.old_alpha);
    one(painter, new, same, roll.new_dy, roll.new_alpha);
    wide
}

/// Draw a clock as its motion says: at rest, writing itself, or with numerals on their way.
/// `old` is what it showed before the minute changed (only looked at while rolling).
#[allow(clippy::too_many_arguments)]
pub fn draw_clock<B: RenderBackend>(
    painter: &mut StereoPainter<'_, B>,
    frame: ClockFrame,
    old: &str,
    new: &str,
    x: f32,
    y: f32,
    height: f32,
    width: f32,
    tone: u8,
    align: TextAlign,
) -> f32 {
    match frame {
        ClockFrame::Rest => stroke::draw_numerals(painter, new, x, y, height, width, tone, align),
        ClockFrame::DrawOn(part) => draw_numerals_part(painter, new, x, y, height, width, tone, align, part),
        ClockFrame::Roll(roll) => draw_numerals_roll(painter, old, new, x, y, height, width, tone, align, roll),
    }
}

#[cfg(test)]
mod tests {
    use std::format;
    use std::string::String;
    use std::vec::Vec;

    use io_local_icons::Icon;

    use super::*;
    use crate::backend::Tilt25D;

    const FULL: MotionPolicy = MotionPolicy::Full;
    const REDUCED: MotionPolicy = MotionPolicy::Reduced;

    /// Writes down what is drawn, with the clip in force.
    #[derive(Default)]
    struct Paper {
        drawn: Vec<String>,
        clip: Option<RectF>,
    }

    impl Paper {
        fn put(&mut self, what: String) {
            let clip = self.clip.map_or(String::new(), |c| format!(" in {:.1},{:.1},{:.1},{:.1}", c.x, c.y, c.w, c.h));
            self.drawn.push(what + &clip);
        }
    }

    impl RenderBackend for Paper {
        fn clear(&mut self, _: u8) {}
        fn set_eye(&mut self, _: f32, _: f32) {}
        fn set_depth(&mut self, _: f32) {}
        fn set_clip(&mut self, clip: Option<RectF>) {
            self.clip = clip;
        }
        fn set_tilt(&mut self, _: Tilt25D) {}
        fn fill_rect(&mut self, r: RectF, _: f32, l: u8, a: u8) {
            self.put(format!("rect {r:?} {l} {a}"));
        }
        fn stroke_rect(&mut self, r: RectF, _: f32, _: f32, l: u8, a: u8) {
            self.put(format!("box {r:?} {l} {a}"));
        }
        fn fill_linear_grad_rect(&mut self, _: RectF, _: f32, _: (f32, f32), _: (f32, f32), _: u8, _: u8, _: u8, _: u8) {}
        fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, l: u8, a: u8) {
            self.put(format!("dot {cx:.2} {cy:.2} {r:.2} {l} {a}"));
        }
        fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, w: f32, l: u8, a: u8) {
            self.put(format!("ring {cx:.2} {cy:.2} {r:.2} {w:.2} {l} {a}"));
        }
        fn stroke_arc(&mut self, cx: f32, cy: f32, r: f32, from: f32, sweep: f32, w: f32, l: u8, a: u8) {
            self.put(format!("arc {cx:.2} {cy:.2} {r:.2} {from:.3} {sweep:.3} {w:.2} {l} {a}"));
        }
        fn stroke_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, _: bool, l: u8, a: u8) {
            self.put(format!("line {x0:.2} {y0:.2} {x1:.2} {y1:.2} {w:.2} {l} {a}"));
        }
        fn fill_poly(&mut self, _: &[(f32, f32)], _: u8, _: u8) {}
        fn stroke_polyline(&mut self, _: &[(f32, f32)], _: f32, _: bool, _: u8, _: u8) {}
        fn draw_icon(&mut self, _: Icon, _: f32, _: f32, _: f32, _: f32, _: u8, _: u8) {}
        fn draw_text(&mut self, _: &str, _: f32, _: f32, _: u8, _: u8, _: u8, _: TextAlign) {}
        fn draw_text_sweep(&mut self, _: &str, _: f32, _: f32, _: u8, _: f32, _: f32, _: u8, _: u8, _: u8, _: TextAlign) {}
        fn measure_text(&self, _: &str, _: u8) -> (f32, f32) {
            (0.0, 0.0)
        }
        fn apply_radial_dim(&mut self, _: f32, _: f32, _: f32, _: f32, _: u8) {}
        fn apply_edge_fade(&mut self, _: f32, _: f32, _: f32, _: f32) {}
    }

    fn drawn(draw: impl FnOnce(&mut StereoPainter<'_, Paper>)) -> Vec<String> {
        let mut paper = Paper::default();
        draw(&mut StereoPainter::new(&mut paper));
        paper.drawn
    }

    /// Numbers that look random and are the same every run.
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            self.0 >> 20
        }
    }

    #[test]
    fn a_run_wants_frames_until_its_end_and_never_after_from_any_start() {
        let mut dice = Dice(7);
        for _ in 0..2_000 {
            let start = dice.roll() % (1 << 40);
            let asked = (dice.roll() % 3_000) as u32;
            let run = Run::begin(start, asked, FULL);
            let length = asked.min(ms::CAP) as Ms;
            if length > 0 {
                assert!(run.wants_frame(start));
                assert!(run.wants_frame(start + length - 1));
                assert!(run.part(start + length - 1) < 1.0);
            }
            assert!(!run.wants_frame(start + length), "ended {asked}");
            for _ in 0..8 {
                let later = start + length + dice.roll() % (1 << 41);
                assert!(!run.wants_frame(later));
                assert_eq!(run.part(later), 1.0);
                assert_eq!(run.left(later), 0);
            }
            // Before its start (the time is never before, but if it were): nothing, at rest.
            assert!(!run.wants_frame(start.saturating_sub(1 + dice.roll() % 1000)) || start == 0);
        }
    }

    #[test]
    fn nothing_lasts_longer_than_the_cap_and_the_ring_no_longer_than_its_own() {
        assert!(!Run::begin(1_000, 60_000, FULL).wants_frame(1_000 + ms::CAP as Ms));
        let mut ring = RingFill::default();
        ring.hold(1_000, 60_000, FULL);
        assert!(ring.wants_frame(1_000 + ms::RING_CAP as Ms - 1));
        assert!(!ring.wants_frame(1_000 + ms::RING_CAP as Ms));
        for length in [ms::IN, ms::OUT, ms::DRAW_ON, ms::EDGE_PULSE, ms::TURN_SWEEP] {
            assert!(length <= ms::CAP);
        }
    }

    /// Every effect, started at `now` under `policy`, as a list of "wants a frame at".
    fn all_started(now: Ms, policy: MotionPolicy) -> Vec<(&'static str, std::boxed::Box<dyn Fn(Ms) -> bool>)> {
        let mut clock_on = ClockMotion::default();
        clock_on.wake(now, policy);
        let mut clock_roll = ClockMotion::default();
        clock_roll.minute(now, policy);
        let mut glide = Glide::at(0.2);
        glide.set(now, 0.9, policy);
        let mut high = HighlightGlide::at(RectF::new(0.0, 0.0, 10.0, 10.0));
        high.move_to(now, RectF::new(50.0, 5.0, 30.0, 12.0), policy);
        let mut ring = RingFill::default();
        ring.hold(now, 850, policy);
        let mut banner_in = Banner::default();
        banner_in.show(now, policy);
        let mut banner_out = Banner::default();
        banner_out.show(now.saturating_sub(1_000), policy);
        banner_out.hide(now, policy);
        let mut edge = EdgePulse::default();
        edge.landed(now, policy);
        let mut turn = TurnSweep::default();
        turn.sweep(now, policy);
        std::vec![
            ("draw-on", std::boxed::Box::new(move |t| clock_on.wants_frame(t)) as std::boxed::Box<dyn Fn(Ms) -> bool>),
            ("roll", std::boxed::Box::new(move |t| clock_roll.wants_frame(t))),
            ("glide", std::boxed::Box::new(move |t| glide.wants_frame(t))),
            ("highlight", std::boxed::Box::new(move |t| high.wants_frame(t))),
            ("ring", std::boxed::Box::new(move |t| ring.wants_frame(t))),
            ("banner in", std::boxed::Box::new(move |t| banner_in.wants_frame(t))),
            ("banner out", std::boxed::Box::new(move |t| banner_out.wants_frame(t))),
            ("edge", std::boxed::Box::new(move |t| edge.wants_frame(t))),
            ("turn", std::boxed::Box::new(move |t| turn.wants_frame(t))),
        ]
    }

    #[test]
    fn no_effect_wants_a_frame_after_its_end_from_any_start() {
        let mut dice = Dice(99);
        for _ in 0..300 {
            let start = 1_000 + dice.roll() % (1 << 38);
            for (name, wants) in all_started(start, FULL) {
                assert!(wants(start), "{name} moves at its start");
                let end = if name == "ring" { ms::RING_CAP } else { ms::CAP } as Ms;
                for _ in 0..6 {
                    assert!(!wants(start + end + dice.roll() % (1 << 39)), "{name} is over");
                }
            }
        }
    }

    #[test]
    fn reduced_changes_at_once_and_asks_for_no_frame() {
        for (name, wants) in all_started(5_000, REDUCED) {
            for at in [5_000, 5_001, 5_100, 9_000] {
                assert!(!wants(at), "{name}");
            }
        }
        let mut glide = Glide::at(0.0);
        glide.set(10, 1.0, REDUCED);
        assert_eq!(glide.value(10), 1.0);
        let mut banner = Banner::default();
        banner.show(10, REDUCED);
        assert_eq!(banner.frame(10), BannerFrame { visible: true, dy: 0.0, alpha: 1.0, page: PAGE_DIM });
        let mut clock = ClockMotion::default();
        clock.wake(10, REDUCED);
        assert_eq!(clock.frame(10), ClockFrame::Rest);
        let mut ring = RingFill::default();
        ring.hold(10, 850, REDUCED);
        assert!(ring.shown());
        assert_eq!(ring.filled(10), 1.0);
    }

    #[test]
    fn the_policy_is_reduced_when_walking_low_switched_off_or_dark() {
        let good = MotionInputs { setting_full: true, walking: false, battery_pct: 20, display_on: true };
        assert_eq!(MotionPolicy::resolve(good), FULL);
        assert_eq!(MotionPolicy::resolve(MotionInputs { walking: true, ..good }), REDUCED);
        assert_eq!(MotionPolicy::resolve(MotionInputs { battery_pct: 19, ..good }), REDUCED);
        assert_eq!(MotionPolicy::resolve(MotionInputs { setting_full: false, ..good }), REDUCED);
        // With the display off nothing is started that could ask for a frame: no effect wakes it.
        assert_eq!(MotionPolicy::resolve(MotionInputs { display_on: false, ..good }), REDUCED);
    }

    #[test]
    fn the_clock_has_one_effect_at_a_time() {
        let mut clock = ClockMotion::default();
        clock.wake(1_000, FULL);
        // The minute changes while it writes itself: it goes on writing, and ends when it would have.
        clock.minute(1_100, FULL);
        assert!(matches!(clock.frame(1_150), ClockFrame::DrawOn(part) if part > 0.0 && part < 1.0));
        assert!(!clock.wants_frame(1_000 + ms::DRAW_ON as Ms));
        // At rest the minute rolls: 8 px at most, the old one out as the new one comes in.
        clock.minute(2_000, FULL);
        let ClockFrame::Roll(first) = clock.frame(2_000) else { panic!("rolls") };
        assert_eq!((first.old_dy, first.old_alpha, first.new_dy, first.new_alpha), (0.0, 1.0, TRAVEL_PX, 0.0));
        let ClockFrame::Roll(mid) = clock.frame(2_100) else { panic!("rolls") };
        assert!(mid.old_dy < 0.0 && mid.old_dy >= -TRAVEL_PX && mid.new_dy > 0.0 && mid.new_dy <= TRAVEL_PX);
        assert!((mid.old_alpha + mid.new_alpha - 1.0).abs() < 1e-6);
        assert_eq!(clock.frame(2_000 + ms::IN as Ms), ClockFrame::Rest);
        // Waking replaces a roll.
        clock.minute(3_000, FULL);
        clock.wake(3_010, FULL);
        assert!(matches!(clock, ClockMotion::DrawOn(_)));
    }

    #[test]
    fn a_glide_goes_on_from_where_it_is_and_arrives_exactly() {
        let mut glide = Glide::at(10.0);
        glide.set(0, 20.0, FULL);
        let half = glide.value(80);
        assert!(half > 15.0 && half < 20.0, "fast first: {half}");
        let before_that = glide.value(79);
        glide.set(80, 0.0, FULL);
        assert_eq!(glide.value(80), half);
        // As in iOS the change of mind bends the movement: it goes on a moment, then turns back.
        assert!((glide.value(81) - half - (half - before_that)).abs() < 0.02, "no jolt");
        assert!(glide.wants_frame(80 + ms::IN as Ms - 1));
        assert_eq!(glide.value(80 + ms::IN as Ms), 0.0);
        // Sent where it is going already: the run is not started again.
        let before = glide;
        glide.set(100, 0.0, FULL);
        assert_eq!(glide, before);
        // The highlight moves and changes size the same way.
        let mut high = HighlightGlide::at(RectF::new(0.0, 0.0, 40.0, 20.0));
        high.move_to(0, RectF::new(100.0, 10.0, 80.0, 30.0), FULL);
        let mid = high.rect(60);
        assert!(mid.x > 0.0 && mid.x < 100.0 && mid.w > 40.0 && mid.w < 80.0);
        assert_eq!(high.rect(ms::IN as Ms), RectF::new(100.0, 10.0, 80.0, 30.0));
    }

    #[test]
    fn the_ring_gathers_speed_fills_once_and_empties_on_release() {
        let mut ring = RingFill::default();
        assert!(!ring.shown());
        ring.hold(0, 850, FULL);
        let mut last = 0.0;
        for at in (0..850).step_by(10) {
            let filled = ring.filled(at);
            assert!(filled >= last && filled < 1.0);
            last = filled;
        }
        assert!(ring.filled(85) < 0.1 * 0.7, "slow at first: {}", ring.filled(85));
        assert_eq!(ring.filled(850), 1.0);
        ring.release();
        assert!(!ring.shown() && !ring.wants_frame(400));
        assert_eq!(ring.filled(400), 0.0);
    }

    #[test]
    fn the_banner_comes_and_leaves_in_its_time_with_the_page_dimmed_behind() {
        let mut banner = Banner::default();
        assert_eq!(banner.frame(0), BannerFrame { visible: false, dy: -TRAVEL_PX, alpha: 0.0, page: 1.0 });
        banner.show(1_000, FULL);
        let (there, gone) = (1_000 + ms::IN as Ms, 5_000 + ms::OUT as Ms);
        assert!(banner.wants_frame(there - 1) && !banner.wants_frame(there));
        let mid = banner.frame(1_050);
        assert!(mid.visible && mid.dy < 0.0 && mid.dy > -TRAVEL_PX && mid.page < 1.0 && mid.page > PAGE_DIM);
        assert_eq!(banner.frame(there), BannerFrame { visible: true, dy: 0.0, alpha: 1.0, page: PAGE_DIM });
        banner.hide(5_000, FULL);
        assert!(banner.wants_frame(gone - 1) && !banner.wants_frame(gone));
        assert_eq!(banner.frame(gone), BannerFrame { visible: false, dy: -TRAVEL_PX, alpha: 0.0, page: 1.0 });
        // Taken back half-way in: it leaves from where it had got to.
        banner.show(6_000, FULL);
        let at = banner.frame(6_040).alpha;
        banner.hide(6_040, FULL);
        assert_eq!(banner.frame(6_040).alpha, at);
    }

    #[test]
    fn the_edge_hint_rises_and_settles_once_and_the_arrow_sweeps_to_its_end() {
        let mut edge = EdgePulse::default();
        assert_eq!(edge.tone(0, 68, 255), 68);
        edge.landed(0, FULL);
        assert!(edge.level(120) > 0.5);
        assert!((edge.level(240) - 1.0).abs() < 0.02);
        assert_eq!(edge.tone(240, 68, 255), 255);
        assert!(edge.level(400) < edge.level(300));
        assert_eq!(edge.tone(480, 68, 255), 68);
        let mut turn = TurnSweep::default();
        assert_eq!(turn.head(0), 1.0);
        turn.sweep(0, FULL);
        assert_eq!(turn.head(0), 0.0);
        assert!(turn.head(250) > 0.5 && turn.head(250) < 1.0);
        assert_eq!(turn.head(500), 1.0);
    }

    #[test]
    fn the_listening_mark_moves_only_while_the_wearer_speaks_and_the_display_is_on() {
        let mut mark = ListeningMark::default();
        let rest = [ListeningMark::REST; 3];
        mark.drew(mark.bars(0, FULL));
        assert!(!mark.wants_frame(10_000, FULL, true), "silent: nothing");
        assert_eq!(mark.next_change(10_000), None);
        // Speech: a frame is wanted, but never with the display off.
        mark.heard(10_000, 200);
        assert!(mark.wants_frame(10_000, FULL, true));
        assert!(!mark.wants_frame(10_000, FULL, false));
        // At most ten changes a second, drawing every millisecond.
        let mut frames = 0;
        for at in 10_000..11_000 {
            if at % 50 == 0 {
                mark.heard(at, 200);
            }
            if mark.wants_frame(at, FULL, true) {
                let bars = mark.bars(at, FULL);
                assert!(bars.iter().all(|&tall| (ListeningMark::REST..=ListeningMark::TALL).contains(&tall)));
                mark.drew(bars);
                frames += 1;
            }
        }
        assert!((5..=10).contains(&frames), "{frames} frames in a second");
        assert!(mark.next_change(10_960).is_some_and(|wait| wait <= ms::LISTEN_STEP));
        // Speech stops: one frame back to rest, then nothing, for good.
        let silent = 10_950 + ms::LISTEN_STALE as Ms;
        assert!(mark.wants_frame(silent, FULL, true));
        assert_eq!(mark.bars(silent, FULL), rest);
        mark.drew(rest);
        let mut dice = Dice(3);
        for _ in 0..500 {
            let later = silent + dice.roll() % (1 << 40);
            assert!(!mark.wants_frame(later, FULL, true));
            assert_eq!(mark.next_change(later), None);
        }
        // Quiet speech moves the bars less than loud speech.
        let (mut quiet, mut loud) = (ListeningMark::default(), ListeningMark::default());
        quiet.heard(0, 0);
        loud.heard(0, 255);
        assert!(quiet.bars(0, FULL).iter().sum::<u8>() < loud.bars(0, FULL).iter().sum::<u8>());
        // Reduced: speaking is one still shape; two frames in all (on, off).
        let mut still = ListeningMark::default();
        still.heard(0, 255);
        let shape = still.bars(0, REDUCED);
        assert_ne!(shape, rest);
        assert_eq!(still.bars(100, REDUCED), shape);
        assert_eq!(still.bars(300, REDUCED), shape);
        // The bars keep inside their box.
        let bounds = ListeningMark::bounds(100.0, 50.0);
        let lines = drawn(|p| ListeningMark::draw(p, [10, 10, 10], 100.0, 50.0, 255));
        assert_eq!(lines.len(), 3);
        assert!(bounds.contains(95.0, 45.0) && bounds.contains(105.0, 55.0) && bounds.w <= 16.0 && bounds.h <= 12.0);
    }

    #[test]
    fn numerals_written_to_the_end_are_the_numerals_as_always() {
        for text in ["9:41", "10:08", "23:57", "-6.5"] {
            let whole = drawn(|p| {
                stroke::draw_numerals(p, text, 56.0, 30.0, 78.0, 5.0, 255, TextAlign::Left);
            });
            let at_end = drawn(|p| {
                draw_numerals_part(p, text, 56.0, 30.0, 78.0, 5.0, 255, TextAlign::Left, 1.0);
            });
            assert_eq!(whole, at_end, "{text}");
            let at_rest = drawn(|p| {
                draw_clock(p, ClockFrame::Rest, "9:40", text, 56.0, 30.0, 78.0, 5.0, 255, TextAlign::Left);
            });
            assert_eq!(whole, at_rest);
            // Stroke by stroke, a hair before the end, nothing is missing.
            let nearly = drawn(|p| {
                draw_numerals_part(p, text, 56.0, 30.0, 78.0, 5.0, 255, TextAlign::Left, 0.9999);
            });
            assert_eq!(nearly.len(), whole.len(), "{text}");
        }
    }

    #[test]
    fn numerals_write_themselves_a_little_at_a_time() {
        let count = |part: f32| drawn(|p| { draw_numerals_part(p, "10:28", 56.0, 30.0, 78.0, 5.0, 255, TextAlign::Left, part); }).len();
        assert_eq!(count(0.0), 0);
        let mut last = 0;
        for step in 1..=20 {
            let now = count(step as f32 / 20.0);
            assert!(now >= last, "nothing is taken back");
            last = now;
        }
        assert!(count(0.3) > 0 && count(0.3) < count(1.0));
        // The colon has no strokes to write: it appears half-way.
        let colon = |part: f32| drawn(|p| { draw_numerals_part(p, ":", 0.0, 0.0, 78.0, 5.0, 255, TextAlign::Left, part); }).len();
        assert_eq!((colon(0.4), colon(0.6)), (0, 2));
        // A glyph is written the same way, and whole at the end.
        let whole = drawn(|p| stroke::draw_glyph_stroked(p, stroke::Glyph::ChevRight, 50.0, 50.0, 24.0, 2.0, 255));
        assert_eq!(drawn(|p| draw_glyph_part(p, stroke::Glyph::ChevRight, 50.0, 50.0, 24.0, 2.0, 255, 1.0)), whole);
        assert_eq!(drawn(|p| draw_glyph_part(p, stroke::Glyph::ChevRight, 50.0, 50.0, 24.0, 2.0, 255, 0.4)).len(), 1);
    }

    #[test]
    fn only_the_numerals_that_changed_roll_and_each_is_cut_at_its_own_box() {
        let roll = Roll { old_dy: -4.0, old_alpha: 0.5, new_dy: 4.0, new_alpha: 0.5 };
        let frame = drawn(|p| {
            draw_numerals_roll(p, "9:41", "9:42", 56.0, 30.0, 78.0, 5.0, 255, TextAlign::Left, roll);
        });
        let still: Vec<_> = frame.iter().filter(|line| !line.contains(" in ")).collect();
        let moving: Vec<_> = frame.iter().filter(|line| line.contains(" in ")).collect();
        let nine_colon_four = drawn(|p| {
            stroke::draw_numerals(p, "9:4", 56.0, 30.0, 78.0, 5.0, 255, TextAlign::Left);
        });
        assert_eq!(still.iter().map(|line| line.as_str()).collect::<Vec<_>>(), nine_colon_four.iter().map(|line| line.as_str()).collect::<Vec<_>>());
        // The 1 leaving (two lines) and the 2 arriving (an arc and two lines).
        assert_eq!(moving.len(), 5);
        // Half bright, and inside a box no taller than the clock and its stroke.
        for line in &moving {
            assert!(line.contains(" 255 128 in ") || line.contains(" 255 127 in "), "{line}");
            let clip: Vec<f32> = line.rsplit(" in ").next().unwrap().split(',').map(|n| n.parse().unwrap()).collect();
            assert_eq!((clip[1], clip[3]), (25.0, 88.0));
        }
        // At the roll's end it is the clock as always.
        let end = drawn(|p| {
            draw_numerals_roll(p, "9:41", "9:42", 56.0, 30.0, 78.0, 5.0, 255, TextAlign::Left, Roll { old_dy: -8.0, old_alpha: 0.0, new_dy: 0.0, new_alpha: 1.0 });
        });
        let whole = drawn(|p| {
            stroke::draw_numerals(p, "9:42", 56.0, 30.0, 78.0, 5.0, 255, TextAlign::Left);
        });
        assert_eq!(end, whole);
        // 9:59 to 10:00 is a different width: every numeral changes place, so all of them roll.
        let wide = drawn(|p| {
            draw_numerals_roll(p, "9:59", "10:00", 56.0, 30.0, 78.0, 5.0, 255, TextAlign::Left, roll);
        });
        assert!(wide.iter().all(|line| line.contains(" in ")));
        // Set from the right, a change of width moves them all too; the same width does not.
        let right = |old: &str, new: &str| drawn(|p| {
            draw_numerals_roll(p, old, new, 484.0, 30.0, 56.0, 5.0, 255, TextAlign::Right, roll);
        });
        assert!(right("11", "12").iter().all(|line| line.contains(" in ")));
        // The 1 that stays is two lines.
        assert_eq!(right("18", "17").iter().filter(|line| !line.contains(" in ")).count(), 2);
    }

    #[test]
    fn the_hash_changes_when_an_effect_stops_so_the_frame_at_rest_is_drawn() {
        let run = Run::begin(1_000, ms::IN, FULL);
        let hash = |now: Ms| {
            let mut hasher = StateHasher::new();
            run.mark(&mut hasher, now);
            hasher.finish()
        };
        assert_eq!(hash(1_000), hash(1_100));
        let end = 1_000 + ms::IN as Ms;
        assert_ne!(hash(end - 1), hash(end));
        assert_eq!(hash(end), hash(99_999_999));
    }

    #[test]
    fn a_slide_depends_on_time_alone_goes_on_without_a_jump_and_ends() {
        assert_eq!((page_slide(0.0), page_slide(1.0)), (0.0, 1.0));
        assert!(page_slide(0.02) < 0.02 && page_slide(0.5) > 0.9, "sets off gently, then settles");
        let mut slide = Slide::at(0.0);
        assert!(!slide.moving());
        slide.send(1.0, 0.6);
        let mut last = 0.0;
        let mut frames = 0;
        while slide.moving() {
            let at = slide.step(1.0 / 60.0);
            assert!(at >= last && at - last < 0.1, "smooth: {last} to {at}");
            last = at;
            frames += 1;
        }
        assert_eq!((slide.value(), frames), (1.0, 36));
        // Sent back on the way: from where it is, and with the way it has.
        slide.send(0.0, 0.6);
        for _ in 0..7 {
            slide.step(1.0 / 60.0);
        }
        let mid = slide.value();
        assert!(mid > 0.3 && mid < 0.7, "{mid}");
        slide.send(1.0, 0.6);
        assert_eq!(slide.value(), mid);
        let first = slide.step(1.0 / 60.0);
        assert!((first - mid).abs() < 0.06, "no jump: {mid} to {first}");
        let mut frames = 1;
        while slide.moving() {
            slide.step(1.0 / 60.0);
            frames += 1;
        }
        assert_eq!(frames, 36);
        // Sending it where it is going changes nothing; at rest it stays, for good.
        let before = slide;
        slide.send(1.0, 0.6);
        assert_eq!(slide, before);
        assert_eq!(slide.step(100.0), 1.0);
        assert!(!slide.moving());
    }

    #[test]
    fn frames_are_wanted_until_the_one_at_rest_is_drawn_and_never_with_nothing_moving() {
        let mut settle = Settle::default();
        for _ in 0..100 {
            assert!(!settle.wants(false));
        }
        assert!(settle.wants(true));
        settle.drew(true);
        // It stopped: one more frame, then nothing.
        assert!(settle.wants(false));
        assert!(settle.wants(false), "until it is drawn");
        settle.drew(false);
        assert!(!settle.wants(false));
    }

    #[test]
    fn walking_is_the_head_bobbing_and_is_over_a_moment_after_it_stops() {
        let mut walk = Walk::default();
        let dt = 1.0 / 60.0;
        // Reading, nodding once: not walking.
        for n in 0..120 {
            walk.motion(if n < 10 { 60.0 } else { 3.0 });
            assert!(!walk.tick(dt));
        }
        // Two steps a second.
        for n in 0..180 {
            walk.motion(45.0 * (n as f32 * dt * 2.0 * core::f32::consts::TAU).sin());
            walk.tick(dt);
        }
        assert!(walk.walking());
        // Standing still: the sensor says nothing more.
        for _ in 0..(4.0 / dt) as usize {
            walk.tick(dt);
        }
        assert!(!walk.walking());
        assert!(!walk.tick(f32::NAN) && !walk.tick(3600.0));
    }
}
