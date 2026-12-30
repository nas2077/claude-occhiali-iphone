//! Whether the glasses are lying somewhere rather than on a head, told from the accelerometer
//! alone. There is no wear sensor, so this is the only way to know that open glasses have
//! been put down.
//!
//! What is measured is where gravity points. A table holds it still: all that changes is the
//! sensor's own noise (about 1 mg a reading at the settings used here, a fifth of that once a
//! second of readings is averaged) and a slow creep with temperature (a milligram or two as
//! the glasses cool). A head does not hold it still: one degree of tilt moves gravity by
//! 17 mg in the level axes, and nobody awake keeps their head within a quarter of a degree of
//! one place for ten minutes on end, however quietly they sit.
//!
//! So the readings are averaged a second at a time, and the glasses count as still for as
//! long as
//!
//! - every such average, on each axis, stays within [`DRIFT_MG`] of every other since the
//!   stillness began (so a slow lean counts as much as a quick one), and
//! - within each second no axis ranges over more than [`SHAKE_MG`] (handling, a knock).
//!
//! Anything else starts the count again. Both limits sit as close above what a table shows as
//! leaves room for a sensor twice as noisy as its data sheet says; if they are still too tight
//! for a real one, the glasses never count as still, which costs battery and loses nothing.
//!
//! Once they rest, [`Stillness::moved`] looks for the opposite: one reading more than
//! [`WAKE_MG`] from where gravity has been pointing. Lifting them does that at once.

/// How long the glasses must have been still before they rest.
pub const STILL_AFTER_MS: u32 = 600_000;
/// How long readings are averaged for.
pub const WINDOW_MS: u32 = 1_000;
/// The most the one-second averages may spread on any axis while still, in mg: 0.23 degrees.
pub const DRIFT_MG: f32 = 4.0;
/// The most one axis may range over within a second while still, in mg.
pub const SHAKE_MG: f32 = 16.0;
/// How far one reading must be from the resting direction to count as being moved, in mg:
/// 0.86 degrees of tilt, or a knock. Fifteen times the sensor's noise.
pub const WAKE_MG: f32 = 15.0;
/// A second with fewer readings than this says nothing (the sensor was not being read).
const FEWEST: u16 = 8;
/// Readings further apart than this are not one stretch.
const GAP_MS: u32 = 400;

/// What the last ten minutes or so looked like, for the log: it is how the limits are checked
/// against a real sensor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    /// Seconds that ended a stillness because something ranged too far within them.
    pub shaken: u16,
    /// Seconds that ended a stillness because the averages had spread too far.
    pub drifted: u16,
    /// The longest stillness, in seconds.
    pub longest_s: u16,
    /// The smallest range within one second on the axis that ranged most, in mg tenths.
    pub quietest_tenths: u16,
}

#[derive(Clone, Copy)]
pub struct Stillness {
    /// Since when they have been still; `None` if they are not.
    since_ms: Option<u32>,
    /// The lowest and highest one-second average on each axis since then, in mg.
    low: [f32; 3],
    high: [f32; 3],
    /// The second being gathered.
    began_ms: u32,
    last_ms: u32,
    count: u16,
    sum: [f32; 3],
    least: [f32; 3],
    most: [f32; 3],
    /// Where gravity points while resting, in mg.
    resting: [f32; 3],
    seen: Seen,
}

const NOTHING_SEEN: Seen = Seen { shaken: 0, drifted: 0, longest_s: 0, quietest_tenths: u16::MAX };

impl Default for Stillness {
    fn default() -> Self {
        Self::new()
    }
}

impl Stillness {
    pub const fn new() -> Self {
        Self {
            since_ms: None,
            low: [0.0; 3],
            high: [0.0; 3],
            began_ms: 0,
            last_ms: 0,
            count: 0,
            sum: [0.0; 3],
            least: [0.0; 3],
            most: [0.0; 3],
            resting: [0.0; 3],
            seen: NOTHING_SEEN,
        }
    }

    /// Start again: nothing is known to be still.
    pub fn reset(&mut self) {
        self.since_ms = None;
        self.count = 0;
    }

    /// One reading of the accelerometer, in g.
    pub fn feed(&mut self, accel_g: [f32; 3], now_ms: u32) {
        let mg = [accel_g[0] * 1000.0, accel_g[1] * 1000.0, accel_g[2] * 1000.0];
        if self.count != 0 && now_ms.wrapping_sub(self.last_ms) > GAP_MS {
            self.reset();
        }
        self.last_ms = now_ms;
        if self.count == 0 {
            self.began_ms = now_ms;
            self.sum = [0.0; 3];
            self.least = mg;
            self.most = mg;
        }
        self.count += 1;
        for axis in 0..3 {
            self.sum[axis] += mg[axis];
            self.least[axis] = self.least[axis].min(mg[axis]);
            self.most[axis] = self.most[axis].max(mg[axis]);
        }
        if now_ms.wrapping_sub(self.began_ms) >= WINDOW_MS {
            self.close(now_ms);
        }
    }

    /// The second is over: does the stillness go on?
    fn close(&mut self, now_ms: u32) {
        let count = core::mem::take(&mut self.count);
        if count < FEWEST {
            self.since_ms = None;
            return;
        }
        let mean = [self.sum[0] / count as f32, self.sum[1] / count as f32, self.sum[2] / count as f32];
        self.resting = mean;
        let range = (0..3).map(|axis| self.most[axis] - self.least[axis]).fold(0.0f32, f32::max);
        self.seen.quietest_tenths = self.seen.quietest_tenths.min((range * 10.0).min(60_000.0) as u16);
        if range > SHAKE_MG {
            self.ended(now_ms);
            self.seen.shaken = self.seen.shaken.saturating_add(1);
            self.since_ms = None;
            return;
        }
        if self.since_ms.is_some() {
            let mut spread = 0.0f32;
            for axis in 0..3 {
                self.low[axis] = self.low[axis].min(mean[axis]);
                self.high[axis] = self.high[axis].max(mean[axis]);
                spread = spread.max(self.high[axis] - self.low[axis]);
            }
            if spread <= DRIFT_MG {
                return;
            }
            self.ended(now_ms);
            self.seen.drifted = self.seen.drifted.saturating_add(1);
        }
        // A quiet second is where the next stillness begins.
        self.since_ms = Some(self.began_ms);
        self.low = mean;
        self.high = mean;
    }

    fn ended(&mut self, now_ms: u32) {
        let lasted_s = (self.still_ms(now_ms) / 1000).min(u16::MAX as u32) as u16;
        self.seen.longest_s = self.seen.longest_s.max(lasted_s);
    }

    /// How long the glasses have been still, in ms; 0 if they are not.
    pub fn still_ms(&self, now_ms: u32) -> u32 {
        self.since_ms.map_or(0, |since| now_ms.wrapping_sub(since))
    }

    /// Whether they have been still for long enough to rest.
    pub fn should_rest(&self, now_ms: u32) -> bool {
        self.still_ms(now_ms) >= STILL_AFTER_MS
    }

    /// While resting: one reading, in g. `Some` with how far it is from the resting direction,
    /// in mg, if the glasses have been moved. Otherwise the resting direction follows the
    /// reading very slowly, so that warming and cooling over hours wakes nothing.
    pub fn moved(&mut self, accel_g: [f32; 3]) -> Option<f32> {
        let mut furthest = 0.0f32;
        for axis in 0..3 {
            let off = accel_g[axis] * 1000.0 - self.resting[axis];
            furthest = furthest.max(if off < 0.0 { -off } else { off });
            self.resting[axis] += off / 128.0;
        }
        (furthest > WAKE_MG).then_some(furthest)
    }

    /// What was seen since this was last asked, for the log.
    pub fn take_seen(&mut self, now_ms: u32) -> Seen {
        self.ended(now_ms);
        core::mem::replace(&mut self.seen, NOTHING_SEEN)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;

    /// Numbers that look random and are the same every run.
    struct Dice(u64);

    impl Dice {
        fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            ((self.0 >> 40) as f32) / ((1u64 << 24) as f32)
        }

        /// About a normal distribution, of standard deviation 1.
        fn normal(&mut self) -> f32 {
            (0..12).map(|_| self.next()).sum::<f32>() - 6.0
        }
    }

    /// What the accelerometer says with the head (or the table) pitched and rolled this far,
    /// in g, with the sensor's noise on top.
    fn reading(pitch_deg: f32, roll_deg: f32, extra_mg: [f32; 3], noise_mg: f32, dice: &mut Dice) -> [f32; 3] {
        let (sp, cp) = (pitch_deg.to_radians().sin(), pitch_deg.to_radians().cos());
        let (sr, cr) = (roll_deg.to_radians().sin(), roll_deg.to_radians().cos());
        let g = [-sp, cp * sr, cp * cr];
        [
            g[0] + (extra_mg[0] + noise_mg * dice.normal()) / 1000.0,
            g[1] + (extra_mg[1] + noise_mg * dice.normal()) / 1000.0,
            g[2] + (extra_mg[2] + noise_mg * dice.normal()) / 1000.0,
        ]
    }

    /// A head on a body, as a model: breathing rocks it, the heart knocks it, and it wanders
    /// (a random walk, so that after `t` seconds it is typically `wander * sqrt(t)` degrees
    /// from where it was). These are the things a wear sensor would not need; the sizes are
    /// arguments so that the quietest head that still counts as worn can be found.
    struct Head {
        breathing_deg: f32,
        heart_mg: f32,
        wander_deg_per_root_s: f32,
        noise_mg: f32,
    }

    /// The longest stillness seen in `minutes` on this head, in seconds, and whether the
    /// glasses would have rested. Read twenty times a second, as with the display off.
    fn wear(head: &Head, minutes: u32, seed: u64) -> (u32, bool) {
        let mut dice = Dice(seed);
        let mut still = Stillness::new();
        let (mut pitch, mut roll) = (8.0f32, -2.0f32);
        let step = head.wander_deg_per_root_s * (0.05f32).sqrt();
        let (mut longest, mut rested) = (0u32, false);
        for tick in 0..minutes * 60 * 20 {
            let t = tick as f32 * 0.05;
            pitch += step * dice.normal();
            roll += step * dice.normal();
            let breath = head.breathing_deg * (core::f32::consts::TAU * 0.25 * t).sin();
            let beat = head.heart_mg * (core::f32::consts::TAU * 1.2 * t).sin();
            let now_ms = 1_000 + tick * 50;
            still.feed(reading(pitch + breath, roll, [0.0, 0.0, beat], head.noise_mg, &mut dice), now_ms);
            longest = longest.max(still.still_ms(now_ms));
            rested |= still.should_rest(now_ms);
        }
        (longest / 1000, rested)
    }

    #[test]
    fn glasses_on_a_table_rest_after_ten_minutes_and_not_before() {
        for (seed, noise_mg) in [(1u64, 0.9f32), (2, 0.9), (3, 1.8)] {
            let mut dice = Dice(seed);
            let mut still = Stillness::new();
            let mut rested_at = None;
            for tick in 0..20 * 60 * 20u32 {
                let now_ms = 5_000 + tick * 50;
                // Cooling: the reading creeps by 1.5 mg over the twenty minutes.
                let creep = 1.5 * tick as f32 / (20.0 * 60.0 * 20.0);
                still.feed(reading(3.0, 1.0, [creep, -creep, creep], noise_mg, &mut dice), now_ms);
                if rested_at.is_none() && still.should_rest(now_ms) {
                    rested_at = Some(tick / 20);
                }
            }
            let at = rested_at.expect("a table is still");
            assert!((600..=602).contains(&at), "rested at {at} s with {noise_mg} mg of noise");
        }
    }

    #[test]
    fn someone_sitting_quietly_in_a_meeting_is_never_taken_for_a_table() {
        // Listening, not talking: a tenth of a degree of breathing, the heart at 1.5 mg, and a
        // head that wanders 0.4 degrees in a minute.
        let listening = Head { breathing_deg: 0.1, heart_mg: 1.5, wander_deg_per_root_s: 0.05, noise_mg: 0.9 };
        // Much quieter than anyone sits: the head wanders a quarter of a degree in ten minutes.
        let frozen = Head { breathing_deg: 0.1, heart_mg: 1.0, wander_deg_per_root_s: 0.01, noise_mg: 0.9 };
        for seed in 1..=6u64 {
            let (longest, rested) = wear(&listening, 240, seed * 77);
            assert!(!rested, "listening, seed {seed}: still for {longest} s");
            assert!(longest < 60, "listening, seed {seed}: still for {longest} s, too near");
            let (longest, rested) = wear(&frozen, 240, seed * 131);
            assert!(!rested, "frozen, seed {seed}: still for {longest} s");
            assert!(longest < 300, "frozen, seed {seed}: still for {longest} s, too near");
        }
    }

    #[test]
    fn breathing_alone_is_enough_to_tell_a_head_from_a_table() {
        // No wandering at all, no heartbeat: only a chest rocking the head by 0.15 degrees.
        let only_breathing = Head { breathing_deg: 0.15, heart_mg: 0.0, wander_deg_per_root_s: 0.0, noise_mg: 0.9 };
        let (longest, rested) = wear(&only_breathing, 60, 9);
        assert!(!rested && longest < 30, "still for {longest} s");
    }

    #[test]
    fn where_the_limit_is_a_head_held_stiller_than_a_tenth_of_a_degree_does_rest() {
        // This is the edge, written down so that it is known: a body that moves the glasses
        // by less than a table's own noise cannot be told from a table.
        let statue = Head { breathing_deg: 0.02, heart_mg: 0.3, wander_deg_per_root_s: 0.0, noise_mg: 0.9 };
        assert!(wear(&statue, 15, 5).1);
    }

    #[test]
    fn a_knock_or_being_picked_up_starts_the_count_again() {
        let mut dice = Dice(4);
        let mut still = Stillness::new();
        let mut now_ms = 0;
        for _ in 0..9 * 60 * 20 {
            now_ms += 50;
            still.feed(reading(0.0, 0.0, [0.0; 3], 0.9, &mut dice), now_ms);
        }
        assert!(still.still_ms(now_ms) > 530_000);
        // One knock of 40 mg.
        now_ms += 50;
        still.feed(reading(0.0, 0.0, [40.0, 0.0, 0.0], 0.9, &mut dice), now_ms);
        for _ in 0..40 {
            now_ms += 50;
            still.feed(reading(0.0, 0.0, [0.0; 3], 0.9, &mut dice), now_ms);
        }
        assert!(still.still_ms(now_ms) < 3_000);
        assert!(!still.should_rest(now_ms));
        let seen = still.take_seen(now_ms);
        assert_eq!(seen.shaken, 1);
        assert!(seen.longest_s >= 530);
        assert!(seen.quietest_tenths > 20 && seen.quietest_tenths < 90, "{seen:?}");
    }

    #[test]
    fn a_stretch_in_which_the_sensor_was_not_read_does_not_count() {
        let mut dice = Dice(6);
        let mut still = Stillness::new();
        let mut now_ms = 0;
        for _ in 0..200 {
            now_ms += 50;
            still.feed(reading(0.0, 0.0, [0.0; 3], 0.9, &mut dice), now_ms);
        }
        assert!(still.still_ms(now_ms) > 8_000);
        // Twenty minutes without a reading (the sensor was asleep), then readings again.
        now_ms += 1_200_000;
        still.feed(reading(0.0, 0.0, [0.0; 3], 0.9, &mut dice), now_ms);
        assert_eq!(still.still_ms(now_ms), 0);
    }

    #[test]
    fn resting_glasses_wake_when_lifted_and_not_as_they_cool() {
        let mut dice = Dice(8);
        let mut still = Stillness::new();
        let mut now_ms = 0;
        for _ in 0..40 {
            now_ms += 50;
            still.feed(reading(2.0, 0.0, [0.0; 3], 0.9, &mut dice), now_ms);
        }
        // Eight hours on the table, read twice a second, creeping by 6 mg as the room cools.
        let readings = 8 * 3600 * 2;
        for tick in 0..readings {
            let creep = 6.0 * tick as f32 / readings as f32;
            assert_eq!(still.moved(reading(2.0, 0.0, [creep, 0.0, -creep], 0.9, &mut dice)), None, "at {tick}");
        }
        // Lifted: one degree of tilt is enough, in the first reading.
        let lifted = still.moved(reading(3.0, 0.0, [6.0, 0.0, -6.0], 0.9, &mut dice));
        assert!(lifted.is_some_and(|mg| mg > WAKE_MG), "{lifted:?}");
    }
}
