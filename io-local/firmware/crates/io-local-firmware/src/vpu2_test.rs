//! The ten-second test that sets the bone-conduction pickup beside the left microphone, on
//! the real glasses. What it measures, and the order things may happen in, is in
//! `io_local_hal::mic_vpu2`; this file is the microphone it is done with.
//!
//! Nothing here runs unless Lens asks (Maintenance), and nothing is remembered: after any
//! start of the glasses the microphone listened to is the left one alone, as always.
//!
//! What it writes that listening does not, all of it what stock writes when it opens these
//! two microphones together (`io_local_hal::mic::two`): the second ADC channel in the codec
//! (it takes digital microphone 5, and is reset, switched on and let into the FIFO beside the
//! first), pads 0x46 and 0x47 (function 1, no pulls), and pad 0x44 (function 0, pull-up on).
//! Once the first second is measured it also puts stock's 12 dB digital gain on both channels
//! (`mic_capture::gain_on`: codec words 0x084, 0x088 and their latch bits in 0x0B4), for the
//! other nine seconds only; the words go back as they were found at the close, before
//! anything else is undone, and are logged before, during and after.
//! All the rest by `mic_capture`'s own opening, which notes the pads in its journal first; all put
//! back by its own closing, or after a reset by its own recovery. The left microphone is
//! ADC channel 0 on pads 0x42 and 0x43, exactly as when it is alone.

use core::cell::RefCell;
use core::fmt::Write;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Duration, Timer};
use io_local_bt::MIC_CLIP_CHUNK;
use io_local_hal::log_println;
use io_local_hal::mic::Source;
use io_local_hal::mic_stream::FRAME;
use io_local_hal::mic_vpu::{Counts, Now, Phase};
use io_local_hal::mic_vpu2::{self, Point, Rig, Second, Test};
use io_local_hal::time::now_ms;

use crate::mic_capture::{self, Open, Report};
use crate::power_log::Tenths;
use crate::{mic_clip, mic_live, rest};

static TEST: Mutex<CriticalSectionRawMutex, RefCell<Test>> = Mutex::new(RefCell::new(Test::new()));

fn with<R>(act: impl FnOnce(&mut Test) -> R) -> R {
    TEST.lock(|test| act(&mut test.borrow_mut()))
}

fn counts() -> Counts {
    let counts = mic_clip::stream_counts();
    Counts { overruns: counts[0], lost: counts[1].wrapping_add(counts[2]) }
}

/// A test is under way.
pub fn running() -> bool {
    with(|test| test.running())
}

/// A test has been asked for: listening stops here, and the switch follows.
pub fn switching() -> bool {
    with(|test| test.phase() == Phase::Switching)
}

/// The phone starts a test (`go`) or asks how the last one stands. `other`: the test of the
/// bone-conduction pickup alone is under way. The answer goes into `json`, the rows into
/// `data`; returns their bytes.
pub fn answer(go: bool, update_running: bool, other: bool, json: &mut heapless::String<192>, data: &mut [u8; MIC_CLIP_CHUNK]) -> usize {
    let now = Now {
        open: mic_live::capturing(),
        resting: rest::resting().then(rest::word),
        update: update_running,
    };
    with(|test| {
        let refused = if go { test.ask(now, other).err() } else { None };
        match (go, refused) {
            (true, None) => log_println!("[VPU2] test asked for: ten seconds of the left and bone-conduction microphones together"),
            (true, Some(why)) => log_println!("[VPU2] test refused: {}", why),
            _ => {}
        }
        test.answer(refused, json, data)
    })
}

/// The real microphones, for `mic_vpu2::run`.
struct Glasses<'a, Stop: Fn() -> Option<&'static str>> {
    report: &'a mut Report,
    open: Option<Open>,
    stop: Stop,
    /// The reader's looks at the FIFO, and when they were last seen to move.
    looks: (u32, u32),
}

impl<Stop: Fn() -> Option<&'static str>> Rig for Glasses<'_, Stop> {
    fn test<R>(&mut self, act: impl FnOnce(&mut Test) -> R) -> R {
        with(act)
    }

    fn stop(&mut self) -> Option<&'static str> {
        if let Some(why) = (self.stop)() {
            return Some(why);
        }
        if self.open.is_none() {
            return None;
        }
        // The reader must keep looking, as while listening: one that has stopped is not waited for.
        let (now, seen) = (now_ms() as u32, mic_clip::looks());
        if seen != self.looks.0 {
            self.looks = (seen, now);
        } else if now.wrapping_sub(self.looks.1) >= 1_000 {
            return Some("reader");
        }
        None
    }

    async fn open(&mut self) -> bool {
        *self.report = Report::new();
        log_println!("[VPU2] opening both: ADC channel 0 the left microphone, channel 1 digital mic 5; pads 46 47, pad 44 parked");
        self.open = mic_capture::open_from(self.report, Source::Both).await;
        self.looks = (mic_clip::looks(), now_ms() as u32);
        self.open.is_some()
    }

    async fn close(&mut self) -> u32 {
        let Some(open) = self.open.take() else {
            return 0;
        };
        mic_capture::close(self.report, open).await;
        self.report.not_undone
    }

    fn frames(&mut self, left: &mut [i16; FRAME], vpu: &mut [i16; FRAME]) -> bool {
        mic_clip::take_pair(left, vpu)
    }

    fn counts(&mut self) -> Counts {
        counts()
    }

    fn now_ms(&mut self) -> u32 {
        now_ms() as u32
    }

    async fn wait(&mut self) {
        // What was said before the test still goes to a phone that is sent blocks.
        mic_live::push_step();
        Timer::after(Duration::from_millis(10)).await;
    }

    fn gain_on(&mut self) -> Option<([u32; 3], [u32; 3])> {
        let words = self.open.as_mut().and_then(mic_capture::gain_on);
        match words {
            Some((before, during)) => log_println!(
                "[VPU2] gain on after second 1: 084 {:08X}->{:08X} 088 {:08X}->{:08X} 0B4 {:08X}->{:08X}",
                before[0], during[0], before[1], during[1], before[2], during[2]
            ),
            None => log_println!("[VPU2] gain NOT put on: a codec word did not answer; the test goes on without it"),
        }
        words
    }

    fn gain_after(&mut self) -> Option<[u32; 3]> {
        self.report.gain_after
    }
}

/// Listening has just stopped. If it stopped for this test, the test is run here: both
/// microphones opened, ten seconds measured, and closed again, whatever happens in between.
/// `stop` gives the reason if the test must end early. Listening then opens the left
/// microphone as it always does.
pub async fn after_listening(report: &mut Report, stop: impl Fn() -> Option<&'static str>) {
    if !switching() {
        return;
    }
    let before = mic_clip::stream_counts();
    let mut glasses = Glasses { report, open: None, stop, looks: (0, 0) };
    mic_vpu2::run(&mut glasses).await;
    // `run` closes what it opened. Should it ever come back with the microphones still open,
    // they are closed here all the same, and the test counted as cut short.
    if glasses.open.is_some() {
        log_println!("[VPU2] the microphones were still open after the test: closing them");
        let not_undone = glasses.close().await;
        with(|test| {
            test.restoring(Some("stopped"));
            test.restored(not_undone);
        });
    }
    say(before);
}

/// Twenty-five numbers of the fifths of a second on one line.
fn say_series(name: &str, points: &[Point], value: impl Fn(&Point) -> i32) {
    for (half, part) in points.chunks(25).enumerate() {
        let mut line = heapless::String::<160>::new();
        for point in part {
            let _ = write!(line, " {}", value(point));
        }
        log_println!("[VPU2] {} {}:{}", name, if half == 0 { "0-5s" } else { "5-10s" }, line);
    }
}

/// The result, for the log: a line a second, then each measure as fifty numbers on two lines.
fn say(before: [u32; 6]) {
    // Copied out first: the log is not written with the test held.
    let (phase, why, seconds, n, points, m, floor) = with(|test| {
        let mut seconds = [Second::default(); mic_vpu2::SECONDS];
        let mut points = [Point::default(); mic_vpu2::POINTS];
        let (n, m) = (test.seconds().len(), test.points().len());
        seconds[..n].copy_from_slice(test.seconds());
        points[..m].copy_from_slice(test.points());
        (test.phase(), test.why(), seconds, n, points, m, test.floor())
    });
    let after = mic_clip::stream_counts();
    log_println!(
        "[VPU2] test {}{}: {} s; both closed; FIFO full {} times, {} words let go, longest wait {} us",
        if phase == Phase::Done { "done" } else { "not finished: " },
        if phase == Phase::Done { "" } else { why },
        n,
        after[0].wrapping_sub(before[0]),
        after[2].wrapping_sub(before[2]),
        after[3]
    );
    log_println!(
        "[VPU2] trial rule: band >= floor + {} dB and V-L >= {} dB, held {} frames; floor at the end {} dBFS",
        Tenths(mic_vpu2::BAND_OVER_FLOOR_DB as i32),
        Tenths(mic_vpu2::RATIO_DB as i32),
        mic_vpu2::HANG_FRAMES,
        Tenths(floor as i32)
    );
    match with(|test| test.gain()) {
        [Some(before), during, after] => {
            let (during, after) = (during.unwrap_or([u32::MAX; 3]), after.unwrap_or([u32::MAX; 3]));
            log_println!(
                "[VPU2] gain 084/088/0B4 before {:08X} {:08X} {:08X} during {:08X} {:08X} {:08X} after {:08X} {:08X} {:08X}; s1 without, the rest with 12 dB",
                before[0], before[1], before[2], during[0], during[1], during[2], after[0], after[1], after[2]
            );
        }
        _ => log_println!("[VPU2] gain: not put on; every second is as the microphones come"),
    }
    for (at, second) in seconds[..n].iter().enumerate() {
        log_println!(
            "[VPU2] s{} L {}/{} V {}/{} V-L {} band {} alike {} loud {} trial {} of {} full {} lost {}",
            at + 1,
            Tenths(second.left_db as i32),
            Tenths(second.left_peak_db as i32),
            Tenths(second.vpu_db as i32),
            Tenths(second.vpu_peak_db as i32),
            Tenths(second.ratio_db() as i32),
            Tenths(second.band_db as i32),
            second.alike,
            second.loud,
            second.trial,
            second.frames,
            second.overruns,
            second.lost
        );
    }
    let points = &points[..m];
    say_series("L dB", points, |point| point.left_db as i32);
    say_series("V dB", points, |point| point.vpu_db as i32);
    say_series("band dB", points, |point| point.band_db as i32);
    say_series("alike", points, |point| point.alike as i32);
    say_series("loud/10", points, |point| point.loud as i32);
    say_series("trial/10", points, |point| point.trial as i32);
}
