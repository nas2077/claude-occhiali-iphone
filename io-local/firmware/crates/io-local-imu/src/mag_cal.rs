//! Two helps for finding out how the compass lies in the glasses, both fed with one reading a
//! second:
//!
//! - [`FieldSamples`]: a small set of readings spread over all directions, and the glasses' own
//!   magnetism (the "hard iron" offset) fitted to them as the centre of a sphere. As the glasses
//!   are turned every way the earth's field keeps its strength, so the readings lie on a sphere
//!   about the offset. This is better than the middle between least and most (`HardIron`),
//!   which one bad reading spoils for good.
//! - [`Holds`]: the times the head was held still for five seconds or more, each with the mean
//!   field and the mean of the accelerometer, so that "facing north", "facing east" and so on
//!   can be read from the log a minute later.
//!
//! Everything is in the sensors' own axes: the field in the compass chip's, in microtesla, as
//! read, nothing taken away; the accelerometer in the motion sensor's, in g.

use libm::{atan2f, sqrtf};

use crate::heading::{FIELD_MAX_UT, FIELD_MIN_UT, norm};

/// How many readings are kept for the fit: 6 bands from down to up, 8 ways round in each.
pub const FIT_SAMPLES: usize = 48;
const FIT_BANDS: usize = 6;
const FIT_SECTORS: usize = 8;
/// Fewer than this and no fit is tried.
pub const FIT_MIN_SAMPLES: usize = 8;
/// For the fit to be believed: this many readings used,
pub const FIT_BELIEVED_SAMPLES: usize = 12;
/// each axis swung this far among them (microtesla),
pub const FIT_BELIEVED_SPREAD_UT: f32 = 25.0;
/// and the readings no further from the sphere than this on the whole (microtesla, RMS).
pub const FIT_BELIEVED_RMS_UT: f32 = 6.0;
/// A reading further from the sphere than this many times the RMS, and than
/// [`FIT_OUTLIER_FLOOR_UT`], is left out and the fit made again.
const FIT_OUTLIER_RMS: f32 = 2.5;
const FIT_OUTLIER_FLOOR_UT: f32 = 3.0;

/// The sphere fitted to the kept readings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SphereFit {
    /// The centre: the glasses' own magnetism, microtesla.
    pub centre: [f32; 3],
    /// The radius: the strength of the earth's field, microtesla.
    pub radius: f32,
    /// How far the readings used are from the sphere, RMS, microtesla.
    pub rms: f32,
    /// How many readings were used (those too far off are left out).
    pub n: u8,
    /// How far each axis swung among the readings used.
    pub spread: [f32; 3],
}

impl SphereFit {
    /// Whether the centre can be used as the offset.
    pub fn believed(&self) -> bool {
        self.n as usize >= FIT_BELIEVED_SAMPLES
            && self.spread.iter().all(|spread| *spread >= FIT_BELIEVED_SPREAD_UT)
            && (FIELD_MIN_UT..=FIELD_MAX_UT).contains(&self.radius)
            && self.rms <= FIT_BELIEVED_RMS_UT
    }
}

/// Up to 48 readings, one for each of 48 directions as seen from the offset as it was thought
/// to be when the reading came. A new reading takes the place of the old one in its direction,
/// so a still head fills one place and not all of them, and a bad reading does not stay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldSamples {
    kept: [[f32; 3]; FIT_SAMPLES],
    have: u64,
}

impl Default for FieldSamples {
    fn default() -> Self {
        Self::new()
    }
}

impl FieldSamples {
    pub const fn new() -> Self {
        Self { kept: [[0.0; 3]; FIT_SAMPLES], have: 0 }
    }

    /// How many readings are kept.
    pub fn len(&self) -> usize {
        self.have.count_ones() as usize
    }

    pub fn is_empty(&self) -> bool {
        self.have == 0
    }

    /// Keep a reading. `centre` is the offset as it is thought to be now; the reading's
    /// direction from it chooses the place. A reading at the centre itself is not kept.
    pub fn feed(&mut self, field: [f32; 3], centre: [f32; 3]) {
        let from = [field[0] - centre[0], field[1] - centre[1], field[2] - centre[2]];
        let len = norm(from);
        if !(len > 1e-3) || !field.iter().all(|part| part.is_finite()) {
            return;
        }
        // Bands of equal height on a sphere have equal area.
        let band = (((from[2] / len + 1.0) * 0.5 * FIT_BANDS as f32) as usize).min(FIT_BANDS - 1);
        let round = (atan2f(from[1], from[0]) + core::f32::consts::PI) / (2.0 * core::f32::consts::PI);
        let sector = ((round * FIT_SECTORS as f32) as usize).min(FIT_SECTORS - 1);
        let place = band * FIT_SECTORS + sector;
        self.kept[place] = field;
        self.have |= 1 << place;
    }

    /// Fit the sphere. `None` with too few readings, or readings that fix no sphere (all in
    /// one plane, or all the same).
    ///
    /// For each reading m: |m|^2 = 2 m.c + (r^2 - |c|^2), which is linear in the centre c and
    /// in the last bracket, so it is solved by least squares in one go (four unknowns). The
    /// readings are first moved to their own mean and scaled to about 1, so that single
    /// precision is enough. Readings far from the fitted sphere are then left out and the fit
    /// made again, twice at most.
    pub fn fit(&self) -> Option<SphereFit> {
        let mut used = self.have;
        let mut fit = self.fit_of(used)?;
        for _ in 0..2 {
            let limit = (fit.rms * FIT_OUTLIER_RMS).max(FIT_OUTLIER_FLOOR_UT);
            let mut keep = used;
            for place in 0..FIT_SAMPLES {
                if used & (1 << place) != 0 && fabs(distance(self.kept[place], fit.centre) - fit.radius) > limit {
                    keep &= !(1 << place);
                }
            }
            if keep == used {
                break;
            }
            match self.fit_of(keep) {
                Some(better) => (fit, used) = (better, keep),
                None => break,
            }
        }
        Some(fit)
    }

    fn fit_of(&self, used: u64) -> Option<SphereFit> {
        const SCALE: f32 = 50.0;
        let n = used.count_ones() as usize;
        if n < FIT_MIN_SAMPLES {
            return None;
        }
        let readings = (0..FIT_SAMPLES).filter(|place| used & (1 << place) != 0).map(|place| self.kept[place]);
        let (mut mean, mut min, mut max) = ([0.0f32; 3], [f32::MAX; 3], [f32::MIN; 3]);
        for m in readings.clone() {
            for axis in 0..3 {
                mean[axis] += m[axis] / n as f32;
                min[axis] = min[axis].min(m[axis]);
                max[axis] = max[axis].max(m[axis]);
            }
        }
        // The normal equations: (sum of row' row) x = sum of row' |p|^2, row = (2p, 1).
        let mut a = [[0.0f32; 5]; 4];
        for m in readings.clone() {
            let p = [0, 1, 2].map(|axis| (m[axis] - mean[axis]) / SCALE);
            let row = [2.0 * p[0], 2.0 * p[1], 2.0 * p[2], 1.0];
            let size = p[0] * p[0] + p[1] * p[1] + p[2] * p[2];
            for i in 0..4 {
                for j in 0..4 {
                    a[i][j] += row[i] * row[j];
                }
                a[i][4] += row[i] * size;
            }
        }
        let x = solve4(a)?;
        let radius2 = x[3] + x[0] * x[0] + x[1] * x[1] + x[2] * x[2];
        if !(radius2 > 0.0) {
            return None;
        }
        let centre = [0, 1, 2].map(|axis| mean[axis] + SCALE * x[axis]);
        let radius = SCALE * sqrtf(radius2);
        let mut sum2 = 0.0;
        for m in readings {
            let off = distance(m, centre) - radius;
            sum2 += off * off;
        }
        let rms = sqrtf(sum2 / n as f32);
        if !(rms.is_finite() && radius.is_finite() && centre.iter().all(|part| part.is_finite())) {
            return None;
        }
        Some(SphereFit { centre, radius, rms, n: n as u8, spread: [0, 1, 2].map(|axis| max[axis] - min[axis]) })
    }
}

fn fabs(x: f32) -> f32 {
    if x < 0.0 { -x } else { x }
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    norm([a[0] - b[0], a[1] - b[1], a[2] - b[2]])
}

/// Four equations in four unknowns, each row with its right side last. `None` if they do not
/// fix an answer.
fn solve4(mut a: [[f32; 5]; 4]) -> Option<[f32; 4]> {
    for col in 0..4 {
        let mut best = col;
        for row in col + 1..4 {
            if fabs(a[row][col]) > fabs(a[best][col]) {
                best = row;
            }
        }
        if !(fabs(a[best][col]) > 1e-5) {
            return None;
        }
        a.swap(col, best);
        for row in 0..4 {
            if row != col {
                let times = a[row][col] / a[col][col];
                for k in col..5 {
                    a[row][k] -= times * a[col][k];
                }
            }
        }
    }
    Some([0, 1, 2, 3].map(|i| a[i][4] / a[i][i]))
}

/// How many holds are kept.
pub const HOLDS_KEPT: usize = 12;
/// Still for this long is a hold.
pub const HOLD_MIN_MS: u32 = 5_000;
/// Readings further apart than this are not one stillness (the display was off between them).
const HOLD_GAP_MS: u32 = 2_500;
/// Still: the accelerometer within 4 degrees of its mean so far (this is its cosine), and the
/// field within 4 microtesla of its mean so far.
const STILL_ACCEL_COS: f32 = 0.99756;
const STILL_FIELD_UT: f32 = 4.0;
/// A new hold, not the last one again: the field's direction more than 15 degrees from the
/// last hold's, or the accelerometer's more than 10 degrees.
const NEW_FIELD_COS: f32 = 0.96593;
const NEW_ACCEL_COS: f32 = 0.98481;

/// One time the head was held still.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hold {
    /// Counted from 1 since the start, so that a hold can be told from the next in the log.
    pub number: u16,
    /// When it began, seconds since the start; and how long it has lasted.
    pub start_s: u32,
    pub len_s: u16,
    /// The mean field over it: microtesla, the chip's axes, as read.
    pub field: [f32; 3],
    /// The mean of the accelerometer over it: g, the motion sensor's axes.
    pub accel: [f32; 3],
}

impl Hold {
    const NONE: Hold = Hold { number: 0, start_s: 0, len_s: 0, field: [0.0; 3], accel: [0.0; 3] };
}

/// The cosine of the angle between two vectors; 1 (the same way) if either has no length.
fn cos_between(a: [f32; 3], b: [f32; 3]) -> f32 {
    let lens = norm(a) * norm(b);
    if !(lens > 1e-9) {
        return 1.0;
    }
    (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / lens
}

/// Finds the holds and keeps the last twelve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Holds {
    /// The stillness now running: sums, how many readings, when it began and was last fed.
    sum_field: [f32; 3],
    sum_accel: [f32; 3],
    n: u16,
    began_ms: u32,
    fed_ms: u32,
    /// Whether the stillness now running is the last kept hold (and keeps it up to date).
    is_last: bool,
    kept: [Hold; HOLDS_KEPT],
    count: usize,
    numbered: u16,
}

impl Default for Holds {
    fn default() -> Self {
        Self::new()
    }
}

impl Holds {
    pub const fn new() -> Self {
        Self {
            sum_field: [0.0; 3],
            sum_accel: [0.0; 3],
            n: 0,
            began_ms: 0,
            fed_ms: 0,
            is_last: false,
            kept: [Hold::NONE; HOLDS_KEPT],
            count: 0,
            numbered: 0,
        }
    }

    /// The holds kept, oldest first.
    pub fn kept(&self) -> &[Hold] {
        &self.kept[..self.count]
    }

    /// Take in one reading. Gives the hold back at the moment a new one is kept (to be said
    /// once); a hold that is like the last one only brings the last one up to date.
    pub fn feed(&mut self, now_ms: u32, field: [f32; 3], accel: [f32; 3]) -> Option<Hold> {
        if self.n > 0 {
            let mean_field = self.sum_field.map(|sum| sum / self.n as f32);
            let moved = now_ms.wrapping_sub(self.fed_ms) > HOLD_GAP_MS
                || cos_between(accel, self.sum_accel) < STILL_ACCEL_COS
                || !(distance(field, mean_field) <= STILL_FIELD_UT);
            if moved {
                self.n = 0;
                self.is_last = false;
            }
        }
        if self.n == 0 {
            (self.sum_field, self.sum_accel, self.began_ms) = ([0.0; 3], [0.0; 3], now_ms);
        }
        for axis in 0..3 {
            self.sum_field[axis] += field[axis];
            self.sum_accel[axis] += accel[axis];
        }
        self.n = self.n.saturating_add(1);
        self.fed_ms = now_ms;
        let len_ms = now_ms.wrapping_sub(self.began_ms);
        if len_ms < HOLD_MIN_MS || self.n == u16::MAX {
            return None;
        }
        let mut hold = Hold {
            number: 0,
            start_s: self.began_ms / 1000,
            len_s: (len_ms / 1000).min(u16::MAX as u32) as u16,
            field: self.sum_field.map(|sum| sum / self.n as f32),
            accel: self.sum_accel.map(|sum| sum / self.n as f32),
        };
        if !self.is_last {
            self.is_last = true;
            let like_last = self.count > 0 && {
                let last = &self.kept[self.count - 1];
                cos_between(hold.field, last.field) >= NEW_FIELD_COS
                    && cos_between(hold.accel, last.accel) >= NEW_ACCEL_COS
            };
            if !like_last {
                if self.count == HOLDS_KEPT {
                    self.kept.copy_within(1.., 0);
                    self.count -= 1;
                }
                self.numbered = self.numbered.wrapping_add(1);
                hold.number = self.numbered;
                self.kept[self.count] = hold;
                self.count += 1;
                return Some(hold);
            }
        }
        // The same hold going on, or the last one again: brought up to date under its number.
        hold.number = self.kept[self.count - 1].number;
        self.kept[self.count - 1] = hold;
        None
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use libm::{cosf, sinf};

    use super::*;

    /// Numbers from -1 to 1 that look random and are the same every run.
    struct Noise(u32);

    impl Noise {
        fn next(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 8) as f32 / (1u32 << 23) as f32 - 1.0
        }
    }

    const CENTRE: [f32; 3] = [-20.3, -17.0, -5.3];
    const RADIUS: f32 = 48.0;

    /// A point on the test sphere: `round` degrees about Z, `lift` degrees above the XY plane.
    fn on_sphere(round: f32, lift: f32) -> [f32; 3] {
        let (r, l) = (round.to_radians(), lift.to_radians());
        [
            CENTRE[0] + RADIUS * cosf(l) * cosf(r),
            CENTRE[1] + RADIUS * cosf(l) * sinf(r),
            CENTRE[2] + RADIUS * sinf(l),
        ]
    }

    /// The glasses turned every way: readings all over the sphere with `noise_ut` on each axis.
    /// They are fed with the offset thought to be `seen_from`.
    fn tumbled(noise_ut: f32, seen_from: [f32; 3]) -> FieldSamples {
        let mut noise = Noise(7);
        let mut samples = FieldSamples::new();
        // One height in the middle of each of the six bands.
        for lift in [-56.4, -30.0, -9.6, 9.6, 30.0, 56.4] {
            for round in (0..360).step_by(20) {
                let m = on_sphere(round as f32 + lift, lift);
                samples.feed(m.map(|part| part + noise_ut * noise.next()), seen_from);
            }
        }
        samples
    }

    fn close(a: [f32; 3], b: [f32; 3], within: f32) -> bool {
        distance(a, b) <= within
    }

    #[test]
    fn a_clean_sphere_is_found_exactly() {
        let samples = tumbled(0.0, CENTRE);
        assert_eq!(samples.len(), FIT_SAMPLES);
        let fit = samples.fit().unwrap();
        assert!(close(fit.centre, CENTRE, 0.01), "{fit:?}");
        assert!((fit.radius - RADIUS).abs() < 0.01, "{fit:?}");
        assert!(fit.rms < 0.01, "{fit:?}");
        assert_eq!(fit.n as usize, FIT_SAMPLES);
        assert!(fit.believed());
    }

    #[test]
    fn noise_moves_the_centre_by_less_than_the_noise() {
        // One microtesla of noise on each axis; the offset thought to be somewhere else (the
        // middle of least and most is not exact either), so the places are filled unevenly.
        let samples = tumbled(1.0, [-15.0, -12.0, 0.0]);
        assert!(samples.len() >= 30, "{}", samples.len());
        let fit = samples.fit().unwrap();
        assert!(close(fit.centre, CENTRE, 0.7), "{fit:?}");
        assert!((fit.radius - RADIUS).abs() < 0.7, "{fit:?}");
        assert!(fit.rms > 0.2 && fit.rms < 1.2, "{fit:?}");
        assert!(fit.believed());
    }

    #[test]
    fn one_reading_far_off_is_left_out() {
        let mut samples = tumbled(1.0, CENTRE);
        // Something magnetic was near for one reading: 40 microtesla outside the sphere.
        let bad = on_sphere(30.0, 20.0).map(|part| part + 23.0);
        samples.feed(bad, CENTRE);
        let with_it = samples.fit_of(samples.have).unwrap();
        let fit = samples.fit().unwrap();
        assert_eq!(fit.n as usize, samples.len() - 1, "{fit:?}");
        assert!(close(fit.centre, CENTRE, 0.7), "{fit:?}");
        assert!((fit.radius - RADIUS).abs() < 0.7, "{fit:?}");
        assert!(fit.rms < 1.2, "{fit:?}");
        // Left in, it pulls the centre away and shows in the RMS.
        assert!(distance(with_it.centre, CENTRE) > 2.0 * distance(fit.centre, CENTRE), "{with_it:?}");
        assert!(with_it.rms > 3.0, "{with_it:?}");
    }

    #[test]
    fn the_middle_of_least_and_most_is_spoiled_by_the_same_reading_and_the_fit_is_not() {
        let mut iron = crate::heading::HardIron::new();
        let mut samples = FieldSamples::new();
        let mut noise = Noise(3);
        let bad = on_sphere(90.0, 0.0).map(|part| part + 23.0);
        let mut readings = Vec::new();
        for lift in [-75.0, -45.0, -15.0, 15.0, 45.0, 75.0] {
            for round in (0..360).step_by(20) {
                readings.push(on_sphere(round as f32, lift).map(|part| part + noise.next()));
            }
        }
        readings.insert(40, bad);
        for m in readings {
            iron.feed(m);
            samples.feed(m, iron.offset());
        }
        assert!(distance(iron.offset(), CENTRE) > 8.0, "{:?}", iron.offset());
        let fit = samples.fit().unwrap();
        assert!(close(fit.centre, CENTRE, 1.0), "{fit:?}");
    }

    #[test]
    fn a_head_that_only_turned_level_gives_no_fit_to_believe() {
        // All readings in one plane fix no sphere.
        let mut samples = FieldSamples::new();
        for round in (0..360).step_by(10) {
            samples.feed(on_sphere(round as f32, 20.0), CENTRE);
        }
        assert_eq!(samples.fit(), None);
        // With noise there is an answer, but one axis has not swung, so it is not believed.
        let mut noise = Noise(11);
        let mut samples = FieldSamples::new();
        for round in (0..360).step_by(10) {
            for lift in [15.0, 20.0, 25.0] {
                samples.feed(on_sphere(round as f32, lift).map(|part| part + noise.next()), CENTRE);
            }
        }
        if let Some(fit) = samples.fit() {
            assert!(fit.spread[2] < FIT_BELIEVED_SPREAD_UT, "{fit:?}");
            assert!(!fit.believed(), "{fit:?}");
        }
    }

    #[test]
    fn too_few_readings_or_all_the_same_give_no_fit() {
        let mut samples = FieldSamples::new();
        assert!(samples.is_empty());
        assert_eq!(samples.fit(), None);
        for round in (0..7).map(|i| i as f32 * 50.0) {
            samples.feed(on_sphere(round, round / 5.0 - 30.0), CENTRE);
        }
        assert_eq!(samples.len(), 7);
        assert_eq!(samples.fit(), None);
        // A still head: the same reading again and again fills one place.
        let mut samples = FieldSamples::new();
        for _ in 0..100 {
            samples.feed(on_sphere(10.0, 10.0), CENTRE);
        }
        assert_eq!(samples.len(), 1);
        // And readings that are not numbers, or at the centre itself, are not kept.
        samples.feed([f32::NAN, 0.0, 0.0], CENTRE);
        samples.feed(CENTRE, CENTRE);
        assert_eq!(samples.len(), 1);
    }

    #[test]
    fn a_sphere_too_small_or_too_large_for_the_earth_is_not_believed() {
        let fit = SphereFit { centre: [0.0; 3], radius: 45.0, rms: 2.0, n: 30, spread: [60.0; 3] };
        assert!(fit.believed());
        assert!(!SphereFit { radius: 15.0, ..fit }.believed());
        assert!(!SphereFit { radius: 90.0, ..fit }.believed());
        assert!(!SphereFit { rms: 8.0, ..fit }.believed());
        assert!(!SphereFit { n: 9, ..fit }.believed());
        assert!(!SphereFit { spread: [60.0, 60.0, 10.0], ..fit }.believed());
    }

    const NORTH: [f32; 3] = [-55.8, -25.5, 10.0];
    const EAST: [f32; 3] = [-36.8, -58.7, 19.0];
    const WORN: [f32; 3] = [0.91, 0.41, 0.08];

    /// Feeds one reading a second from `from_s` for `seconds`, with a little noise; gives back
    /// the holds that were said.
    fn held(holds: &mut Holds, from_s: u32, seconds: u32, field: [f32; 3], accel: [f32; 3]) -> Vec<Hold> {
        let mut noise = Noise(from_s + 1);
        let mut said = Vec::new();
        for s in from_s..from_s + seconds {
            let field = field.map(|part| part + 0.5 * noise.next());
            let accel = accel.map(|part| part + 0.005 * noise.next());
            said.extend(holds.feed(s * 1000, field, accel));
        }
        said
    }

    #[test]
    fn five_seconds_still_is_a_hold_and_less_is_not() {
        let mut holds = Holds::new();
        // Readings at 100..=104 s span four seconds: not yet.
        assert!(held(&mut holds, 100, 5, NORTH, WORN).is_empty());
        assert!(holds.kept().is_empty());
        // The sixth reading makes five seconds.
        let said = held(&mut holds, 105, 1, NORTH, WORN);
        assert_eq!(said.len(), 1);
        assert_eq!((said[0].number, said[0].start_s, said[0].len_s), (1, 100, 5));
        assert!(close(said[0].field, NORTH, 0.5) && close(said[0].accel, WORN, 0.01), "{:?}", said[0]);
        // Held on, it is the same hold growing, and it is not said again.
        assert!(held(&mut holds, 106, 6, NORTH, WORN).is_empty());
        assert_eq!(holds.kept().len(), 1);
        assert_eq!((holds.kept()[0].number, holds.kept()[0].start_s, holds.kept()[0].len_s), (1, 100, 11));
        assert!(close(holds.kept()[0].field, NORTH, 0.5));
    }

    #[test]
    fn a_moving_head_makes_no_hold() {
        let mut holds = Holds::new();
        // Turning: the field changes by more than 4 microtesla each second.
        for s in 0..60u32 {
            let turn = s as f32 * 8.0;
            assert_eq!(holds.feed(s * 1000, on_sphere(turn, 0.0), WORN), None);
        }
        // Walking: the accelerometer swings by more than 4 degrees.
        for s in 60..120u32 {
            let swing = if s % 2 == 0 { 0.12 } else { -0.12 };
            assert_eq!(holds.feed(s * 1000, NORTH, [WORN[0], WORN[1] + swing, WORN[2]]), None);
        }
        assert!(holds.kept().is_empty());
    }

    #[test]
    fn the_same_pose_again_brings_the_last_hold_up_to_date_and_a_new_pose_is_a_new_hold() {
        let mut holds = Holds::new();
        assert_eq!(held(&mut holds, 10, 8, NORTH, WORN).len(), 1);
        // A glance away (one reading), then north again: no new hold, the last one is
        // replaced by the later stillness under the same number.
        assert_eq!(holds.feed(18_000, EAST, WORN), None);
        assert!(held(&mut holds, 19, 9, NORTH, WORN).is_empty());
        assert_eq!(holds.kept().len(), 1);
        assert_eq!((holds.kept()[0].number, holds.kept()[0].start_s, holds.kept()[0].len_s), (1, 19, 8));
        // Facing east: the field's direction is far more than 15 degrees off.
        let said = held(&mut holds, 30, 7, EAST, WORN);
        assert_eq!(said.len(), 1);
        assert_eq!((said[0].number, said[0].start_s), (2, 30));
        // Still east, looking down: the field as read may be alike, gravity is not.
        let down = [0.70, 0.41, 0.58];
        let said = held(&mut holds, 40, 7, EAST, down);
        assert_eq!(said.len(), 1);
        assert_eq!(said[0].number, 3);
        assert_eq!(holds.kept().iter().map(|hold| hold.number).collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn the_display_going_off_ends_a_stillness() {
        let mut holds = Holds::new();
        // Three seconds, a gap of ten with no readings, three more: no hold.
        assert!(held(&mut holds, 0, 4, NORTH, WORN).is_empty());
        assert!(held(&mut holds, 14, 4, NORTH, WORN).is_empty());
        assert!(holds.kept().is_empty());
        assert_eq!(held(&mut holds, 18, 3, NORTH, WORN).len(), 1);
        assert_eq!(holds.kept()[0].start_s, 14);
    }

    #[test]
    fn only_the_last_twelve_holds_are_kept() {
        let mut holds = Holds::new();
        for pose in 0..15u32 {
            // Each pose a quarter turn from the one before.
            let field = on_sphere(pose as f32 * 90.0, 0.0);
            assert_eq!(held(&mut holds, pose * 20, 7, field, WORN).len(), 1, "pose {pose}");
        }
        assert_eq!(holds.kept().len(), HOLDS_KEPT);
        assert_eq!(holds.kept().iter().map(|hold| hold.number).collect::<Vec<_>>(), (4..=15).collect::<Vec<u16>>());
        assert_eq!(holds.kept()[11].start_s, 280);
    }

    #[test]
    fn four_equations_are_solved_and_ones_that_fix_nothing_are_refused() {
        // x=1, y=-2, z=3, w=0.5, with the rows mixed so that a pivot must be looked for.
        let x = solve4([
            [0.0, 1.0, 0.0, 2.0, -1.0],
            [1.0, 1.0, 0.0, 0.0, -1.0],
            [0.0, 0.0, 2.0, 0.0, 6.0],
            [1.0, 0.0, 1.0, 2.0, 5.0],
        ])
        .unwrap();
        for (found, want) in x.iter().zip([1.0, -2.0, 3.0, 0.5]) {
            assert!((found - want).abs() < 1e-5, "{x:?}");
        }
        assert_eq!(solve4([[1.0, 2.0, 3.0, 4.0, 1.0]; 4]), None);
    }
}
