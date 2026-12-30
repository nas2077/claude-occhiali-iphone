//! The ten-second test of the bone-conduction microphone, on the real glasses. What it is,
//! and the order things may happen in, is in `io_local_hal::mic_vpu`; this file is the
//! microphone it is done with.
//!
//! Nothing here runs unless Lens asks (Maintenance), and nothing is remembered: after any
//! start of the glasses the microphone listened to is the left one, as always.
//!
//! What it writes that listening does not: the field of codec word 0xC8 that names the
//! microphone (5 while the test listens), and pads 0x46 and 0x47 (function 1, no pulls). Both
//! by `mic_capture`'s own opening, which notes the pads in its journal first; both put back by
//! its own closing, or after a reset by its own recovery. The left microphone's pads are put
//! back to how they were found for the ten seconds, as at every closing.

use core::cell::RefCell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Duration, Timer};
use io_local_bt::MIC_CLIP_CHUNK;
use io_local_hal::log_println;
use io_local_hal::mic::Source;
use io_local_hal::mic_stream::FRAME;
use io_local_hal::mic_vpu::{self, Counts, Now, Phase, Rig, Row, Test};
use io_local_hal::time::now_ms;

use crate::mic_capture::{self, Open, Report};
use crate::power_log::Tenths;
use crate::{mic_clip, mic_live, rest, vpu2_test};

static TEST: Mutex<CriticalSectionRawMutex, RefCell<Test>> = Mutex::new(RefCell::new(Test::new()));

fn with<R>(act: impl FnOnce(&mut Test) -> R) -> R {
    TEST.lock(|test| act(&mut test.borrow_mut()))
}

fn counts() -> Counts {
    let counts = mic_clip::stream_counts();
    Counts { overruns: counts[0], lost: counts[1].wrapping_add(counts[2]) }
}

/// A test is under way (this one, or the one of both microphones together): listening says
/// so to the phone in place of a reason of its own.
pub fn running() -> bool {
    with(|test| test.running()) || vpu2_test::running()
}

/// Listening should measure the frames it takes: the left microphone's second is being taken.
pub fn reference_wanted() -> bool {
    with(|test| test.phase() == Phase::Reference)
}

/// A frame as listening took it from the left microphone, and the mark listening gave it.
pub fn reference(frame: &[i16; FRAME], own: bool) {
    let counts = counts();
    with(|test| test.reference(frame, own, counts));
}

/// The left microphone's second is whole, or the test of both microphones together has
/// been asked for: listening stops here, and the switch follows.
pub fn switching() -> bool {
    with(|test| test.phase() == Phase::Switching) || vpu2_test::switching()
}

/// The phone starts the test of both microphones together (`go`) or asks how the last one
/// stands (`vpu2_test`). It is refused while this test is under way, as this one is while
/// that one is.
pub fn answer_two(go: bool, update_running: bool, json: &mut heapless::String<192>, data: &mut [u8; MIC_CLIP_CHUNK]) -> usize {
    let other = with(|test| test.running());
    vpu2_test::answer(go, update_running, other, json, data)
}

/// The phone starts a test (`go`) or asks how the last one stands. The answer goes into
/// `json`, the rows into `data`; returns their bytes.
pub fn answer(go: bool, update_running: bool, json: &mut heapless::String<192>, data: &mut [u8; MIC_CLIP_CHUNK]) -> usize {
    let now = Now {
        open: mic_live::capturing(),
        resting: rest::resting().then(rest::word),
        update: update_running,
    };
    let other = vpu2_test::running();
    with(|test| {
        let refused = match (go, other) {
            (false, _) => None,
            (true, true) => Some("busy"),
            (true, false) => test.ask(now).err(),
        };
        match (go, refused) {
            (true, None) => log_println!("[VPU] test asked for: one more second of the left microphone, then ten of the bone-conduction one"),
            (true, Some(why)) => log_println!("[VPU] test refused: {}", why),
            _ => {}
        }
        test.answer(refused, json, data)
    })
}

/// The real microphone, for `mic_vpu::run`.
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
        log_println!("[VPU] opening the bone-conduction microphone: codec 0C8 source 5, pads 46 and 47");
        self.open = mic_capture::open_from(self.report, Source::Vpu).await;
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

    fn frame(&mut self, frame: &mut [i16; FRAME]) -> bool {
        mic_clip::take_frame(frame)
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
}

/// Listening has just stopped. If it stopped for a test, the test is run here: the
/// bone-conduction microphone opened, ten seconds measured, and closed again, whatever
/// happens in between. `stop` gives the reason if the test must end early. Listening then
/// opens the left microphone as it always does.
pub async fn after_listening(report: &mut Report, stop: impl Fn() -> Option<&'static str>) {
    // The test of both microphones together, if that is what listening stopped for.
    vpu2_test::after_listening(report, &stop).await;
    match with(|test| test.phase()) {
        // Listening stopped by itself before the left microphone's second was whole.
        Phase::Reference => with(|test| test.fail("stopped")),
        Phase::Switching => {
            let mut glasses = Glasses { report, open: None, stop, looks: (0, 0) };
            mic_vpu::run(&mut glasses).await;
            // `run` closes what it opened. Should it ever come back with the microphone still
            // open, it is closed here all the same, and the test counted as cut short.
            if glasses.open.is_some() {
                log_println!("[VPU] the bone-conduction microphone was still open after the test: closing it");
                let not_undone = glasses.close().await;
                with(|test| {
                    test.restoring(Some("stopped"));
                    test.restored(not_undone);
                });
            }
            say();
        }
        _ => return,
    }
    if with(|test| test.phase()) == Phase::Failed {
        log_println!("[VPU] test failed: {}", with(|test| test.why()));
    }
}

fn say_row(name: &str, second: usize, row: &Row) {
    log_println!(
        "[VPU] {} {}: rms {} dBFS, peak {} dBFS, {} crossings, {} of {} frames marked own speech, FIFO full {} times, {} samples lost",
        name,
        second,
        Tenths(row.rms_db as i32),
        Tenths(row.peak_db as i32),
        row.crossings,
        row.own,
        row.frames,
        row.overruns,
        row.lost
    );
}

/// The result, for the log.
fn say() {
    // Copied out first: the log is not written with the test held.
    let (phase, why, rows, count) = with(|test| {
        let mut rows = [Row::default(); mic_vpu::ROWS];
        let count = test.rows().len();
        rows[..count].copy_from_slice(test.rows());
        (test.phase(), test.why(), rows, count)
    });
    log_println!(
        "[VPU] test {}{}: {} rows; the bone-conduction microphone is closed; listening opens the left one again",
        if phase == Phase::Done { "done" } else { "not finished: " },
        if phase == Phase::Done { "" } else { why },
        count
    );
    for (at, row) in rows[..count].iter().enumerate() {
        if at == 0 {
            say_row("left microphone, second", 0, row);
        } else {
            say_row("bone conduction, second", at, row);
        }
    }
    let mean = |rows: &[Row]| rows.iter().map(|row| row.rms_db as i32).sum::<i32>() / rows.len().max(1) as i32;
    if count == mic_vpu::ROWS {
        log_println!(
            "[VPU] seconds 1 to 5 (the wearer speaking) mean {} dBFS, seconds 6 to 10 (others speaking) mean {} dBFS; the left microphone before {} dBFS",
            Tenths(mean(&rows[1..6])),
            Tenths(mean(&rows[6..11])),
            Tenths(rows[0].rms_db as i32)
        );
    }
}
