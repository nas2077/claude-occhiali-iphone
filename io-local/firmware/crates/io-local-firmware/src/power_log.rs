//! What the glasses spend: how much of the time the processor sleeps, and what the batteries
//! say they give. One line a minute, so that a day on one setting can be set beside a day on
//! another. Nothing here changes how the glasses run: the sleep is the same `wfe` the
//! executor's own loop does, timed, and the batteries are only read.

use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed};

use io_local_hal::log_println;
use io_local_sensors::power::BatteryDrain;

/// Time spent asleep, in ticks of the 6 MHz counter (it comes round every 715 s; only
/// differences over a minute are used), and how many times the processor went to sleep.
static ASLEEP_TICKS: AtomicU32 = AtomicU32::new(0);
static SLEEPS: AtomicU32 = AtomicU32::new(0);
/// Both batteries' smoothed current together, tenths of a milliamp, as last read; and whether
/// it has been read at all.
static BATTERY_TENTH_MA: AtomicI32 = AtomicI32::new(0);
static BATTERY_READ: AtomicBool = AtomicBool::new(false);
/// How many times it has been read.
static BATTERY_READS: AtomicU32 = AtomicU32::new(0);

/// What the look for a compass at the start found (`MagProbe::to_bits`; 0 before the look), and
/// which motion sensor is in use: its kind (0 not known yet, else 1 + its place in `IMU_KINDS`)
/// and what its identity register read. Kept so that they can be said again each minute: the
/// log holds about a minute, and the lines said at the start are gone from it soon after.
static MAG_FOUND: AtomicU32 = AtomicU32::new(0);
static IMU_KIND: AtomicU32 = AtomicU32::new(0);
static IMU_ID: AtomicU32 = AtomicU32::new(0);
const IMU_KINDS: [io_local_imu::ImuKind; 4] = [
    io_local_imu::ImuKind::Icm45608,
    io_local_imu::ImuKind::Lsm6dsr,
    io_local_imu::ImuKind::Simulated,
    io_local_imu::ImuKind::None,
];

/// The compass's last reading, to be said with the line above each minute: the field on its
/// three axes in tenths of a microtesla (the chip's own axes), the heading in whole degrees
/// (below zero: none yet, see `compass.rs`), and when (ms). `MAG_STATE`: 0 no reading
/// yet, 1 a reading is kept, 2 the chip did not start, 3 it was stopped after failing.
static MAG_FIELD: [AtomicI32; 3] = [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)];
static MAG_HEADING: AtomicI32 = AtomicI32::new(-1);
static MAG_AT_MS: AtomicU32 = AtomicU32::new(0);
static MAG_STATE: AtomicU32 = AtomicU32::new(0);

/// Remember the compass's last reading (microtesla) and heading.
pub fn compass_read(field_ut: [f32; 3], heading_deg: Option<u32>, now_ms: u32) {
    for (kept, part) in MAG_FIELD.iter().zip(field_ut) {
        kept.store(libm::roundf(part * 10.0) as i32, Relaxed);
    }
    MAG_HEADING.store(heading_deg.map_or(-1, |deg| deg as i32), Relaxed);
    MAG_AT_MS.store(now_ms, Relaxed);
    MAG_STATE.store(1, Relaxed);
}

/// Remember that the compass is not being used: it did not start, or (`after_failures`) it was
/// stopped after readings failed.
pub fn compass_stopped(after_failures: bool) {
    MAG_STATE.store(if after_failures { 3 } else { 2 }, Relaxed);
}

/// The compass's part of the sensors line.
struct CompassSaid;

impl core::fmt::Display for CompassSaid {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match MAG_STATE.load(Relaxed) {
            1 => {
                write!(
                    f,
                    "; compass last x={} y={} z={} uT heading=",
                    Tenths(MAG_FIELD[0].load(Relaxed)),
                    Tenths(MAG_FIELD[1].load(Relaxed)),
                    Tenths(MAG_FIELD[2].load(Relaxed))
                )?;
                match MAG_HEADING.load(Relaxed) {
                    deg if deg >= 0 => write!(f, "{}", deg)?,
                    _ => f.write_str("- (unmapped)")?,
                }
                let ago_s = (io_local_hal::time::now_ms() as u32).wrapping_sub(MAG_AT_MS.load(Relaxed)) / 1000;
                write!(f, ", {} s ago", ago_s)
            }
            2 => f.write_str("; compass not started"),
            3 => f.write_str("; compass stopped after failed readings"),
            _ => Ok(()),
        }
    }
}

/// What the motion sensor is doing: 0 running, 1 asleep for the folded rest, 2 running through
/// a folded rest because it would not be put to sleep.
static MOTION_SENSOR: AtomicU32 = AtomicU32::new(0);

/// The motion task says what the motion sensor is doing now, for the sensors line.
pub fn motion_sensor(state: u32) {
    MOTION_SENSOR.store(state, Relaxed);
}

/// Remember which motion sensor is in use and what the look for a compass found.
pub fn sensors_found(kind: io_local_imu::ImuKind, who_am_i: u8, mag: io_local_imu::mag_probe::MagProbe) {
    let place = IMU_KINDS.iter().position(|known| *known == kind).unwrap_or(3);
    IMU_KIND.store(place as u32 + 1, Relaxed);
    IMU_ID.store(who_am_i as u32, Relaxed);
    MAG_FOUND.store(mag.to_bits(), Relaxed);
}

/// Say it, in one line; nothing before the look has been made.
pub fn say_sensors() {
    let Some(mag) = io_local_imu::mag_probe::MagProbe::from_bits(MAG_FOUND.load(Relaxed)) else {
        return;
    };
    let kind = IMU_KINDS[(IMU_KIND.load(Relaxed).saturating_sub(1) as usize).min(3)];
    let state = match MOTION_SENSOR.load(Relaxed) {
        1 => "asleep (folded rest)",
        2 => "running (would not sleep for the folded rest)",
        _ => "running",
    };
    // The factory's mount angles of the motion sensor, as read at the start (`[IMU] mount=`).
    let (mount, from_factory) = io_local_imu::MountMatrix::read_factory_euler_deg();
    log_println!(
        "{}; motion sensor {} who_am_i=0x{:02X} {} mount=({},{},{}) factory={}{}",
        mag,
        kind.as_str(),
        IMU_ID.load(Relaxed),
        state,
        io_local_hal::uart::Places(mount[0], 2),
        io_local_hal::uart::Places(mount[1], 2),
        io_local_hal::uart::Places(mount[2], 2),
        from_factory,
        CompassSaid
    );
    crate::compass::say_minute();
}

/// Sleep until something happens: an interrupt, or a task woken from one. What the executor
/// does between events, with the time it took added up. (The time includes the interrupt that
/// ended the sleep, which runs before this returns.)
#[inline]
pub fn sleep_until_event() {
    let before = io_local_hal::time::fast_ticks_low();
    // power: a trial (deep.rs), only while the glasses are in deep sleep folded: the same
    // wait, asked of the chip as its deep one. The time the counter stood still counts as sleep.
    let stopped_ms = if crate::deep::clock_may_stop() {
        crate::deep::idle()
    } else {
        // SAFETY: `wfe` only waits; a wake-up that came first is remembered by the processor
        // and ends the wait at once.
        unsafe { core::arch::asm!("wfe", options(nomem, nostack, preserves_flags)) };
        0
    };
    ASLEEP_TICKS.fetch_add(
        io_local_hal::time::fast_ticks_low().wrapping_sub(before).wrapping_add(stopped_ms.wrapping_mul(6_000)),
        Relaxed,
    );
    SLEEPS.fetch_add(1, Relaxed);
}

/// Where the sleep counts stand, to be given back to [`say`] a minute later.
pub fn mark() -> (u32, u32) {
    (ASLEEP_TICKS.load(Relaxed), SLEEPS.load(Relaxed))
}

/// Both batteries' current together in tenths of a milliamp (below zero: the glasses run on
/// them), once it has been read.
pub fn battery_tenth_ma() -> Option<i32> {
    BATTERY_READ.load(Relaxed).then(|| BATTERY_TENTH_MA.load(Relaxed))
}

/// The same with how many times it has been read, so that each reading can be told apart.
pub fn battery_reading() -> (u32, i32) {
    (BATTERY_READS.load(Relaxed), BATTERY_TENTH_MA.load(Relaxed))
}

/// Tenths, written as "12.3" or "-0.4".
pub struct Tenths(pub i32);

impl core::fmt::Display for Tenths {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let size = self.0.unsigned_abs();
        write!(f, "{}{}.{}", if self.0 < 0 { "-" } else { "" }, size / 10, size % 10)
    }
}

/// The line: how the last `ms` went since `since` (from [`mark`]), and what the batteries say.
pub fn say(ms: u64, since: (u32, u32), left: Option<BatteryDrain>, right: Option<BatteryDrain>, power: bool) {
    crate::deep::say_last_rest();
    say_sensors();
    let (ticks, sleeps) = mark();
    let asleep_ms = ticks.wrapping_sub(since.0) as u64 / 6_000;
    let share = (asleep_ms * 1000 / ms.max(1)).min(1000) as i32;
    let one = |battery: Option<BatteryDrain>| battery.unwrap_or_default();
    let both = one(left).tenth_ma + one(right).tenth_ma;
    if left.is_some() || right.is_some() {
        BATTERY_TENTH_MA.store(both, Relaxed);
        BATTERY_READ.store(true, Relaxed);
        BATTERY_READS.fetch_add(1, Relaxed);
    }
    log_println!(
        "[PWR] last {} s: the processor slept {}% of the time in {} sleeps; batteries {} mA together (left {} right {}, smoothed by the gauges, below zero is out of the battery), {} + {} mAh left{}{}; power {}; boost converter (chip 75) register 02 at the start: {}; panels' last temperature: {}",
        ms / 1000,
        Tenths(share),
        sleeps.wrapping_sub(since.1),
        Tenths(both),
        Tenths(one(left).tenth_ma),
        Tenths(one(right).tenth_ma),
        Tenths(one(left).tenth_mah as i32),
        Tenths(one(right).tenth_mah as i32),
        if left.is_none() { "; the left battery did not answer" } else { "" },
        if right.is_none() { "; the right battery did not answer" } else { "" },
        if power { "connected" } else { "not connected" },
        io_local_sensors::power::boost_floor_seen(),
        crate::display_care::PanelsSaid
    );
}
