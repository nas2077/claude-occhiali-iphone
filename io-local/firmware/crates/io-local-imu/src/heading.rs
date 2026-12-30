//! From the compass's field to a heading: the offset of the glasses' own magnetism found while
//! the head turns, the heading with the tilt of the head taken out, and a smoothing that knows
//! 359 and 1 are neighbours.
//!
//! UNMAPPED. How the compass chip, the motion sensor and the head lie to each other is not
//! known yet. Nothing is assumed about it here: the field is used in the compass chip's own
//! axes and gravity in the motion sensor's own axes, as if the two were the same axes, with
//! X taken as "ahead", Y as "left" and Z as "up". Until the true mapping is found and put in
//! front of [`heading_deg`], the number it gives is not a direction on the ground; it is only
//! good for finding the mapping. Whoever shows it must say "unmapped".

use libm::{atan2f, cosf, sinf, sqrtf};

/// An axis must have seen its field change by this much (microtesla) before its midpoint is
/// believed: less, and the head has not turned far enough about it.
pub const HARD_IRON_MIN_SPREAD_UT: f32 = 30.0;
/// The earth's field is between about 25 and 65 microtesla everywhere; a corrected field
/// outside these limits means the offset is wrong or something magnetic is near.
pub const FIELD_MIN_UT: f32 = 20.0;
pub const FIELD_MAX_UT: f32 = 70.0;
/// Time constant of the smoothing, seconds.
pub const HEADING_SMOOTH_S: f32 = 1.0;

/// The length of a vector.
pub fn norm(v: [f32; 3]) -> f32 {
    sqrtf(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
}

/// The glasses' own magnetism ("hard iron"): a fixed field added to the earth's on each axis.
/// As the head turns, the earth's part swings equally to both sides and the fixed part stays,
/// so the fixed part is the middle between the least and the most an axis has read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HardIron {
    min: [f32; 3],
    max: [f32; 3],
    fed: bool,
}

impl Default for HardIron {
    fn default() -> Self {
        Self::new()
    }
}

impl HardIron {
    pub const fn new() -> Self {
        Self { min: [0.0; 3], max: [0.0; 3], fed: false }
    }

    /// Take in one reading (microtesla, the chip's axes).
    pub fn feed(&mut self, field: [f32; 3]) {
        if !self.fed {
            self.min = field;
            self.max = field;
            self.fed = true;
            return;
        }
        for axis in 0..3 {
            if field[axis] < self.min[axis] {
                self.min[axis] = field[axis];
            }
            if field[axis] > self.max[axis] {
                self.max[axis] = field[axis];
            }
        }
    }

    /// The offset as it stands: the middle of each axis. All zero before the first reading.
    pub fn offset(&self) -> [f32; 3] {
        [0, 1, 2].map(|axis| (self.min[axis] + self.max[axis]) * 0.5)
    }

    /// How far each axis has swung, most less least.
    pub fn spread(&self) -> [f32; 3] {
        [0, 1, 2].map(|axis| self.max[axis] - self.min[axis])
    }

    /// The reading with the offset taken away.
    pub fn corrected(&self, field: [f32; 3]) -> [f32; 3] {
        let offset = self.offset();
        [0, 1, 2].map(|axis| field[axis] - offset[axis])
    }

    /// Whether the offset can be believed for this reading: every axis has swung far enough,
    /// and what is left of the reading is as strong as the earth's field can be.
    pub fn valid_for(&self, field: [f32; 3]) -> bool {
        let strength = norm(self.corrected(field));
        self.spread().iter().all(|spread| *spread >= HARD_IRON_MIN_SPREAD_UT)
            && (FIELD_MIN_UT..=FIELD_MAX_UT).contains(&strength)
    }
}

/// The heading in degrees, 0 up to but not 360, growing as the head turns to the right, with
/// the tilt of the head taken out. UNMAPPED: see the top of this file.
///
/// `gravity` is what the accelerometer reads (any unit; at rest it points up, away from the
/// ground) and `field` is the corrected field. Both are taken to be in the same axes: X
/// ahead, Y left, Z up.
///
/// This is the usual "roll and pitch, then atan2", written with vectors so that no angle is
/// near a jump: "up" is the accelerometer's reading; "ahead on the ground" is X with its
/// upward part taken away; "left on the ground" is at right angles to both. The heading is the
/// angle of the field between those two.
///
/// `None` if the accelerometer reads nothing, or X points almost straight up or down (within
/// about ten degrees), where there is no "ahead on the ground".
pub fn heading_deg(gravity: [f32; 3], field: [f32; 3]) -> Option<f32> {
    heading_deg_with(gravity, field, [1.0, 0.0, 0.0], false)
}

/// The same with "ahead" given: `forward` is the way the head faces, in the sensors' axes
/// (any length). `mirrored` turns the answer the other way round; it is for a sensor whose
/// accelerometer points at the ground and not away from it. Both come from the set-up
/// (`mag_setup`), which finds them from the wearer facing north, east, south and west.
pub fn heading_deg_with(gravity: [f32; 3], field: [f32; 3], forward: [f32; 3], mirrored: bool) -> Option<f32> {
    let g = norm(gravity);
    let f = norm(forward);
    if !(g > 1e-6) || !(f > 1e-6) {
        return None;
    }
    let up = gravity.map(|part| part / g);
    let forward = forward.map(|part| part / f);
    // "Ahead" less its upward part.
    let rise = forward[0] * up[0] + forward[1] * up[1] + forward[2] * up[2];
    let ahead = [forward[0] - rise * up[0], forward[1] - rise * up[1], forward[2] - rise * up[2]];
    let ahead_len = norm(ahead);
    if ahead_len < 0.17 {
        return None;
    }
    let ahead = ahead.map(|part| part / ahead_len);
    // up x ahead.
    let left = [
        up[1] * ahead[2] - up[2] * ahead[1],
        up[2] * ahead[0] - up[0] * ahead[2],
        up[0] * ahead[1] - up[1] * ahead[0],
    ];
    let north_ahead = field[0] * ahead[0] + field[1] * ahead[1] + field[2] * ahead[2];
    let north_left = field[0] * left[0] + field[1] * left[1] + field[2] * left[2];
    if north_ahead == 0.0 && north_left == 0.0 {
        return None;
    }
    // North to the left means the head has turned to the right of north.
    let turned = atan2f(north_left, north_ahead).to_degrees();
    Some(wrap_deg_360(if mirrored { -turned } else { turned }))
}

/// Into 0 up to but not 360.
pub fn wrap_deg_360(deg: f32) -> f32 {
    let mut deg = deg % 360.0;
    if deg < 0.0 {
        deg += 360.0;
    }
    if deg >= 360.0 {
        deg = 0.0;
    }
    deg
}

/// Smooths a heading over about a second. The sine and the cosine are smoothed, not the
/// angle, so that going from 359 to 1 passes through 0 and not through 180.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeadingSmoother {
    sin: f32,
    cos: f32,
    started: bool,
}

impl Default for HeadingSmoother {
    fn default() -> Self {
        Self::new()
    }
}

impl HeadingSmoother {
    pub const fn new() -> Self {
        Self { sin: 0.0, cos: 0.0, started: false }
    }

    /// Forget everything; the next heading is taken as it is.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Take in a heading `dt_s` seconds after the last one, and give the smoothed one.
    pub fn feed(&mut self, deg: f32, dt_s: f32) -> f32 {
        let (sin, cos) = (sinf(deg.to_radians()), cosf(deg.to_radians()));
        if self.started {
            let dt_s = if dt_s > 0.0 { dt_s } else { 0.0 };
            let share = dt_s / (HEADING_SMOOTH_S + dt_s);
            self.sin += (sin - self.sin) * share;
            self.cos += (cos - self.cos) * share;
        } else {
            (self.sin, self.cos, self.started) = (sin, cos, true);
        }
        wrap_deg_360(atan2f(self.sin, self.cos).to_degrees())
    }

    /// The smoothed heading; `None` before the first one.
    pub fn value(&self) -> Option<f32> {
        self.started.then(|| wrap_deg_360(atan2f(self.sin, self.cos).to_degrees()))
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;

    /// A field like the one in the middle of the United States: 20 microtesla along the ground
    /// to the north and 45 into it.
    const NORTH_UT: f32 = 20.0;
    const DOWN_UT: f32 = 45.0;

    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    }

    /// `v` turned about the unit vector `axis` by `deg` (right-handed).
    fn turned(v: [f32; 3], axis: [f32; 3], deg: f32) -> [f32; 3] {
        let (s, c) = (sinf(deg.to_radians()), cosf(deg.to_radians()));
        let (k, d) = (cross(axis, v), dot(axis, v));
        [0, 1, 2].map(|i| v[i] * c + k[i] * s + axis[i] * d * (1.0 - c))
    }

    /// What a head reads that faces `heading` degrees to the right of north, nods up by
    /// `pitch` and leans to the right by `roll`: (accelerometer in g, field in microtesla),
    /// both in the head's axes (X ahead, Y left, Z up). The ground's axes: north, west, up.
    fn head(heading: f32, pitch: f32, roll: f32) -> ([f32; 3], [f32; 3]) {
        let up = [0.0, 0.0, 1.0];
        let field = [NORTH_UT, 0.0, -DOWN_UT];
        let h = heading.to_radians();
        let mut ahead = [cosf(h), -sinf(h), 0.0];
        let mut left = [sinf(h), cosf(h), 0.0];
        let mut top = up;
        // Nod: about the left axis; nose up is a turn by minus the angle.
        ahead = turned(ahead, left, -pitch);
        top = turned(top, left, -pitch);
        // Lean: about the ahead axis.
        left = turned(left, ahead, roll);
        top = turned(top, ahead, roll);
        let seen = |v: [f32; 3]| [dot(v, ahead), dot(v, left), dot(v, top)];
        (seen(up), seen(field))
    }

    fn near(a: f32, b: f32, within: f32) -> bool {
        let d = (a - b).abs() % 360.0;
        d.min(360.0 - d) <= within
    }

    #[test]
    fn a_level_head_reads_the_way_it_faces() {
        // Facing north the field is ahead; facing east, north is to the left.
        assert_eq!(head(0.0, 0.0, 0.0).1, [NORTH_UT, 0.0, -DOWN_UT]);
        let (gravity, field) = head(90.0, 0.0, 0.0);
        assert!(near(heading_deg(gravity, field).unwrap(), 90.0, 0.01));
        for facing in [0.0, 1.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0, 359.0] {
            let (gravity, field) = head(facing, 0.0, 0.0);
            let heading = heading_deg(gravity, field).unwrap();
            assert!(near(heading, facing, 0.01), "facing {facing} read {heading}");
            assert!((0.0..360.0).contains(&heading));
        }
    }

    #[test]
    fn a_tilted_head_reads_the_same_heading() {
        for facing in [0.0, 30.0, 90.0, 200.0, 270.0, 350.0] {
            for pitch in [-40.0, -15.0, 0.0, 20.0, 45.0] {
                for roll in [-30.0, 0.0, 10.0, 35.0] {
                    let (gravity, field) = head(facing, pitch, roll);
                    let heading = heading_deg(gravity, field).unwrap();
                    assert!(
                        near(heading, facing, 0.05),
                        "facing {facing} pitch {pitch} roll {roll} read {heading}"
                    );
                }
            }
        }
    }

    #[test]
    fn without_the_tilt_taken_out_the_same_head_would_read_wrong() {
        // The check that the test above tests something: the plain atan2 of X and Y is far off
        // once the head leans, because the strong downward field leaks into Y.
        let (gravity, field) = head(0.0, 0.0, 30.0);
        let plain = wrap_deg_360(atan2f(field[1], field[0]).to_degrees());
        assert!(!near(plain, 0.0, 20.0), "plain read {plain}");
        assert!(near(heading_deg(gravity, field).unwrap(), 0.0, 0.05));
    }

    #[test]
    fn the_size_of_gravity_does_not_matter_but_it_must_be_there() {
        let (gravity, field) = head(123.0, 10.0, -5.0);
        let doubled = gravity.map(|part| part * 2.0);
        assert!(near(heading_deg(doubled, field).unwrap(), 123.0, 0.05));
        assert_eq!(heading_deg([0.0; 3], field), None);
        assert_eq!(heading_deg([f32::NAN; 3], field), None);
    }

    #[test]
    fn looking_straight_up_or_down_gives_no_heading() {
        for pitch in [90.0, -90.0, 85.0, -85.0] {
            let (gravity, field) = head(40.0, pitch, 0.0);
            assert_eq!(heading_deg(gravity, field), None, "pitch {pitch}");
        }
        let (gravity, field) = head(40.0, 70.0, 0.0);
        assert!(near(heading_deg(gravity, field).unwrap(), 40.0, 0.05));
    }

    #[test]
    fn a_known_offset_is_found_once_the_head_has_turned_every_way() {
        let offset = [35.0, -80.0, 12.5];
        let mut iron = HardIron::new();
        assert_eq!(iron.offset(), [0.0; 3]);
        // Turned every way, upside down too, as when the glasses are turned over in the hand:
        // each axis must point along the field and against it for its middle to be true.
        for facing in (0..360).step_by(10) {
            for pitch in [-80.0, -40.0, 0.0, 40.0, 80.0] {
                for roll in [-135.0, -90.0, -45.0, 0.0, 45.0, 90.0, 135.0, 180.0] {
                    let (_, field) = head(facing as f32, pitch, roll);
                    iron.feed([0, 1, 2].map(|axis| field[axis] + offset[axis]));
                }
            }
        }
        let found = iron.offset();
        for axis in 0..3 {
            assert!((found[axis] - offset[axis]).abs() < 2.0, "axis {axis}: {found:?}");
        }
        // And with it the heading of a tilted head comes out right through the offset.
        let (gravity, field) = head(250.0, 15.0, -10.0);
        let read = [0, 1, 2].map(|axis| field[axis] + offset[axis]);
        assert!(iron.valid_for(read));
        let heading = heading_deg(gravity, iron.corrected(read)).unwrap();
        assert!(near(heading, 250.0, 4.0), "read {heading}");
        // Without the correction it is nowhere near.
        assert!(!near(heading_deg(gravity, read).unwrap(), 250.0, 20.0));
    }

    #[test]
    fn the_offset_is_not_believed_until_every_axis_has_swung() {
        let offset = [35.0, -80.0, 12.5];
        let mut iron = HardIron::new();
        // A level turn swings X and Y by 40 and Z not at all.
        for facing in (0..360).step_by(5) {
            let (_, field) = head(facing as f32, 0.0, 0.0);
            let read = [0, 1, 2].map(|axis| field[axis] + offset[axis]);
            iron.feed(read);
            assert!(!iron.valid_for(read));
        }
        let spread = iron.spread();
        assert!(spread[0] > 39.0 && spread[1] > 39.0 && spread[2] < 0.01, "{spread:?}");
        // X and Y are found all the same.
        let found = iron.offset();
        assert!((found[0] - 35.0).abs() < 0.5 && (found[1] + 80.0).abs() < 0.5, "{found:?}");
    }

    #[test]
    fn a_field_too_weak_or_too_strong_is_not_believed() {
        let mut iron = HardIron::new();
        // Swung 100 on every axis about zero: the offset is zero.
        iron.feed([-50.0, -50.0, -50.0]);
        iron.feed([50.0, 50.0, 50.0]);
        assert_eq!(iron.offset(), [0.0; 3]);
        assert_eq!(iron.spread(), [100.0; 3]);
        assert!(iron.valid_for([20.0, 0.0, -45.0]));
        assert!(iron.valid_for([0.0, 20.0, 0.0]));
        assert!(!iron.valid_for([0.0, 19.0, 0.0]));
        assert!(iron.valid_for([0.0, 0.0, -70.0]));
        assert!(!iron.valid_for([10.0, 0.0, -70.0]));
        assert!(!iron.valid_for([f32::NAN, 0.0, 0.0]));
    }

    #[test]
    fn smoothing_goes_through_north_and_not_round_the_other_way() {
        let mut smooth = HeadingSmoother::new();
        assert_eq!(smooth.value(), None);
        assert!(near(smooth.feed(350.0, 1.0), 350.0, 0.01));
        // Half way after one second, by the short way: 350 -> 10 passes 0.
        let half = smooth.feed(10.0, 1.0);
        assert!(near(half, 0.0, 0.01), "read {half}");
        let mut last = half;
        for _ in 0..10 {
            last = smooth.feed(10.0, 1.0);
            // Never anywhere near south on the way.
            assert!(near(last, 5.0, 5.01), "read {last}");
            assert!((0.0..360.0).contains(&last));
        }
        assert!(near(last, 10.0, 0.1), "read {last}");
        assert!(near(smooth.value().unwrap(), last, 0.001));
    }

    #[test]
    fn smoothing_settles_in_about_a_second_and_keeps_noise_down() {
        let mut smooth = HeadingSmoother::new();
        smooth.feed(100.0, 1.0);
        // After one time constant of small steps, about 63% of the way; the steps here are
        // coarse, so a little less.
        let mut read = 0.0;
        for _ in 0..10 {
            read = smooth.feed(140.0, 0.1);
        }
        assert!(read > 120.0 && read < 130.0, "read {read}");
        // Noise of +-6 degrees about 359.5 stays within 3 once settled, and never jumps.
        let mut smooth = HeadingSmoother::new();
        for step in 0..40 {
            let noisy = wrap_deg_360(359.5 + if step % 2 == 0 { 6.0 } else { -6.0 });
            let read = smooth.feed(noisy, 1.0);
            if step > 5 {
                assert!(near(read, 359.5, 3.01), "step {step} read {read}");
            }
        }
        smooth.reset();
        assert_eq!(smooth.value(), None);
    }

    #[test]
    fn wrapping_stays_inside_the_circle() {
        assert_eq!(wrap_deg_360(0.0), 0.0);
        assert_eq!(wrap_deg_360(360.0), 0.0);
        assert_eq!(wrap_deg_360(-90.0), 270.0);
        assert_eq!(wrap_deg_360(725.0), 5.0);
        assert!((0.0..360.0).contains(&wrap_deg_360(-1e-9)));
    }
}
