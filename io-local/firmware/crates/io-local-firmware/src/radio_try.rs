//! From Lens's Maintenance (diagnostics kind 37): the reading of radio and battery values, and
//! stock's two radio settings, each to be tried for one start of the glasses. What is read and
//! what is tried are in `io_local_bt::radio_probe`, `io_local_sensors::battery_probe` and
//! `io_local_bt::radio_trial`; this is the glasses' side of them.

use core::fmt::Write as _;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};

use embassy_time::{Duration, Timer};
use io_local_bt::RadioAsked;
use io_local_bt::radio_probe::{self, Peek};
use io_local_bt::radio_trial::{self, Choice, Note};
use io_local_hal::{ispi, log_println};
use io_local_pac::{mem, read32, write32};
use io_local_sensors::{SensorHub, battery_probe};

/// The choice for the next start: two words of retained RAM that nothing else uses (`kept` has
/// the list). Never in the storage chip.
struct Kept;
const NOTE: u32 = mem::BOOT_RECORD_ADDR + 0x1860;

impl Note for Kept {
    fn get(&self) -> [u32; 2] {
        // SAFETY: two words of retained RAM kept for this.
        unsafe { [read32(NOTE), read32(NOTE + 4)] }
    }

    fn set(&mut self, words: [u32; 2]) {
        // SAFETY: as above. That RAM is not cached: it is there before anything else is done.
        unsafe {
            write32(NOTE, words[0]);
            write32(NOTE + 4, words[1]);
        }
        cortex_m::asm::dsb();
    }
}

/// What this start uses.
static NOW: AtomicU8 = AtomicU8::new(0);
static RESTART: AtomicBool = AtomicBool::new(false);
/// The reading: 0 not asked for since the start, 1 asked for or under way, 2 done.
static PROBE: AtomicU8 = AtomicU8::new(0);
static LINES: AtomicU32 = AtomicU32::new(0);

/// Before the radio is started: what to try this time. The note is wiped by then.
pub fn take() -> Choice {
    let choice = radio_trial::take(&mut Kept);
    NOW.store(choice.bits(), Relaxed);
    choice
}

pub fn answer(asked: RadioAsked, updating: bool, json: &mut heapless::String<192>) {
    if asked.lead.is_some() || asked.gain.is_some() {
        let was = radio_trial::chosen(&Kept);
        let now = radio_trial::choose(&mut Kept, asked.lead, asked.gain);
        if now != was {
            log_println!(
                "[BT] trial: for the next start only, stock's FC71 {}, stock's receive gain {}",
                if now.lead { "on" } else { "off" },
                if now.gain { "on" } else { "off" }
            );
        }
    }
    if asked.probe && !updating && PROBE.swap(1, Relaxed) != 1 {
        crate::rest::nudge();
    }
    let next = radio_trial::chosen(&Kept);
    let mut refused = "";
    if asked.restart {
        // Until io-local has run for a minute a restart would start the maker's firmware.
        refused = if !next.any() {
            "none"
        } else if updating {
            "update"
        } else if io_local_boot::boot_latch_armed() != Some(true) {
            "soon"
        } else {
            RESTART.store(true, Relaxed);
            ""
        };
    }
    let _ = write!(
        json,
        "{{\"ok\":1,\"probe\":{},\"lines\":{},\"next\":{},\"now\":{}",
        PROBE.load(Relaxed),
        LINES.load(Relaxed),
        next.bits(),
        NOW.load(Relaxed)
    );
    if !refused.is_empty() {
        let _ = write!(json, ",\"no\":\"{refused}\"");
    }
    let _ = json.push('}');
}

/// After a message has been answered: the restart, if one was asked for.
pub async fn restart_if_asked(bt: &mut io_local_bt::BtController) {
    if !RESTART.swap(false, Relaxed) {
        return;
    }
    log_println!("[BT] trial: restarting, as the phone asked");
    // The answer leaves first, then the link is ended, as before an update's restart.
    Timer::after(Duration::from_millis(150)).await;
    crate::black_box::note(io_local_bt::black_box::What::RestartAsked, 0);
    bt.hang_up().await;
    crate::saved::flush("a restart");
    crate::charge_feed::poke();
    io_local_boot::soc_reset(false);
}

struct Chip;

impl Peek for Chip {
    fn word(&mut self, addr: u32) -> Option<u32> {
        io_local_boot::probe_read32(addr)
    }

    fn pmu(&mut self, reg: u16) -> Option<u16> {
        ispi::try_read_reg(ispi::SLAVE_PMU, reg)
    }
}

/// All that one battery's chip holds, into the log: how many lines.
#[inline(never)]
pub fn battery(hub: &mut SensorHub, side: usize, name: &str) -> u32 {
    hub.with_gauge(side, |gauge| battery_probe::read(name, gauge, |line| log_println!("{}", line)))
}

/// Each turn of the sensors task, which has the batteries' bus: the reading, if asked for.
/// Other tasks run between its parts, the one that keeps the batteries charging among them; it
/// is not called from here, because it writes to their chips and this only reads.
pub async fn read_if_asked(hub: &mut SensorHub) {
    if PROBE.load(Relaxed) != 1 {
        return;
    }
    let say = |line: &str| log_println!("{}", line);
    let mut lines = radio_probe::read(&mut Chip, io_local_bt::hci::controller_may_be_asleep(), say);
    for (side, name) in io_local_sensors::care::SIDES.into_iter().enumerate() {
        Timer::after(Duration::from_millis(5)).await;
        lines += battery(hub, side, name);
    }
    LINES.store(lines, Relaxed);
    PROBE.store(2, Relaxed);
}
