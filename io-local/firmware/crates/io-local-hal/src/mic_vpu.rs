//! The ten-second test of the bone-conduction microphone: the pickup in the frame that hears
//! the wearer's own voice through the head (stock calls it the VPU).
//!
//! Lens asks for it from Maintenance. The glasses must be listening as usual. They measure one
//! more second of the left microphone, to set beside the rest; close the microphone the usual
//! way; open it again on the bone-conduction pickup (`mic::Source::Vpu`: one field of one codec
//! word and the two pads of that pickup, nothing else); measure ten seconds of it, a row a
//! second; close it the usual way; and go back to listening, which opens the left microphone
//! as it always does. Nothing heard in those ten seconds is sent to the phone or kept.
//!
//! The microphone is closed and opened again, and not switched while it runs, because stock
//! never changes the microphone of a running stream: it sets it before the start.
//!
//! This file is the part that needs no glasses: the measuring, the steps of the test and what
//! may happen in which order, and the answer for the phone. The firmware's `vpu_test` is the
//! part that touches the microphone.

use crate::mic_stream::{FRAME, Gate, Loud};

/// Seconds of the bone-conduction microphone measured.
pub const SECONDS: usize = 10;
/// Rows of a whole result: the left microphone's second first, then the ten.
pub const ROWS: usize = SECONDS + 1;
/// Frames in a row: one second.
pub const ROW_FRAMES: u32 = 50;
/// Frames after an opening that are not measured: the microphone starting up is a bang.
pub const SETTLE_FRAMES: u32 = 8;
/// A row as bytes for the phone.
pub const ROW_BYTES: usize = 12;
/// The ten seconds are given up if they have not come after this long.
pub const LISTEN_MOST_MS: u32 = 14_000;
/// What a level of nothing at all is said as: tenths of a dB below full scale.
pub const SILENT_DB: i16 = -990;

/// The base-two logarithm of `x` (at least 1), in 65,536ths.
fn log2_q16(x: u64) -> i64 {
    let high = 63 - x.leading_zeros();
    // The part above the highest bit, as a number from 1 to 2 with 31 bits after the point.
    let mut m = (x << (63 - high)) >> 32;
    let mut frac = 0i64;
    for _ in 0..16 {
        m = (m * m) >> 31;
        frac <<= 1;
        if m >= 1 << 32 {
            frac |= 1;
            m >>= 1;
        }
    }
    ((high as i64) << 16) | frac
}

fn tenths(log2: i64, full_scale_bits: i64, per_bit_thousandths: i64) -> i16 {
    let scaled = (log2 - (full_scale_bits << 16)) * per_bit_thousandths;
    let whole = 65_536 * 1_000;
    let rounded = if scaled < 0 { (scaled - whole / 2) / whole } else { (scaled + whole / 2) / whole };
    rounded.clamp(SILENT_DB as i64, 0) as i16
}

/// A mean power (the square of an RMS, full scale 32,768) in tenths of a dB below full scale.
pub fn power_db(power: u64) -> i16 {
    if power == 0 { SILENT_DB } else { tenths(log2_q16(power), 30, 30_103) }
}

/// A sample's size (full scale 32,768) in tenths of a dB below full scale.
pub fn peak_db(peak: u32) -> i16 {
    if peak == 0 { SILENT_DB } else { tenths(log2_q16(peak as u64), 15, 60_206) }
}

/// What the reader has counted since it started: times it found the FIFO full, and samples lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Counts {
    pub overruns: u32,
    pub lost: u32,
}

/// One second of a microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Row {
    /// Frames measured: 50.
    pub frames: u8,
    /// Frames the loudness mark took for the wearer's own speech (`mic_stream::Loud`).
    pub own: u8,
    /// The level (RMS, each frame around its own mean) and the largest sample, in tenths of a
    /// dB below full scale.
    pub rms_db: i16,
    pub peak_db: i16,
    /// Times the sound crossed its own mean.
    pub crossings: u16,
    /// Times the reader found the FIFO full in this second, and samples it lost.
    pub overruns: u16,
    pub lost: u16,
}

impl Row {
    pub fn pack(&self) -> [u8; ROW_BYTES] {
        let mut out = [0u8; ROW_BYTES];
        out[0] = self.frames;
        out[1] = self.own;
        out[2..4].copy_from_slice(&self.rms_db.to_le_bytes());
        out[4..6].copy_from_slice(&self.peak_db.to_le_bytes());
        out[6..8].copy_from_slice(&self.crossings.to_le_bytes());
        out[8..10].copy_from_slice(&self.overruns.to_le_bytes());
        out[10..12].copy_from_slice(&self.lost.to_le_bytes());
        out
    }

    pub fn unpack(bytes: &[u8; ROW_BYTES]) -> Self {
        let pair = |at: usize| [bytes[at], bytes[at + 1]];
        Self {
            frames: bytes[0],
            own: bytes[1],
            rms_db: i16::from_le_bytes(pair(2)),
            peak_db: i16::from_le_bytes(pair(4)),
            crossings: u16::from_le_bytes(pair(6)),
            overruns: u16::from_le_bytes(pair(8)),
            lost: u16::from_le_bytes(pair(10)),
        }
    }
}

/// Measures frames as the microphone gives them (before the gain), and gives a row a second.
pub struct Meter {
    loud: Loud,
    frames: u32,
    power: u64,
    peak: u32,
    crossings: u32,
    own: u32,
    /// Whether the last sample was at or above its frame's mean.
    above: Option<bool>,
}

impl Meter {
    pub const fn new() -> Self {
        Self { loud: Loud::new(), frames: 0, power: 0, peak: 0, crossings: 0, own: 0, above: None }
    }

    /// One frame. `own` is the loudness mark listening gave it; without one the same mark is
    /// worked out here. Returns the row when a second is whole (its counts are not filled in).
    pub fn frame(&mut self, frame: &[i16; FRAME], own: Option<bool>) -> Option<Row> {
        let power = Gate::power(frame);
        let mean = frame.iter().map(|sample| *sample as i32).sum::<i32>() / FRAME as i32;
        let mut above = self.above.unwrap_or(frame[0] as i32 >= mean);
        for sample in frame {
            let off = *sample as i32 - mean;
            self.peak = self.peak.max(off.unsigned_abs());
            if (off >= 0) != above {
                above = !above;
                self.crossings += 1;
            }
        }
        self.above = Some(above);
        // The mark is stepped with every frame, as listening steps it.
        let marked = self.loud.frame(power.isqrt() as u32);
        self.own += own.unwrap_or(marked) as u32;
        self.power += power;
        self.frames += 1;
        if self.frames < ROW_FRAMES {
            return None;
        }
        let row = Row {
            frames: self.frames as u8,
            own: self.own as u8,
            rms_db: power_db(self.power / self.frames as u64),
            peak_db: peak_db(self.peak),
            crossings: self.crossings.min(u16::MAX as u32) as u16,
            overruns: 0,
            lost: 0,
        };
        (self.frames, self.power, self.peak, self.crossings, self.own) = (0, 0, 0, 0, 0);
        Some(row)
    }
}

/// Where a test has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// None has been asked for since the glasses started.
    Idle = 0,
    /// Listening goes on as usual; one second of the left microphone is being measured.
    Reference = 1,
    /// The left microphone is being closed and the bone-conduction one opened.
    Switching = 2,
    /// The bone-conduction microphone is open and being measured.
    Listening = 3,
    /// It is being closed and everything put back.
    Restoring = 4,
    /// Over, with eleven rows.
    Done = 5,
    /// Over, without them all; `why` says why. Everything has been put back.
    Failed = 6,
}

/// How things stand on the glasses when the phone asks for a test.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    /// The microphone is open and listening as usual.
    pub open: bool,
    /// Why the glasses rest, if they do: "folded" or "still".
    pub resting: Option<&'static str>,
    /// An update is being received.
    pub update: bool,
}

/// One test, from the asking to the result. It only keeps count: the firmware does what each
/// phase stands for, and tells it.
pub struct Test {
    phase: Phase,
    /// Which test this is since the glasses started, so the phone can tell its own from an older one.
    run: u32,
    why: &'static str,
    rows: [Row; ROWS],
    filled: usize,
    meter: Meter,
    settle: u32,
    /// Frames of the bone-conduction microphone measured so far.
    counted: u32,
    last: Option<Counts>,
}

impl Test {
    pub const fn new() -> Self {
        Self {
            phase: Phase::Idle,
            run: 0,
            why: "",
            rows: [Row { frames: 0, own: 0, rms_db: 0, peak_db: 0, crossings: 0, overruns: 0, lost: 0 }; ROWS],
            filled: 0,
            meter: Meter::new(),
            settle: 0,
            counted: 0,
            last: None,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// A test is under way: asked for and not yet over.
    pub fn running(&self) -> bool {
        matches!(self.phase, Phase::Reference | Phase::Switching | Phase::Listening | Phase::Restoring)
    }

    /// The bone-conduction microphone is open, or being closed: it must be put back before
    /// anything else is done with the microphone.
    pub fn must_restore(&self) -> bool {
        matches!(self.phase, Phase::Listening | Phase::Restoring)
    }

    /// The rows there are: the left microphone's second, then the bone-conduction seconds.
    pub fn rows(&self) -> &[Row] {
        &self.rows[..self.filled]
    }

    pub fn why(&self) -> &'static str {
        self.why
    }

    /// The phone asks for a test. Refused, with a word for the phone, if one is under way, an
    /// update is running, the glasses are folded or lying still, or the microphone is not open.
    pub fn ask(&mut self, now: Now) -> Result<(), &'static str> {
        if self.running() {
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
        *self = Self { phase: Phase::Reference, run: self.run.wrapping_add(1), ..Self::new() };
        Ok(())
    }

    fn row(&mut self, mut row: Row, counts: Counts) {
        let last = self.last.replace(counts).unwrap_or(counts);
        row.overruns = counts.overruns.wrapping_sub(last.overruns).min(u16::MAX as u32) as u16;
        row.lost = counts.lost.wrapping_sub(last.lost).min(u16::MAX as u32) as u16;
        self.rows[self.filled] = row;
        self.filled += 1;
    }

    /// A frame of the left microphone, as listening took it, with the mark listening gave it.
    /// `true` once its second is whole: listening then stops and the switch follows.
    pub fn reference(&mut self, frame: &[i16; FRAME], own: bool, counts: Counts) -> bool {
        if self.phase != Phase::Reference {
            return false;
        }
        self.last.get_or_insert(counts);
        let Some(row) = self.meter.frame(frame, Some(own)) else {
            return false;
        };
        self.row(row, counts);
        self.phase = Phase::Switching;
        true
    }

    /// The test cannot go on, and the bone-conduction microphone is not open. While it is open
    /// this does nothing: the only ways on from there are `restoring` and `restored`.
    pub fn fail(&mut self, why: &'static str) {
        if matches!(self.phase, Phase::Reference | Phase::Switching) {
            (self.phase, self.why) = (Phase::Failed, why);
        }
    }

    /// The bone-conduction microphone has been opened.
    pub fn listening(&mut self, counts: Counts) {
        if self.phase == Phase::Switching {
            self.phase = Phase::Listening;
            self.meter = Meter::new();
            self.settle = SETTLE_FRAMES;
            self.counted = 0;
            self.last = Some(counts);
        }
    }

    /// A frame of the bone-conduction microphone. `true` once the ten seconds are whole.
    pub fn heard(&mut self, frame: &[i16; FRAME], counts: Counts) -> bool {
        if self.phase != Phase::Listening {
            return false;
        }
        if self.settle > 0 {
            self.settle -= 1;
            self.last = Some(counts);
            return false;
        }
        self.counted += 1;
        if let Some(row) = self.meter.frame(frame, None) {
            self.row(row, counts);
            if self.filled == ROWS {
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
        } else if self.why.is_empty() && self.filled < ROWS {
            self.why = "short";
        }
        self.phase = if self.why.is_empty() { Phase::Done } else { Phase::Failed };
    }

    /// The answer for the phone: which test, the phase (`"st"`), rows there are (`"n"`),
    /// milliseconds of the bone-conduction microphone measured (`"t"`), why it failed, and
    /// (`no`) why a test just asked for was refused. The rows go into `data`; returns their bytes.
    pub fn answer(&self, no: Option<&'static str>, json: &mut impl core::fmt::Write, data: &mut [u8]) -> usize {
        let _ = write!(json, "{{\"ok\":1,\"run\":{},\"st\":{},\"n\":{},\"t\":{}", self.run, self.phase as u8, self.filled, self.counted * 20);
        if !self.why.is_empty() {
            let _ = write!(json, ",\"why\":\"{}\"", self.why);
        }
        if let Some(no) = no {
            let _ = write!(json, ",\"no\":\"{}\"", no);
        }
        let _ = json.write_str("}");
        let mut size = 0;
        for row in self.rows() {
            let Some(room) = data.get_mut(size..size + ROW_BYTES) else {
                break;
            };
            room.copy_from_slice(&row.pack());
            size += ROW_BYTES;
        }
        size
    }
}

/// What the test needs of the glasses. The firmware's is the real microphone; the tests' and
/// the stand-in's are made up.
#[allow(async_fn_in_trait)]
pub trait Rig {
    /// Do something with the test.
    fn test<R>(&mut self, act: impl FnOnce(&mut Test) -> R) -> R;
    /// Why the test must stop now, if it must: folded, an update, the phone said stop.
    fn stop(&mut self) -> Option<&'static str>;
    /// Open the microphone on the bone-conduction pickup and start reading it. `false`, with
    /// everything put back, if it could not be.
    async fn open(&mut self) -> bool;
    /// Stop reading, close the microphone and put everything back. Returns how many things
    /// could not be put back.
    async fn close(&mut self) -> u32;
    /// The next frame, if a whole one is waiting.
    fn frame(&mut self, frame: &mut [i16; FRAME]) -> bool;
    fn counts(&mut self) -> Counts;
    fn now_ms(&mut self) -> u32;
    /// Wait a little for more sound.
    async fn wait(&mut self);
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
    let mut frame = [0i16; FRAME];
    let mut why = None;
    'listening: loop {
        while rig.frame(&mut frame) {
            let counts = rig.counts();
            if rig.test(|test| test.heard(&frame, counts)) {
                break 'listening;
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
    rig.test(|test| test.restored(not_undone));
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    fn tone(amplitude: f64, hz: f64, offset: i16, from: usize) -> [i16; FRAME] {
        core::array::from_fn(|k| {
            offset + (amplitude * (2.0 * std::f64::consts::PI * hz * (from + k) as f64 / 16_000.0).sin()) as i16
        })
    }

    fn second(amplitude: f64, hz: f64, offset: i16) -> Row {
        let mut meter = Meter::new();
        (0..ROW_FRAMES as usize).find_map(|at| meter.frame(&tone(amplitude, hz, offset, at * FRAME), None)).unwrap()
    }

    #[test]
    fn levels_are_said_in_tenths_of_a_db_below_full_scale() {
        for value in [1u32, 2, 3, 7, 16, 90, 150, 707, 1000, 4096, 23_170, 32_767, 32_768] {
            let exact = 200.0 * (value as f64 / 32_768.0).log10();
            assert!((peak_db(value) as f64 - exact).abs() <= 0.51, "peak {value}: {} for {exact}", peak_db(value));
            let power = value as u64 * value as u64;
            assert!((power_db(power) as f64 - exact).abs() <= 0.51, "power of {value}: {} for {exact}", power_db(power));
        }
        assert_eq!((peak_db(32_768), power_db(1 << 30)), (0, 0));
        assert_eq!((peak_db(16_384), power_db(1 << 28)), (-60, -60));
        assert_eq!((peak_db(0), power_db(0)), (SILENT_DB, SILENT_DB));
        // Louder than full scale cannot be; it is said as full scale.
        assert_eq!(power_db(u64::MAX), 0);
    }

    #[test]
    fn a_second_of_a_tone_is_measured_as_it_is() {
        // 440 Hz at 1000: RMS 707 is 33.3 dB down, the peak 30.3 dB down, 880 crossings.
        let row = second(1000.0, 440.0, 0);
        assert_eq!(row.frames, 50);
        assert!((row.rms_db + 333).abs() <= 1, "{}", row.rms_db);
        // (The peak is taken around each frame's own mean, which for a tone that does not fit
        // a frame is a little off zero.)
        assert!((row.peak_db + 303).abs() <= 3, "{}", row.peak_db);
        assert!((878..=882).contains(&row.crossings), "{}", row.crossings);
        // Loud from the second frame on, as the mark has it (two loud frames running).
        assert_eq!(row.own, 49);
        // A steady offset, as a microphone may have, changes none of it.
        let offset = second(1000.0, 440.0, 1500);
        assert_eq!((offset.rms_db, offset.own), (row.rms_db, row.own));
        assert!((offset.crossings as i32 - row.crossings as i32).abs() <= 2);
        assert!((offset.peak_db - row.peak_db).abs() <= 3);
    }

    #[test]
    fn silence_and_quiet_sound_are_not_the_wearers() {
        assert_eq!(second(0.0, 440.0, 0), Row { frames: 50, own: 0, rms_db: SILENT_DB, peak_db: SILENT_DB, crossings: 0, overruns: 0, lost: 0 });
        // Someone else at conversation distance: an RMS of 35.
        let other = second(50.0, 300.0, 0);
        assert_eq!(other.own, 0);
        assert!((other.rms_db + 594).abs() <= 2, "{}", other.rms_db);
    }

    #[test]
    fn a_mark_given_is_counted_and_one_not_given_is_worked_out() {
        let mut meter = Meter::new();
        let row = (0..50).find_map(|at| meter.frame(&tone(1000.0, 440.0, 0, at * FRAME), Some(at % 5 == 0))).unwrap();
        assert_eq!(row.own, 10);
        // The meter starts the next second clean, but its own mark carries on from the last.
        let row = (50..100).find_map(|at| meter.frame(&tone(1000.0, 440.0, 0, at * FRAME), None)).unwrap();
        assert_eq!((row.frames, row.own), (50, 50));
    }

    #[test]
    fn a_row_survives_the_wire() {
        let row = Row { frames: 50, own: 37, rms_db: -412, peak_db: -1, crossings: 4321, overruns: 2, lost: 65_535 };
        assert_eq!(Row::unpack(&row.pack()), row);
        assert_eq!(row.pack(), [50, 37, 0x64, 0xFE, 0xFF, 0xFF, 0xE1, 0x10, 2, 0, 0xFF, 0xFF]);
    }

    const FINE: Now = Now { open: true, resting: None, update: false };

    #[test]
    fn a_test_is_refused_with_a_reason_and_nothing_changes() {
        for (now, word) in [
            (Now { open: false, ..FINE }, "closed"),
            (Now { resting: Some("folded"), ..FINE }, "folded"),
            (Now { resting: Some("still"), ..FINE }, "still"),
            (Now { update: true, ..FINE }, "update"),
            // An update is the reason given even with the microphone still open.
            (Now { update: true, resting: Some("folded"), open: false }, "update"),
        ] {
            let mut test = Test::new();
            assert_eq!(test.ask(now), Err(word));
            assert_eq!(test.phase(), Phase::Idle);
            assert!(!test.running() && !test.must_restore());
        }
        let mut test = Test::new();
        assert_eq!(test.ask(FINE), Ok(()));
        assert_eq!(test.phase(), Phase::Reference);
        assert_eq!(test.ask(FINE), Err("busy"));
        assert_eq!(test.phase(), Phase::Reference);
    }

    /// Made-up glasses: sound that is one tone for five seconds and a quieter one after, and
    /// a count of what was done to the microphone.
    struct Glasses {
        test: Test,
        opens: u32,
        closes: u32,
        can_open: bool,
        not_undone: u32,
        /// Frames given so far, and the most there are.
        given: usize,
        frames: usize,
        /// Stop for this reason once this many frames have been given.
        stop_at: Option<(usize, &'static str)>,
        now_ms: u32,
        /// What was done, in order.
        did: Vec<&'static str>,
    }

    impl Glasses {
        fn new() -> Self {
            Self {
                test: Test::new(),
                opens: 0,
                closes: 0,
                can_open: true,
                not_undone: 0,
                given: 0,
                frames: usize::MAX,
                stop_at: None,
                now_ms: 1000,
                did: Vec::new(),
            }
        }

        /// Ask, and give the second of the left microphone that listening would.
        fn asked() -> Self {
            let mut glasses = Self::new();
            glasses.test.ask(FINE).unwrap();
            for at in 0..ROW_FRAMES as usize {
                let whole = glasses.test.reference(&tone(300.0, 200.0, 0, at * FRAME), at >= 10, Counts { overruns: 7, lost: 100 + at as u32 });
                assert_eq!(whole, at == 49);
            }
            assert_eq!(glasses.test.phase(), Phase::Switching);
            glasses
        }
    }

    impl Rig for Glasses {
        fn test<R>(&mut self, act: impl FnOnce(&mut Test) -> R) -> R {
            act(&mut self.test)
        }
        fn stop(&mut self) -> Option<&'static str> {
            self.stop_at.filter(|(at, _)| self.given >= *at).map(|(_, why)| why)
        }
        async fn open(&mut self) -> bool {
            self.did.push("open");
            self.opens += self.can_open as u32;
            self.can_open
        }
        async fn close(&mut self) -> u32 {
            assert!(self.test.must_restore(), "closed while it was not open");
            self.did.push("close");
            self.closes += 1;
            self.not_undone
        }
        fn frame(&mut self, frame: &mut [i16; FRAME]) -> bool {
            assert_eq!(self.opens, self.closes + 1, "read while it was not open");
            // Four frames a pass, as when the task comes round late.
            if self.given >= self.frames || (self.given % 4 == 3 && self.did.last() != Some(&"wait")) {
                return false;
            }
            self.did.push("frame");
            let counted = self.given.saturating_sub(SETTLE_FRAMES as usize);
            *frame = if self.given < SETTLE_FRAMES as usize {
                [i16::MAX; FRAME]
            } else if counted < 250 {
                tone(2000.0, 250.0, 0, self.given * FRAME)
            } else {
                tone(20.0, 250.0, 0, self.given * FRAME)
            };
            self.given += 1;
            true
        }
        fn counts(&mut self) -> Counts {
            // One overrun in the bang of the start, one in the third second.
            let counted = self.given.saturating_sub(SETTLE_FRAMES as usize);
            Counts { overruns: (self.given > 2) as u32 + (counted > 120) as u32, lost: if counted > 120 { 48 } else { 0 } }
        }
        fn now_ms(&mut self) -> u32 {
            self.now_ms
        }
        async fn wait(&mut self) {
            self.did.push("wait");
            self.now_ms += 10;
        }
    }

    fn finish(glasses: &mut Glasses) {
        let mut run = core::pin::pin!(run(glasses));
        let mut context = core::task::Context::from_waker(core::task::Waker::noop());
        assert!(run.as_mut().poll(&mut context).is_ready(), "the made-up glasses never wait for real");
    }

    use core::future::Future;

    #[test]
    fn a_whole_test_gives_eleven_rows_and_closes_what_it_opened() {
        let mut glasses = Glasses::asked();
        finish(&mut glasses);
        assert_eq!(glasses.test.phase(), Phase::Done);
        assert_eq!((glasses.opens, glasses.closes), (1, 1));
        assert_eq!(glasses.did.first(), Some(&"open"));
        assert_eq!(glasses.did.last(), Some(&"close"));
        assert!(!glasses.test.running() && !glasses.test.must_restore());
        // The bang of the start is not measured: 500 frames after the eight.
        assert_eq!(glasses.given, 508);

        let rows = glasses.test.rows();
        assert_eq!(rows.len(), ROWS);
        // The left microphone's second, with listening's own marks and nothing lost in it.
        assert_eq!((rows[0].frames, rows[0].own, rows[0].overruns, rows[0].lost), (50, 40, 0, 49));
        assert!((rows[0].rms_db + 438).abs() <= 1, "{}", rows[0].rms_db);
        // Five loud seconds, then five quiet ones.
        for row in &rows[1..6] {
            assert!((row.rms_db + 273).abs() <= 1 && row.own >= 49 && row.frames == 50, "{row:?}");
            assert!((498..=502).contains(&row.crossings), "{row:?}");
        }
        for row in &rows[6..] {
            assert!((row.rms_db + 673).abs() <= 3, "{row:?}");
        }
        // The mark lets go 200 ms into the quiet, and not before.
        assert_eq!(rows[6].own, 9);
        assert!(rows[7..].iter().all(|row| row.own == 0));
        // The overrun of the start is nobody's; the later one is the third second's.
        let overruns: Vec<u16> = rows[1..].iter().map(|row| row.overruns).collect();
        assert_eq!(overruns, [0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(rows[3].lost, 48);

        let (mut json, mut data) = (String::new(), [0u8; 480]);
        let size = glasses.test.answer(None, &mut json, &mut data);
        assert_eq!(json, "{\"ok\":1,\"run\":1,\"st\":5,\"n\":11,\"t\":10000}");
        assert_eq!(size, ROWS * ROW_BYTES);
        assert_eq!(Row::unpack(data[ROW_BYTES..2 * ROW_BYTES].try_into().unwrap()), rows[1]);

        // The next test is another run, and starts with no rows.
        glasses.test.ask(FINE).unwrap();
        let mut json = String::new();
        assert_eq!(glasses.test.answer(None, &mut json, &mut data), 0);
        assert_eq!(json, "{\"ok\":1,\"run\":2,\"st\":1,\"n\":0,\"t\":0}");
        // One refused meanwhile says so and leaves the one under way alone.
        let refused = glasses.test.ask(FINE).unwrap_err();
        let mut json = String::new();
        glasses.test.answer(Some(refused), &mut json, &mut data);
        assert_eq!(json, "{\"ok\":1,\"run\":2,\"st\":1,\"n\":0,\"t\":0,\"no\":\"busy\"}");
    }

    #[test]
    fn nothing_is_opened_when_the_glasses_are_folded_before_the_switch() {
        let mut glasses = Glasses::asked();
        glasses.stop_at = Some((0, "folded"));
        finish(&mut glasses);
        assert_eq!((glasses.test.phase(), glasses.test.why()), (Phase::Failed, "folded"));
        assert_eq!((glasses.opens, glasses.closes), (0, 0));
        assert!(glasses.did.is_empty());
        // The left microphone's second is still there to read.
        assert_eq!(glasses.test.rows().len(), 1);
    }

    #[test]
    fn a_microphone_that_does_not_open_ends_the_test_with_nothing_to_close() {
        let mut glasses = Glasses::asked();
        glasses.can_open = false;
        finish(&mut glasses);
        assert_eq!((glasses.test.phase(), glasses.test.why()), (Phase::Failed, "open"));
        assert_eq!((glasses.opens, glasses.closes), (0, 0));
        assert_eq!(glasses.did, ["open"]);
    }

    #[test]
    fn whenever_it_is_cut_short_the_microphone_is_closed_once() {
        for at in [0usize, 1, 7, 8, 9, 57, 58, 59, 257, 458, 507] {
            for why in ["folded", "update", "paused", "reader"] {
                let mut glasses = Glasses::asked();
                glasses.stop_at = Some((at.max(1), why));
                finish(&mut glasses);
                assert_eq!((glasses.test.phase(), glasses.test.why()), (Phase::Failed, why), "at frame {at}");
                assert_eq!((glasses.opens, glasses.closes), (1, 1), "at frame {at}");
                assert_eq!(glasses.did.last(), Some(&"close"));
                assert!(!glasses.test.must_restore());
                // Whole seconds measured before the cut are kept.
                let whole = at.max(1).saturating_sub(SETTLE_FRAMES as usize) / ROW_FRAMES as usize;
                assert!(glasses.test.rows().len() >= 1 + whole.min(SECONDS), "at frame {at}");
                assert!(glasses.test.rows().len() < ROWS);
            }
        }
    }

    #[test]
    fn sound_that_stops_coming_ends_the_test_and_the_microphone_is_closed() {
        for frames in [0usize, 5, 300] {
            let mut glasses = Glasses::asked();
            glasses.frames = frames;
            finish(&mut glasses);
            assert_eq!((glasses.test.phase(), glasses.test.why()), (Phase::Failed, "slow"), "{frames} frames");
            assert_eq!((glasses.opens, glasses.closes), (1, 1));
            assert!(glasses.now_ms - 1000 >= LISTEN_MOST_MS);
        }
    }

    #[test]
    fn something_not_put_back_is_a_failure_even_with_every_row() {
        let mut glasses = Glasses::asked();
        glasses.not_undone = 1;
        finish(&mut glasses);
        assert_eq!((glasses.test.phase(), glasses.test.why()), (Phase::Failed, "restore"));
        assert_eq!(glasses.test.rows().len(), ROWS);
        let (mut json, mut data) = (String::new(), [0u8; 480]);
        glasses.test.answer(None, &mut json, &mut data);
        assert_eq!(json, "{\"ok\":1,\"run\":1,\"st\":6,\"n\":11,\"t\":10000,\"why\":\"restore\"}");
    }

    #[test]
    fn an_open_microphone_can_only_be_left_through_the_close() {
        let mut test = Glasses::asked().test;
        test.listening(Counts::default());
        assert!(test.must_restore());
        // Neither a failure from elsewhere, nor a new test, nor a frame of the left
        // microphone, nor a close that was never begun gets it out of there.
        test.fail("stopped");
        assert_eq!(test.ask(FINE), Err("busy"));
        assert!(!test.reference(&[0; FRAME], false, Counts::default()));
        test.restored(0);
        assert_eq!(test.phase(), Phase::Listening);
        test.restoring(Some("folded"));
        assert_eq!(test.phase(), Phase::Restoring);
        test.fail("stopped");
        assert!(test.must_restore());
        test.restored(0);
        assert_eq!((test.phase(), test.why()), (Phase::Failed, "folded"));
    }

    #[test]
    fn listening_that_stops_during_the_first_second_fails_the_test() {
        let mut test = Test::new();
        test.ask(FINE).unwrap();
        for at in 0..20 {
            assert!(!test.reference(&tone(300.0, 200.0, 0, at * FRAME), false, Counts::default()));
        }
        test.fail("stopped");
        assert_eq!((test.phase(), test.why(), test.rows().len()), (Phase::Failed, "stopped", 0));
        // Nothing else moves it on, and nothing was opened.
        test.listening(Counts::default());
        assert!(!test.heard(&[0; FRAME], Counts::default()));
        assert_eq!(test.phase(), Phase::Failed);
        assert!(!test.must_restore());
    }

    #[test]
    fn nothing_runs_unless_a_test_waits_for_the_switch() {
        let mut glasses = Glasses::new();
        finish(&mut glasses);
        assert_eq!(glasses.test.phase(), Phase::Idle);
        glasses.test.ask(FINE).unwrap();
        finish(&mut glasses);
        assert_eq!(glasses.test.phase(), Phase::Reference);
        assert!(glasses.did.is_empty());
    }
}
