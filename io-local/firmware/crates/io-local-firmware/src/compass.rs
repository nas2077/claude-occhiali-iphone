//! The compass: readings, the glasses' own magnetism, and a set-up done with the wearer's help
//! from the phone that finds how the chip lies in the head. Nothing is shown on the display.
//! What is learnt (the glasses' own magnetism, and the way the head faces once the set-up has
//! been done) is handed to the saved settings (`saved.rs`) and taken up again at the next start.
//!
//! It is run from the motion sensor's task, between that sensor's own reads, so the two never
//! share the bus in the middle of anything. A reading is taken once a second, and only when the
//! task says the display is on and the glasses are open: with the display off the compass is
//! not spoken to at all, and it draws nothing between readings (it takes one when asked and
//! then stops by itself). The one exception is the set-up: from the first step asked from the
//! phone until three minutes after the last, readings go on with the display asleep, and come
//! faster while a step is measured (twenty a second for two seconds) or while the glasses are
//! turned in the hand (ten a second, forty seconds at most). A faster reading is the same one
//! write as a slow one, only sooner.
//!
//! No heading is said until the set-up has found the mapping and its four directions agree
//! (`heading=- (unmapped)` until then). The arithmetic is in `io_local_imu::mag_setup`.
//!
//! What is kept. A calibration (the offset, and the way the head faces) comes from one of
//! three places: the saved settings at the start, the phone (Lens keeps a copy and sends it
//! back to glasses that have none), or a set-up done now. While there is one, the fit that
//! goes on in the background is only said in the log and never takes its place: a restart
//! must not swap a good fit for a worse one made from a few minutes of looking about. It is
//! handed to the saved settings each time it changes, and they write it as soon as they may.
//! The saved settings are read at the start; if the storage chip is busy just then, they are
//! tried again each second until they have been read. `[MAG] saved ...` says what is kept
//! and from where, at the start and at each change.
//!
//! The phone may also send the declination (headings are then from true north) and a trim
//! found by walking; both are saved too. And it may ask for the heading: the compass is then
//! read for five seconds more with the display asleep, one reading a second.

use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Duration, Timer};
use io_local_hal::log_println;
use io_local_hal::uart::Places;
use io_local_imu::mag::{self, MagError, Mmc5603Bus};
use io_local_imu::mag_cal::Hold;
use io_local_imu::mag_probe::{MAG_PRODUCT_ID_MMC5603NJ, MagProbe};
use io_local_imu::mag_setup::{Calibration, Mapping, Mark, Setup, Source};

/// A line in the log this often (the log holds about 230 lines, and the marks must not be
/// pushed out of it),
const SAY_EVERY_MS: u32 = 10_000;
/// and after this many readings failed one after another, no more until the next start.
const FAILURES_ALLOWED: u8 = 3;

/// Everything remembered: the offset, the holds, the marks, the mapping. Here, and not in
/// [`Compass`], because the phone's link and the once-a-minute line are other tasks.
static SETUP: Mutex<CriticalSectionRawMutex, RefCell<Setup>> = Mutex::new(RefCell::new(Setup::new()));
/// Whether the chip is being read: `false` if there is none, it did not start, or it failed.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// The wait the driver asks for; other tasks run meanwhile.
async fn wait(ms: u32) {
    Timer::after(Duration::from_millis(ms as u64)).await;
}

fn now_ms() -> u32 {
    io_local_hal::time::now_ms() as u32
}

/// Whether the saved settings have been read for the compass (they can be read only once
/// the storage chip is free), and when that was last tried.
static LOADED: AtomicBool = AtomicBool::new(false);
static LOAD_TRIED_MS: AtomicU32 = AtomicU32::new(0);
static LOAD_TRIES: AtomicU32 = AtomicU32::new(0);
/// After this many tries a second apart it is said once, and tried only every half minute.
const LOAD_TRIES_SOON: u32 = 30;

/// Whether the compass is to be read with the display asleep: a set-up from the phone is in
/// progress, or the phone has just asked for the heading.
pub fn setup_active() -> bool {
    RUNNING.load(Relaxed) && SETUP.lock(|setup| setup.borrow().active(now_ms()))
}

/// The heading for the display: whole degrees, and whether from true north. `None` unless the
/// compass is set up and was read in the last three seconds.
pub fn heading() -> Option<(u16, bool)> {
    if !RUNNING.load(Relaxed) {
        return None;
    }
    let (deg, true_north) = SETUP.lock(|setup| setup.borrow().heading_now(now_ms()))?;
    Some(((libm::roundf(deg) as i32).rem_euclid(360) as u16, true_north))
}

/// Whether the set-up has been done (or its result taken up): there is a way the head faces.
pub fn set_up() -> bool {
    RUNNING.load(Relaxed) && SETUP.lock(|setup| setup.borrow().calibration().is_some_and(|kept| kept.forward.is_some()))
}

/// `[MAG] saved fit=(x,y,z) r=R map=(x,y,z) north=true|magnetic trim=T (from ...)`: what is kept.
#[inline(never)]
fn say_saved(kept: Option<Calibration>, north: (Option<f32>, f32)) {
    struct Three(Option<[f32; 3]>, u8);
    impl core::fmt::Display for Three {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            match self.0 {
                Some(v) => write!(f, "({},{},{})", Places(v[0], self.1), Places(v[1], self.1), Places(v[2], self.1)),
                None => f.write_str("none"),
            }
        }
    }
    // The declination itself is not said: it tells roughly where on the earth the glasses are.
    let north_is = if north.0.is_some() { "true" } else { "magnetic" };
    match kept {
        Some(kept) => log_println!(
            "[MAG] saved fit={} r={} map={} north={} trim={} ({})",
            Three(Some(kept.centre), 1),
            Places(kept.radius, 1),
            Three(kept.forward, 3),
            north_is,
            Places(north.1, 1),
            kept.source.as_str()
        ),
        None => log_println!("[MAG] saved fit=none map=none north={} trim={} (nothing in the store)", north_is, Places(north.1, 1)),
    }
}

/// Read the saved settings for the compass, once they can be read: at the start, and if the
/// storage chip was busy then, again each second until it is not. What the phone or a set-up
/// has given meanwhile is not replaced by what was saved.
fn load() {
    if LOADED.load(Relaxed) {
        return;
    }
    let now_ms = now_ms();
    let tried_ms = LOAD_TRIED_MS.load(Relaxed);
    let tries = LOAD_TRIES.load(Relaxed);
    let every_ms = if tries < LOAD_TRIES_SOON { 1_000 } else { 30_000 };
    if tried_ms != 0 && now_ms.wrapping_sub(tried_ms) < every_ms {
        return;
    }
    LOAD_TRIED_MS.store(now_ms.max(1), Relaxed);
    if !crate::saved::readable() {
        if LOAD_TRIES.fetch_add(1, Relaxed) + 1 == LOAD_TRIES_SOON {
            log_println!("[MAG] saved: not read, the saved settings cannot be read yet; tried again every half minute");
        }
        return;
    }
    let saved = crate::saved::compass_load()
        .and_then(|saved| Calibration::checked(saved.centre, saved.radius, saved.forward, Source::Store));
    let north = crate::saved::north_load();
    LOADED.store(true, Relaxed);
    let (kept, north) = SETUP.lock(|setup| {
        let mut setup = setup.borrow_mut();
        if let Some(saved) = saved.filter(|_| setup.calibration().is_none()) {
            setup.restore(saved);
        }
        if let Some((declination, trim)) = north {
            // Only what the phone has not already sent since the start.
            let (now_declination, now_trim) = setup.north();
            setup.set_north(declination.filter(|_| now_declination.is_none()), Some(trim).filter(|_| now_trim == 0.0), false);
        }
        (setup.calibration(), setup.north())
    });
    say_saved(kept, north);
}

/// Hand to the saved settings whatever has changed in what is kept, and say it.
fn keep() {
    let (changed, north_changed, north) = SETUP.lock(|setup| {
        let mut setup = setup.borrow_mut();
        (setup.take_changed(), setup.take_north_changed(), setup.north())
    });
    if let Some(kept) = changed {
        crate::saved::compass_save(&crate::saved::CompassSaved { centre: kept.centre, radius: kept.radius, forward: kept.forward });
    }
    if north_changed {
        crate::saved::north_save(north.0, north.1);
    }
    if changed.is_some() || north_changed {
        let kept = SETUP.lock(|setup| setup.borrow().calibration());
        say_saved(kept, north);
    }
}

/// The phone's link: do what `meta` asks (`io_local_imu::mag_setup::Setup::link`) and write
/// how the compass stands. Without a compass being read the answer is `{"ok":0,"err":"none"}`.
pub fn link(meta: &[u8], json: &mut heapless::String<192>, data: &mut heapless::String<400>) {
    if !RUNNING.load(Relaxed) {
        json.clear();
        let _ = json.push_str("{\"ok\":0,\"err\":\"none\"}");
        return;
    }
    // So that the phone is never told "nothing is kept" only because nothing was read yet.
    load();
    let now_ms = now_ms();
    let (mount, _) = io_local_imu::MountMatrix::read_factory_euler_deg();
    let asked = SETUP.lock(|setup| {
        let mut setup = setup.borrow_mut();
        let asked = setup.link(meta, now_ms);
        setup.answer(now_ms, mount, json, data);
        asked
    });
    if let Some(code) = asked.step {
        log_println!("[MAG] set-up: step {} asked from the phone", code);
    }
    if asked.refused {
        log_println!("[MAG] from the phone: numbers out of range, not taken");
    }
    keep();
}

fn say_hold(hold: &Hold) {
    log_println!(
        "[MAG] hold {} t={}s len={}s raw=({},{},{}) acc=({},{},{})",
        hold.number,
        hold.start_s,
        hold.len_s,
        Places(hold.field[0], 1),
        Places(hold.field[1], 1),
        Places(hold.field[2], 1),
        Places(hold.accel[0], 3),
        Places(hold.accel[1], 3),
        Places(hold.accel[2], 3)
    );
}

/// A mark: its pose (1 north, 2 east, 3 south, 4 west, 5 looking down, 6 leaning right), the
/// means as read, and the scatter of the field (microtesla) and of the accelerometer (g).
fn say_mark(pose: usize, mark: &Mark, kept: bool) {
    log_println!(
        "[MAG] mark {} raw=({},{},{}) acc=({},{},{}) sd=({},{}) n={}{}",
        pose,
        Places(mark.field[0], 1),
        Places(mark.field[1], 1),
        Places(mark.field[2], 1),
        Places(mark.accel[0], 3),
        Places(mark.accel[1], 3),
        Places(mark.accel[2], 3),
        Places(mark.field_sd, 1),
        Places(mark.accel_sd, 3),
        mark.n,
        if kept { "" } else { " NOT KEPT: not held still" }
    );
}

/// A check's error, or "-" for a check not made.
struct Check(Option<f32>);

impl core::fmt::Display for Check {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(off) => write!(f, "{}", Places(off, 1)),
            None => f.write_str("-"),
        }
    }
}

/// The mapping: the way the head faces in the sensors' axes, whether the turn is mirrored, how
/// far each of north, east, south, west is off (degrees), the dip and its spread over the
/// marks, how far the two checks read from north, whether it is believed, and which two
/// directions look as if they were faced the wrong way round (`swap=EW`, `NS`, or `-`).
fn say_map(map: &Mapping) {
    log_println!(
        "[MAG] map fwd=({},{},{}) mirrored={} res=({},{},{},{}) dip={} spread={} chk=({},{}) ok={} swap={}",
        Places(map.forward[0], 3),
        Places(map.forward[1], 3),
        Places(map.forward[2], 3),
        map.mirrored as u8,
        Places(map.residual_deg[0], 1),
        Places(map.residual_deg[1], 1),
        Places(map.residual_deg[2], 1),
        Places(map.residual_deg[3], 1),
        Places(map.dip_deg, 1),
        Places(map.dip_spread_deg, 1),
        Check(map.check_deg[0]),
        Check(map.check_deg[1]),
        map.believed() as u8,
        map.swap.map_or("-", |swap| swap.as_str())
    );
}

/// The compass's lines of each minute: the fit, the marks of the set-up (six at most) or,
/// before any, the holds (twelve at most), and the mapping. Nothing if the compass has not
/// given a reading.
pub fn say_minute() {
    // Copied out first: nothing is printed with the lock held.
    let (holds, marks, fit, mapping, samples) = SETUP.lock(|setup| {
        let setup = setup.borrow();
        (*setup.holds(), *setup.marks(), setup.fit(), setup.mapping(), setup.samples().len())
    });
    if samples == 0 {
        return;
    }
    match fit {
        // c: the fitted centre (the offset). r: the radius. rms: how far the readings used are
        // from the sphere. n: readings used, of how many kept. ok: whether it is believed.
        Some(fit) => log_println!(
            "[MAG] fit c=({},{},{}) r={} rms={} n={} of {} ok={}",
            Places(fit.centre[0], 1),
            Places(fit.centre[1], 1),
            Places(fit.centre[2], 1),
            Places(fit.radius, 1),
            Places(fit.rms, 1),
            fit.n,
            samples,
            fit.believed() as u8
        ),
        None => log_println!("[MAG] fit none n=0 of {}", samples),
    }
    if marks.iter().any(|mark| mark.is_some()) {
        for (at, mark) in marks.iter().enumerate() {
            if let Some(mark) = mark {
                say_mark(at + 1, mark, true);
            }
        }
    } else {
        for hold in holds.kept() {
            say_hold(hold);
        }
    }
    if let Some(map) = mapping {
        say_map(&map);
    }
}

pub struct Compass {
    /// The chip, while it is being used: `None` if there is none, if it did not start, or after
    /// it failed too often.
    bus: Option<Mmc5603Bus>,
    /// What the accelerometer last read, in the motion sensor's own axes, in g.
    gravity: [f32; 3],
    /// When the last reading was asked for, and when the line was last said.
    asked_ms: u32,
    said_ms: u32,
    failures: u8,
}

impl Compass {
    /// Start the chip if the look found an MMC5603NJ: once, and if that fails it is said and
    /// the chip is left alone for the rest of this run.
    pub async fn start(found: MagProbe) -> Self {
        let mut compass = Self { bus: None, gravity: [0.0; 3], asked_ms: 0, said_ms: 0, failures: 0 };
        if !matches!(found, MagProbe::Answered { id: MAG_PRODUCT_ID_MMC5603NJ, .. }) {
            return compass;
        }
        let mut bus = Mmc5603Bus::new();
        match mag::init(&mut bus, wait).await {
            Ok(()) => {
                log_println!("[MAG] started: a reading a second while the display is on");
                compass.asked_ms = now_ms().wrapping_sub(1_000);
                compass.bus = Some(bus);
                RUNNING.store(true, Relaxed);
                // What was saved at an earlier start, if the store can be read this early.
                load();
            }
            Err(error) => {
                if let MagError::WrongId(id) = error {
                    log_println!("[MAG] not started: product ID 0x{:02X} after the reset; left alone until the next start", id);
                } else {
                    log_println!("[MAG] not started: {}; left alone until the next start", error.as_str());
                }
                crate::power_log::compass_stopped(false);
            }
        }
        compass
    }

    /// What the accelerometer just read (g, the motion sensor's own axes, nothing changed).
    pub fn gravity(&mut self, accel_g: [f32; 3]) {
        self.gravity = accel_g;
    }

    /// Call each time round while the display is on and the glasses are open, or while a
    /// set-up is in progress ([`setup_active`]); never otherwise. Does nothing until the next
    /// reading is due: a second after the last, or sooner during a step of the set-up.
    pub async fn step(&mut self, now_ms: u32) {
        let Some(bus) = self.bus.as_mut() else {
            return;
        };
        let every_ms = SETUP.lock(|setup| setup.borrow().every_ms());
        if now_ms.wrapping_sub(self.asked_ms) < every_ms {
            return;
        }
        // Before any heading is worked out: the saved settings, if they could not be read yet.
        load();
        self.asked_ms = now_ms;
        let field = match mag::measure(bus, wait).await {
            Ok(reading) => reading.microtesla(),
            Err(error) => {
                self.failures += 1;
                if self.failures >= FAILURES_ALLOWED {
                    log_println!(
                        "[MAG] stopped: {} readings failed one after another, the last: {}; left alone until the next start",
                        self.failures,
                        error.as_str()
                    );
                    self.bus = None;
                    RUNNING.store(false, Relaxed);
                    crate::power_log::compass_stopped(true);
                }
                return;
            }
        };
        self.failures = 0;
        let gravity = self.gravity;
        let fed = SETUP.lock(|setup| setup.borrow_mut().feed(now_ms, field, gravity));
        if fed.fit_due {
            // The fit is made on a copy, outside the lock: it is the one long sum here.
            let samples = SETUP.lock(|setup| setup.borrow().samples());
            let fit = samples.fit();
            SETUP.lock(|setup| setup.borrow_mut().set_fit(fit));
        }
        // A set-up's result (the turning in the hand, the fourth direction) is saved here.
        keep();
        if let Some(hold) = fed.new_hold {
            say_hold(&hold);
        }
        if let Some((pose, mark, kept)) = fed.mark {
            say_mark(pose as usize, &mark, kept);
            if let Some(map) = SETUP.lock(|setup| setup.borrow().mapping()) {
                say_map(&map);
            }
        }
        let heading = fed.heading.map(|deg| (libm::roundf(deg) as i32).rem_euclid(360) as u32);
        crate::power_log::compass_read(field, heading, now_ms);
        if now_ms.wrapping_sub(self.said_ms) >= SAY_EVERY_MS {
            self.said_ms = now_ms;
            // x, y, z: the reading as it came, the chip's axes. |B|: its strength with the
            // offset taken away. acc: the accelerometer, the motion sensor's axes, in g.
            // off: the offset in use. cal: 2 the fitted offset, 1 the middle of least and
            // most, 0 neither is believed. heading: only once the set-up's mapping is believed.
            log_println!(
                "[MAG] x={} y={} z={} uT |B|={} acc=({},{},{}) off=({},{},{}) cal={} heading={}",
                Places(field[0], 1),
                Places(field[1], 1),
                Places(field[2], 1),
                Places(fed.strength, 1),
                Places(gravity[0], 3),
                Places(gravity[1], 3),
                Places(gravity[2], 3),
                Places(fed.offset[0], 1),
                Places(fed.offset[1], 1),
                Places(fed.offset[2], 1),
                fed.cal,
                Heading(heading, fed.true_north)
            );
        }
    }
}

/// The heading as the line says it.
struct Heading(Option<u32>, bool);

impl core::fmt::Display for Heading {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(deg) => write!(f, "{} ({})", deg, if self.1 { "true north" } else { "magnetic" }),
            None => f.write_str("- (unmapped)"),
        }
    }
}
