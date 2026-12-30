//! What the battery-powered chips hold, kept once and compared at each start: the glasses' side of
//! `io_local_sensors::held`, which has what is in the record and when it is taken.
//!
//! It is run from the sensors task, which has the batteries' bus: once a start, from 90 seconds on,
//! with the display on. It only reads the chips, one a turn with other tasks in between. The
//! record goes into the saved settings, and Lens can read it from there (diagnostics kind 51).

use core::fmt::Write as _;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

use io_local_bt::link_service::MIC_CLIP_CHUNK;
use io_local_hal::i2c::{BesI2c, I2cBus};
use io_local_hal::{ispi, log_println};
use io_local_sensors::care::{Gauge, SIDES};
use io_local_sensors::held::{BYTES, CHIPS, Compared, Due, GAUGE_UNDER_STOCK, Place, Record, Unusable, VERSION, Watch, stored_sum};
use io_local_sensors::SensorHub;

use crate::events::{FAST_OTA_ACTIVE, SCREEN_ACTIVE_ATOMIC};

/// The owner has asked for what the chips hold now to be kept.
static ASKED: AtomicBool = AtomicBool::new(false);
/// How it stands, as the phone is told (`io_local_bt::link_service::HELD_KIND`).
static STATE: AtomicU8 = AtomicU8::new(0);
static DIFFER: AtomicU8 = AtomicU8::new(0);

const SAME: u8 = 1;
const DIFFERS: u8 = 2;
const TAKEN: u8 = 3;
const FAILED: u8 = 4;

/// The words [`io_local_sensors::held::GAUGE`], as the log shows them.
struct Words([u16; 8]);

impl core::fmt::Display for Words {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.0.iter().try_for_each(|word| write!(f, " {word:04X}"))
    }
}

#[inline(never)]
fn read(hub: &mut SensorHub, place: Place) -> Option<u16> {
    let bus = BesI2c::new(I2cBus::Bus2);
    match place {
        Place::Pmu(reg) => ispi::try_read_reg(ispi::SLAVE_PMU, reg),
        Place::Panel(reg) => bus.read_reg(0x70, reg).ok().map(u16::from),
        Place::Boost(reg) => bus.read_reg(0x75, reg).ok().map(u16::from),
        Place::Gauge(side, reg) => hub.with_gauge(side as usize, |gauge| gauge.read(reg).ok()),
        Place::Stored(side) => hub.with_gauge(side as usize, |gauge| stored_sum(gauge)),
    }
}

pub struct Look {
    watch: Watch,
    now: Record,
    /// The next of [`CHIPS`] to read.
    chip: usize,
}

impl Look {
    pub const fn new() -> Self {
        Self { watch: Watch::new(), now: Record::new(), chip: 0 }
    }

    /// Each turn of the sensors task: nothing, but for once in a start or when the owner asks. Then
    /// one chip a turn (a few milliseconds each), and at the turn after the last what comes of it.
    pub fn step(&mut self, hub: &mut SensorHub, usual: bool) {
        let now_ms = io_local_hal::time::now_ms();
        let good = usual && SCREEN_ACTIVE_ATOMIC.load(Relaxed) && !FAST_OTA_ACTIVE.load(Relaxed);
        let due = self.watch.due(now_ms, good, ASKED.load(Relaxed));
        if due == Due::Nothing {
            // Begun again from the first chip if the display goes off half-way.
            self.chip = 0;
        } else if self.chip < CHIPS.len() {
            if self.chip == 0 {
                self.now = Record::new();
            }
            self.now.read_chip(self.chip, &mut |place| read(hub, place));
            self.chip += 1;
        } else {
            self.chip = 0;
            self.finish(hub, due, now_ms);
        }
    }

    #[inline(never)]
    fn finish(&mut self, hub: &mut SensorHub, due: Due, now_ms: u64) {
        let now = &mut self.now;
        // Which of stock's own settings the battery chips still have: read only, never put back.
        log_println!(
            "[HELD] 01 02 03 0B AB AC 28 2A: L{}, R{}, under stock{}",
            Words(now.gauge(0)), Words(now.gauge(1)), Words(GAUGE_UNDER_STOCK)
        );
        if due == Due::Keep {
            let taken = now.whole();
            if taken {
                crate::saved::held_save(now);
                DIFFER.store(0, Relaxed);
            }
            log_println!("[HELD] taken and kept: {}", taken);
            STATE.store(if taken { TAKEN } else { FAILED }, Relaxed);
            if self.watch.kept(now_ms, taken) {
                ASKED.store(false, Relaxed);
            }
            return;
        }
        let loaded = crate::saved::held_load();
        self.watch.loaded(now_ms, loaded.as_ref().map(Result::is_ok));
        let Some(Ok(kept)) = loaded else {
            log_println!(
                "[HELD] {}",
                match loaded {
                    None => "the settings store does not read now",
                    Some(Err(Unusable::Nothing)) => "nothing kept yet",
                    _ => "the kept record is no good",
                }
            );
            STATE.store(if loaded.is_none() { FAILED } else { 0 }, Relaxed);
            return;
        };
        log_println!("[HELD] {}", Compared(&kept, now));
        let (mut differ, mut stored) = (0u8, [false; 2]);
        kept.compare(now, &mut |place, _, _| {
            differ = differ.saturating_add(1);
            if let Place::Stored(side) = place {
                stored[side as usize] = true;
            }
        });
        DIFFER.store(differ, Relaxed);
        STATE.store(if differ > 0 { DIFFERS } else { SAME }, Relaxed);
        if differ > 0 {
            io_local_display::supplies::tell();
            // Only a sum of a battery chip's stored words is kept: all of them, if that differs.
            for side in 0..2 {
                if stored[side] {
                    crate::radio_try::battery(hub, side, SIDES[side]);
                }
            }
        }
    }
}

/// For the phone: how it stands, and the kept record into `data`.
pub fn answer(keep: bool, json: &mut heapless::String<192>, data: &mut [u8; MIC_CLIP_CHUNK]) -> usize {
    if keep {
        ASKED.store(true, Relaxed);
    }
    let Some(kept) = crate::saved::held_load() else {
        let _ = json.push_str("{\"ok\":0,\"err\":\"busy\"}");
        return 0;
    };
    let _ = write!(
        json,
        "{{\"ok\":1,\"v\":{},\"st\":{},\"diff\":{},\"asked\":{}}}",
        VERSION,
        STATE.load(Relaxed),
        DIFFER.load(Relaxed),
        ASKED.load(Relaxed) as u8
    );
    match kept {
        Ok(mut kept) => {
            data[..BYTES].copy_from_slice(kept.sealed());
            BYTES
        }
        Err(_) => 0,
    }
}
