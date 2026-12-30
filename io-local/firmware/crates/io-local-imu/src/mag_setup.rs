//! Setting up the compass with the wearer's help, step by step from the phone.
//!
//! How the compass chip and the motion sensor lie in the head is not known from the drawings,
//! so it is measured: the wearer turns the glasses every way in the hand (that gives the
//! glasses' own magnetism, see `mag_cal`), then wears them and faces north, east, south and
//! west, pressing a button on the phone each time (a "mark"). From the four marks the way the
//! head faces is found in the sensors' own axes ([`map_from_marks`]). Two more marks, looking
//! down and leaning the head to the right while facing north, check that the tilt is taken out
//! properly. Nothing is kept past a restart.
//!
//! All of it is plain arithmetic on readings handed in, so it runs the same in the tests and in
//! the stand-in for the glasses as on the glasses. The firmware (`compass.rs`) only reads the
//! chip and calls in here.
//!
//! One thing is taken for granted and then checked: that the compass chip's axes and the motion
//! sensor's are the same axes. If they were not, the angle of the field below the horizon (the
//! "dip") would come out different from mark to mark; its spread is reported.

use core::fmt::Write;

use heapless::String;
use libm::{asinf, atan2f, cosf, roundf, sinf, sqrtf};

use crate::heading::{FIELD_MAX_UT, FIELD_MIN_UT, HardIron, HeadingSmoother, heading_deg_with, norm};
use crate::mag_cal::{FieldSamples, Hold, Holds, SphereFit};

/// What the phone can ask for (the number in `{"mark":N}`).
pub const POSE_NORTH: u32 = 1;
pub const POSE_EAST: u32 = 2;
pub const POSE_SOUTH: u32 = 3;
pub const POSE_WEST: u32 = 4;
/// Facing north, looking down by about 30 degrees.
pub const POSE_DOWN: u32 = 5;
/// Facing north, the head leant to the right by about 20 degrees.
pub const POSE_TILT: u32 = 6;
pub const ASK_TUMBLE_START: u32 = 7;
pub const ASK_TUMBLE_END: u32 = 8;
pub const ASK_CLEAR: u32 = 9;
/// How many poses there are.
pub const POSES: usize = 6;

/// A mark is the mean over this long,
pub const MARK_MS: u32 = 2_000;
/// of at least this many readings; with fewer after [`MARK_GIVE_UP_MS`] it is given up.
const MARK_MIN_READINGS: u16 = 5;
const MARK_GIVE_UP_MS: u32 = 6_000;
/// While a mark is measured a reading is wanted this often, while the glasses are turned in
/// the hand this often, and otherwise once a second.
pub const MARK_EVERY_MS: u32 = 50;
pub const TUMBLE_EVERY_MS: u32 = 100;
pub const USUAL_EVERY_MS: u32 = 1_000;
/// The turning in the hand ends by itself after this long.
pub const TUMBLE_MAX_MS: u32 = 40_000;
/// The set-up is "in progress" from the first thing asked until this long after the last;
/// for that time the compass is read even while the display sleeps.
pub const ACTIVE_MS: u32 = 180_000;
/// A mark counts as held still if the field scattered by no more than this (microtesla, all
/// three axes together) and the accelerometer by no more than this (g).
pub const STILL_FIELD_SD_UT: f32 = 2.0;
pub const STILL_ACCEL_SD_G: f32 = 0.04;
/// The directions agree if no mark is further than this from where it should be (degrees).
pub const MAP_BELIEVED_DEG: f32 = 10.0;

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(v: [f32; 3]) -> Option<[f32; 3]> {
    let len = norm(v);
    (len > 1e-6).then(|| v.map(|part| part / len))
}

/// Into -180 up to 180.
fn wrap_deg_180(deg: f32) -> f32 {
    let mut deg = deg % 360.0;
    if deg >= 180.0 {
        deg -= 360.0;
    }
    if deg < -180.0 {
        deg += 360.0;
    }
    deg
}

fn fabs(x: f32) -> f32 {
    if x < 0.0 { -x } else { x }
}

/// What the sensors read in one pose: the accelerometer (any unit) and the field with the
/// glasses' own magnetism taken away (microtesla). Both in the sensors' own axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoseReading {
    pub accel: [f32; 3],
    pub field: [f32; 3],
}

/// How the head lies in the sensors' axes, found from the four marks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mapping {
    /// The way the head faces, in the sensors' axes (length 1, level when the head is).
    pub forward: [f32; 3],
    /// The accelerometer points at the ground and not away from it (see `heading_deg_with`).
    pub mirrored: bool,
    /// How far each mark (north, east, south, west) is from where it should be, degrees.
    pub residual_deg: [f32; 4],
    /// The largest of those, without its sign.
    pub worst_deg: f32,
    /// The angle of the field below the horizon, the mean over the marks, and how far the
    /// marks differ in it (most less least). Below zero: the field points up, as it does
    /// south of the equator, or the accelerometer points at the ground.
    pub dip_deg: f32,
    pub dip_spread_deg: f32,
    /// The heading read while looking down and while leaning right, both facing north: how far
    /// from north, degrees. `None` for a mark not made.
    pub check_deg: [Option<f32>; 2],
    /// Two of the four directions look swapped (only ever with `mirrored`).
    pub swap: Option<Swap>,
}

/// Which two marks look as if they were made the wrong way round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swap {
    EastWest,
    NorthSouth,
    /// One pair or the other: the four marks alone cannot tell which. The look-down mark can.
    Either,
}

impl Swap {
    /// For the log.
    pub const fn as_str(self) -> &'static str {
        match self {
            Swap::EastWest => "EW",
            Swap::NorthSouth => "NS",
            Swap::Either => "EW or NS",
        }
    }

    /// For the phone: 1, 2 or 3 (0 there: none).
    pub const fn code(self) -> u8 {
        match self {
            Swap::EastWest => 1,
            Swap::NorthSouth => 2,
            Swap::Either => 3,
        }
    }
}

impl Mapping {
    /// Whether the four directions agreed well enough for a heading to be shown. Never when
    /// the fit is a mirrored one: the chips cannot be mounted as in a mirror, so that means two
    /// of the directions were faced the wrong way round ([`Self::swap`]).
    pub fn believed(&self) -> bool {
        self.worst_deg < MAP_BELIEVED_DEG && !self.mirrored
    }

    /// A mapping that was saved at an earlier start: only the way the head faces is known.
    pub fn restored(forward: [f32; 3]) -> Self {
        Self {
            forward,
            mirrored: false,
            residual_deg: [0.0; 4],
            worst_deg: 0.0,
            dip_deg: 0.0,
            dip_spread_deg: 0.0,
            check_deg: [None, None],
            swap: None,
        }
    }

    /// The heading: degrees to the right of magnetic north, 0 up to but not 360.
    pub fn heading_deg(&self, accel: [f32; 3], field: [f32; 3]) -> Option<f32> {
        heading_deg_with(accel, field, self.forward, self.mirrored)
    }
}

/// Find the mapping from the wearer facing north, east, south and west (in that order).
///
/// "Up" is the accelerometer's reading, the mean of the four (the head is taken to be held
/// level). The part of each mark's field that lies along the ground points to magnetic north.
/// Seen in the sensors' axes that north swings round as the wearer turns; the way the head
/// faces is the one direction along the ground from which north is ahead at the first mark, to
/// the left at the second, behind at the third and to the right at the fourth. One angle about
/// "up" is looked for (the mean of what the four marks each say), turning both ways round, and
/// the way that fits is kept.
///
/// `None` if the accelerometer read nothing or a field had no part along the ground.
pub fn map_from_marks(facing: &[PoseReading; 4], checks: [Option<PoseReading>; 2]) -> Option<Mapping> {
    let mut up = [0.0f32; 3];
    for pose in facing {
        let one = unit(pose.accel)?;
        up = [up[0] + one[0], up[1] + one[1], up[2] + one[2]];
    }
    let up = unit(up)?;
    // Two directions along the ground to measure angles in: the first is the axis that lies
    // flattest, with its upward part taken away.
    let mut flattest = 0;
    for axis in 1..3 {
        if fabs(up[axis]) < fabs(up[flattest]) {
            flattest = axis;
        }
    }
    let mut e1 = [0.0f32; 3];
    e1[flattest] = 1.0;
    let e1 = unit([e1[0] - up[flattest] * up[0], e1[1] - up[flattest] * up[1], e1[2] - up[flattest] * up[2]])?;
    let e2 = cross(up, e1);
    // Where north lies at each mark, as an angle from e1 towards e2.
    let mut north = [0.0f32; 4];
    for (at, pose) in facing.iter().enumerate() {
        let own_up = unit(pose.accel)?;
        let along = dot(pose.field, own_up);
        let ground = [0, 1, 2].map(|axis| pose.field[axis] - along * own_up[axis]);
        if !(norm(ground) > 1e-3) {
            return None;
        }
        north[at] = atan2f(dot(ground, e2), dot(ground, e1));
    }
    // The forward angle that fits four norths best, turning one way or the other: the angle,
    // how far each mark is off, and the worst of those.
    let fit = |north: [f32; 4], mirrored: bool| {
        let way = if mirrored { -1.0 } else { 1.0 };
        // What each mark says the forward angle is, and their mean (of sines and cosines).
        let says = [0, 1, 2, 3].map(|at| north[at] - way * (at as f32 * 90.0).to_radians());
        let (sin, cos) = says.iter().fold((0.0, 0.0), |(s, c), angle| (s + sinf(*angle), c + cosf(*angle)));
        let forward = atan2f(sin, cos);
        let residual = says.map(|angle| wrap_deg_180((angle - forward).to_degrees()));
        let worst = residual.iter().fold(0.0f32, |worst, off| worst.max(fabs(*off)));
        (forward, residual, worst)
    };
    let along = |angle: f32| [0, 1, 2].map(|axis| cosf(angle) * e1[axis] + sinf(angle) * e2[axis]);
    let (plain, mirror) = (fit(north, false), fit(north, true));
    let mirrored = mirror.2 < plain.2;
    let (angle, residual_deg, worst_deg) = if mirrored { mirror } else { plain };
    let forward = along(angle);
    // A mirrored fit that agrees is two directions the wrong way round. With east and west
    // changed over, or north and south, the plain way fits; the two differ only in which way
    // is ahead, and looking down tells: the head's "up" then leans back from ahead.
    let mut swap = None;
    if mirrored && worst_deg < MAP_BELIEVED_DEG {
        let east_west = fit([north[0], north[3], north[2], north[1]], false);
        let north_south = fit([north[2], north[1], north[0], north[3]], false);
        if east_west.2 < MAP_BELIEVED_DEG || north_south.2 < MAP_BELIEVED_DEG {
            let leans = checks[0].and_then(|down| unit(down.accel)).map(|up| dot(up, along(east_west.0)));
            swap = Some(match leans {
                Some(leans) if leans < -0.17 => Swap::EastWest,
                Some(leans) if leans > 0.17 => Swap::NorthSouth,
                _ => Swap::Either,
            });
        }
    }
    // The dip at every mark made.
    let (mut sum, mut least, mut most, mut count) = (0.0f32, f32::MAX, f32::MIN, 0.0f32);
    for pose in facing.iter().copied().chain(checks.into_iter().flatten()) {
        let (Some(own_up), strength) = (unit(pose.accel), norm(pose.field)) else {
            continue;
        };
        if !(strength > 1e-3) {
            continue;
        }
        let sine = -dot(pose.field, own_up) / strength;
        let dip = asinf(if sine > 1.0 { 1.0 } else if sine < -1.0 { -1.0 } else { sine }).to_degrees();
        sum += dip;
        least = least.min(dip);
        most = most.max(dip);
        count += 1.0;
    }
    let check_deg = checks.map(|pose| {
        pose.and_then(|pose| heading_deg_with(pose.accel, pose.field, forward, mirrored)).map(wrap_deg_180)
    });
    Some(Mapping {
        forward,
        mirrored,
        residual_deg,
        worst_deg,
        dip_deg: sum / count,
        dip_spread_deg: most - least,
        check_deg,
        swap,
    })
}

/// One mark: the means over two seconds, as read (the field with nothing taken away), and how
/// much each scattered in that time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    /// Microtesla, the chip's axes.
    pub field: [f32; 3],
    /// g, the motion sensor's axes.
    pub accel: [f32; 3],
    /// The scatter (standard deviation, the three axes together) of the field and of the
    /// accelerometer.
    pub field_sd: f32,
    pub accel_sd: f32,
    /// How many readings went into it.
    pub n: u16,
}

impl Mark {
    /// Whether the head was held still enough for the mark to count.
    pub fn still(&self) -> bool {
        self.field_sd <= STILL_FIELD_SD_UT && self.accel_sd <= STILL_ACCEL_SD_G
    }
}

/// Where a calibration that is kept came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Read from the saved settings at the start.
    Store = 1,
    /// Sent back by the phone, which keeps a copy.
    Phone = 2,
    /// Made by the set-up on these glasses since the start.
    SetUp = 3,
}

impl Source {
    pub const fn as_str(self) -> &'static str {
        match self {
            Source::Store => "from store",
            Source::Phone => "from phone",
            Source::SetUp => "from set-up",
        }
    }
}

/// What the compass keeps from one start to the next: the glasses' own magnetism and, once the
/// set-up has been done, the way the head faces. Nothing else is needed for a heading: "up"
/// comes from the accelerometer each time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Calibration {
    /// The fitted sphere's centre and radius, microtesla.
    pub centre: [f32; 3],
    pub radius: f32,
    /// The way the head faces in the sensors' axes (length 1).
    pub forward: Option<[f32; 3]>,
    pub source: Source,
}

impl Calibration {
    /// A calibration from numbers that came from outside (the store, the phone): `None` unless
    /// they can be one. The centre within 300 microtesla on each axis, the radius a strength
    /// the earth's field has, the forward axis of length 1 (it is made exactly 1).
    pub fn checked(centre: [f32; 3], radius: f32, forward: Option<[f32; 3]>, source: Source) -> Option<Self> {
        if !centre.iter().all(|part| part.is_finite() && fabs(*part) <= 300.0) || !(FIELD_MIN_UT..=FIELD_MAX_UT).contains(&radius) {
            return None;
        }
        let forward = match forward {
            Some(forward) => {
                let len = norm(forward);
                if !forward.iter().all(|part| part.is_finite()) || !(0.9..=1.1).contains(&len) {
                    return None;
                }
                Some(forward.map(|part| part / len))
            }
            None => None,
        };
        Some(Self { centre, radius, forward, source })
    }
}

/// The declination the phone may send: further than this from zero is not one on this earth
/// where people live. The trim from the walking check: no more than this either way.
pub const DECLINATION_MAX_DEG: f32 = 40.0;
pub const TRIM_MAX_DEG: f32 = 15.0;
/// The phone asking for the heading keeps the compass read for this long after each asking.
pub const LIVE_MS: u32 = 5_000;
/// A heading older than this is not given out.
pub const HEADING_FRESH_MS: u32 = 3_000;

/// A whole number after `"key":` in a small piece of JSON, with its sign. `None` if the key is
/// not there or no number follows it.
pub fn json_int(json: &[u8], key: &str) -> Option<i32> {
    let key = key.as_bytes();
    let mut at = 0;
    while at + key.len() + 3 <= json.len() {
        if json[at] == b'"' && json[at + 1..].starts_with(key) && json[at + 1 + key.len()..].starts_with(b"\":") {
            let mut rest = json[at + key.len() + 3..].iter().copied().skip_while(|byte| *byte == b' ').peekable();
            let negative = rest.peek() == Some(&b'-');
            if negative {
                rest.next();
            }
            let (mut value, mut digits) = (0i32, 0);
            for byte in rest {
                if !byte.is_ascii_digit() || digits == 8 {
                    break;
                }
                value = value * 10 + (byte - b'0') as i32;
                digits += 1;
            }
            return (digits > 0).then_some(if negative { -value } else { value });
        }
        at += 1;
    }
    None
}

/// What something asked over the link changed, for the firmware to save and to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Asked {
    /// A step of the set-up (the number), if one was asked and known.
    pub step: Option<u32>,
    /// A calibration was sent and taken; or sent and refused.
    pub restored: bool,
    pub refused: bool,
    /// The declination or the trim was changed.
    pub north: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    /// A mark is being measured for this pose (1 to 6).
    Measuring(u8),
    /// The glasses are being turned in the hand, since then.
    Tumbling(u32),
}

/// What one reading led to, for the firmware to say in the log.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fed {
    /// The offset in use, and the strength of the field with it taken away.
    pub offset: [f32; 3],
    pub strength: f32,
    /// 2 the fitted centre is used, 1 the middle of least and most, 0 neither is believed.
    pub cal: u8,
    /// The heading, smoothed, once the set-up has given a mapping that is believed: degrees to
    /// the right of north, with the trim from the walking check added. True north if the phone
    /// has sent the declination (`true_north`), magnetic north otherwise.
    pub heading: Option<f32>,
    pub true_north: bool,
    /// A hold that was just kept.
    pub new_hold: Option<Hold>,
    /// A mark that was just finished: its pose, what was measured, and whether it was kept.
    pub mark: Option<(u8, Mark, bool)>,
    /// The fit should be made again now (it is made outside, see [`Setup::samples`]).
    pub fit_due: bool,
}

/// Everything the compass remembers while it runs: the offset two ways, the holds, the marks
/// and the mapping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setup {
    iron: HardIron,
    samples: FieldSamples,
    fit: Option<SphereFit>,
    fit_ms: u32,
    fit_due: bool,
    holds: Holds,
    marks: [Option<Mark>; POSES],
    mapping: Option<Mapping>,
    phase: Phase,
    /// The mark being measured: when its first reading came, that reading (the sums are of
    /// differences from it, to keep them small), the sums, the sums of squares, the count.
    began_ms: Option<u32>,
    first: [f32; 6],
    sum: [f32; 6],
    squares: [f32; 6],
    n: u16,
    /// The last mark measured, kept or not: its pose, the mark, whether it was kept.
    last: Option<(u8, Mark, bool)>,
    /// When something was last asked or finished, if anything was.
    touched_ms: Option<u32>,
    smooth: HeadingSmoother,
    heading_ms: u32,
    /// The calibration that is kept: from the store, from the phone, or made by the set-up.
    /// While there is one its offset is the one used. The fit that goes on in the background
    /// never takes its place: only turning the glasses in the hand as a step of the set-up
    /// does, or the phone sending another.
    kept: Option<Calibration>,
    /// `kept` has changed and is to be saved.
    changed: bool,
    /// The next fit handed in is the one from turning the glasses in the hand.
    adopt_fit: bool,
    /// From the phone: how far magnetic north is from true north here (degrees, east is
    /// above zero), and the correction found by walking. `north_changed`: to be saved.
    declination: Option<f32>,
    trim: f32,
    north_changed: bool,
    /// When the phone last asked for the heading, and the last heading and when.
    live_ms: Option<u32>,
    heading: Option<(f32, u32)>,
}

impl Default for Setup {
    fn default() -> Self {
        Self::new()
    }
}

impl Setup {
    pub const fn new() -> Self {
        Self {
            iron: HardIron::new(),
            samples: FieldSamples::new(),
            fit: None,
            fit_ms: 0,
            fit_due: false,
            holds: Holds::new(),
            marks: [None; POSES],
            mapping: None,
            phase: Phase::Idle,
            began_ms: None,
            first: [0.0; 6],
            sum: [0.0; 6],
            squares: [0.0; 6],
            n: 0,
            last: None,
            touched_ms: None,
            smooth: HeadingSmoother::new(),
            heading_ms: 0,
            kept: None,
            changed: false,
            adopt_fit: false,
            declination: None,
            trim: 0.0,
            north_changed: false,
            live_ms: None,
            heading: None,
        }
    }

    /// Take up a calibration from the store or from the phone. One from the phone is to be
    /// saved ([`Self::take_changed`]). Marks made before it are forgotten: they belong to
    /// another offset.
    pub fn restore(&mut self, calibration: Calibration) {
        self.kept = Some(calibration);
        self.changed = calibration.source != Source::Store;
        self.marks = [None; POSES];
        self.remap();
    }

    /// The calibration that is kept, if there is one.
    pub fn calibration(&self) -> Option<Calibration> {
        self.kept
    }

    /// The kept calibration, once, after it has changed: to be saved and said.
    pub fn take_changed(&mut self) -> Option<Calibration> {
        core::mem::take(&mut self.changed).then_some(self.kept).flatten()
    }

    /// The declination (`None`: not known, headings are magnetic) and the trim, degrees.
    pub fn north(&self) -> (Option<f32>, f32) {
        (self.declination, self.trim)
    }

    /// Set them as they were saved, or as the phone sends them. Out of range: left as it is.
    /// `save`: note that they are to be saved ([`Self::take_north_changed`]).
    pub fn set_north(&mut self, declination: Option<f32>, trim: Option<f32>, save: bool) {
        let before = (self.declination, self.trim);
        if let Some(declination) = declination.filter(|deg| fabs(*deg) <= DECLINATION_MAX_DEG) {
            self.declination = Some(declination);
        }
        if let Some(trim) = trim.filter(|deg| fabs(*deg) <= TRIM_MAX_DEG) {
            self.trim = trim;
        }
        if save && before != (self.declination, self.trim) {
            self.north_changed = true;
        }
    }

    pub fn take_north_changed(&mut self) -> bool {
        core::mem::take(&mut self.north_changed)
    }

    /// The heading if one was worked out in the last three seconds, and whether it is from
    /// true north.
    pub fn heading_now(&self, now_ms: u32) -> Option<(f32, bool)> {
        let (deg, at_ms) = self.heading?;
        (now_ms.wrapping_sub(at_ms) <= HEADING_FRESH_MS).then_some((deg, self.declination.is_some()))
    }

    /// Something asked over the link, as the small piece of JSON it came in:
    /// `{"mark":N}` a step of the set-up; `{"live":1}` the phone wants the heading for the
    /// next five seconds; `{"decl":D}` and `{"trim":T}` the declination and the trim in tenths
    /// of a degree; `{"cx":..,"cy":..,"cz":..,"cr":..}` a calibration to take up (tenths of a
    /// microtesla), with `"fx","fy","fz"` (thousandths) when the way the head faces is known.
    /// Several may come together. Numbers out of range are refused and change nothing.
    pub fn link(&mut self, meta: &[u8], now_ms: u32) -> Asked {
        let mut asked = Asked::default();
        let tenths = |key: &str| json_int(meta, key).map(|value| value as f32 / 10.0);
        if let Some(code) = json_int(meta, "mark").filter(|code| *code > 0) {
            if self.ask(code as u32, now_ms) {
                asked.step = Some(code as u32);
            }
        }
        if json_int(meta, "live") == Some(1) {
            self.live_ms = Some(now_ms);
        }
        let (declination, trim) = (tenths("decl"), tenths("trim"));
        if declination.is_some() || trim.is_some() {
            let before = self.north();
            self.set_north(declination, trim, true);
            asked.north = before != self.north();
            asked.refused |= declination.is_some_and(|deg| fabs(deg) > DECLINATION_MAX_DEG) || trim.is_some_and(|deg| fabs(deg) > TRIM_MAX_DEG);
        }
        if let (Some(x), Some(y), Some(z), Some(radius)) = (tenths("cx"), tenths("cy"), tenths("cz"), tenths("cr")) {
            let milli = |key: &str| json_int(meta, key).map(|value| value as f32 / 1000.0);
            let forward = match (milli("fx"), milli("fy"), milli("fz")) {
                (Some(x), Some(y), Some(z)) => Some(Some([x, y, z])),
                (None, None, None) => Some(None),
                _ => None,
            };
            match forward.and_then(|forward| Calibration::checked([x, y, z], radius, forward, Source::Phone)) {
                Some(calibration) => {
                    self.restore(calibration);
                    asked.restored = true;
                }
                None => asked.refused = true,
            }
        }
        asked
    }

    pub fn fit(&self) -> Option<SphereFit> {
        self.fit
    }

    pub fn holds(&self) -> &Holds {
        &self.holds
    }

    pub fn marks(&self) -> &[Option<Mark>; POSES] {
        &self.marks
    }

    pub fn mapping(&self) -> Option<Mapping> {
        self.mapping
    }

    /// The readings kept for the fit: a copy, so that the fit can be made without holding
    /// anything up, and handed back with [`Self::set_fit`].
    pub fn samples(&self) -> FieldSamples {
        self.samples
    }

    /// The fit made from [`Self::samples`]. The one made when the turning in the hand ends is
    /// kept if it is believed (the way the head faces stays as it was); any other is only
    /// used while nothing is kept. The mapping is worked out again.
    pub fn set_fit(&mut self, fit: Option<SphereFit>) {
        self.fit = fit;
        if core::mem::take(&mut self.adopt_fit)
            && let Some(fit) = fit.filter(|fit| fit.believed())
        {
            let forward = self.kept.and_then(|kept| kept.forward);
            self.kept = Some(Calibration { centre: fit.centre, radius: fit.radius, forward, source: Source::SetUp });
            self.changed = true;
        }
        self.remap();
    }

    /// Whether the compass is to be read even while the display sleeps: a set-up is in
    /// progress (something was asked or finished in the last three minutes), or the phone
    /// asked for the heading in the last five seconds.
    pub fn active(&self, now_ms: u32) -> bool {
        self.touched_ms.is_some_and(|touched| now_ms.wrapping_sub(touched) < ACTIVE_MS)
            || self.live_ms.is_some_and(|asked| now_ms.wrapping_sub(asked) < LIVE_MS)
    }

    /// How long after the last reading the next one is wanted.
    pub fn every_ms(&self) -> u32 {
        match self.phase {
            Phase::Measuring(_) => MARK_EVERY_MS,
            Phase::Tumbling(_) => TUMBLE_EVERY_MS,
            Phase::Idle => USUAL_EVERY_MS,
        }
    }

    /// Something asked from the phone (the numbers at the top of this file). Gives back whether
    /// the number was one of them.
    pub fn ask(&mut self, code: u32, now_ms: u32) -> bool {
        match code {
            POSE_NORTH..=POSE_TILT => {
                self.phase = Phase::Measuring(code as u8);
                self.began_ms = None;
                self.n = 0;
                self.last = None;
            }
            ASK_TUMBLE_START => {
                // From nothing: what was learnt before is forgotten, the marks are not.
                self.iron = HardIron::new();
                self.samples = FieldSamples::new();
                self.fit = None;
                self.adopt_fit = false;
                self.remap();
                self.phase = Phase::Tumbling(now_ms);
            }
            ASK_TUMBLE_END => {
                if matches!(self.phase, Phase::Tumbling(_)) {
                    self.phase = Phase::Idle;
                    self.fit_due = true;
                    self.adopt_fit = true;
                }
            }
            ASK_CLEAR => {
                self.marks = [None; POSES];
                // The way the head faces is forgotten, in what is kept too; the offset stays.
                if let Some(kept) = self.kept.as_mut().filter(|kept| kept.forward.is_some()) {
                    kept.forward = None;
                    kept.source = Source::SetUp;
                    self.changed = true;
                }
                self.mapping = None;
                self.last = None;
                self.phase = Phase::Idle;
                self.smooth.reset();
                self.touched_ms = None;
                return true;
            }
            _ => return false,
        }
        self.touched_ms = Some(now_ms);
        true
    }

    /// The offset in use and whether it is a fitted one: the kept one if there is one, else
    /// the fit that goes on in the background once it is believed, else the middle of least
    /// and most.
    fn offset(&self) -> ([f32; 3], bool) {
        match (self.kept, self.fit) {
            (Some(kept), _) => (kept.centre, true),
            (None, Some(fit)) if fit.believed() => (fit.centre, true),
            _ => (self.iron.offset(), false),
        }
    }

    /// Work the mapping out again from the marks and the offset as they stand.
    fn remap(&mut self) {
        let (offset, _) = self.offset();
        let pose = |mark: Option<Mark>| {
            mark.map(|mark| PoseReading {
                accel: mark.accel,
                field: [mark.field[0] - offset[0], mark.field[1] - offset[1], mark.field[2] - offset[2]],
            })
        };
        let mapping = match (pose(self.marks[0]), pose(self.marks[1]), pose(self.marks[2]), pose(self.marks[3])) {
            (Some(north), Some(east), Some(south), Some(west)) => {
                map_from_marks(&[north, east, south, west], [pose(self.marks[4]), pose(self.marks[5])])
            }
            _ => self.kept.and_then(|kept| kept.forward).map(Mapping::restored),
        };
        // Once all four directions are marked, what is kept is what they give: the way the
        // head faces if they are believed, with the offset it was made on (the background
        // fit's, if nothing was kept yet), and no direction if they are not. So what is saved
        // is always what the heading is worked out from.
        if let Some(map) = mapping.filter(|_| self.marks[..4].iter().all(|mark| mark.is_some())) {
            if self.kept.is_none()
                && map.believed()
                && let Some(fit) = self.fit.filter(|fit| fit.believed())
            {
                self.kept = Some(Calibration { centre: fit.centre, radius: fit.radius, forward: None, source: Source::SetUp });
            }
            let forward = map.believed().then_some(map.forward);
            if let Some(kept) = self.kept.as_mut().filter(|kept| kept.forward != forward) {
                kept.forward = forward;
                kept.source = Source::SetUp;
                self.changed = true;
            }
        }
        // The smoothing starts again only when the way the head faces has changed.
        if mapping.map(|map| map.forward) != self.mapping.map(|map| map.forward) {
            self.smooth.reset();
        }
        self.mapping = mapping;
    }

    /// Take in one reading: the field as read (microtesla, the chip's axes) and what the
    /// accelerometer reads (g, the motion sensor's axes).
    pub fn feed(&mut self, now_ms: u32, field: [f32; 3], accel: [f32; 3]) -> Fed {
        self.iron.feed(field);
        // The reading's place in the set is chosen by its direction from the offset as it is
        // thought to be now: the last fit's centre, or the middle of least and most before one.
        let seen_from = self.fit.map_or(self.iron.offset(), |fit| fit.centre);
        self.samples.feed(field, seen_from);

        let mut fed_mark = None;
        let mut new_hold = None;
        match self.phase {
            Phase::Idle => new_hold = self.holds.feed(now_ms, field, accel),
            Phase::Tumbling(began_ms) => {
                if now_ms.wrapping_sub(began_ms) >= TUMBLE_MAX_MS {
                    self.phase = Phase::Idle;
                    self.fit_due = true;
                    self.adopt_fit = true;
                }
            }
            Phase::Measuring(pose) => {
                let reading = [field[0], field[1], field[2], accel[0], accel[1], accel[2]];
                let began_ms = *self.began_ms.get_or_insert_with(|| {
                    (self.first, self.sum, self.squares) = (reading, [0.0; 6], [0.0; 6]);
                    now_ms
                });
                for part in 0..6 {
                    let from_first = reading[part] - self.first[part];
                    self.sum[part] += from_first;
                    self.squares[part] += from_first * from_first;
                }
                self.n = self.n.saturating_add(1);
                let lasted = now_ms.wrapping_sub(began_ms);
                if (lasted >= MARK_MS && self.n >= MARK_MIN_READINGS) || lasted >= MARK_GIVE_UP_MS {
                    let n = self.n as f32;
                    let mean = [0, 1, 2, 3, 4, 5].map(|part| self.first[part] + self.sum[part] / n);
                    let spread = [0, 1, 2, 3, 4, 5].map(|part| {
                        let mean = self.sum[part] / n;
                        (self.squares[part] / n - mean * mean).max(0.0)
                    });
                    let mark = Mark {
                        field: [mean[0], mean[1], mean[2]],
                        accel: [mean[3], mean[4], mean[5]],
                        field_sd: sqrtf(spread[0] + spread[1] + spread[2]),
                        accel_sd: sqrtf(spread[3] + spread[4] + spread[5]),
                        n: self.n,
                    };
                    let kept = mark.still() && self.n >= MARK_MIN_READINGS;
                    if kept {
                        self.marks[pose as usize - 1] = Some(mark);
                        self.remap();
                    }
                    self.last = Some((pose, mark, kept));
                    fed_mark = self.last;
                    self.phase = Phase::Idle;
                    self.touched_ms = Some(now_ms);
                }
            }
        }

        let fit_due = self.fit_due || now_ms.wrapping_sub(self.fit_ms) >= USUAL_EVERY_MS;
        if fit_due {
            self.fit_due = false;
            self.fit_ms = now_ms;
        }

        let (offset, fitted) = self.offset();
        let corrected = [field[0] - offset[0], field[1] - offset[1], field[2] - offset[2]];
        let strength = norm(corrected);
        let cal = if !(FIELD_MIN_UT..=FIELD_MAX_UT).contains(&strength) {
            0
        } else if fitted {
            2
        } else {
            self.iron.valid_for(field) as u8
        };
        // A heading only from a mapping that is believed, on an offset that is. The smoothing
        // starts again after a gap, so that an old heading is not mixed into a new one.
        let heading = self
            .mapping
            .filter(|mapping| mapping.believed() && cal != 0)
            .and_then(|mapping| mapping.heading_deg(accel, corrected));
        let heading = match heading {
            Some(deg) => {
                let dt_ms = now_ms.wrapping_sub(self.heading_ms);
                self.heading_ms = now_ms;
                if dt_ms > 3 * USUAL_EVERY_MS {
                    self.smooth.reset();
                }
                Some(self.smooth.feed(deg, dt_ms as f32 * 1e-3))
            }
            None => {
                self.smooth.reset();
                None
            }
        };
        // From magnetic north to true north, and the correction found by walking.
        let heading = heading.map(|deg| crate::heading::wrap_deg_360(deg + self.declination.unwrap_or(0.0) + self.trim));
        self.heading = heading.map(|deg| (deg, now_ms));
        Fed { offset, strength, cal, heading, true_north: self.declination.is_some(), new_hold, mark: fed_mark, fit_due }
    }

    /// The answer to the phone, in two parts, all whole numbers.
    ///
    /// `json`: `{"ok":1,"st":S,"pose":P,"res":R,"have":H,"t":T,"hd":D,"tn":N,"dc":C,"tr":M}`.
    /// `hd`: the heading in whole degrees, -1 when there is none (not set up, or no reading in
    /// the last three seconds); `tn`: 1 if it is from true north; `dc`: the declination in
    /// tenths of a degree (9999: not known); `tr`: the trim in tenths. `st`: 0 nothing going on,
    /// 1 a mark is being measured, 2 the glasses are being turned in the hand. `pose`: the
    /// mark being measured, or the last one measured (0: none). `res`: for that last one,
    /// 1 kept, 2 not held still and not kept (0: none yet). `have`: which marks are kept,
    /// bit 0 for north up to bit 5 for the lean. `t`: seconds of turning so far.
    ///
    /// `data`, a second piece of JSON: `"raw"`, `"acc"`, `"sd"` and `"n"` for the last mark
    /// measured (tenths of a microtesla; thousandths of g; scatter of the field in tenths and
    /// of the accelerometer in thousandths; readings); `"fit"`: centre x, y, z, radius and RMS
    /// in tenths, readings used, believed (0 or 1), readings kept; `"mount"`: the factory's
    /// mount angles in hundredths of a degree; `"map"`, once north, east, south and west are
    /// kept: believed (0 or 1), the worst mark's error, the dip and its spread in tenths of a
    /// degree, the way the head faces in thousandths (x, y, z), mirrored (0 or 1), the four
    /// marks' errors and the two checks' in tenths of a degree (9999: not made); `"swap"`, only
    /// when two directions look swapped: 1 east and west, 2 north and south, 3 one or the other;
    /// `"cal"`, when a calibration is kept: its centre and radius in tenths, the way the head
    /// faces in thousandths (three zeros: not known), and where it came from (1 the store,
    /// 2 the phone, 3 the set-up).
    pub fn answer(&self, now_ms: u32, mount_deg: [f32; 3], json: &mut String<192>, data: &mut String<400>) {
        let scaled = |value: f32, by: f32| roundf(value * by) as i32;
        let (state, turning_s) = match self.phase {
            Phase::Idle => (0, 0),
            Phase::Measuring(_) => (1, 0),
            Phase::Tumbling(began_ms) => (2, now_ms.wrapping_sub(began_ms) / 1000),
        };
        let pose = match (self.phase, self.last) {
            (Phase::Measuring(pose), _) => pose,
            (_, Some((pose, _, _))) => pose,
            _ => 0,
        };
        let result = match (self.phase, self.last) {
            (Phase::Measuring(_), _) | (_, None) => 0,
            (_, Some((_, _, true))) => 1,
            (_, Some((_, _, false))) => 2,
        };
        let have = (0..POSES).fold(0u32, |have, at| have | (self.marks[at].is_some() as u32) << at);
        json.clear();
        let _ = write!(
            json,
            "{{\"ok\":1,\"st\":{},\"pose\":{},\"res\":{},\"have\":{},\"t\":{},\"hd\":{},\"tn\":{},\"dc\":{},\"tr\":{}}}",
            state,
            pose,
            result,
            have,
            turning_s,
            self.heading_now(now_ms).map_or(-1, |(deg, _)| (roundf(deg) as i32).rem_euclid(360)),
            self.declination.is_some() as u8,
            self.declination.map_or(9999, |deg| scaled(deg, 10.0)),
            scaled(self.trim, 10.0)
        );
        data.clear();
        let _ = write!(
            data,
            "{{\"mount\":[{},{},{}]",
            scaled(mount_deg[0], 100.0),
            scaled(mount_deg[1], 100.0),
            scaled(mount_deg[2], 100.0)
        );
        if let (Some((_, mark, _)), false) = (self.last, matches!(self.phase, Phase::Measuring(_))) {
            let _ = write!(
                data,
                ",\"raw\":[{},{},{}],\"acc\":[{},{},{}],\"sd\":[{},{}],\"n\":{}",
                scaled(mark.field[0], 10.0),
                scaled(mark.field[1], 10.0),
                scaled(mark.field[2], 10.0),
                scaled(mark.accel[0], 1000.0),
                scaled(mark.accel[1], 1000.0),
                scaled(mark.accel[2], 1000.0),
                scaled(mark.field_sd, 10.0),
                scaled(mark.accel_sd, 1000.0),
                mark.n
            );
        }
        if let Some(fit) = self.fit {
            let _ = write!(
                data,
                ",\"fit\":[{},{},{},{},{},{},{},{}]",
                scaled(fit.centre[0], 10.0),
                scaled(fit.centre[1], 10.0),
                scaled(fit.centre[2], 10.0),
                scaled(fit.radius, 10.0),
                scaled(fit.rms, 10.0),
                fit.n,
                fit.believed() as u8,
                self.samples.len()
            );
        }
        if let Some(map) = self.mapping {
            let check = |off: Option<f32>| off.map_or(9999, |off| scaled(off, 10.0));
            let _ = write!(
                data,
                ",\"map\":[{},{},{},{},{},{},{},{},{},{},{},{},{},{}]",
                map.believed() as u8,
                scaled(map.worst_deg, 10.0),
                scaled(map.dip_deg, 10.0),
                scaled(map.dip_spread_deg, 10.0),
                scaled(map.forward[0], 1000.0),
                scaled(map.forward[1], 1000.0),
                scaled(map.forward[2], 1000.0),
                map.mirrored as u8,
                scaled(map.residual_deg[0], 10.0),
                scaled(map.residual_deg[1], 10.0),
                scaled(map.residual_deg[2], 10.0),
                scaled(map.residual_deg[3], 10.0),
                check(map.check_deg[0]),
                check(map.check_deg[1])
            );
        }
        if let Some(kept) = self.kept {
            let forward = kept.forward.unwrap_or([0.0; 3]);
            let _ = write!(
                data,
                ",\"cal\":[{},{},{},{},{},{},{},{}]",
                scaled(kept.centre[0], 10.0),
                scaled(kept.centre[1], 10.0),
                scaled(kept.centre[2], 10.0),
                scaled(kept.radius, 10.0),
                scaled(forward[0], 1000.0),
                scaled(forward[1], 1000.0),
                scaled(forward[2], 1000.0),
                kept.source as u8
            );
        }
        if let Some(swap) = self.mapping.and_then(|map| map.swap) {
            let _ = write!(data, ",\"swap\":{}", swap.code());
        }
        let _ = data.push('}');
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::string::ToString;

    use super::*;

    /// Numbers from -1 to 1 that look random and are the same every run.
    struct Noise(u32);

    impl Noise {
        fn next(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 8) as f32 / (1u32 << 23) as f32 - 1.0
        }
    }

    /// `v` turned about the unit vector `axis` by `deg` (right-handed).
    fn turned(v: [f32; 3], axis: [f32; 3], deg: f32) -> [f32; 3] {
        let (s, c) = (sinf(deg.to_radians()), cosf(deg.to_radians()));
        let (k, d) = (cross(axis, v), dot(axis, v));
        [0, 1, 2].map(|i| v[i] * c + k[i] * s + axis[i] * d * (1.0 - c))
    }

    /// A field like the one in the middle of the United States: 51.8 microtesla, 66 degrees
    /// below the horizon.
    const STRENGTH_UT: f32 = 51.8;
    const DIP_DEG: f32 = 66.0;
    /// The glasses' own magnetism, as the fit found it on the real ones.
    const OFFSET: [f32; 3] = [-4.4, -21.3, 1.9];

    /// A sensor fixed in a head: the head's ahead, left and up as the sensor sees them (three
    /// unit vectors at right angles, in the sensor's axes).
    #[derive(Clone, Copy)]
    struct Mount {
        ahead: [f32; 3],
        left: [f32; 3],
        up: [f32; 3],
    }

    impl Mount {
        /// The sensor's axes are the head's turned by the three angles in turn, like the
        /// factory's mount angles on the real glasses: nothing lines up with anything.
        fn turned_by(x_deg: f32, y_deg: f32, z_deg: f32) -> Self {
            let turn = |v: [f32; 3]| {
                let v = turned(v, [1.0, 0.0, 0.0], x_deg);
                let v = turned(v, [0.0, 1.0, 0.0], y_deg);
                turned(v, [0.0, 0.0, 1.0], z_deg)
            };
            Self { ahead: turn([1.0, 0.0, 0.0]), left: turn([0.0, 1.0, 0.0]), up: turn([0.0, 0.0, 1.0]) }
        }

        /// As worn on the real glasses the accelerometer reads about (0.9, 0.4, 0.05): "up" is
        /// that way, and ahead is some way at right angles to it.
        fn as_worn(ahead_about_up_deg: f32) -> Self {
            let up = unit([0.9, 0.4, 0.05]).unwrap();
            let ahead = turned(unit(cross(up, [0.0, 0.0, 1.0])).unwrap(), up, ahead_about_up_deg);
            Self { ahead, left: cross(up, ahead), up }
        }

        /// A vector given in the head's ahead, left, up, as the sensor reads it.
        fn seen(&self, head: [f32; 3]) -> [f32; 3] {
            [0, 1, 2].map(|i| head[0] * self.ahead[i] + head[1] * self.left[i] + head[2] * self.up[i])
        }

        /// What the sensors read with the head facing `heading` degrees to the right of north,
        /// nodding up by `pitch` and leaning right by `roll`: (accelerometer in g, field as
        /// read in microtesla, the glasses' own magnetism included).
        fn reads(&self, heading: f32, pitch: f32, roll: f32) -> ([f32; 3], [f32; 3]) {
            // The ground's axes: north, west, up.
            let (h, dip) = (heading.to_radians(), DIP_DEG.to_radians());
            let field = [STRENGTH_UT * cosf(dip), 0.0, -STRENGTH_UT * sinf(dip)];
            let mut ahead = [cosf(h), -sinf(h), 0.0];
            let mut left = [sinf(h), cosf(h), 0.0];
            let mut top = [0.0, 0.0, 1.0];
            ahead = turned(ahead, left, -pitch);
            top = turned(top, left, -pitch);
            left = turned(left, ahead, roll);
            top = turned(top, ahead, roll);
            let in_head = |v: [f32; 3]| [dot(v, ahead), dot(v, left), dot(v, top)];
            let read = self.seen(in_head(field));
            (self.seen(in_head([0.0, 0.0, 1.0])), [read[0] + OFFSET[0], read[1] + OFFSET[1], read[2] + OFFSET[2]])
        }

        /// The same as a pose for the mapping: the offset taken away again.
        fn pose(&self, heading: f32, pitch: f32, roll: f32) -> PoseReading {
            let (accel, field) = self.reads(heading, pitch, roll);
            PoseReading { accel, field: [field[0] - OFFSET[0], field[1] - OFFSET[1], field[2] - OFFSET[2]] }
        }
    }

    fn angle_between_deg(a: [f32; 3], b: [f32; 3]) -> f32 {
        libm::acosf((dot(a, b) / (norm(a) * norm(b))).clamp(-1.0, 1.0)).to_degrees()
    }

    fn near(a: f32, b: f32, within: f32) -> bool {
        fabs(wrap_deg_180(a - b)) <= within
    }

    const MOUNTS: [(f32, f32, f32); 4] =
        [(98.02, -64.67, -62.46), (0.0, 0.0, 0.0), (10.0, 200.0, -75.0), (-130.0, 35.0, 160.0)];

    #[test]
    fn the_way_the_head_faces_is_found_whatever_way_the_sensor_is_mounted() {
        for (x, y, z) in MOUNTS {
            let mount = Mount::turned_by(x, y, z);
            let facing = [0.0, 90.0, 180.0, 270.0].map(|heading| mount.pose(heading, 0.0, 0.0));
            let checks = [Some(mount.pose(0.0, -30.0, 0.0)), Some(mount.pose(0.0, 0.0, 20.0))];
            let map = map_from_marks(&facing, checks).unwrap();
            assert!(angle_between_deg(map.forward, mount.ahead) < 0.1, "mount {x},{y},{z}: {map:?}");
            assert!(!map.mirrored);
            assert!(map.worst_deg < 0.1 && map.believed(), "{map:?}");
            assert!(fabs(map.dip_deg - DIP_DEG) < 0.1 && map.dip_spread_deg < 0.1, "{map:?}");
            assert!(fabs(map.check_deg[0].unwrap()) < 0.1 && fabs(map.check_deg[1].unwrap()) < 0.1, "{map:?}");
            // And with it any pose reads its heading, tilted or not.
            for (heading, pitch, roll) in [(37.0, 0.0, 0.0), (200.0, -25.0, 10.0), (359.0, 15.0, -20.0)] {
                let pose = mount.pose(heading, pitch, roll);
                let read = map.heading_deg(pose.accel, pose.field).unwrap();
                assert!(near(read, heading, 0.1), "mount {x},{y},{z} facing {heading}: {read}");
            }
        }
    }

    #[test]
    fn noise_and_a_wearer_who_faces_a_few_degrees_off_still_give_the_mount() {
        let mut noise = Noise(5);
        for (x, y, z) in MOUNTS {
            let mount = Mount::turned_by(x, y, z);
            // Each direction faced up to 4 degrees off, the head up to 3 degrees from level,
            // half a microtesla and a hundredth of a g of noise.
            let mut pose = |heading: f32, pitch: f32, roll: f32| {
                let mut pose = mount.pose(
                    heading + 4.0 * noise.next(),
                    pitch + 3.0 * noise.next(),
                    roll + 3.0 * noise.next(),
                );
                pose.field = pose.field.map(|part| part + 0.5 * noise.next());
                pose.accel = pose.accel.map(|part| part + 0.01 * noise.next());
                pose
            };
            let facing = [0.0, 90.0, 180.0, 270.0].map(|heading| pose(heading, 0.0, 0.0));
            let checks = [Some(pose(0.0, -30.0, 0.0)), Some(pose(0.0, 0.0, 20.0))];
            let map = map_from_marks(&facing, checks).unwrap();
            assert!(angle_between_deg(map.forward, mount.ahead) < 5.0, "mount {x},{y},{z}: {map:?}");
            assert!(!map.mirrored && map.believed(), "{map:?}");
            assert!(map.worst_deg < 8.0, "{map:?}");
            assert!(fabs(map.dip_deg - DIP_DEG) < 3.0 && map.dip_spread_deg < 8.0, "{map:?}");
            assert!(fabs(map.check_deg[0].unwrap()) < 9.0 && fabs(map.check_deg[1].unwrap()) < 9.0, "{map:?}");
        }
    }

    #[test]
    fn the_real_glasses_as_worn_are_a_case_like_any_other() {
        // Gravity as the real ones read it on the head: about (0.9, 0.4, 0.05).
        for about in [0.0, 70.0, 155.0, 290.0] {
            let mount = Mount::as_worn(about);
            let (accel, _) = mount.reads(0.0, 0.0, 0.0);
            assert!(angle_between_deg(accel, [0.9, 0.4, 0.05]) < 0.01);
            let facing = [0.0, 90.0, 180.0, 270.0].map(|heading| mount.pose(heading, 0.0, 0.0));
            let map = map_from_marks(&facing, [None, None]).unwrap();
            assert!(angle_between_deg(map.forward, mount.ahead) < 0.1, "{about}: {map:?}");
            // Ahead is level: at right angles to what the accelerometer reads.
            assert!(fabs(dot(map.forward, unit(accel).unwrap())) < 1e-3);
            assert!(map.believed() && map.check_deg == [None, None]);
            let pose = mount.pose(123.0, -20.0, 15.0);
            assert!(near(map.heading_deg(pose.accel, pose.field).unwrap(), 123.0, 0.1));
        }
    }

    #[test]
    fn an_accelerometer_that_points_at_the_ground_is_told_and_allowed_for() {
        let mount = Mount::turned_by(98.02, -64.67, -62.46);
        let flipped = |heading: f32, pitch: f32, roll: f32| {
            let pose = mount.pose(heading, pitch, roll);
            PoseReading { accel: pose.accel.map(|part| -part), field: pose.field }
        };
        let facing = [0.0, 90.0, 180.0, 270.0].map(|heading| flipped(heading, 0.0, 0.0));
        let map = map_from_marks(&facing, [Some(flipped(0.0, -30.0, 0.0)), None]).unwrap();
        // It is told (mirrored, the field seeming to point up) but never believed: no chip
        // is mounted so, and the same marks come from two directions faced the wrong way round.
        assert!(map.mirrored && !map.believed() && map.swap.is_some() && map.worst_deg < 0.1, "{map:?}");
        // The field seems to point up.
        assert!(fabs(map.dip_deg + DIP_DEG) < 0.1, "{map:?}");
        assert!(fabs(map.check_deg[0].unwrap()) < 0.1);
        let pose = flipped(250.0, 10.0, -15.0);
        assert!(near(map.heading_deg(pose.accel, pose.field).unwrap(), 250.0, 0.1));
    }

    #[test]
    fn directions_that_do_not_agree_are_not_believed() {
        let mount = Mount::turned_by(98.02, -64.67, -62.46);
        // East and west the wrong way round: no single turn fits, either way round.
        let facing = [0.0, 270.0, 180.0, 90.0].map(|heading| mount.pose(heading, 0.0, 0.0));
        let swapped = map_from_marks(&facing, [None, None]).unwrap();
        assert!(swapped.mirrored && !swapped.believed(), "{swapped:?}");
        // The wearer did not turn at all: north four times.
        let facing = [0.0, 0.0, 0.0, 0.0].map(|heading| mount.pose(heading, 0.0, 0.0));
        let stood = map_from_marks(&facing, [None, None]).unwrap();
        assert!(!stood.believed() && stood.worst_deg > 80.0, "{stood:?}");
        // Something magnetic near at the south mark: the field there turned by 40 degrees.
        let mut facing = [0.0, 90.0, 180.0, 270.0].map(|heading| mount.pose(heading, 0.0, 0.0));
        facing[2] = mount.pose(220.0, 0.0, 0.0);
        let bent = map_from_marks(&facing, [None, None]).unwrap();
        assert!(!bent.believed() && bent.worst_deg > 20.0, "{bent:?}");
        // No accelerometer: nothing to go by.
        let mut facing = [0.0, 90.0, 180.0, 270.0].map(|heading| mount.pose(heading, 0.0, 0.0));
        facing[1].accel = [0.0; 3];
        assert_eq!(map_from_marks(&facing, [None, None]), None);
    }

    #[test]
    fn two_directions_the_wrong_way_round_are_named_and_not_believed() {
        let mut noise = Noise(21);
        for (x, y, z) in MOUNTS {
            let mount = Mount::turned_by(x, y, z);
            let mut pose = |heading: f32, pitch: f32| {
                let mut pose = mount.pose(heading + 3.0 * noise.next(), pitch + 2.0 * noise.next(), 2.0 * noise.next());
                pose.field = pose.field.map(|part| part + 0.5 * noise.next());
                pose.accel = pose.accel.map(|part| part + 0.01 * noise.next());
                pose
            };
            // East and west the wrong way round; then north and south.
            for (faced, named) in [([0.0, 270.0, 180.0, 90.0], Swap::EastWest), ([180.0, 90.0, 0.0, 270.0], Swap::NorthSouth)] {
                let facing = faced.map(|heading| pose(heading, 0.0));
                // The four alone: a pair is swapped, but which cannot be told.
                let map = map_from_marks(&facing, [None, None]).unwrap();
                assert!(map.mirrored && !map.believed(), "mount {x},{y},{z} {named:?}: {map:?}");
                assert_eq!(map.swap, Some(Swap::Either), "mount {x},{y},{z} {named:?}: {map:?}");
                // With the look down (made facing what the wearer took for north) it can.
                let map = map_from_marks(&facing, [Some(pose(faced[0], -30.0)), None]).unwrap();
                assert!(!map.believed());
                assert_eq!(map.swap, Some(named), "mount {x},{y},{z}: {map:?}");
            }
            // Faced properly there is no swap, with the look down or without.
            let facing = [0.0, 90.0, 180.0, 270.0].map(|heading| pose(heading, 0.0));
            let map = map_from_marks(&facing, [Some(pose(0.0, -30.0)), None]).unwrap();
            assert!(map.believed() && map.swap.is_none(), "{map:?}");
        }
        assert_eq!((Swap::EastWest.as_str(), Swap::NorthSouth.as_str(), Swap::Either.as_str()), ("EW", "NS", "EW or NS"));
    }

    #[test]
    fn a_swap_gives_no_heading_and_is_put_right_by_marking_the_two_again() {
        let mut bench = Bench::new(Mount::turned_by(98.02, -64.67, -62.46));
        bench.tumble(30);
        for (code, heading) in [(POSE_NORTH, 0.0), (POSE_EAST, 270.0), (POSE_SOUTH, 180.0), (POSE_WEST, 90.0)] {
            bench.mark(code, heading, 0.0, 0.0);
        }
        let map = bench.setup.mapping().unwrap();
        assert!(!map.believed() && map.swap == Some(Swap::Either), "{map:?}");
        bench.read(40.0, 0.0, 0.0);
        assert_eq!(bench.fed.unwrap().heading, None);
        assert!(bench.answer().1.ends_with(",\"swap\":3}"), "{}", bench.answer().1);
        bench.mark(POSE_DOWN, 0.0, -30.0, 0.0);
        assert_eq!(bench.setup.mapping().unwrap().swap, Some(Swap::EastWest));
        assert!(bench.answer().1.ends_with(",\"swap\":1}"), "{}", bench.answer().1);
        // East and west again, the right way round.
        bench.mark(POSE_EAST, 90.0, 0.0, 0.0);
        bench.mark(POSE_WEST, 270.0, 0.0, 0.0);
        let map = bench.setup.mapping().unwrap();
        assert!(map.believed() && map.swap.is_none(), "{map:?}");
        assert!(!bench.answer().1.contains("swap"));
        // The smoothing takes a few seconds to come round from where the last mark was made.
        for _ in 0..10 {
            bench.read(40.0, 0.0, 0.0);
        }
        assert!(near(bench.fed.unwrap().heading.unwrap(), 40.0, 4.0));
    }

    #[test]
    fn what_was_saved_is_used_until_it_is_measured_again() {
        let mount = Mount::turned_by(98.02, -64.67, -62.46);
        let mut bench = Bench::new(mount);
        bench.setup.restore(Calibration::checked(OFFSET, STRENGTH_UT, Some(mount.ahead), Source::Store).unwrap());
        // At once, with no turning in the hand and no marks: a heading.
        for _ in 0..4 {
            bench.read(200.0, -10.0, 5.0);
        }
        let fed = bench.fed.unwrap();
        assert_eq!(fed.cal, 2);
        assert!(near(fed.heading.unwrap(), 200.0, 2.0), "{fed:?}");
        // A new turning in the hand keeps both until its own fit is believed, and after.
        bench.tumble(30);
        assert!(bench.setup.fit().unwrap().believed());
        bench.read(200.0, 0.0, 0.0);
        bench.read(200.0, 0.0, 0.0);
        assert!(near(bench.fed.unwrap().heading.unwrap(), 200.0, 3.0));
        // Forgetting the directions forgets the saved ones too; the offset stays.
        bench.setup.ask(ASK_CLEAR, bench.now_ms);
        bench.read(200.0, 0.0, 0.0);
        let fed = bench.fed.unwrap();
        assert_eq!((fed.heading, fed.cal), (None, 2));
        // Only an offset saved: no heading, but the field is corrected from the first reading.
        let mut bench = Bench::new(mount);
        bench.setup.restore(Calibration::checked(OFFSET, STRENGTH_UT, None, Source::Store).unwrap());
        bench.read(10.0, 0.0, 0.0);
        let fed = bench.fed.unwrap();
        assert_eq!((fed.heading, fed.cal), (None, 2));
        assert!(fabs(fed.strength - STRENGTH_UT) < 1.5, "{fed:?}");
    }

    #[test]
    fn the_fit_in_the_background_never_takes_the_place_of_a_kept_one() {
        let mount = Mount::turned_by(98.02, -64.67, -62.46);
        // Kept: an offset three microtesla from the true one, as an older fit might be.
        let kept = [OFFSET[0] + 3.0, OFFSET[1] - 2.0, OFFSET[2] + 1.0];
        let mut bench = Bench::new(mount);
        bench.setup.restore(Calibration::checked(kept, 50.0, Some(mount.ahead), Source::Store).unwrap());
        assert_eq!(bench.setup.take_changed(), None);
        // A day of the head going every way, with no step of the set-up asked: the fit in the
        // background becomes one that is believed, and it is not the kept one.
        for step in 0..400 {
            let step = step as f32;
            bench.read(step * 37.0, 80.0 * sinf(step * 0.21), 170.0 * sinf(step * 0.13));
        }
        let live = bench.setup.fit().unwrap();
        assert!(live.believed() && norm([live.centre[0] - kept[0], live.centre[1] - kept[1], live.centre[2] - kept[2]]) > 2.0, "{live:?}");
        assert_eq!(bench.fed.unwrap().offset, kept);
        assert_eq!(bench.setup.calibration().unwrap().centre, kept);
        assert_eq!(bench.setup.take_changed(), None);
        // Turned in the hand as a step of the set-up, the new fit is kept, to be saved, and
        // the way the head faces stays.
        bench.tumble(30);
        let now = bench.setup.take_changed().unwrap();
        assert_eq!((now.source, now.forward), (Source::SetUp, Some(mount.ahead)));
        assert!(norm([now.centre[0] - OFFSET[0], now.centre[1] - OFFSET[1], now.centre[2] - OFFSET[2]]) < 1.0, "{now:?}");
        bench.read(0.0, 0.0, 0.0);
        assert_eq!(bench.fed.unwrap().offset, now.centre);
        assert_eq!(bench.setup.take_changed(), None);
        // A turning that covers too little is not believed and changes nothing.
        bench.setup.ask(ASK_TUMBLE_START, bench.now_ms);
        for _ in 0..20 {
            bench.read(10.0, 0.0, 0.0);
        }
        bench.setup.ask(ASK_TUMBLE_END, bench.now_ms);
        bench.read(10.0, 0.0, 0.0);
        assert_eq!(bench.setup.take_changed(), None);
        assert_eq!(bench.setup.calibration(), Some(now));
    }

    #[test]
    fn the_set_up_is_kept_to_be_saved_at_the_last_direction_and_forgotten_when_cleared() {
        let mut bench = Bench::new(Mount::turned_by(98.02, -64.67, -62.46));
        bench.tumble(30);
        // The turning alone is worth keeping: the offset, no direction yet.
        let fit = bench.setup.take_changed().unwrap();
        assert_eq!((fit.source, fit.forward), (Source::SetUp, None));
        for (code, heading) in [(POSE_NORTH, 0.0), (POSE_EAST, 90.0), (POSE_SOUTH, 180.0)] {
            bench.mark(code, heading, 0.0, 0.0);
            assert_eq!(bench.setup.take_changed(), None);
        }
        bench.mark(POSE_WEST, 270.0, 0.0, 0.0);
        let whole = bench.setup.take_changed().unwrap();
        assert_eq!(whole.centre, fit.centre);
        assert!(angle_between_deg(whole.forward.unwrap(), bench.mount.ahead) < 2.0, "{whole:?}");
        // The two checks change nothing that is kept; nor do the seconds that follow.
        bench.mark(POSE_DOWN, 0.0, -30.0, 0.0);
        for _ in 0..5 {
            bench.read(20.0, 0.0, 0.0);
        }
        assert_eq!(bench.setup.take_changed(), None);
        let (_, data) = bench.answer();
        assert!(data.contains(",\"cal\":[") && data.ends_with(",3]}"), "{data}");
        // Cleared: the direction goes from what is kept as well, the offset stays.
        bench.setup.ask(ASK_CLEAR, bench.now_ms);
        let cleared = bench.setup.take_changed().unwrap();
        assert_eq!((cleared.centre, cleared.forward), (fit.centre, None));
    }

    #[test]
    fn directions_marked_again_that_do_not_agree_take_the_kept_direction_away_too() {
        let mount = Mount::turned_by(98.02, -64.67, -62.46);
        let mut bench = Bench::new(mount);
        bench.setup.restore(Calibration::checked(OFFSET, STRENGTH_UT, Some(mount.ahead), Source::Store).unwrap());
        // Three directions marked again: the kept direction is still the one in use.
        for (code, heading) in [(POSE_NORTH, 0.0), (POSE_EAST, 270.0), (POSE_SOUTH, 180.0)] {
            bench.mark(code, heading, 0.0, 0.0);
        }
        assert_eq!(bench.setup.take_changed(), None);
        assert!(bench.setup.mapping().unwrap().believed());
        // The fourth, with east and west faced the wrong way round: not believed, no heading,
        // and what is kept (and saved) no longer says which way the head faces.
        bench.mark(POSE_WEST, 90.0, 0.0, 0.0);
        assert!(!bench.setup.mapping().unwrap().believed());
        let kept = bench.setup.take_changed().unwrap();
        assert_eq!((kept.forward, kept.centre, kept.source), (None, OFFSET, Source::SetUp));
        bench.read(0.0, 0.0, 0.0);
        assert_eq!(bench.fed.unwrap().heading, None);
        // Put right: kept again.
        bench.mark(POSE_EAST, 90.0, 0.0, 0.0);
        bench.mark(POSE_WEST, 270.0, 0.0, 0.0);
        let kept = bench.setup.take_changed().unwrap();
        assert!(angle_between_deg(kept.forward.unwrap(), mount.ahead) < 2.0, "{kept:?}");
    }

    #[test]
    fn a_calibration_from_the_phone_is_checked_taken_up_and_gives_a_heading_at_once() {
        let mount = Mount::turned_by(98.02, -64.67, -62.46);
        let mut bench = Bench::new(mount);
        let sent = std::format!(
            "{{\"cx\":{},\"cy\":{},\"cz\":{},\"cr\":518,\"fx\":{},\"fy\":{},\"fz\":{}}}",
            roundf(OFFSET[0] * 10.0) as i32,
            roundf(OFFSET[1] * 10.0) as i32,
            roundf(OFFSET[2] * 10.0) as i32,
            roundf(mount.ahead[0] * 1000.0) as i32,
            roundf(mount.ahead[1] * 1000.0) as i32,
            roundf(mount.ahead[2] * 1000.0) as i32
        );
        let asked = bench.setup.link(sent.as_bytes(), bench.now_ms);
        assert_eq!(asked, Asked { restored: true, ..Asked::default() });
        let kept = bench.setup.take_changed().unwrap();
        assert_eq!(kept.source, Source::Phone);
        assert!(fabs(norm(kept.forward.unwrap()) - 1.0) < 1e-5 && angle_between_deg(kept.forward.unwrap(), mount.ahead) < 0.1);
        for _ in 0..4 {
            bench.read(310.0, 5.0, -5.0);
        }
        assert!(near(bench.fed.unwrap().heading.unwrap(), 310.0, 2.0));
        // The owner's own numbers, as the glasses' log gave them, are a calibration.
        let mut setup = Setup::new();
        let asked = setup.link(b"{\"cx\":-55,\"cy\":-225,\"cz\":-5,\"cr\":508,\"fx\":-360,\"fy\":828,\"fz\":-429}", 0);
        assert!(asked.restored && !asked.refused);
        let kept = setup.calibration().unwrap();
        assert_eq!((kept.centre, kept.radius), ([-5.5, -22.5, -0.5], 50.8));
        // Only an offset: taken, with no direction.
        let mut setup = Setup::new();
        assert!(setup.link(b"{\"cx\":-55,\"cy\":-225,\"cz\":-5,\"cr\":508}", 0).restored);
        assert_eq!(setup.calibration().unwrap().forward, None);
        // Numbers that cannot be a calibration are refused and change nothing.
        for bad in [
            &b"{\"cx\":-55,\"cy\":-225,\"cz\":-5,\"cr\":908}"[..],
            b"{\"cx\":-5500,\"cy\":-225,\"cz\":-5,\"cr\":508}",
            b"{\"cx\":-55,\"cy\":-225,\"cz\":-5,\"cr\":508,\"fx\":0,\"fy\":0,\"fz\":0}",
            b"{\"cx\":-55,\"cy\":-225,\"cz\":-5,\"cr\":508,\"fx\":-360,\"fy\":828,\"fz\":-2429}",
            b"{\"cx\":-55,\"cy\":-225,\"cz\":-5,\"cr\":508,\"fx\":-360}",
        ] {
            let mut setup = Setup::new();
            let asked = setup.link(bad, 0);
            assert!(asked.refused && !asked.restored, "{}", core::str::from_utf8(bad).unwrap());
            assert_eq!(setup.calibration(), None);
        }
        // Half a calibration is none, and is not even looked at.
        assert_eq!(Setup::new().link(b"{\"cx\":-55,\"cy\":-225}", 0), Asked::default());
    }

    #[test]
    fn the_declination_and_the_trim_turn_the_heading_and_are_bounded() {
        let mount = Mount::turned_by(98.02, -64.67, -62.46);
        let mut bench = Bench::new(mount);
        bench.setup.restore(Calibration::checked(OFFSET, STRENGTH_UT, Some(mount.ahead), Source::Store).unwrap());
        for _ in 0..4 {
            bench.read(350.0, 0.0, 0.0);
        }
        let fed = bench.fed.unwrap();
        assert!(near(fed.heading.unwrap(), 350.0, 1.0) && !fed.true_north);
        assert!(bench.answer().0.ends_with(",\"hd\":350,\"tn\":0,\"dc\":9999,\"tr\":0}"), "{}", bench.answer().0);
        // Magnetic north is 13.5 degrees east of true north here: true headings are larger.
        assert_eq!(bench.setup.link(b"{\"decl\":135}", bench.now_ms), Asked { north: true, ..Asked::default() });
        assert!(bench.setup.take_north_changed() && !bench.setup.take_north_changed());
        bench.read(350.0, 0.0, 0.0);
        let fed = bench.fed.unwrap();
        assert!(near(fed.heading.unwrap(), 3.5, 1.0) && fed.true_north, "{fed:?}");
        // The same again changes nothing; the trim adds to it.
        assert_eq!(bench.setup.link(b"{\"decl\":135}", bench.now_ms), Asked::default());
        assert!(bench.setup.link(b"{\"trim\":-60}", bench.now_ms).north);
        assert!(bench.setup.take_north_changed());
        bench.read(350.0, 0.0, 0.0);
        assert!(near(bench.fed.unwrap().heading.unwrap(), 357.5, 1.0));
        assert_eq!(bench.setup.north(), (Some(13.5), -6.0));
        assert!(bench.answer().0.ends_with(",\"hd\":358,\"tn\":1,\"dc\":135,\"tr\":-60}") || bench.answer().0.ends_with(",\"hd\":357,\"tn\":1,\"dc\":135,\"tr\":-60}"), "{}", bench.answer().0);
        // Out of range: refused, nothing changed.
        for bad in [&b"{\"decl\":450}"[..], b"{\"trim\":151}", b"{\"trim\":-200}"] {
            let asked = bench.setup.link(bad, bench.now_ms);
            assert!(asked.refused && !asked.north);
        }
        assert_eq!(bench.setup.north(), (Some(13.5), -6.0));
        assert!(!bench.setup.take_north_changed());
        // As saved: set without being saved again.
        let mut setup = Setup::new();
        setup.set_north(Some(-4.0), Some(2.5), false);
        assert_eq!(setup.north(), (Some(-4.0), 2.5));
        assert!(!setup.take_north_changed());
    }

    #[test]
    fn the_phone_asking_keeps_the_compass_read_for_five_seconds_and_a_heading_goes_stale() {
        let mount = Mount::as_worn(40.0);
        let mut bench = Bench::new(mount);
        bench.setup.restore(Calibration::checked(OFFSET, STRENGTH_UT, Some(mount.ahead), Source::Store).unwrap());
        assert!(!bench.setup.active(bench.now_ms));
        assert_eq!(bench.setup.link(b"{\"live\":1}", bench.now_ms), Asked::default());
        assert!(bench.setup.active(bench.now_ms) && bench.setup.active(bench.now_ms + LIVE_MS - 1));
        assert!(!bench.setup.active(bench.now_ms + LIVE_MS));
        // A step of the set-up through the same door.
        assert_eq!(bench.setup.link(b"{\"mark\":7}", bench.now_ms).step, Some(7));
        assert_eq!(bench.setup.link(b"{\"mark\":44}", bench.now_ms).step, None);
        bench.setup.ask(ASK_TUMBLE_END, bench.now_ms);
        // The heading is given for three seconds after the reading it came from.
        bench.read(100.0, 0.0, 0.0);
        let read_ms = bench.now_ms - USUAL_EVERY_MS;
        assert!(bench.setup.heading_now(read_ms + HEADING_FRESH_MS).is_some());
        assert_eq!(bench.setup.heading_now(read_ms + HEADING_FRESH_MS + 1), None);
    }

    #[test]
    fn whole_numbers_are_read_from_json_with_their_sign() {
        let json = b"{\"mark\":7,\"decl\":-135, \"cx\": 42,\"x\":9,\"none\":\"a\",\"big\":123456789012}";
        assert_eq!(json_int(json, "mark"), Some(7));
        assert_eq!(json_int(json, "decl"), Some(-135));
        assert_eq!(json_int(json, "cx"), Some(42));
        assert_eq!(json_int(json, "x"), Some(9));
        assert_eq!(json_int(json, "none"), None);
        assert_eq!(json_int(json, "missing"), None);
        // Eight digits at most are read, so nothing overflows.
        assert_eq!(json_int(json, "big"), Some(12345678));
        assert_eq!(json_int(b"", "x"), None);
        assert_eq!(json_int(b"{\"x\":-}", "x"), None);
    }

    /// The set-up driven as the firmware drives it: a reading whenever one is wanted, the fit
    /// made outside when it is due.
    struct Bench {
        setup: Setup,
        mount: Mount,
        now_ms: u32,
        noise: Noise,
        /// How much the head shakes: degrees.
        shake_deg: f32,
        /// What was last fed back.
        fed: Option<Fed>,
        marks_said: std::vec::Vec<(u8, bool)>,
    }

    impl Bench {
        fn new(mount: Mount) -> Self {
            Self { setup: Setup::new(), mount, now_ms: 5_000, noise: Noise(9), shake_deg: 0.2, fed: None, marks_said: std::vec::Vec::new() }
        }

        /// One reading in the given pose, then on to when the next is wanted.
        fn read(&mut self, heading: f32, pitch: f32, roll: f32) {
            let shake = self.shake_deg;
            let (accel, field) = self.mount.reads(
                heading + shake * self.noise.next(),
                pitch + shake * self.noise.next(),
                roll + shake * self.noise.next(),
            );
            let field = field.map(|part| part + 0.4 * self.noise.next());
            let fed = self.setup.feed(self.now_ms, field, accel);
            if fed.fit_due {
                let fit = self.setup.samples().fit();
                self.setup.set_fit(fit);
            }
            if let Some((pose, _, kept)) = fed.mark {
                self.marks_said.push((pose, kept));
            }
            self.fed = Some(fed);
            self.now_ms += self.setup.every_ms();
        }

        /// The glasses turned every way in the hand for `seconds`.
        fn tumble(&mut self, seconds: u32) {
            assert!(self.setup.ask(ASK_TUMBLE_START, self.now_ms));
            let until = self.now_ms + seconds * 1000;
            let mut step = 0.0f32;
            while self.now_ms < until {
                step += 1.0;
                self.read(step * 37.0, 80.0 * sinf(step * 0.21), 170.0 * sinf(step * 0.13));
            }
            assert!(self.setup.ask(ASK_TUMBLE_END, self.now_ms));
            self.read(0.0, 0.0, 0.0);
        }

        /// A mark asked for and the pose held until it is over.
        fn mark(&mut self, code: u32, heading: f32, pitch: f32, roll: f32) {
            assert!(self.setup.ask(code, self.now_ms));
            for _ in 0..200 {
                self.read(heading, pitch, roll);
                if self.setup.every_ms() != MARK_EVERY_MS {
                    return;
                }
            }
            panic!("the mark never finished");
        }

        fn answer(&self) -> (std::string::String, std::string::String) {
            let (mut json, mut data) = (String::new(), String::new());
            self.setup.answer(self.now_ms, [98.02, -64.67, -62.46], &mut json, &mut data);
            (json.as_str().to_string(), data.as_str().to_string())
        }
    }

    #[test]
    fn a_whole_set_up_ends_in_a_heading() {
        let mut bench = Bench::new(Mount::turned_by(98.02, -64.67, -62.46));
        // Before anything: once a second, nothing in progress, no heading.
        assert_eq!(bench.setup.every_ms(), 1_000);
        assert!(!bench.setup.active(bench.now_ms));
        bench.read(10.0, 0.0, 0.0);
        assert_eq!(bench.fed.unwrap().heading, None);
        assert_eq!(bench.answer().0, "{\"ok\":1,\"st\":0,\"pose\":0,\"res\":0,\"have\":0,\"t\":0,\"hd\":-1,\"tn\":0,\"dc\":9999,\"tr\":0}");

        bench.tumble(30);
        let fit = bench.setup.fit().unwrap();
        assert!(fit.believed(), "{fit:?}");
        assert!(norm([fit.centre[0] - OFFSET[0], fit.centre[1] - OFFSET[1], fit.centre[2] - OFFSET[2]]) < 1.0, "{fit:?}");
        assert!(fabs(fit.radius - STRENGTH_UT) < 1.0);
        assert!(bench.setup.active(bench.now_ms));

        for (code, heading) in [(POSE_NORTH, 0.0), (POSE_EAST, 90.0), (POSE_SOUTH, 180.0)] {
            bench.mark(code, heading, 0.0, 0.0);
            assert_eq!(bench.setup.mapping(), None);
            assert_eq!(bench.fed.unwrap().heading, None);
        }
        assert_eq!(bench.answer().0, "{\"ok\":1,\"st\":0,\"pose\":3,\"res\":1,\"have\":7,\"t\":0,\"hd\":-1,\"tn\":0,\"dc\":9999,\"tr\":0}");
        bench.mark(POSE_WEST, 270.0, 0.0, 0.0);
        let map = bench.setup.mapping().unwrap();
        assert!(map.believed() && !map.mirrored, "{map:?}");
        assert!(angle_between_deg(map.forward, bench.mount.ahead) < 2.0, "{map:?}");
        assert_eq!(map.check_deg, [None, None]);
        bench.mark(POSE_DOWN, 0.0, -30.0, 0.0);
        bench.mark(POSE_TILT, 0.0, 0.0, 20.0);
        let map = bench.setup.mapping().unwrap();
        assert!(fabs(map.check_deg[0].unwrap()) < 3.0 && fabs(map.check_deg[1].unwrap()) < 3.0, "{map:?}");
        assert_eq!(bench.marks_said, [(1, true), (2, true), (3, true), (4, true), (5, true), (6, true)]);

        // From here every reading carries a heading; turned to the south-east it follows.
        for _ in 0..8 {
            bench.read(135.0, -10.0, 5.0);
        }
        let fed = bench.fed.unwrap();
        assert_eq!(fed.cal, 2);
        assert!(near(fed.heading.unwrap(), 135.0, 3.0), "{fed:?}");

        let (json, data) = bench.answer();
        assert_eq!(json, "{\"ok\":1,\"st\":0,\"pose\":6,\"res\":1,\"have\":63,\"t\":0,\"hd\":135,\"tn\":0,\"dc\":9999,\"tr\":0}");
        assert!(data.starts_with("{\"mount\":[9802,-6467,-6246],\"raw\":["), "{data}");
        assert!(data.contains(",\"fit\":[") && data.contains(",\"map\":[1,") && data.ends_with("]}"), "{data}");
        assert!(data.contains(",\"cal\":[") && data.len() < 390, "{}", data.len());

        // Three minutes after the last mark the set-up is over; the heading stays.
        assert!(bench.setup.active(bench.now_ms));
        bench.now_ms += ACTIVE_MS;
        assert!(!bench.setup.active(bench.now_ms));
        bench.read(135.0, 0.0, 0.0);
        assert!(bench.fed.unwrap().heading.is_some());

        // Cleared: the marks and the heading go, the fit stays.
        assert!(bench.setup.ask(ASK_CLEAR, bench.now_ms));
        bench.read(135.0, 0.0, 0.0);
        assert_eq!(bench.fed.unwrap().heading, None);
        assert_eq!(bench.setup.marks(), &[None; POSES]);
        assert!(bench.setup.fit().is_some() && !bench.setup.active(bench.now_ms));
    }

    #[test]
    fn a_mark_is_two_seconds_of_readings_twenty_a_second() {
        let mut bench = Bench::new(Mount::as_worn(40.0));
        bench.read(0.0, 0.0, 0.0);
        let before = bench.now_ms;
        assert!(bench.setup.ask(POSE_EAST, bench.now_ms));
        assert_eq!(bench.setup.every_ms(), MARK_EVERY_MS);
        assert_eq!(bench.answer().0, "{\"ok\":1,\"st\":1,\"pose\":2,\"res\":0,\"have\":0,\"t\":0,\"hd\":-1,\"tn\":0,\"dc\":9999,\"tr\":0}");
        bench.mark(POSE_EAST, 90.0, 0.0, 0.0);
        let (pose, mark, kept) = bench.fed.unwrap().mark.unwrap();
        assert_eq!((pose, kept, mark.n), (2, true, 41));
        assert_eq!(bench.now_ms - before, 2_000 + USUAL_EVERY_MS);
        // The mean is the pose, as read; the scatter is small.
        let (accel, field) = bench.mount.reads(90.0, 0.0, 0.0);
        assert!(norm([mark.field[0] - field[0], mark.field[1] - field[1], mark.field[2] - field[2]]) < 0.5, "{mark:?}");
        assert!(norm([mark.accel[0] - accel[0], mark.accel[1] - accel[1], mark.accel[2] - accel[2]]) < 0.01, "{mark:?}");
        assert!(mark.field_sd > 0.1 && mark.field_sd < 1.0 && mark.accel_sd < 0.01, "{mark:?}");
        assert_eq!(bench.setup.marks()[1], Some(mark));
        let (_, data) = bench.answer();
        assert!(data.contains(",\"n\":41"), "{data}");
    }

    #[test]
    fn a_head_that_moved_during_the_mark_is_told_and_the_mark_is_not_kept() {
        let mut bench = Bench::new(Mount::as_worn(40.0));
        bench.mark(POSE_NORTH, 0.0, 0.0, 0.0);
        let good = bench.setup.marks()[0].unwrap();
        // Asked again while turning the head: 12 degrees of shake.
        bench.shake_deg = 12.0;
        bench.mark(POSE_NORTH, 0.0, 0.0, 0.0);
        let (pose, mark, kept) = bench.fed.unwrap().mark.unwrap();
        assert_eq!((pose, kept), (1, false));
        assert!(!mark.still(), "{mark:?}");
        // The good one from before is still there.
        assert_eq!(bench.setup.marks()[0], Some(good));
        assert_eq!(bench.answer().0, "{\"ok\":1,\"st\":0,\"pose\":1,\"res\":2,\"have\":1,\"t\":0,\"hd\":-1,\"tn\":0,\"dc\":9999,\"tr\":0}");
        assert_eq!(bench.marks_said, [(1, true), (1, false)]);
    }

    #[test]
    fn a_mark_with_too_few_readings_is_given_up_and_not_kept() {
        let mut setup = Setup::new();
        assert!(setup.ask(POSE_SOUTH, 1_000));
        // The chip answers only every two seconds.
        let mut said = None;
        for step in 0..4u32 {
            said = setup.feed(1_000 + step * 2_000, [10.0, 20.0, 30.0], [0.9, 0.4, 0.05]).mark;
            if said.is_some() {
                break;
            }
        }
        let (pose, mark, kept) = said.unwrap();
        assert_eq!((pose, kept, mark.n), (3, false, 4));
        assert_eq!(setup.marks()[2], None);
        assert_eq!(setup.every_ms(), USUAL_EVERY_MS);
    }

    #[test]
    fn the_turning_starts_from_nothing_reads_ten_times_a_second_and_ends_by_itself() {
        let mut bench = Bench::new(Mount::as_worn(40.0));
        for _ in 0..30 {
            bench.read(0.0, 0.0, 0.0);
        }
        assert!(bench.setup.samples().len() >= 1);
        assert!(bench.setup.ask(ASK_TUMBLE_START, bench.now_ms));
        assert!(bench.setup.samples().is_empty() && bench.setup.fit().is_none());
        assert_eq!(bench.setup.every_ms(), TUMBLE_EVERY_MS);
        let began = bench.now_ms;
        let mut step = 0.0f32;
        while bench.setup.every_ms() == TUMBLE_EVERY_MS {
            step += 1.0;
            bench.read(step * 37.0, 80.0 * sinf(step * 0.21), 170.0 * sinf(step * 0.13));
            if bench.now_ms - began == 12_000 {
                assert_eq!(bench.answer().0, "{\"ok\":1,\"st\":2,\"pose\":0,\"res\":0,\"have\":0,\"t\":12,\"hd\":-1,\"tn\":0,\"dc\":9999,\"tr\":0}");
            }
            assert!(bench.now_ms - began < 60_000, "it never ended");
        }
        // Forty seconds, and the fit was made at once at the end.
        assert_eq!(bench.now_ms - began, TUMBLE_MAX_MS + USUAL_EVERY_MS);
        assert!(bench.fed.unwrap().fit_due);
        assert!(bench.setup.fit().unwrap().believed());
        // Ending it again, or asking for something unknown, changes nothing.
        let before = bench.setup;
        assert!(bench.setup.ask(ASK_TUMBLE_END, bench.now_ms));
        assert!(!bench.setup.ask(0, bench.now_ms) && !bench.setup.ask(10, bench.now_ms));
        assert_eq!(bench.setup.fit(), before.fit());
        assert_eq!(bench.setup.every_ms(), USUAL_EVERY_MS);
    }

    #[test]
    fn no_heading_is_given_while_the_directions_do_not_agree() {
        let mut bench = Bench::new(Mount::turned_by(10.0, 200.0, -75.0));
        bench.tumble(30);
        // The wearer never turned: north four times.
        for code in [POSE_NORTH, POSE_EAST, POSE_SOUTH, POSE_WEST] {
            bench.mark(code, 0.0, 0.0, 0.0);
        }
        let map = bench.setup.mapping().unwrap();
        assert!(!map.believed(), "{map:?}");
        bench.read(0.0, 0.0, 0.0);
        assert_eq!(bench.fed.unwrap().heading, None);
        let (_, data) = bench.answer();
        assert!(data.contains(",\"map\":[0,"), "{data}");
        // Done again properly, it is believed.
        for (code, heading) in [(POSE_EAST, 90.0), (POSE_SOUTH, 180.0), (POSE_WEST, 270.0)] {
            bench.mark(code, heading, 0.0, 0.0);
        }
        assert!(bench.setup.mapping().unwrap().believed());
        // The smoothing takes a few seconds to come round from where the last mark was made.
        for _ in 0..10 {
            bench.read(300.0, 0.0, 0.0);
        }
        assert!(near(bench.fed.unwrap().heading.unwrap(), 300.0, 4.0));
    }

    #[test]
    fn holds_are_still_found_between_marks() {
        let mut bench = Bench::new(Mount::as_worn(0.0));
        bench.shake_deg = 0.05;
        let mut holds = 0;
        for _ in 0..8 {
            bench.read(45.0, 0.0, 0.0);
            holds += bench.fed.unwrap().new_hold.is_some() as u32;
        }
        assert_eq!(holds, 1);
        assert_eq!(bench.setup.holds().kept().len(), 1);
    }
}
