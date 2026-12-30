//! Choosing one of a line of things by turning the head, or by steps.
//!
//! One model, two inputs. The head's angle along the line (yaw for a row, pitch for a list)
//! moves a position 1:1, and the choice follows it with hysteresis; a step (a detent of the
//! crown today, a click of a ring controller later) moves the choice by one and makes the
//! head's present angle the middle of the new item, so the two never disagree.
//!
//! No hardware here: angles and rates go in, a choice and a position come out.

/// The choice moves on when the head is this far of the way to the next item, and so moves
/// back when it has come back to `1 - GO` of the way.
pub const GO: f32 = 0.6;
/// Above this rate along the line the choice holds: the head is being swung, not pointed.
pub const FAST_DPS: f32 = 60.0;
/// With a reach set, the head is "quiet" below this rate, and when it has been quiet for
/// [`QUIET_S`] where it points becomes the middle of the item chosen.
pub const QUIET_DPS: f32 = 4.0;
pub const QUIET_S: f32 = 0.6;
/// A reading older than this says nothing about how fast the head turns now: the sensor only
/// speaks when the head moves.
pub const STALE_S: f32 = 0.12;

/// Walking, told by the bob of the head. A small copy of the test in the dashboard's
/// look-around (`io-local-app-dashboard/src/look.rs`, `WALK_*`), which could not be shared
/// from here without editing that crate; same numbers. One thing is added: a steady tilt one
/// way is taken off, so that pitching down a list on purpose does not read as a bob.
pub const WALK_ON_DPS: f32 = 14.0;
pub const WALK_OFF_DPS: f32 = 7.0;
pub const WALK_CALM_S: f32 = 1.5;
const WALK_TAU_S: f32 = 1.0;
const MAX_STEP_S: f32 = 0.05;

fn abs(v: f32) -> f32 {
    if v < 0.0 { -v } else { v }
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

/// `1 - e^(-dt / tau)` near enough, and never more than 1.
pub fn part(dt: f32, tau: f32) -> f32 {
    let x = dt / tau;
    (x / (1.0 + 0.5 * x + 0.125 * x * x)).min(1.0)
}

/// See [`WALK_ON_DPS`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Walk {
    bob_dps: f32,
    mean_dps: f32,
    calm_s: f32,
    walking: bool,
}

impl Default for Walk {
    fn default() -> Self {
        Self::new()
    }
}

impl Walk {
    pub const fn new() -> Self {
        Self { bob_dps: 0.0, mean_dps: 0.0, calm_s: 0.0, walking: false }
    }

    pub const fn walking(&self) -> bool {
        self.walking
    }

    /// Go on by `dt` (at most a twentieth of a second at once) with the head pitching at
    /// `pitch_dps`.
    pub fn step(&mut self, dt: f32, pitch_dps: f32) {
        let k = part(dt, WALK_TAU_S);
        self.bob_dps += (abs(pitch_dps) - self.bob_dps) * k;
        self.mean_dps += (pitch_dps - self.mean_dps) * k;
        let bob = self.bob_dps - abs(self.mean_dps);
        if bob > WALK_ON_DPS {
            self.walking = true;
            self.calm_s = 0.0;
        } else if self.walking {
            self.calm_s = if bob < WALK_OFF_DPS { self.calm_s + dt } else { 0.0 };
            if self.calm_s >= WALK_CALM_S {
                self.walking = false;
            }
        }
    }
}

/// How far apart the items are for the head, and how much of that is slack.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TiltConfig {
    /// Degrees of head from one item to the next.
    pub deg_per_item: f32,
    /// Within this many degrees of an item's middle the position rests exactly on it.
    pub dead_deg: f32,
    /// How many items either side of where it last rested the head can move the choice; `0`
    /// is as many as there are. A long line is too far to turn the head along: with a reach,
    /// the head makes short moves from wherever it comes to rest ([`QUIET_S`]) and the steps
    /// make the long ones.
    pub reach: u8,
}

/// See the module.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TiltSelect {
    cfg: TiltConfig,
    count: u8,
    sel: u8,
    /// A reading has been taken since the line was opened or the head was let go.
    seen: bool,
    last_deg: f32,
    /// The head's angle with the turns of the compass taken out.
    turn_deg: f32,
    /// The angle at which the head is on the middle of item 0.
    zero_deg: f32,
    rate_dps: f32,
    pitch_dps: f32,
    since_s: f32,
    pos: f32,
    /// The item chosen when the head last rested; the reach is counted from it.
    anchor: u8,
    quiet_s: f32,
    walk: Walk,
}

impl TiltSelect {
    pub const fn new(cfg: TiltConfig) -> Self {
        Self {
            cfg,
            count: 1,
            sel: 0,
            seen: false,
            last_deg: 0.0,
            turn_deg: 0.0,
            zero_deg: 0.0,
            rate_dps: 0.0,
            pitch_dps: 0.0,
            since_s: 1.0,
            pos: 0.0,
            anchor: 0,
            quiet_s: 0.0,
            walk: Walk::new(),
        }
    }

    /// Start again with `count` items and `start` chosen. Where the head points at its next
    /// reading is the middle of that item.
    pub fn open(&mut self, count: u8, start: u8) {
        self.count = count.max(1);
        self.sel = start.min(self.count - 1);
        self.pos = self.sel as f32;
        self.anchor = self.sel;
        self.quiet_s = 0.0;
        self.seen = false;
        self.rate_dps = 0.0;
        self.pitch_dps = 0.0;
        self.since_s = 1.0;
        self.walk = Walk::new();
    }

    /// Forget where the head was: its next reading is the middle of the chosen item.
    pub fn let_go(&mut self) {
        self.seen = false;
        self.pos = self.sel as f32;
        self.anchor = self.sel;
    }

    pub const fn selected(&self) -> u8 {
        self.sel
    }

    pub const fn count(&self) -> u8 {
        self.count
    }

    /// Where the head is along the line, in items: `2.0` is the middle of item 2.
    pub const fn position(&self) -> f32 {
        self.pos
    }

    pub const fn walking(&self) -> bool {
        self.walk.walking()
    }

    /// The head's angle along the line since it was first read, in degrees.
    pub const fn turn_deg(&self) -> f32 {
        self.turn_deg
    }

    /// How fast the head turns along the line now; nothing if it has not spoken lately.
    pub fn rate_dps(&self) -> f32 {
        if self.since_s > STALE_S { 0.0 } else { self.rate_dps }
    }

    /// The head is swung too fast for the choice to follow.
    pub fn fast(&self) -> bool {
        abs(self.rate_dps()) > FAST_DPS
    }

    /// A reading of the head. `angle_deg` grows toward the higher items (the caller turns the
    /// sensor's sign round), `rate_dps` is its rate, `pitch_dps` the nodding rate the walking
    /// test wants. Says whether the choice moved.
    pub fn motion(&mut self, angle_deg: f32, rate_dps: f32, pitch_dps: f32) -> bool {
        if !angle_deg.is_finite() || !rate_dps.is_finite() || !pitch_dps.is_finite() {
            return false;
        }
        if self.seen {
            self.turn_deg += wrap(angle_deg - self.last_deg);
        } else {
            self.zero_deg = self.turn_deg - (self.sel as f32) * self.cfg.deg_per_item;
            self.anchor = self.sel;
            self.seen = true;
        }
        if abs(rate_dps) >= QUIET_DPS {
            self.quiet_s = 0.0;
        }
        self.last_deg = angle_deg;
        self.rate_dps = rate_dps;
        self.pitch_dps = pitch_dps;
        self.since_s = 0.0;
        self.settle()
    }

    /// Go on by `dt_s`. Says whether the choice moved (a swing that has ended lets it).
    pub fn tick(&mut self, dt_s: f32) -> bool {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return false;
        }
        let was_walking = self.walk.walking();
        let mut left = dt_s.min(2.0);
        while left > 0.0 {
            let dt = left.min(MAX_STEP_S);
            self.since_s += dt;
            let pitch = if self.since_s > STALE_S { 0.0 } else { self.pitch_dps };
            self.walk.step(dt, pitch);
            left -= dt;
            self.quiet_s = if abs(self.rate_dps()) < QUIET_DPS { self.quiet_s + dt } else { 0.0 };
        }
        // The head has come to rest: where it points is the middle of what is chosen.
        if self.cfg.reach > 0 && self.seen && self.quiet_s >= QUIET_S {
            self.rezero();
        }
        if was_walking && !self.walk.walking() {
            self.rezero();
        }
        self.settle()
    }

    /// A step of the crown or a ring: `n` items on (back if negative), stopping at the ends.
    /// The head's present angle becomes the middle of the new item. Says whether it moved.
    pub fn step(&mut self, n: i32) -> bool {
        let max = self.count as i32 - 1;
        let next = (self.sel as i32).saturating_add(n).clamp(0, max) as u8;
        let moved = next != self.sel;
        self.sel = next;
        self.rezero();
        moved
    }

    /// As [`Self::step`], but past either end it comes round to the other.
    pub fn step_round(&mut self, n: i32) -> bool {
        let next = (self.sel as i32).saturating_add(n).rem_euclid(self.count as i32) as u8;
        let moved = next != self.sel;
        self.sel = next;
        self.rezero();
        moved
    }

    fn rezero(&mut self) {
        self.zero_deg = self.turn_deg - (self.sel as f32) * self.cfg.deg_per_item;
        self.pos = self.sel as f32;
        self.anchor = self.sel;
    }

    fn settle(&mut self) -> bool {
        if !self.seen {
            return false;
        }
        if self.walk.walking() {
            // Nothing follows a bobbing head; where it points when it stops is the middle.
            self.rezero();
            return false;
        }
        let per = self.cfg.deg_per_item;
        let (mut low, mut top) = (0.0, (self.count - 1) as f32);
        if self.cfg.reach > 0 {
            low = (self.anchor as f32 - self.cfg.reach as f32).max(low);
            top = (self.anchor as f32 + self.cfg.reach as f32).min(top);
        }
        let mut raw = (self.turn_deg - self.zero_deg) / per;
        // Past either end (of the line, or of the reach) the line comes along, so that turning
        // back answers at once.
        if raw < low {
            self.zero_deg = self.turn_deg - low * per;
            raw = low;
        } else if raw > top {
            self.zero_deg = self.turn_deg - top * per;
            raw = top;
        }
        // The slack round each item's middle, taken up evenly on the way to the next.
        let slack = (self.cfg.dead_deg / per).min(0.45);
        let near = (raw + 0.5) as i32 as f32;
        let off = raw - near;
        let out = (abs(off) - slack).max(0.0) * 0.5 / (0.5 - slack);
        self.pos = near + if off < 0.0 { -out } else { out };

        if self.fast() {
            return false;
        }
        let before = self.sel;
        loop {
            let at = self.sel as f32;
            if raw - at >= GO && self.sel + 1 < self.count {
                self.sel += 1;
            } else if at - raw >= GO && self.sel > 0 {
                self.sel -= 1;
            } else {
                break;
            }
        }
        self.sel != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: TiltConfig = TiltConfig { deg_per_item: 7.0, dead_deg: 1.5, reach: 0 };
    const DT: f32 = 1.0 / 60.0;

    /// A head that turns to `deg` slowly and is then read once more at rest.
    fn turn_to(tilt: &mut TiltSelect, from: f32, to: f32) {
        let steps = ((to - from).abs() / 0.25).ceil().max(1.0) as usize;
        for i in 1..=steps {
            let at = from + (to - from) * i as f32 / steps as f32;
            tilt.motion(at, 15.0 * (to - from).signum(), 0.0);
            tilt.tick(DT);
        }
    }

    fn opened(start: u8) -> TiltSelect {
        let mut tilt = TiltSelect::new(ROW);
        tilt.open(4, start);
        tilt.motion(100.0, 0.0, 0.0);
        tilt
    }

    #[test]
    fn the_first_reading_is_the_middle_of_the_item_chosen() {
        let tilt = opened(1);
        assert_eq!(tilt.selected(), 1);
        assert_eq!(tilt.position(), 1.0);
    }

    #[test]
    fn small_movements_inside_the_dead_zone_move_nothing() {
        let mut tilt = opened(1);
        for deg in [101.4, 98.6, 100.9] {
            tilt.motion(deg, 3.0, 0.0);
            assert_eq!(tilt.selected(), 1);
            assert_eq!(tilt.position(), 1.0, "at {deg}");
        }
        // Outside it the position follows, and reaches the next item's middle exactly there.
        tilt.motion(102.5, 3.0, 0.0);
        assert!(tilt.position() > 1.0 && tilt.position() < 1.3);
    }

    #[test]
    fn the_choice_moves_at_sixty_percent_and_back_at_forty() {
        let mut tilt = opened(1);
        turn_to(&mut tilt, 100.0, 104.1); // 59 % of 7 degrees
        assert_eq!(tilt.selected(), 1);
        turn_to(&mut tilt, 104.1, 104.3); // 61 %
        assert_eq!(tilt.selected(), 2);
        // Coming back, it stays until the head is at 40 % of the way again.
        turn_to(&mut tilt, 104.3, 102.9);
        assert_eq!(tilt.selected(), 2);
        turn_to(&mut tilt, 102.9, 102.7);
        assert_eq!(tilt.selected(), 1);
        // And the other way from the start.
        turn_to(&mut tilt, 102.7, 95.7);
        assert_eq!(tilt.selected(), 0);
        turn_to(&mut tilt, 95.7, 97.1);
        assert_eq!(tilt.selected(), 0);
        turn_to(&mut tilt, 97.1, 97.3);
        assert_eq!(tilt.selected(), 1);
    }

    #[test]
    fn a_fast_turn_holds_the_choice_until_the_head_slows() {
        let mut tilt = opened(1);
        tilt.motion(107.0, 120.0, 0.0);
        assert_eq!(tilt.selected(), 1, "held while swinging");
        assert!(tilt.fast());
        assert!(tilt.position() > 1.9, "the position still follows the head");
        // The head stops and says no more: the rate goes stale, and the choice catches up.
        let mut moved = false;
        for _ in 0..12 {
            moved |= tilt.tick(DT);
        }
        assert!(moved);
        assert_eq!(tilt.selected(), 2);
    }

    #[test]
    fn walking_holds_the_choice_and_recentres_when_it_ends() {
        let mut tilt = opened(1);
        // Two steps a second: the head pitches up and down while it also turns away.
        let mut yaw = 100.0;
        for i in 0..240 {
            let t = i as f32 * DT;
            let bob = 40.0 * (core::f32::consts::TAU * 2.0 * t).sin();
            // The turn comes once the walk has been going a second.
            if i >= 120 {
                yaw += 0.1;
            }
            tilt.motion(yaw, 6.0, bob);
            tilt.tick(DT);
        }
        assert!(tilt.walking());
        assert_eq!(tilt.selected(), 1);
        assert_eq!(tilt.position(), 1.0);
        // Standing again: after the calm time the head's angle is the middle of the item.
        for _ in 0..(4.0 / DT) as usize {
            tilt.motion(yaw, 0.0, 0.0);
            tilt.tick(DT);
        }
        assert!(!tilt.walking());
        assert_eq!(tilt.selected(), 1);
        turn_to(&mut tilt, yaw, yaw + 4.5);
        assert_eq!(tilt.selected(), 2);
    }

    #[test]
    fn a_steady_pitch_one_way_is_not_walking() {
        let mut tilt = TiltSelect::new(TiltConfig { deg_per_item: 4.0, dead_deg: 1.0, reach: 0 });
        tilt.open(11, 0);
        let mut pitch = 0.0;
        tilt.motion(pitch, 0.0, 0.0);
        // Down a whole list at 20 degrees a second.
        for _ in 0..120 {
            pitch += 20.0 * DT;
            tilt.motion(pitch, 20.0, 20.0);
            tilt.tick(DT);
        }
        assert!(!tilt.walking());
        assert_eq!(tilt.selected(), 10);
    }

    #[test]
    fn steps_always_work_and_make_the_head_the_middle_of_the_new_item() {
        let mut tilt = opened(1);
        turn_to(&mut tilt, 100.0, 103.0); // part of the way to item 2
        assert!(tilt.step(1));
        assert_eq!(tilt.selected(), 2);
        assert_eq!(tilt.position(), 2.0);
        // From here it is a whole 60 % again to the next, not the little that was left.
        turn_to(&mut tilt, 103.0, 106.9);
        assert_eq!(tilt.selected(), 2);
        turn_to(&mut tilt, 106.9, 107.4);
        assert_eq!(tilt.selected(), 3);
        // Steps stop at the ends, and work while the head is swinging or the wearer walks.
        assert!(!tilt.step(5));
        assert_eq!(tilt.selected(), 3);
        tilt.motion(140.0, 200.0, 0.0);
        assert!(tilt.step(-2));
        assert_eq!(tilt.selected(), 1);
    }

    #[test]
    fn past_the_end_the_line_comes_along_and_yaw_wraps() {
        let mut tilt = TiltSelect::new(ROW);
        tilt.open(4, 3);
        tilt.motion(175.0, 0.0, 0.0);
        // Twenty degrees past the last item, over the +/-180 seam.
        turn_to(&mut tilt, 175.0, 195.0);
        assert_eq!(tilt.selected(), 3);
        assert_eq!(tilt.position(), 3.0);
        // Turning back answers at once: 60 % of one item, not twenty degrees and then some.
        tilt.motion(-165.0 - 4.5, -10.0, 0.0);
        assert_eq!(tilt.selected(), 2);
    }

    #[test]
    fn with_a_reach_the_head_moves_the_choice_two_items_at_most_from_where_it_rested() {
        let mut tilt = TiltSelect::new(TiltConfig { reach: 2, ..ROW });
        tilt.open(8, 0);
        tilt.motion(0.0, 0.0, 0.0);
        // Forty degrees to the right in one go: two items, not five.
        turn_to(&mut tilt, 0.0, 40.0);
        assert_eq!(tilt.selected(), 2);
        assert_eq!(tilt.position(), 2.0);
        // Turning back answers at once from there.
        turn_to(&mut tilt, 40.0, 35.5);
        assert_eq!(tilt.selected(), 1);
        // Rest for 0.6 s (after the last reading has gone stale): this is the new middle, and
        // two more are in reach.
        for _ in 0..48 {
            tilt.tick(DT);
        }
        assert_eq!(tilt.position(), 1.0);
        turn_to(&mut tilt, 35.5, 75.0);
        assert_eq!(tilt.selected(), 3);
    }

    #[test]
    fn with_a_reach_resting_part_way_makes_that_the_middle() {
        let mut tilt = TiltSelect::new(TiltConfig { reach: 2, ..ROW });
        tilt.open(8, 3);
        tilt.motion(0.0, 0.0, 0.0);
        turn_to(&mut tilt, 0.0, 3.5); // half way to item 4, not chosen
        assert!(tilt.position() > 3.2);
        for _ in 0..30 {
            tilt.tick(DT);
        }
        assert!(tilt.position() > 3.2, "not yet: 0.5 s");
        for _ in 0..20 {
            tilt.tick(DT);
        }
        assert_eq!((tilt.selected(), tilt.position()), (3, 3.0));
        // From here it is a whole 60 % to the next again.
        turn_to(&mut tilt, 3.5, 7.5);
        assert_eq!(tilt.selected(), 3);
        turn_to(&mut tilt, 7.5, 7.8);
        assert_eq!(tilt.selected(), 4);
        // Without a reach nothing of the kind happens.
        let mut free = opened(1);
        turn_to(&mut free, 100.0, 103.5);
        for _ in 0..120 {
            free.tick(DT);
        }
        assert!(free.position() > 1.2);
    }

    #[test]
    fn steps_can_come_round_the_ends() {
        let mut tilt = TiltSelect::new(ROW);
        tilt.open(8, 0);
        assert!(tilt.step_round(-1));
        assert_eq!(tilt.selected(), 7);
        assert!(tilt.step_round(2));
        assert_eq!(tilt.selected(), 1);
    }

    #[test]
    fn letting_go_takes_the_next_reading_as_the_middle() {
        let mut tilt = opened(1);
        tilt.let_go();
        tilt.motion(140.0, 0.0, 0.0);
        assert_eq!(tilt.selected(), 1);
        assert_eq!(tilt.position(), 1.0);
    }
}
