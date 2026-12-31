//! "Look around": on the resting dashboard, turning the head brings what is beside it into view.
//!
//! This is only the arithmetic: where the view is, given how the head has turned. It knows
//! nothing of the sensor, the display or what the pages hold, so it runs the same in a test.
//! Angles are degrees, rates degrees a second, times seconds. Yaw grows as the head turns LEFT
//! (the stabilizer's sign), and it is only ever compared with itself: a compass could be fed in
//! its place later without a change here.
//!
//! The rules, in the order they are applied:
//! - **Out of the way.** While `paused` (a banner, another page, a route, the first moment after
//!   the page appears) or while the wearer is walking, the view is home and "ahead" is wherever
//!   the head points. After a pause the first reading of the head says where that is, so a
//!   display that was off, with the head turned meanwhile, starts square on home.
//! - **Ahead follows the body.** Home sits "ahead". While home is in front and the head is quiet
//!   ([`QUIET_DPS`]), ahead creeps after the head ([`TRACK_TAU_S`]), so the sensor's drift and a slow turn of the body are taken up
//!   and never move the view. A turn held short of a side page is taken up the same way.
//! - **A glance.** Past [`TRIGGER_DEG`] to a side that has something, with the head come to rest
//!   ([`SETTLE_DPS`]), the side page is in front. Short of that nothing moves but the words at
//!   the edge. The page then comes across in ONE slide that takes [`SLIDE_S`], slow at both
//!   ends, whatever the head does meanwhile: the head says only where to go, never where the
//!   view is, so the sensor's small steps are not seen in it.
//! - **Back.** Looking back inside [`RETURN_DEG`] is home again, by the same slide (less than it
//!   took to leave home, so the view does not flicker at one angle). A change of mind on the
//!   way goes on from where the view is, with no jump.
//! - **Held.** A side page looked at without moving for [`SIDE_HOLD_S`] has been read, or the
//!   body has turned: home comes back in front, where the head now points. Further round than
//!   any page ([`BEYOND_DEG`]) is the body turning or something in the room: home at once.
//! - **Not a shake, not a nod.** Two fast swings one after the other the opposite way, or the
//!   head pitching harder than it turns, hold the view where it is for a moment.

/// The three numbers to tune the feel by.
/// A side page comes across once the head is this far off ahead and has come to rest.
pub const TRIGGER_DEG: f32 = 10.0;
/// Back inside this much of ahead, home comes back.
pub const RETURN_DEG: f32 = 5.0;
/// How long a page takes to come across, slow at both ends
/// ([`io_local_ui::motion::PAGE_SLIDE_EASE`]).
pub const SLIDE_S: f32 = 0.6;

/// Further round than this there is no page: the body turned, or the wearer looks at the room.
pub const BEYOND_DEG: f32 = 38.0;
/// A hint of what is to a side shows from this much towards it.
pub const HINT_DEG: f32 = 2.5;
/// Slower than this the head is at rest.
pub const SETTLE_DPS: f32 = 25.0;
/// Slower than this it is not moving on purpose: ahead follows, and time held counts.
pub const QUIET_DPS: f32 = 12.0;
/// A swing this fast, followed inside [`SHAKE_WINDOW_S`] by one the other way, is a shake.
pub const SHAKE_DPS: f32 = 90.0;
pub const SHAKE_WINDOW_S: f32 = 0.7;
/// A nod: pitching at least this fast, and this many times faster than turning.
pub const NOD_DPS: f32 = 40.0;
pub const NOD_OVER_YAW: f32 = 1.3;
/// How long a shake or nod holds the view where it is.
pub const FREEZE_S: f32 = 0.5;
/// How fast ahead creeps after the head while home is in front.
pub const TRACK_TAU_S: f32 = 1.5;
/// And how fast it goes to the head when home is brought back in front.
pub const RECENTRE_TAU_S: f32 = 0.35;
/// Home has been brought back when ahead is this near the head.
pub const RECENTRED_DEG: f32 = 1.5;
/// A side page looked at this long without moving gives way to home.
pub const SIDE_HOLD_S: f32 = 6.0;
/// After the page appears (a wake, a banner gone) nothing moves for this long.
pub const START_S: f32 = 0.8;
/// The rate is trusted this far ahead, to make up for the time a frame takes.
pub const LEAD_S: f32 = 0.03;
/// Walking: the head bobs. Smoothed pitch rate above [`WALK_ON_DPS`] is walking, and it is over
/// when it has been below [`WALK_OFF_DPS`] for [`WALK_CALM_S`].
pub const WALK_ON_DPS: f32 = 14.0;
pub const WALK_OFF_DPS: f32 = 7.0;
pub const WALK_CALM_S: f32 = 1.5;
const WALK_TAU_S: f32 = 1.0;
/// A reading older than this says nothing about how fast the head turns now: the sensor only
/// speaks when the head moves.
const STALE_S: f32 = 0.12;
/// The longest step taken at once, however long the display slept between two.
const MAX_STEP_S: f32 = 0.05;

/// Which sides have something to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sides {
    pub left: bool,
    pub right: bool,
}

impl Sides {
    pub const NONE: Self = Self { left: false, right: false };
    pub const BOTH: Self = Self { left: true, right: true };

    /// `side` is -1 for the left, 1 for the right.
    fn has(self, side: i8) -> bool {
        if side < 0 { self.left } else { side > 0 && self.right }
    }
}

/// What a side can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Left: the timers running and the rest of today's events.
    Today,
    /// Left: the to-dos, when there are more than home has room for.
    Todos,
    /// Right: the newest card, whole.
    Card,
    /// Right: the last answer to a question asked.
    Answer,
    /// Right: notifications not yet read.
    Notices,
    /// Either side: a page of the dashboard the wearer made.
    Made,
}

impl Page {
    /// Two words at most, for the edge of home.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Today => "Oggi",
            Self::Todos => "Da fare",
            Self::Card => "Ultima scheda",
            Self::Answer => "Risposta",
            Self::Notices => "Nuove",
            Self::Made => "La mia pagina",
        }
    }
}

/// What there is to show, counted by the dashboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Context {
    /// A timer is counting down.
    pub timer: bool,
    /// An event is on now or starts within the hour.
    pub soon: bool,
    /// Events still to come today, counting one that is on now.
    pub events: u8,
    pub todos: u8,
    /// There is a card to read.
    pub card: bool,
    /// There is an answer to the last question asked.
    pub answer: bool,
    /// Notifications not yet read.
    pub unread: u8,
}

/// How many to-dos and events home itself shows: a side page is for what does not fit there.
const HOME_TODOS: u8 = 2;
const HOME_EVENTS: u8 = 2;

/// What goes on the left and on the right of home, or nothing.
///
/// A kind of thing is always on the same side: what has a time on the left, what was said or
/// sent on the right. So a page never changes sides, and a side with nothing worth the turn of
/// the head stays shut. On each side the more pressing thing wins.
pub fn neighbours(ctx: &Context) -> [Option<Page>; 2] {
    let left = if ctx.timer || ctx.soon || ctx.events > HOME_EVENTS {
        Some(Page::Today)
    } else if ctx.todos > HOME_TODOS {
        Some(Page::Todos)
    } else {
        None
    };
    let right = if ctx.unread > 0 {
        Some(Page::Notices)
    } else if ctx.card {
        Some(Page::Card)
    } else if ctx.answer {
        Some(Page::Answer)
    } else {
        None
    };
    [left, right]
}

use io_local_ui::motion::Slide;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LookAround {
    /// The yaw that is "ahead", where home sits.
    ahead_deg: f32,
    yaw_deg: f32,
    yaw_dps: f32,
    pitch_dps: f32,
    /// Whether a reading has come since the view was last paused, and how long ago the last did.
    seen: bool,
    since_s: f32,
    /// The page in front when the head rests: -1 left, 0 home, 1 right.
    page: i8,
    /// Where the view is now and where it is going: -1.0 the left page whole, 0.0 home, 1.0
    /// the right page whole.
    slide: Slide,
    /// Pages change at once, with no slide (the wearer's choice, or the battery is low).
    at_once: bool,
    /// How long the head has been quiet on a side page.
    held_s: f32,
    /// Home is being brought back in front: no side page until the head is near ahead again.
    recentring: bool,
    /// The last fast swing: its direction and how long ago.
    swing: i8,
    swing_ago_s: f32,
    frozen_s: f32,
    start_s: f32,
    bob_dps: f32,
    walking: bool,
    calm_s: f32,
}

impl Default for LookAround {
    fn default() -> Self {
        Self::new()
    }
}

fn wrap(deg: f32) -> f32 {
    let mut deg = deg;
    while deg >= 180.0 {
        deg -= 360.0;
    }
    while deg < -180.0 {
        deg += 360.0;
    }
    deg
}

/// `1 - e^(-dt / tau)` near enough, and never more than 1: the part of the way to go in `dt`.
fn part(dt: f32, tau: f32) -> f32 {
    let x = dt / tau;
    // Padé: exact to a few parts in a thousand for the steps taken here, with no `exp`.
    (x / (1.0 + 0.5 * x + 0.125 * x * x)).min(1.0)
}

impl LookAround {
    pub const fn new() -> Self {
        Self {
            ahead_deg: 0.0,
            yaw_deg: 0.0,
            yaw_dps: 0.0,
            pitch_dps: 0.0,
            seen: false,
            since_s: 0.0,
            page: 0,
            slide: Slide::at(0.0),
            at_once: false,
            held_s: 0.0,
            recentring: false,
            swing: 0,
            swing_ago_s: 10.0,
            frozen_s: 0.0,
            start_s: START_S,
            bob_dps: 0.0,
            walking: false,
            calm_s: 0.0,
        }
    }

    /// A reading of the head: its yaw, and how fast it turns and pitches.
    pub fn motion(&mut self, yaw_deg: f32, yaw_dps: f32, pitch_dps: f32) {
        if !yaw_deg.is_finite() || !yaw_dps.is_finite() || !pitch_dps.is_finite() {
            return;
        }
        if !self.seen {
            self.ahead_deg = yaw_deg;
        }
        self.seen = true;
        self.since_s = 0.0;
        self.yaw_deg = yaw_deg;
        self.yaw_dps = yaw_dps;
        self.pitch_dps = pitch_dps;
    }

    /// How far the head is turned from ahead, to the RIGHT positive.
    pub fn off_deg(&self) -> f32 {
        -wrap(self.yaw_deg - self.ahead_deg)
    }

    /// Where the view is: -1.0 the left page whole in front, 0.0 home, 1.0 the right page.
    pub fn at(&self) -> f32 {
        self.slide.value()
    }

    /// Whether the view is on its way somewhere: frames are wanted one after another only
    /// while it is.
    pub fn sliding(&self) -> bool {
        self.slide.moving()
    }

    /// Whether pages change at once, with no slide.
    pub fn set_at_once(&mut self, at_once: bool) {
        self.at_once = at_once;
    }

    /// The page in front when the head is at rest: -1 left, 0 home, 1 right.
    pub fn page(&self) -> i8 {
        self.page
    }

    pub fn walking(&self) -> bool {
        self.walking
    }

    /// Nothing is moving and nothing is being timed: the display need not be drawn again until
    /// the head moves.
    pub fn resting(&self) -> bool {
        self.page == 0 && !self.slide.moving() && self.slide.value() == 0.0 && !self.recentring
    }

    /// Whether to say in words what is on `side` (-1 left, 1 right) at the edge of home: when
    /// the head starts that way. (A small mark is at the edge all the time; that costs nothing.)
    pub fn hint(&self, side: i8, sides: Sides) -> bool {
        sides.has(side)
            && self.page == 0
            && !self.walking
            && !self.recentring
            && self.start_s <= 0.0
            && self.off_deg() * side as f32 >= HINT_DEG
    }

    fn home(&mut self) {
        self.ahead_deg = self.yaw_deg;
        self.page = 0;
        self.held_s = 0.0;
        self.recentring = false;
        self.swing = 0;
        self.frozen_s = 0.0;
    }

    /// Go on by `dt_s`. `paused`: something else has the display or the wearer's eye. `sides`:
    /// which sides have a page. Returns where the view is, as [`Self::at`].
    pub fn tick(&mut self, dt_s: f32, paused: bool, sides: Sides) -> f32 {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return self.at();
        }
        let mut left = dt_s;
        while left > 0.0 {
            let dt = left.min(MAX_STEP_S);
            self.step(dt, paused, sides);
            left -= dt;
            // A long sleep of the display is one long step of nothing: no need to walk it all.
            if left > 1.0 && self.resting() {
                break;
            }
        }
        self.at()
    }

    fn step(&mut self, dt: f32, paused: bool, sides: Sides) {
        self.since_s += dt;
        let stale = self.since_s > STALE_S;
        let yaw_dps = if stale { 0.0 } else { self.yaw_dps };
        let pitch_dps = if stale { 0.0 } else { self.pitch_dps };
        let (turning, pitching) = (yaw_dps.abs(), pitch_dps.abs());

        // Walking: the head bobs, whichever way it faces.
        self.bob_dps += (pitching - self.bob_dps) * part(dt, WALK_TAU_S);
        if self.bob_dps > WALK_ON_DPS {
            self.walking = true;
            self.calm_s = 0.0;
        } else if self.walking {
            self.calm_s = if self.bob_dps < WALK_OFF_DPS { self.calm_s + dt } else { 0.0 };
            if self.calm_s >= WALK_CALM_S {
                self.walking = false;
            }
        }

        if paused {
            // Where the head points when this is over is not known until it next moves (the
            // display may have been off): the first reading after it says where ahead is.
            self.start_s = START_S;
            self.seen = false;
        } else if self.start_s > 0.0 {
            self.start_s -= dt;
        }
        if paused || !self.seen || self.start_s > 0.0 {
            // Something else has the display: home is there at once, under it.
            self.home();
            self.slide.snap(0.0);
            return;
        }
        if self.walking {
            self.home();
            self.ease(dt);
            return;
        }
        // A shake is two fast swings, one each way; a nod pitches harder than it turns.
        self.swing_ago_s += dt;
        if turning > SHAKE_DPS {
            let way: i8 = if yaw_dps > 0.0 { 1 } else { -1 };
            if self.swing == -way && self.swing_ago_s < SHAKE_WINDOW_S {
                self.frozen_s = FREEZE_S;
            }
            self.swing = way;
            self.swing_ago_s = 0.0;
        }
        if pitching > NOD_DPS && pitching > NOD_OVER_YAW * turning {
            self.frozen_s = FREEZE_S;
        }
        if self.frozen_s > 0.0 {
            self.frozen_s -= dt;
            // Held where it was: on the page it was on (or going to), whole.
            self.ease(dt);
            return;
        }

        // Turned to the right is positive from here on; the rate reaches a little ahead.
        let off = self.off_deg() - yaw_dps * LEAD_S;
        let side: i8 = if off > 0.0 { 1 } else { -1 };
        let far = off.abs();
        let open = sides.has(side);
        let quiet = turning < QUIET_DPS;

        if self.page == 0 {
            if far > BEYOND_DEG {
                // Further round than any page: the body turned. Home comes to the head.
                self.recentring = true;
            }
            // Ahead follows the head while the head is quiet, so drift, a slow turn of the body
            // and a turn that is held are taken up, and a quick glance is measured whole. It
            // goes quickly when home is being brought back.
            if self.recentring || quiet {
                let tau = if self.recentring { RECENTRE_TAU_S } else { TRACK_TAU_S };
                self.ahead_deg = wrap(self.ahead_deg + wrap(self.yaw_deg - self.ahead_deg) * part(dt, tau));
            }
            if self.recentring {
                self.recentring = self.off_deg().abs() > RECENTRED_DEG;
            } else if open && far > TRIGGER_DEG && turning < SETTLE_DPS {
                self.page = side;
                self.held_s = 0.0;
            }
        } else {
            let towards = off * self.page as f32;
            self.held_s = if quiet { self.held_s + dt } else { 0.0 };
            if towards < RETURN_DEG {
                // Looked back.
                self.page = 0;
            } else if !sides.has(self.page) || towards > BEYOND_DEG || self.held_s >= SIDE_HOLD_S {
                // Nothing there any more, turned right round, or read: home comes to the head.
                self.page = 0;
                self.recentring = true;
            }
        }

        self.ease(dt);
    }

    /// The view goes to the page in front, in one slide that only time moves.
    fn ease(&mut self, dt: f32) {
        if self.at_once {
            self.slide.snap(self.page as f32);
            return;
        }
        self.slide.send(self.page as f32, SLIDE_S);
        self.slide.step(dt);
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// A head: turns to where it is told at a steady rate, and says so the way the sensor does.
    struct Head {
        look: LookAround,
        yaw: f32,
        paused: bool,
        sides: Sides,
        /// The furthest the view was from home since this was last cleared.
        furthest: f32,
    }

    impl Head {
        fn new() -> Self {
            let mut head = Self { look: LookAround::new(), yaw: 0.0, paused: false, sides: Sides::BOTH, furthest: 0.0 };
            head.look.motion(0.0, 0.0, 0.0);
            // The page has been up a while.
            head.rest(4.0);
            head
        }

        fn frame(&mut self, yaw_dps: f32, pitch_dps: f32) {
            // To the right is yaw going down.
            self.yaw -= yaw_dps * DT;
            if yaw_dps != 0.0 || pitch_dps != 0.0 {
                self.look.motion(self.yaw, -yaw_dps, pitch_dps);
            }
            let at = self.look.tick(DT, self.paused, self.sides);
            self.furthest = self.furthest.max(at.abs());
        }

        /// Turn `deg` to the right (left if negative) at `dps`.
        fn turn(&mut self, deg: f32, dps: f32) {
            let frames = (deg.abs() / dps / DT).round() as usize;
            for _ in 0..frames {
                self.frame(dps * deg.signum(), 0.0);
            }
        }

        fn rest(&mut self, seconds: f32) {
            for _ in 0..(seconds / DT) as usize {
                self.frame(0.0, 0.0);
            }
        }
    }

    #[test]
    fn a_glance_shows_the_side_page_and_looking_back_is_home() {
        let mut head = Head::new();
        assert!(head.look.resting());
        head.turn(18.0, 80.0);
        // Still turning, nothing has moved: the page waits for the head to come to rest.
        assert_eq!(head.look.at(), 0.0);
        head.rest(0.3);
        // Then it is on its way, and there after the time a slide takes.
        assert!(head.look.at() > 0.0 && head.look.at() < 1.0 && head.look.sliding(), "{}", head.look.at());
        head.rest(SLIDE_S);
        assert_eq!((head.look.page(), head.look.at(), head.look.sliding()), (1, 1.0, false));
        head.rest(2.0);
        assert_eq!((head.look.page(), head.look.at()), (1, 1.0));
        head.turn(-18.0, 80.0);
        head.rest(0.4 + SLIDE_S);
        assert_eq!((head.look.page(), head.look.at()), (0, 0.0));
        // And the same to the left.
        head.turn(-18.0, 60.0);
        head.rest(0.4 + SLIDE_S);
        assert_eq!((head.look.page(), head.look.at()), (-1, -1.0));
        head.turn(18.0, 60.0);
        head.rest(0.4 + SLIDE_S);
        assert_eq!((head.look.page(), head.look.at()), (0, 0.0));
        assert!(head.look.resting());
    }

    /// The sensor's own steps and noise, as on the glasses: uneven, a fraction of a degree.
    fn jitter(n: usize) -> f32 {
        let n = (n as u32).wrapping_mul(2_654_435_761);
        ((n >> 16) % 500) as f32 / 1000.0 - 0.25
    }

    #[test]
    fn once_begun_a_slide_is_moved_by_time_alone_however_the_head_jitters() {
        // The same glance twice: once with a head that then holds still, once with one that
        // trembles and creeps all the way through the slide.
        let track = |shaky: bool| -> std::vec::Vec<f32> {
            let mut head = Head::new();
            head.turn(14.0, 60.0);
            let mut track = std::vec::Vec::new();
            for n in 0..90 {
                if shaky {
                    // Uneven steps of up to a quarter of a degree, at up to 15 degrees a second.
                    let step = jitter(n);
                    head.yaw -= step;
                    head.look.motion(head.yaw, -step / DT, jitter(n + 7) * 20.0);
                    head.look.tick(DT, false, head.sides);
                } else {
                    head.frame(0.0, 0.0);
                }
                if head.look.sliding() || !track.is_empty() {
                    track.push(head.look.at());
                }
            }
            track
        };
        let (still, shaky) = (track(false), track(true));
        assert!(still.len() > 40);
        // The slide is the curve and nothing else: 36 frames of it at 60 a second.
        for (n, at) in still.iter().take(36).enumerate() {
            let want = io_local_ui::motion::page_slide((n + 1) as f32 * DT / SLIDE_S);
            assert!((at - want).abs() < 1e-3, "frame {n}: {at}, the curve says {want}");
        }
        // It only ever goes on, in steps a slide would take, and ends whole.
        for pair in still.windows(2) {
            assert!(pair[1] >= pair[0] && pair[1] - pair[0] < 0.1, "{pair:?}");
        }
        assert_eq!(still[36..].iter().filter(|at| **at != 1.0).count(), 0);
        // With the head trembling it is the same track, frame for frame.
        let from = shaky.len().min(still.len());
        assert!(from > 40);
        assert_eq!(&shaky[..36], &still[..36]);
    }

    #[test]
    fn a_change_of_mind_on_the_way_goes_on_from_where_the_view_is() {
        let mut head = Head::new();
        head.turn(14.0, 60.0);
        // A good part of the slide gone (it begins when the head is known to have stopped): back it goes.
        head.rest(STALE_S + SLIDE_S * 0.15);
        let before = head.look.at();
        assert!(before > 0.2 && before < 0.8 && head.look.page() == 1, "{before}");
        let mut last = before;
        let mut turned = false;
        let mut since = 0;
        for frame in 0..90 {
            // Back to ahead at 60 degrees a second, then still.
            if frame < 14 {
                head.frame(-60.0, 0.0);
            } else {
                head.frame(0.0, 0.0);
            }
            let at = head.look.at();
            // No jump, either where it turns round or after.
            assert!((at - last).abs() < 0.1, "frame {frame}: {last} to {at}");
            if head.look.page() == 0 {
                // It bends, as in iOS: carried on for a few frames by the way it had, then only home.
                since += 1;
                assert!(at <= last || since < 8, "frame {frame}: {last} to {at}");
                turned = true;
            }
            last = at;
        }
        assert!(turned);
        assert_eq!((head.look.page(), head.look.at()), (0, 0.0));
        assert!(head.look.resting());
    }

    #[test]
    fn no_frame_is_wanted_once_the_slide_has_ended() {
        let mut head = Head::new();
        assert!(!head.look.sliding());
        head.turn(14.0, 60.0);
        head.rest(0.2);
        assert!(head.look.sliding());
        head.rest(SLIDE_S);
        // The side page is in front and being read: nothing moves, however long.
        for _ in 0..(3.0 / DT) as usize {
            head.frame(0.0, 0.0);
            assert!(!head.look.sliding());
            assert_eq!(head.look.at(), 1.0);
        }
        // Trembling on the page wants none either.
        for n in 0..120 {
            head.frame(jitter(n) * 30.0, 0.0);
            assert!(!head.look.sliding());
        }
        head.turn(-14.0, 60.0);
        head.rest(0.3 + SLIDE_S);
        assert!(!head.look.sliding() && head.look.resting());
        // Changing at once (the wearer's choice, a low battery): there, and never a frame.
        head.look.set_at_once(true);
        head.turn(14.0, 60.0);
        head.rest(0.2);
        assert_eq!((head.look.at(), head.look.sliding()), (1.0, false));
    }

    #[test]
    fn small_movements_do_not_move_the_view() {
        let mut head = Head::new();
        // Reading, talking: a few degrees each way, again and again.
        for _ in 0..10 {
            head.turn(4.0, 20.0);
            head.turn(-8.0, 25.0);
            head.turn(4.0, 15.0);
            head.rest(0.3);
        }
        // Never a page, and not a pixel of slide.
        assert_eq!(head.furthest, 0.0);
        assert_eq!(head.look.page(), 0);
        head.rest(0.5);
        assert!(head.look.resting());
    }

    #[test]
    fn a_turn_held_short_of_a_page_is_taken_up_and_home_stays() {
        let mut head = Head::new();
        // Eight degrees and stay there: short of the page.
        head.turn(8.0, 40.0);
        head.rest(0.5);
        assert_eq!((head.look.page(), head.look.at(), head.furthest), (0, 0.0, 0.0));
        head.rest(5.0);
        assert!(head.look.off_deg().abs() < 1.0, "{}", head.look.off_deg());
        // From there a glance is a glance again, measured from where the head now rests.
        head.turn(16.0, 80.0);
        head.rest(0.4 + SLIDE_S);
        assert_eq!(head.look.page(), 1);
    }

    #[test]
    fn a_side_page_held_gives_way_to_home_where_the_head_now_points() {
        let mut head = Head::new();
        head.turn(20.0, 80.0);
        head.rest(SIDE_HOLD_S - 1.0);
        assert_eq!((head.look.page(), head.look.at()), (1, 1.0));
        head.rest(2.0 + SLIDE_S);
        // Home is in front again though the head never turned back, and stays.
        assert_eq!((head.look.page(), head.look.at()), (0, 0.0));
        head.rest(3.0);
        assert_eq!((head.look.page(), head.look.at()), (0, 0.0));
        assert!(head.look.off_deg().abs() < 1.0 && head.look.resting());
        // Turning back to where ahead used to be is now a glance to the left.
        head.turn(-20.0, 80.0);
        head.rest(0.4 + SLIDE_S);
        assert_eq!(head.look.page(), -1);
    }

    #[test]
    fn the_sensors_drift_and_a_slow_turn_of_the_body_are_taken_up() {
        let mut head = Head::new();
        // Drift: a degree a second for a minute, which no head would call turning.
        for _ in 0..60 * 60 {
            head.yaw -= 1.0 * DT;
            head.look.motion(head.yaw, -1.0, 0.0);
            let at = head.look.tick(DT, false, head.sides);
            head.furthest = head.furthest.max(at.abs());
        }
        assert_eq!(head.furthest, 0.0);
        // The body turning slowly, a quarter of the way round at six degrees a second.
        head.turn(90.0, 6.0);
        assert_eq!((head.furthest, head.look.page()), (0.0, 0));
        // Turned right round quickly: further than any page, so home stays in front.
        head.turn(120.0, 150.0);
        head.rest(2.5);
        assert_eq!((head.look.page(), head.look.at()), (0, 0.0));
        assert!(head.look.off_deg().abs() < 1.5, "{}", head.look.off_deg());
    }

    #[test]
    fn a_shake_or_a_nod_is_not_a_glance() {
        let mut head = Head::new();
        // A shake of the head: fast, one way and the other, as shake-to-sleep looks for.
        head.turn(-8.0, 160.0);
        head.furthest = 0.0;
        for _ in 0..3 {
            head.turn(16.0, 160.0);
            head.turn(-16.0, 160.0);
        }
        head.turn(8.0, 160.0);
        head.rest(1.0);
        assert_eq!(head.look.page(), 0);
        // Whatever it slid in the first swing, it never came near a page and is home again.
        assert!(head.furthest < 0.5, "{}", head.furthest);
        assert_eq!(head.look.at(), 0.0);

        // A nod while turned a little: the pitch is the greater, so the view holds.
        let mut head = Head::new();
        for _ in 0..12 {
            head.frame(30.0, -80.0);
        }
        for _ in 0..12 {
            head.frame(30.0, 70.0);
        }
        head.rest(1.0);
        assert_eq!((head.look.page(), head.furthest), (0, 0.0));
    }

    #[test]
    fn it_takes_more_to_leave_home_than_to_come_back_so_one_angle_never_flickers() {
        let mut head = Head::new();
        head.turn(11.0, 60.0);
        head.rest(0.3 + SLIDE_S);
        assert_eq!(head.look.page(), 1);
        // Back to seven degrees, where home would not have been left: still the side page.
        head.turn(-4.0, 20.0);
        head.rest(0.3);
        assert_eq!((head.look.page(), head.look.at()), (1, 1.0));
        // Trembling about there changes nothing.
        for _ in 0..6 {
            head.turn(1.5, 10.0);
            head.turn(-1.5, 10.0);
        }
        assert_eq!((head.look.page(), head.look.at()), (1, 1.0));
        // Back inside five degrees it is home.
        head.turn(-3.0, 20.0);
        head.rest(0.3 + SLIDE_S);
        assert_eq!((head.look.page(), head.look.at()), (0, 0.0));
    }

    #[test]
    fn a_banner_or_anything_else_that_takes_the_display_brings_the_view_home() {
        let mut head = Head::new();
        head.turn(20.0, 80.0);
        head.rest(0.4 + SLIDE_S);
        assert_eq!(head.look.page(), 1);
        head.paused = true;
        head.rest(0.5);
        assert_eq!((head.look.page(), head.look.at()), (0, 0.0));
        // Turning under the banner does nothing.
        head.turn(-40.0, 80.0);
        assert_eq!((head.look.page(), head.look.at()), (0, 0.0));
        // When it has gone, ahead is where the head points, and for a moment nothing moves.
        head.paused = false;
        head.turn(20.0, 80.0);
        assert_eq!((head.look.page(), head.look.at()), (0, 0.0));
        head.rest(START_S);
        head.turn(20.0, 80.0);
        head.rest(0.4 + SLIDE_S);
        assert_eq!(head.look.page(), 1);
    }

    #[test]
    fn a_head_that_turned_while_the_display_was_off_starts_square_on_home() {
        let mut head = Head::new();
        // The display goes off and comes on again; meanwhile the head turned, unseen.
        head.paused = true;
        head.rest(0.3);
        head.yaw -= 25.0;
        head.paused = false;
        head.rest(2.0);
        // The first small movement says where the head is: that is ahead.
        head.turn(1.0, 10.0);
        head.rest(0.5);
        assert_eq!((head.look.page(), head.furthest), (0, 0.0));
        assert!(head.look.off_deg().abs() < 1.5);
        head.turn(18.0, 80.0);
        head.rest(0.4 + SLIDE_S);
        assert_eq!(head.look.page(), 1);
    }

    #[test]
    fn walking_keeps_the_view_home() {
        let mut head = Head::new();
        // Two steps a second: the head pitches up and down, and sways a little.
        let step = |head: &mut Head, n: usize| {
            let phase = n as f32 * DT * 2.0 * core::f32::consts::TAU;
            head.frame(12.0 * (phase * 0.5).sin(), 45.0 * phase.sin());
        };
        for n in 0..(3.0 / DT) as usize {
            step(&mut head, n);
        }
        assert!(head.look.walking());
        // A turn of the head while walking shows nothing.
        head.furthest = 0.0;
        for n in 0..30 {
            step(&mut head, n);
            head.frame(60.0, 0.0);
        }
        for n in 0..60 {
            step(&mut head, n);
        }
        assert_eq!((head.look.page(), head.furthest), (0, 0.0));
        // Standing still again, it works after a moment.
        head.rest(WALK_CALM_S + 3.0 + START_S);
        assert!(!head.look.walking());
        head.turn(18.0, 80.0);
        head.rest(0.4 + SLIDE_S);
        assert_eq!(head.look.page(), 1);
    }

    #[test]
    fn a_side_with_nothing_on_it_never_comes_into_view() {
        let mut head = Head::new();
        head.sides = Sides { left: false, right: true };
        head.turn(-20.0, 80.0);
        head.rest(0.5);
        assert_eq!((head.look.page(), head.furthest), (0, 0.0));
        // Coming back from there does not open the other side by mistake.
        head.turn(20.0, 80.0);
        head.rest(0.5);
        assert_eq!(head.look.page(), 0);
        assert!(head.furthest < 0.5, "{}", head.furthest);
        // What a side page showed goes away while it is looked at: home comes back.
        head.rest(2.0);
        head.turn(18.0, 80.0);
        head.rest(0.4 + SLIDE_S);
        assert_eq!(head.look.page(), 1);
        head.sides = Sides::NONE;
        head.rest(0.6 + SLIDE_S);
        assert_eq!((head.look.page(), head.look.at()), (0, 0.0));
    }

    #[test]
    fn what_is_beside_home_follows_what_there_is_and_each_kind_keeps_its_side() {
        let none = Context::default();
        assert_eq!(neighbours(&none), [None, None]);
        // What home already shows whole is not worth a side page.
        let little = Context { events: 2, todos: 2, ..none };
        assert_eq!(neighbours(&little), [None, None]);
        // Left: a timer or an event within the hour before a long list of to-dos.
        assert_eq!(neighbours(&Context { todos: 5, ..none }), [Some(Page::Todos), None]);
        assert_eq!(neighbours(&Context { todos: 5, timer: true, ..none }), [Some(Page::Today), None]);
        assert_eq!(neighbours(&Context { todos: 5, soon: true, events: 1, ..none }), [Some(Page::Today), None]);
        assert_eq!(neighbours(&Context { events: 4, ..none }), [Some(Page::Today), None]);
        // Right: something unread, then the newest card, then the last answer.
        assert_eq!(neighbours(&Context { answer: true, ..none }), [None, Some(Page::Answer)]);
        assert_eq!(neighbours(&Context { answer: true, card: true, ..none }), [None, Some(Page::Card)]);
        assert_eq!(neighbours(&Context { answer: true, card: true, unread: 1, ..none }), [None, Some(Page::Notices)]);
        // The two sides do not disturb each other.
        let both = Context { timer: true, card: true, ..none };
        assert_eq!(neighbours(&both), [Some(Page::Today), Some(Page::Card)]);
        assert_eq!(neighbours(&Context { card: false, ..both })[0], Some(Page::Today));
        for page in [Page::Today, Page::Todos, Page::Card, Page::Answer, Page::Notices] {
            assert!(page.label().split(' ').count() <= 2);
        }
    }

    #[test]
    fn the_words_at_the_edge_show_when_the_head_starts_that_way() {
        let mut look = LookAround::new();
        look.motion(0.0, 0.0, 0.0);
        let sides = Sides { left: true, right: false };
        look.tick(START_S + 0.1, false, sides);
        assert!(!look.hint(-1, sides) && !look.hint(1, sides) && look.resting());
        // Three degrees to the left: the hint is back.
        look.motion(3.0, 5.0, 0.0);
        look.tick(DT, false, sides);
        assert!(look.hint(-1, sides) && !look.hint(1, Sides::BOTH));
        // Not a side with nothing on it, however far.
        look.motion(-9.0, -5.0, 0.0);
        look.tick(DT, false, sides);
        assert!(!look.hint(1, sides) && look.hint(1, Sides::BOTH));
    }

    #[test]
    fn a_long_sleep_of_the_display_and_readings_that_are_not_numbers_do_no_harm() {
        let mut head = Head::new();
        head.look.motion(f32::NAN, 0.0, 0.0);
        head.look.motion(0.0, f32::INFINITY, 0.0);
        assert_eq!(head.look.tick(3600.0, false, Sides::BOTH), 0.0);
        assert_eq!(head.look.tick(f32::NAN, false, Sides::BOTH), 0.0);
        // Across the place where yaw wraps round.
        head.yaw = -175.0;
        head.look.motion(head.yaw, 0.0, 0.0);
        head.rest(3.0);
        head.turn(18.0, 80.0);
        head.rest(0.4 + SLIDE_S);
        assert_eq!(head.look.page(), 1);
    }
}
