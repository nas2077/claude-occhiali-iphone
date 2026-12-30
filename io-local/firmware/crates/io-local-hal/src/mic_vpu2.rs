//! The ten-second test that sets the bone-conduction pickup beside the left microphone: both
//! open at once (`mic::Source::Both`), a frame of each taken at the same moments.
//!
//! Lens asks for it from Maintenance. The glasses must be listening as usual. Listening stops
//! and the microphone is closed the usual way; it is opened again with two channels; ten
//! seconds are measured; it is closed the usual way; and listening opens the left microphone
//! as it always does. Nothing heard in those ten seconds is sent to the phone or kept.
//!
//! What is measured, for each second and for each fifth of a second: both levels and peaks;
//! how much of the pickup's sound lies between about 100 and 1000 Hz (where a voice carried by
//! the head is); how alike the two loudness curves are; how many frames the loudness rule that
//! listening uses took for the wearer's own speech; and how many a trial rule did, which is
//! the one this test is for: the pickup's band well above its quiet level, and the pickup not
//! too far below the left microphone. The rule's numbers are sent with the result, so that
//! better ones can be chosen from what was measured.
//!
//! This file is the part that needs no glasses. The firmware's `vpu2_test` is the part that
//! touches the microphone.

use crate::mic_stream::{FRAME, Gate, Loud};
use crate::mic_vpu::{Counts, Now, Phase, SILENT_DB, peak_db, power_db};

/// Seconds measured, and the fifths of a second in them.
pub const SECONDS: usize = 10;
pub const POINTS: usize = 50;
/// Frames (20 ms) in a second and in a fifth of one.
pub const SECOND_FRAMES: u32 = 50;
pub const POINT_FRAMES: u32 = 10;
/// Frames after the opening that are not measured: the microphones starting up are a bang.
pub const SETTLE_FRAMES: u32 = 8;
/// A second and a fifth of a second as bytes for the phone.
pub const SECOND_BYTES: usize = 18;
pub const POINT_BYTES: usize = 5;
/// Seconds measured as the microphones come, before stock's 12 dB digital gain is put on both
/// (`mic::two::gain_on`) for the rest. The first second shows what the glasses give today.
pub const PLAIN_SECONDS: usize = 1;
/// The gain's three codec words, three times over (before, during, after), as bytes.
pub const GAIN_BYTES: usize = 36;
/// The ten seconds are given up if they have not come after this long.
pub const LISTEN_MOST_MS: u32 = 14_000;

/// The trial rule. A frame is the wearer's own voice when the pickup's band is at least this
/// far above its quiet level (tenths of a dB)...
pub const BAND_OVER_FLOOR_DB: i16 = 60;
/// ...and the pickup's level is no further below the left microphone's than this (tenths of
/// a dB; the pickup is the quieter of the two)...
pub const RATIO_DB: i16 = -200;
/// ...and it stays so for this many frames after the last such frame (200 ms).
pub const HANG_FRAMES: u8 = 10;
/// The quiet level follows the band down at once and creeps up one tenth of a dB in this many
/// frames (half a dB a second).
pub const FLOOR_RISE_FRAMES: u8 = 10;

/// The part of a sound between about 100 and 1000 Hz, by two one-pole filters: cheap, and
/// enough to tell a voice's body from hiss and from slow drift.
pub struct Band {
    /// The sound below about 1000 Hz, and the part of that below about 100 Hz; 256ths.
    low: i64,
    slow: i64,
}

impl Band {
    pub const fn new() -> Self {
        Self { low: 0, slow: 0 }
    }

    /// The mean power of a frame's band.
    pub fn power(&mut self, frame: &[i16; FRAME]) -> u64 {
        let mut squares = 0u64;
        for sample in frame {
            // 21,299 and 2,523 of 65,536: the steps for 1000 Hz and 100 Hz at 16 kHz.
            self.low += (((*sample as i64) << 8) - self.low) * 21_299 >> 16;
            self.slow += (self.low - self.slow) * 2_523 >> 16;
            let band = (self.low - self.slow) >> 8;
            squares += (band * band) as u64;
        }
        squares / FRAME as u64
    }
}

/// The largest sample of a frame, around the frame's own mean.
fn peak(frame: &[i16; FRAME]) -> u32 {
    let mean = frame.iter().map(|sample| *sample as i32).sum::<i32>() / FRAME as i32;
    frame.iter().map(|sample| (*sample as i32 - mean).unsigned_abs()).max().unwrap_or(0)
}

/// The trial rule, frame by frame.
pub struct Trial {
    floor: Option<i16>,
    quiet: u8,
    hang: u8,
}

impl Trial {
    pub const fn new() -> Self {
        Self { floor: None, quiet: 0, hang: 0 }
    }

    /// The pickup's quiet level so far, in tenths of a dB below full scale.
    pub fn floor(&self) -> i16 {
        self.floor.unwrap_or(SILENT_DB)
    }

    /// One frame: the pickup's band level, its whole level and the left microphone's, all in
    /// tenths of a dB below full scale.
    pub fn frame(&mut self, band_db: i16, vpu_db: i16, left_db: i16) -> bool {
        let floor = match self.floor {
            Some(floor) if band_db >= floor => {
                self.quiet += 1;
                if self.quiet >= FLOOR_RISE_FRAMES {
                    self.quiet = 0;
                    floor + 1
                } else {
                    floor
                }
            }
            _ => band_db,
        };
        self.floor = Some(floor);
        let own = band_db - floor >= BAND_OVER_FLOOR_DB && vpu_db - left_db >= RATIO_DB;
        if own {
            self.hang = HANG_FRAMES;
        } else if self.hang > 0 {
            self.hang -= 1;
            return true;
        }
        own
    }
}

/// What a run of frames adds up to, before it is said as a row.
#[derive(Clone, Copy, Default)]
struct Sum {
    frames: u32,
    left: u64,
    vpu: u64,
    band: u64,
    left_peak: u32,
    vpu_peak: u32,
    loud: u32,
    trial: u32,
    /// For how alike the two loudness curves are: sums over the frames' levels in tenths of a dB.
    x: i64,
    y: i64,
    xx: i64,
    yy: i64,
    xy: i64,
}

impl Sum {
    const fn new() -> Self {
        Self { frames: 0, left: 0, vpu: 0, band: 0, left_peak: 0, vpu_peak: 0, loud: 0, trial: 0, x: 0, y: 0, xx: 0, yy: 0, xy: 0 }
    }

    /// How alike the two loudness curves were: 100 the same shape, 0 nothing in common,
    /// below 0 one up as the other goes down. 0 when either did not move at all.
    fn alike(&self) -> i8 {
        let n = self.frames as i64;
        let (left, vpu) = (n * self.xx - self.x * self.x, n * self.yy - self.y * self.y);
        if left <= 0 || vpu <= 0 {
            return 0;
        }
        let both = n * self.xy - self.x * self.y;
        let scale = ((left as u128 * vpu as u128).isqrt() as i64).max(1);
        (both * 100 / scale).clamp(-100, 100) as i8
    }

    fn mean_db(&self, power: u64) -> i16 {
        power_db(power / self.frames.max(1) as u64)
    }

    /// The band's share of the pickup's whole sound, in tenths of a dB (0 is all of it).
    fn band_db(&self) -> i16 {
        if self.vpu == 0 {
            return SILENT_DB;
        }
        (self.mean_db(self.band) - self.mean_db(self.vpu)).clamp(SILENT_DB, 0)
    }
}

/// One second of the two microphones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Second {
    /// Frames measured: 50.
    pub frames: u8,
    /// Frames the loudness rule listening uses took for the wearer's own speech (from the
    /// left microphone), and frames the trial rule did.
    pub loud: u8,
    pub trial: u8,
    /// How alike the two loudness curves were, -100 to 100.
    pub alike: i8,
    /// Each microphone's level and largest sample, in tenths of a dB below full scale.
    pub left_db: i16,
    pub left_peak_db: i16,
    pub vpu_db: i16,
    pub vpu_peak_db: i16,
    /// The 100 to 1000 Hz band's share of the pickup's sound, in tenths of a dB.
    pub band_db: i16,
    /// Times the reader found the FIFO full in this second, and moments of sound it lost.
    pub overruns: u16,
    pub lost: u16,
}

impl Second {
    /// The pickup's level against the left microphone's, in tenths of a dB.
    pub fn ratio_db(&self) -> i16 {
        self.vpu_db - self.left_db
    }

    pub fn pack(&self) -> [u8; SECOND_BYTES] {
        let mut out = [0u8; SECOND_BYTES];
        (out[0], out[1], out[2], out[3]) = (self.frames, self.loud, self.trial, self.alike as u8);
        for (at, value) in [self.left_db, self.left_peak_db, self.vpu_db, self.vpu_peak_db, self.band_db].into_iter().enumerate() {
            out[4 + 2 * at..6 + 2 * at].copy_from_slice(&value.to_le_bytes());
        }
        out[14..16].copy_from_slice(&self.overruns.to_le_bytes());
        out[16..18].copy_from_slice(&self.lost.to_le_bytes());
        out
    }

    pub fn unpack(bytes: &[u8; SECOND_BYTES]) -> Self {
        let signed = |at: usize| i16::from_le_bytes([bytes[at], bytes[at + 1]]);
        Self {
            frames: bytes[0],
            loud: bytes[1],
            trial: bytes[2],
            alike: bytes[3] as i8,
            left_db: signed(4),
            left_peak_db: signed(6),
            vpu_db: signed(8),
            vpu_peak_db: signed(10),
            band_db: signed(12),
            overruns: u16::from_le_bytes([bytes[14], bytes[15]]),
            lost: u16::from_le_bytes([bytes[16], bytes[17]]),
        }
    }
}

/// A fifth of a second of the two microphones, in whole dB.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Point {
    pub left_db: i8,
    pub vpu_db: i8,
    pub band_db: i8,
    pub alike: i8,
    /// Of its ten frames, how many each rule took for the wearer's own speech.
    pub loud: u8,
    pub trial: u8,
}

/// Tenths of a dB as whole dB, rounded.
fn whole_db(tenths: i16) -> i8 {
    ((tenths as i32 - 5) / 10).clamp(-99, 0) as i8
}

impl Point {
    pub fn pack(&self) -> [u8; POINT_BYTES] {
        [self.left_db as u8, self.vpu_db as u8, self.band_db as u8, self.alike as u8, (self.loud.min(15) << 4) | self.trial.min(15)]
    }

    pub fn unpack(bytes: &[u8; POINT_BYTES]) -> Self {
        Self {
            left_db: bytes[0] as i8,
            vpu_db: bytes[1] as i8,
            band_db: bytes[2] as i8,
            alike: bytes[3] as i8,
            loud: bytes[4] >> 4,
            trial: bytes[4] & 0xF,
        }
    }
}

/// Measures the two microphones frame by frame, and gives a point every fifth of a second
/// and a row every second.
pub struct Meter {
    band: Band,
    loud: Loud,
    trial: Trial,
    point: Sum,
    second: Sum,
}

impl Meter {
    pub const fn new() -> Self {
        Self { band: Band::new(), loud: Loud::new(), trial: Trial::new(), point: Sum::new(), second: Sum::new() }
    }

    pub fn floor(&self) -> i16 {
        self.trial.floor()
    }

    /// A frame of each microphone, taken at the same moments. The counts of a second given
    /// back are not filled in.
    pub fn frame(&mut self, left: &[i16; FRAME], vpu: &[i16; FRAME]) -> (Option<Point>, Option<Second>) {
        let (left_power, vpu_power, band_power) = (Gate::power(left), Gate::power(vpu), self.band.power(vpu));
        let (left_db, vpu_db) = (power_db(left_power), power_db(vpu_power));
        // The loudness rule is listening's own, on the microphone listening hears.
        let loud = self.loud.frame(left_power.isqrt() as u32);
        let trial = self.trial.frame(power_db(band_power), vpu_db, left_db);
        let (left_peak, vpu_peak) = (peak(left), peak(vpu));
        for sum in [&mut self.point, &mut self.second] {
            sum.frames += 1;
            sum.left += left_power;
            sum.vpu += vpu_power;
            sum.band += band_power;
            sum.left_peak = sum.left_peak.max(left_peak);
            sum.vpu_peak = sum.vpu_peak.max(vpu_peak);
            sum.loud += loud as u32;
            sum.trial += trial as u32;
            let (x, y) = (left_db as i64, vpu_db as i64);
            sum.x += x;
            sum.y += y;
            sum.xx += x * x;
            sum.yy += y * y;
            sum.xy += x * y;
        }
        let point = (self.point.frames >= POINT_FRAMES).then(|| {
            let sum = core::mem::replace(&mut self.point, Sum::new());
            Point {
                left_db: whole_db(sum.mean_db(sum.left)),
                vpu_db: whole_db(sum.mean_db(sum.vpu)),
                band_db: whole_db(sum.band_db()),
                alike: sum.alike(),
                loud: sum.loud as u8,
                trial: sum.trial as u8,
            }
        });
        let second = (self.second.frames >= SECOND_FRAMES).then(|| {
            let sum = core::mem::replace(&mut self.second, Sum::new());
            Second {
                frames: sum.frames as u8,
                loud: sum.loud as u8,
                trial: sum.trial as u8,
                alike: sum.alike(),
                left_db: sum.mean_db(sum.left),
                left_peak_db: peak_db(sum.left_peak),
                vpu_db: sum.mean_db(sum.vpu),
                vpu_peak_db: peak_db(sum.vpu_peak),
                band_db: sum.band_db(),
                overruns: 0,
                lost: 0,
            }
        });
        (point, second)
    }
}

/// One test, from the asking to the result. It only keeps count: the firmware does what each
/// phase stands for, and tells it. The phases are the first test's (`mic_vpu::Phase`), less
/// its second of the left microphone alone: a test asked for waits for the switch at once.
pub struct Test {
    phase: Phase,
    /// Which test this is since the glasses started, so the phone can tell its own from an older one.
    run: u32,
    why: &'static str,
    seconds: [Second; SECONDS],
    points: [Point; POINTS],
    filled: (usize, usize),
    meter: Meter,
    settle: u32,
    /// Frames measured so far.
    counted: u32,
    last: Option<Counts>,
    /// The gain has been asked for (whether or not it could be put on).
    gain_asked: bool,
    /// The gain's three codec words (0x084, 0x088, 0x0B4) before it was put on, while it was
    /// on, and after it was taken off again.
    gain: [Option<[u32; 3]>; 3],
}

impl Test {
    pub const fn new() -> Self {
        Self {
            phase: Phase::Idle,
            run: 0,
            why: "",
            seconds: [Second {
                frames: 0,
                loud: 0,
                trial: 0,
                alike: 0,
                left_db: 0,
                left_peak_db: 0,
                vpu_db: 0,
                vpu_peak_db: 0,
                band_db: 0,
                overruns: 0,
                lost: 0,
            }; SECONDS],
            points: [Point { left_db: 0, vpu_db: 0, band_db: 0, alike: 0, loud: 0, trial: 0 }; POINTS],
            filled: (0, 0),
            meter: Meter::new(),
            settle: 0,
            counted: 0,
            last: None,
            gain_asked: false,
            gain: [None; 3],
        }
    }

    /// The plain seconds are whole and the gain has not been asked for yet: it is due now.
    pub fn wants_gain(&self) -> bool {
        self.phase == Phase::Listening && self.filled.0 >= PLAIN_SECONDS && !self.gain_asked
    }

    /// The gain has been put on: the three words as they were and as they are. `None` if it
    /// could not be (nothing was written): the test goes on without it. The trial rule looks
    /// for the pickup's quiet level afresh, since every level has just moved.
    pub fn gain_set(&mut self, words: Option<([u32; 3], [u32; 3])>) {
        self.gain_asked = true;
        if let Some((before, during)) = words {
            (self.gain[0], self.gain[1]) = (Some(before), Some(during));
            self.meter.trial = Trial::new();
        }
    }

    /// The three words after the gain was taken off again.
    pub fn gain_after(&mut self, after: Option<[u32; 3]>) {
        if self.gain[0].is_some() {
            self.gain[2] = after;
        }
    }

    /// The gain's words before, during and after; `None` where they were not read.
    pub fn gain(&self) -> [Option<[u32; 3]>; 3] {
        self.gain
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// A test is under way: asked for and not yet over.
    pub fn running(&self) -> bool {
        matches!(self.phase, Phase::Switching | Phase::Listening | Phase::Restoring)
    }

    /// The two microphones are open, or being closed: they must be put back before anything
    /// else is done with the microphone.
    pub fn must_restore(&self) -> bool {
        matches!(self.phase, Phase::Listening | Phase::Restoring)
    }

    pub fn seconds(&self) -> &[Second] {
        &self.seconds[..self.filled.0]
    }

    pub fn points(&self) -> &[Point] {
        &self.points[..self.filled.1]
    }

    pub fn why(&self) -> &'static str {
        self.why
    }

    /// The pickup's quiet level as the trial rule had it at the end, tenths of a dB.
    pub fn floor(&self) -> i16 {
        self.meter.floor()
    }

    /// The phone asks for a test. Refused, with a word for the phone, if one is under way
    /// (`other`: the other microphone test is), an update is running, the glasses are folded
    /// or lying still, or the microphone is not open.
    pub fn ask(&mut self, now: Now, other: bool) -> Result<(), &'static str> {
        if self.running() || other {
            return Err("busy");
        }
        if now.update {
            return Err("update");
        }
        if let Some(word) = now.resting {
            return Err(word);
        }
        if !now.open {
            return Err("closed");
        }
        *self = Self { phase: Phase::Switching, run: self.run.wrapping_add(1), ..Self::new() };
        Ok(())
    }

    /// The test cannot go on, and the two microphones are not open. While they are open this
    /// does nothing: the only ways on from there are `restoring` and `restored`.
    pub fn fail(&mut self, why: &'static str) {
        if self.phase == Phase::Switching {
            (self.phase, self.why) = (Phase::Failed, why);
        }
    }

    /// The two microphones have been opened.
    pub fn listening(&mut self, counts: Counts) {
        if self.phase == Phase::Switching {
            self.phase = Phase::Listening;
            self.settle = SETTLE_FRAMES;
            self.last = Some(counts);
        }
    }

    /// A frame of each microphone. `true` once the ten seconds are whole.
    pub fn heard(&mut self, left: &[i16; FRAME], vpu: &[i16; FRAME], counts: Counts) -> bool {
        if self.phase != Phase::Listening {
            return false;
        }
        if self.settle > 0 {
            self.settle -= 1;
            self.last = Some(counts);
            return false;
        }
        self.counted += 1;
        let (point, second) = self.meter.frame(left, vpu);
        if let Some(point) = point
            && self.filled.1 < POINTS
        {
            self.points[self.filled.1] = point;
            self.filled.1 += 1;
        }
        if let Some(mut second) = second {
            let last = self.last.replace(counts).unwrap_or(counts);
            second.overruns = counts.overruns.wrapping_sub(last.overruns).min(u16::MAX as u32) as u16;
            second.lost = counts.lost.wrapping_sub(last.lost).min(u16::MAX as u32) as u16;
            self.seconds[self.filled.0] = second;
            self.filled.0 += 1;
            if self.filled.0 == SECONDS {
                self.phase = Phase::Restoring;
                return true;
            }
        }
        false
    }

    /// Measuring is over, whole or (`why`) cut short: the microphone is being closed.
    pub fn restoring(&mut self, why: Option<&'static str>) {
        if self.phase == Phase::Listening {
            (self.phase, self.why) = (Phase::Restoring, why.unwrap_or(""));
        }
    }

    /// The microphone has been closed; `not_undone` things could not be put back.
    pub fn restored(&mut self, not_undone: u32) {
        if self.phase != Phase::Restoring {
            return;
        }
        if not_undone != 0 {
            self.why = "restore";
        } else if self.why.is_empty() && self.filled.0 < SECONDS {
            self.why = "short";
        }
        self.phase = if self.why.is_empty() { Phase::Done } else { Phase::Failed };
    }

    /// The answer for the phone: which test, the phase (`"st"`), seconds and fifths there are
    /// (`"n"`, `"m"`), milliseconds measured (`"t"`), the trial rule's three numbers (`"thr"`)
    /// and the quiet level it found (`"fl"`), `"g":1` once the gain has been put on, why it
    /// failed, and (`no`) why a test just asked for was refused. The seconds, then the fifths,
    /// then (with `"g"`) the gain's words go into `data`; returns their bytes.
    pub fn answer(&self, no: Option<&'static str>, json: &mut impl core::fmt::Write, data: &mut [u8]) -> usize {
        let _ = write!(
            json,
            "{{\"ok\":1,\"run\":{},\"st\":{},\"n\":{},\"m\":{},\"t\":{},\"thr\":[{},{},{}],\"fl\":{}",
            self.run,
            self.phase as u8,
            self.filled.0,
            self.filled.1,
            self.counted * 20,
            BAND_OVER_FLOOR_DB,
            RATIO_DB,
            HANG_FRAMES,
            self.floor()
        );
        if self.gain[0].is_some() {
            let _ = json.write_str(",\"g\":1");
        }
        if !self.why.is_empty() {
            let _ = write!(json, ",\"why\":\"{}\"", self.why);
        }
        if let Some(no) = no {
            let _ = write!(json, ",\"no\":\"{}\"", no);
        }
        let _ = json.write_str("}");
        let mut size = 0;
        for second in self.seconds() {
            let Some(room) = data.get_mut(size..size + SECOND_BYTES) else {
                return size;
            };
            room.copy_from_slice(&second.pack());
            size += SECOND_BYTES;
        }
        for point in self.points() {
            let Some(room) = data.get_mut(size..size + POINT_BYTES) else {
                break;
            };
            room.copy_from_slice(&point.pack());
            size += POINT_BYTES;
        }
        // With `"g":1`: the gain's words last, nine of them; one not read is all ones.
        if self.gain[0].is_some()
            && let Some(room) = data.get_mut(size..size + GAIN_BYTES)
        {
            for (at, word) in self.gain.iter().flat_map(|words| words.unwrap_or([u32::MAX; 3])).enumerate() {
                room[4 * at..4 * at + 4].copy_from_slice(&word.to_le_bytes());
            }
            size += GAIN_BYTES;
        }
        size
    }
}

/// What the test needs of the glasses. The firmware's is the real microphones; the tests' and
/// the stand-in's are made up.
#[allow(async_fn_in_trait)]
pub trait Rig {
    /// Do something with the test.
    fn test<R>(&mut self, act: impl FnOnce(&mut Test) -> R) -> R;
    /// Why the test must stop now, if it must: folded, an update, the phone said stop.
    fn stop(&mut self) -> Option<&'static str>;
    /// Open the two microphones and start reading them. `false`, with everything put back, if
    /// it could not be.
    async fn open(&mut self) -> bool;
    /// Stop reading, close the microphone and put everything back. Returns how many things
    /// could not be put back.
    async fn close(&mut self) -> u32;
    /// The next frame of each, if both are whole: the left microphone's, then the pickup's.
    fn frames(&mut self, left: &mut [i16; FRAME], vpu: &mut [i16; FRAME]) -> bool;
    fn counts(&mut self) -> Counts;
    fn now_ms(&mut self) -> u32;
    /// Wait a little for more sound.
    async fn wait(&mut self);
    /// Put stock's 12 dB gain on both channels (`mic::two::gain_on`), remembering how the
    /// words were so that `close` puts them back first. The words before and now.
    fn gain_on(&mut self) -> Option<([u32; 3], [u32; 3])>;
    /// The gain's words as `close` read them after putting them back.
    fn gain_after(&mut self) -> Option<[u32; 3]>;
}

/// The switch, the ten seconds and the way back. Call when listening has stopped; does nothing
/// unless a test is waiting for the switch. Once the microphone has been opened there is one way
/// out, and it is through `Rig::close`.
pub async fn run(rig: &mut impl Rig) {
    if rig.test(|test| test.phase()) != Phase::Switching {
        return;
    }
    if let Some(why) = rig.stop() {
        rig.test(|test| test.fail(why));
        return;
    }
    if !rig.open().await {
        rig.test(|test| test.fail("open"));
        return;
    }
    let began = rig.now_ms();
    let counts = rig.counts();
    rig.test(|test| test.listening(counts));
    let (mut left, mut vpu) = ([0i16; FRAME], [0i16; FRAME]);
    let mut why = None;
    'listening: loop {
        while rig.frames(&mut left, &mut vpu) {
            let counts = rig.counts();
            if rig.test(|test| test.heard(&left, &vpu, counts)) {
                break 'listening;
            }
            // The first second is as the glasses are today; the rest has stock's gain.
            if rig.test(|test| test.wants_gain()) {
                let words = rig.gain_on();
                rig.test(|test| test.gain_set(words));
            }
        }
        if let Some(stop) = rig.stop() {
            why = Some(stop);
            break;
        }
        if rig.now_ms().wrapping_sub(began) >= LISTEN_MOST_MS {
            why = Some("slow");
            break;
        }
        rig.wait().await;
    }
    rig.test(|test| test.restoring(why));
    let not_undone = rig.close().await;
    let after = rig.gain_after();
    rig.test(|test| {
        test.gain_after(after);
        test.restored(not_undone)
    });
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    fn tone(amplitude: f64, hz: f64, from: usize) -> [i16; FRAME] {
        core::array::from_fn(|k| (amplitude * (2.0 * std::f64::consts::PI * hz * (from + k) as f64 / 16_000.0).sin()) as i16)
    }

    /// A second of two steady tones.
    fn second(left: (f64, f64), vpu: (f64, f64)) -> (Second, Vec<Point>) {
        let mut meter = Meter::new();
        let mut points = Vec::new();
        for at in 0..SECOND_FRAMES as usize {
            let (point, second) = meter.frame(&tone(left.0, left.1, at * FRAME), &tone(vpu.0, vpu.1, at * FRAME));
            points.extend(point);
            if let Some(second) = second {
                return (second, points);
            }
        }
        panic!("no second");
    }

    #[test]
    fn both_levels_and_what_lies_between_them_are_measured() {
        // The left microphone at 1000 (RMS 707: 33.3 dB down), the pickup at 100: 20 dB less.
        let (row, points) = second((1000.0, 440.0), (100.0, 300.0));
        assert_eq!(row.frames, 50);
        assert!((row.left_db + 333).abs() <= 1, "{}", row.left_db);
        assert!((row.vpu_db + 533).abs() <= 2, "{}", row.vpu_db);
        assert!((row.ratio_db() + 200).abs() <= 2, "{}", row.ratio_db());
        assert!((row.left_peak_db + 303).abs() <= 3 && (row.vpu_peak_db + 503).abs() <= 4, "{row:?}");
        // A fifth of a second says the same in whole dB, five times.
        assert_eq!(points.len(), 5);
        assert!(points.iter().all(|point| (point.left_db, point.vpu_db) == (-33, -53)), "{points:?}");
        // Silence on both is said as silence, and nothing is alike about it.
        let (quiet, _) = second((0.0, 1.0), (0.0, 1.0));
        assert_eq!((quiet.left_db, quiet.vpu_db, quiet.band_db, quiet.alike, quiet.loud, quiet.trial), (SILENT_DB, SILENT_DB, SILENT_DB, 0, 0, 0));
    }

    #[test]
    fn the_band_keeps_a_voices_body_and_drops_hiss_and_drift() {
        let share = |hz: f64| second((0.0, 1.0), (2000.0, hz)).0.band_db;
        // 300 Hz is nearly all inside; 4 kHz and 20 Hz are mostly outside.
        assert!(share(300.0) >= -15, "{}", share(300.0));
        assert!(share(4000.0) <= -100, "{}", share(4000.0));
        assert!(share(20.0) <= -100, "{}", share(20.0));
        // A steady offset, as a microphone may have, is not in the band at all.
        let mut band = Band::new();
        let power = (0..50).map(|_| band.power(&[1500; FRAME])).last().unwrap();
        assert_eq!(power, 0);
    }

    #[test]
    fn loudness_curves_that_move_together_are_alike_and_others_are_not() {
        let run = |vpu: &dyn Fn(usize) -> f64| {
            let mut meter = Meter::new();
            (0..50).find_map(|at| {
                // The left microphone swells and fades five times a second.
                let left = 300.0 + 250.0 * (at as f64 * 0.63).sin();
                meter.frame(&tone(left, 440.0, at * FRAME), &tone(vpu(at), 300.0, at * FRAME)).1
            })
        };
        let same = run(&|at| 30.0 + 25.0 * (at as f64 * 0.63).sin()).unwrap();
        assert!(same.alike >= 90, "{}", same.alike);
        let against = run(&|at| 30.0 - 25.0 * (at as f64 * 0.63).sin()).unwrap();
        assert!(against.alike <= -70, "{}", against.alike);
        let apart = run(&|at| 30.0 + 25.0 * (at as f64 * 1.9 + 1.0).cos()).unwrap();
        assert!(apart.alike.abs() <= 35, "{}", apart.alike);
        // A pickup that does not move at all has nothing in common with anything.
        assert_eq!(run(&|_| 30.0).unwrap().alike, 0);
    }

    #[test]
    fn the_trial_rule_wants_the_band_over_its_floor_and_the_pickup_near_the_left_microphone() {
        let mut trial = Trial::new();
        // Quiet first: the floor is found, and nothing is the wearer's.
        assert!((0..20).all(|_| !trial.frame(-700, -690, -650)));
        // (It creeps up a tenth and is brought straight back down.)
        assert!((-700..=-699).contains(&trial.floor()), "{}", trial.floor());
        // The band 10 dB up with the pickup 15 dB under the left microphone: the wearer.
        assert!(trial.frame(-598, -590, -440));
        // The band up but the pickup 30 dB under the left microphone: someone else, loud; the
        // mark holds for ten frames more (200 ms) and then goes.
        let held: Vec<bool> = (0..12).map(|_| trial.frame(-598, -590, -290)).collect();
        assert_eq!(held.iter().filter(|own| **own).count(), HANG_FRAMES as usize);
        assert!(held[..10].iter().all(|own| *own) && !held[10] && !held[11]);
        // The pickup near the left microphone but its band not over the floor: not the wearer.
        assert!(!trial.frame(-660, -650, -640));
        // Just at both lines counts; a tenth under either does not.
        let mut edge = Trial::new();
        edge.frame(-700, -700, -700);
        assert!(edge.frame(-700 + BAND_OVER_FLOOR_DB, -500, -500 - RATIO_DB));
        let mut under = Trial::new();
        under.frame(-700, -700, -700);
        assert!(!under.frame(-700 + BAND_OVER_FLOOR_DB - 1, -500, -500 - RATIO_DB));
        assert!(!under.frame(-700 + BAND_OVER_FLOOR_DB, -500, -499 - RATIO_DB));
        // The floor follows a quieter band down at once.
        under.frame(-800, -800, -800);
        assert_eq!(under.floor(), -800);
    }

    #[test]
    fn both_rules_are_counted_in_a_second_and_in_its_fifths() {
        let mut meter = Meter::new();
        let mut points = Vec::new();
        let mut seconds = Vec::new();
        for at in 0..100 {
            // A quiet second, then the wearer: loud on the left, and strong on the pickup.
            let (left, vpu) = if at < 50 { (20.0, 5.0) } else { (1000.0, 300.0) };
            let (point, second) = meter.frame(&tone(left, 440.0, at * FRAME), &tone(vpu, 300.0, at * FRAME));
            points.extend(point);
            seconds.extend(second);
        }
        assert_eq!((seconds[0].loud, seconds[0].trial), (0, 0));
        // The loudness rule wants two loud frames running; the trial rule takes the first.
        assert_eq!((seconds[1].loud, seconds[1].trial), (49, 50));
        assert_eq!(points.len(), 10);
        assert_eq!((points[5].loud, points[5].trial), (9, 10));
        assert_eq!((points[9].loud, points[9].trial), (10, 10));
        assert_eq!(seconds[1].loud as u32, points[5..].iter().map(|point| point.loud as u32).sum::<u32>());
    }

    #[test]
    fn rows_survive_the_wire() {
        let second = Second {
            frames: 50,
            loud: 37,
            trial: 12,
            alike: -45,
            left_db: -412,
            left_peak_db: -1,
            vpu_db: -613,
            vpu_peak_db: -350,
            band_db: -27,
            overruns: 2,
            lost: 65_535,
        };
        assert_eq!(Second::unpack(&second.pack()), second);
        assert_eq!(second.pack(), [50, 37, 12, 0xD3, 0x64, 0xFE, 0xFF, 0xFF, 0x9B, 0xFD, 0xA2, 0xFE, 0xE5, 0xFF, 2, 0, 0xFF, 0xFF]);
        let point = Point { left_db: -41, vpu_db: -61, band_db: -3, alike: 100, loud: 10, trial: 7 };
        assert_eq!(Point::unpack(&point.pack()), point);
        assert_eq!(point.pack(), [0xD7, 0xC3, 0xFD, 100, 0xA7]);
        assert_eq!((whole_db(-333), whole_db(-335), whole_db(0), whole_db(SILENT_DB)), (-33, -34, 0, -99));
        // A whole result fits one answer.
        assert!(SECONDS * SECOND_BYTES + POINTS * POINT_BYTES <= 480);
    }

    const FINE: Now = Now { open: true, resting: None, update: false };

    #[test]
    fn a_test_is_refused_with_a_reason_and_nothing_changes() {
        for (now, other, word) in [
            (Now { open: false, ..FINE }, false, "closed"),
            (Now { resting: Some("folded"), ..FINE }, false, "folded"),
            (Now { resting: Some("still"), ..FINE }, false, "still"),
            (Now { update: true, ..FINE }, false, "update"),
            (Now { update: true, resting: Some("folded"), open: false }, false, "update"),
            // The other microphone test is under way.
            (FINE, true, "busy"),
        ] {
            let mut test = Test::new();
            assert_eq!(test.ask(now, other), Err(word));
            assert_eq!(test.phase(), Phase::Idle);
            assert!(!test.running() && !test.must_restore());
        }
        let mut test = Test::new();
        assert_eq!(test.ask(FINE, false), Ok(()));
        assert_eq!(test.phase(), Phase::Switching);
        assert_eq!(test.ask(FINE, false), Err("busy"));
        assert_eq!(test.phase(), Phase::Switching);
    }

    /// Made-up glasses: the wearer for five seconds, then someone else, and a count of what
    /// was done to the microphone.
    struct Glasses {
        test: Test,
        can_open: bool,
        not_undone: u32,
        given: usize,
        /// Frames given since the last wait.
        burst: u32,
        frames: usize,
        stop_at: Option<(usize, &'static str)>,
        now_ms: u32,
        overruns: u32,
        did: Vec<&'static str>,
        /// The codec's words, and the gain's three as they were before it was put on.
        codec: Codec,
        gain_before: Option<[u32; 3]>,
        gain_after: Option<[u32; 3]>,
    }

    /// The gain's three words as a made-up codec holds them, and every write to it.
    struct Codec {
        held: std::collections::BTreeMap<u32, u32>,
        writes: Vec<(u32, u32)>,
        deaf: bool,
    }

    const FOUND: [u32; 3] = [0x0040_0260, 0x0040_0260, 0x3020_0000];

    impl Codec {
        fn new() -> Self {
            let held = crate::mic::two::GAIN_WORDS.iter().zip(FOUND).map(|(offset, value)| (crate::mic::CODEC + offset, value)).collect();
            Self { held, writes: Vec::new(), deaf: false }
        }

        fn words(&self) -> [u32; 3] {
            crate::mic::two::GAIN_WORDS.map(|offset| self.held[&(crate::mic::CODEC + offset)])
        }
    }

    impl crate::mic::Bus for Codec {
        fn read(&mut self, addr: u32) -> Option<u32> {
            if self.deaf { None } else { self.held.get(&addr).copied() }
        }

        fn write(&mut self, addr: u32, value: u32) {
            self.held.insert(addr, value);
            self.writes.push((addr - crate::mic::CODEC, value));
        }

        fn wait_us(&mut self, _us: u32) {}
    }

    impl Glasses {
        fn new() -> Self {
            Self {
                test: Test::new(),
                can_open: true,
                not_undone: 0,
                given: 0,
                burst: 0,
                frames: usize::MAX,
                stop_at: None,
                now_ms: 0,
                overruns: 0,
                did: Vec::new(),
                codec: Codec::new(),
                gain_before: None,
                gain_after: None,
            }
        }

        fn asked() -> Self {
            let mut glasses = Self::new();
            glasses.test.ask(FINE, false).unwrap();
            glasses
        }

        fn run(&mut self) {
            let mut run = core::pin::pin!(run(self));
            let mut context = core::task::Context::from_waker(core::task::Waker::noop());
            for _ in 0..100_000 {
                if run.as_mut().poll(&mut context).is_ready() {
                    return;
                }
            }
            panic!("the test never ended");
        }
    }

    impl Rig for Glasses {
        fn test<R>(&mut self, act: impl FnOnce(&mut Test) -> R) -> R {
            act(&mut self.test)
        }

        fn stop(&mut self) -> Option<&'static str> {
            self.stop_at.and_then(|(at, why)| (self.given >= at).then_some(why))
        }

        async fn open(&mut self) -> bool {
            self.did.push(if self.can_open { "open" } else { "open failed" });
            self.can_open
        }

        async fn close(&mut self) -> u32 {
            self.did.push("close");
            // As the glasses' own closing does: the gain back first, and counted if it is not.
            let mut not_undone = self.not_undone;
            if let Some(before) = self.gain_before.take() {
                self.gain_after = crate::mic::two::gain_back(&mut self.codec, &before);
                not_undone += (self.gain_after != Some(before)) as u32;
            }
            not_undone
        }

        fn gain_on(&mut self) -> Option<([u32; 3], [u32; 3])> {
            self.did.push("gain");
            let (before, during) = crate::mic::two::gain_on(&mut self.codec)?;
            self.gain_before = Some(before);
            Some((before, during))
        }

        fn gain_after(&mut self) -> Option<[u32; 3]> {
            self.gain_after
        }

        fn frames(&mut self, left: &mut [i16; FRAME], vpu: &mut [i16; FRAME]) -> bool {
            // Five frames at a time, as they come from the real reader between two waits.
            if self.given >= self.frames || self.burst == 5 {
                self.burst = 0;
                return false;
            }
            self.burst += 1;
            let measured = self.given.saturating_sub(SETTLE_FRAMES as usize);
            let wearer = measured < 250;
            // The wearer swells and fades almost to nothing, as speech does between words;
            // someone else is steady on the left and barely there on the pickup.
            let swell = 1.0 + 0.95 * (measured as f64 * 0.5).sin();
            *left = tone(if wearer { 800.0 * swell } else { 400.0 }, 440.0, self.given * FRAME);
            *vpu = tone(if wearer { 200.0 * swell } else { 4.0 }, 300.0, self.given * FRAME);
            self.given += 1;
            if self.given == 100 {
                self.overruns += 3;
            }
            true
        }

        fn counts(&mut self) -> Counts {
            Counts { overruns: self.overruns, lost: self.overruns * 4 }
        }

        fn now_ms(&mut self) -> u32 {
            self.now_ms
        }

        async fn wait(&mut self) {
            self.now_ms += 10;
            let mut waited = false;
            core::future::poll_fn(|_| if core::mem::replace(&mut waited, true) { core::task::Poll::Ready(()) } else { core::task::Poll::Pending }).await;
        }
    }

    #[test]
    fn a_whole_test_opens_once_measures_ten_seconds_and_closes_once() {
        let mut glasses = Glasses::asked();
        glasses.run();
        assert_eq!(glasses.did, ["open", "gain", "close"]);
        let test = &glasses.test;
        assert_eq!((test.phase(), test.why()), (Phase::Done, ""));
        // The gain: put on once the first second was whole, stock's 12 dB in both channels'
        // fields with both latch bits pulsed, and every bit back as found at the close.
        let during = [0x00FE_CA60, 0x00FE_CA60, 0x30E0_0000];
        assert_eq!(test.gain(), [Some(FOUND), Some(during), Some(FOUND)]);
        assert_eq!(glasses.codec.words(), FOUND);
        assert_eq!(
            glasses.codec.writes[..6],
            [(0x084, during[0]), (0x0B4, 0x3020_0000), (0x0B4, 0x3060_0000), (0x088, during[1]), (0x0B4, 0x3060_0000), (0x0B4, 0x30E0_0000)]
        );
        assert_eq!(
            glasses.codec.writes[6..],
            [
                (0x084, FOUND[0]),
                (0x0B4, 0x30A0_0000),
                (0x0B4, 0x30E0_0000),
                (0x088, FOUND[1]),
                (0x0B4, 0x3060_0000),
                (0x0B4, 0x30E0_0000),
                (0x0B4, FOUND[2])
            ]
        );
        assert_eq!((test.seconds().len(), test.points().len()), (SECONDS, POINTS));
        // The frames while the microphones settle are not measured.
        assert_eq!(glasses.given, (SECONDS as u32 * SECOND_FRAMES + SETTLE_FRAMES) as usize);
        // The wearer's seconds: both rules mark nearly all (the trial rule once it has heard
        // a gap between words, which is how it finds the pickup's quiet level), the curves
        // move together, and the pickup is 12 dB under the left microphone.
        assert!(test.seconds()[0].trial >= 35, "{:?}", test.seconds()[0]);
        for second in &test.seconds()[..5] {
            assert!(second.loud >= 48 && (second.trial >= 45 || second == &test.seconds()[0]), "{second:?}");
            assert!(second.alike >= 90, "{second:?}");
            assert!((second.ratio_db() + 120).abs() <= 3, "{second:?}");
        }
        // Someone else's: the loudness rule still marks them (it only hears the left
        // microphone); the trial rule does not, once its 200 ms have run out.
        assert_eq!(test.seconds()[5].trial, HANG_FRAMES);
        for second in &test.seconds()[6..] {
            assert_eq!((second.loud, second.trial), (50, 0), "{second:?}");
            assert!(second.ratio_db() <= -390, "{second:?}");
        }
        // What the reader lost is put to the second it was lost in.
        let lost: Vec<(u16, u16)> = test.seconds().iter().map(|second| (second.overruns, second.lost)).collect();
        assert_eq!(lost[1], (3, 12));
        assert!(lost.iter().enumerate().all(|(at, counts)| at == 1 || *counts == (0, 0)));
        // The answer for the phone.
        let (mut json, mut data) = (String::new(), [0u8; 480]);
        let size = test.answer(None, &mut json, &mut data);
        assert_eq!(size, SECONDS * SECOND_BYTES + POINTS * POINT_BYTES + GAIN_BYTES);
        assert!(size <= 480 && json.contains(",\"g\":1"));
        let words: Vec<u32> = data[size - GAIN_BYTES..size].chunks(4).map(|word| u32::from_le_bytes(word.try_into().unwrap())).collect();
        assert_eq!(words, [FOUND, during, FOUND].concat());
        assert!(json.starts_with("{\"ok\":1,\"run\":1,\"st\":5,\"n\":10,\"m\":50,\"t\":10000,\"thr\":[60,-200,10],\"fl\":-"), "{json}");
        assert!(json.len() <= 192 && json.ends_with('}'), "{json}");
        assert_eq!(Second::unpack(data[..SECOND_BYTES].try_into().unwrap()), test.seconds()[0]);
        assert_eq!(Point::unpack(data[SECONDS * SECOND_BYTES..][..POINT_BYTES].try_into().unwrap()), test.points()[0]);
    }

    #[test]
    fn every_way_out_after_the_opening_goes_through_the_close() {
        for (why, at) in [("folded", 0usize), ("update", 120), ("paused", 400), ("reader", 500), ("battery", 1)] {
            let mut glasses = Glasses::asked();
            // Stopped only once the microphones are open: before, the stop is seen first.
            glasses.stop_at = Some((at.max(1), why));
            glasses.run();
            // Stopped in the first second the gain was never put on; after it, it was, and
            // either way the codec's words are as they were found once the close is done.
            let with_gain = at >= 100;
            assert_eq!(glasses.did, if with_gain { &["open", "gain", "close"][..] } else { &["open", "close"][..] }, "{why}");
            assert_eq!((glasses.test.phase(), glasses.test.why()), (Phase::Failed, why));
            assert!(!glasses.test.running() && !glasses.test.must_restore());
            assert_eq!(glasses.codec.words(), FOUND, "{why}");
            assert_eq!(glasses.codec.writes.is_empty(), !with_gain, "{why}");
            assert_eq!(glasses.test.gain()[2], with_gain.then_some(FOUND), "{why}");
        }
        // Sound that stops coming: given up after fourteen seconds, and closed.
        let mut glasses = Glasses::asked();
        glasses.frames = 200;
        glasses.run();
        assert_eq!(glasses.did, ["open", "gain", "close"]);
        assert_eq!((glasses.test.phase(), glasses.test.why()), (Phase::Failed, "slow"));
        assert_eq!(glasses.test.seconds().len(), 3);
        assert_eq!((glasses.codec.words(), glasses.test.gain()[2]), (FOUND, Some(FOUND)));
        // A codec that does not answer when the gain is due: nothing is written, the test
        // runs on without the gain and says so by leaving it out.
        let mut glasses = Glasses::asked();
        glasses.codec.deaf = true;
        glasses.run();
        assert_eq!(glasses.did, ["open", "gain", "close"]);
        assert!(glasses.codec.writes.is_empty());
        assert_eq!((glasses.test.phase(), glasses.test.gain()), (Phase::Done, [None; 3]));
        let mut json = String::new();
        assert_eq!(glasses.test.answer(None, &mut json, &mut [0u8; 480]), SECONDS * SECOND_BYTES + POINTS * POINT_BYTES);
        assert!(!json.contains("\"g\""));
        // Something could not be put back: said, even after ten whole seconds.
        let mut glasses = Glasses::asked();
        glasses.not_undone = 1;
        glasses.run();
        assert_eq!((glasses.test.phase(), glasses.test.why()), (Phase::Failed, "restore"));
        assert_eq!(glasses.test.seconds().len(), SECONDS);
    }

    #[test]
    fn nothing_is_opened_when_the_test_must_not_start() {
        // Folded between the asking and the switch.
        let mut glasses = Glasses::asked();
        glasses.stop_at = Some((0, "folded"));
        glasses.run();
        assert!(glasses.did.is_empty());
        assert_eq!((glasses.test.phase(), glasses.test.why()), (Phase::Failed, "folded"));
        // The opening fails: it has put everything back itself, and no close follows.
        let mut glasses = Glasses::asked();
        glasses.can_open = false;
        glasses.run();
        assert_eq!(glasses.did, ["open failed"]);
        assert_eq!((glasses.test.phase(), glasses.test.why()), (Phase::Failed, "open"));
        // No test asked for: nothing at all.
        let mut glasses = Glasses::new();
        glasses.run();
        assert!(glasses.did.is_empty());
        assert_eq!(glasses.test.phase(), Phase::Idle);
    }

    #[test]
    fn the_steps_only_go_forward() {
        let mut test = Test::new();
        let (left, vpu) = (tone(500.0, 440.0, 0), tone(50.0, 300.0, 0));
        // Nothing asked for: frames and steps do nothing.
        assert!(!test.heard(&left, &vpu, Counts::default()));
        test.listening(Counts::default());
        test.restoring(None);
        test.restored(0);
        assert_eq!(test.phase(), Phase::Idle);
        test.ask(FINE, false).unwrap();
        // Not open yet: no frame is measured, and it cannot be "restored".
        assert!(!test.heard(&left, &vpu, Counts::default()));
        test.restored(0);
        assert_eq!(test.phase(), Phase::Switching);
        test.listening(Counts::default());
        // Open: it cannot fail without the close.
        test.fail("stopped");
        assert_eq!(test.phase(), Phase::Listening);
        assert!(test.must_restore());
        test.restoring(Some("paused"));
        assert!(test.must_restore() && test.running());
        test.restored(0);
        assert_eq!((test.phase(), test.why()), (Phase::Failed, "paused"));
        // A new test starts clean, with the next number.
        test.ask(FINE, false).unwrap();
        let mut json = String::new();
        test.answer(Some("busy"), &mut json, &mut []);
        assert_eq!(json, "{\"ok\":1,\"run\":2,\"st\":2,\"n\":0,\"m\":0,\"t\":0,\"thr\":[60,-200,10],\"fl\":-990,\"no\":\"busy\"}");
    }
}
