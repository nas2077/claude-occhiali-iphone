//! The microphone's reader: what takes samples out of the codec for listening (`mic_live`).
//!
//! The codec's FIFO holds eight samples: half a millisecond. A task that takes turns with the
//! others cannot empty it that often, so while the microphone is open the FIFO is emptied from
//! an interrupt: a second, tiny executor that runs above every ordinary task, with one task that
//! wakes eight thousand times a second, takes what is waiting and goes back to sleep. It uses the
//! time driver the firmware already has and an interrupt line nothing else uses (76; the codec's
//! own interrupts stay masked). Or the DMA unit reads it, where that was found to deliver
//! (`io_local_hal::mic_dma`).
//!
//! What is taken goes into a ring of samples that the listening task takes frames from.
//! (The file is named for the microphone test's clips, which it once recorded as well.)

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};

use embassy_executor::InterruptExecutor;
use embassy_time::{Duration, Timer};
use io_local_boot::probe_read32 as word;
use io_local_hal::log_println;
use io_local_hal::mic;
use io_local_hal::mic_dma::{self, Run, Tried};
use io_local_hal::mic_stream;
use io_local_hal::probe;
use io_local_hal::time::{delay_us, fast_ticks_low, now_us};

use crate::mic_capture::Registers;

/// How often the FIFO is emptied from the interrupt: two ticks of the 16 kHz clock the time
/// driver's alarm counts (anything from 62 to 125 us rounds up to two). At 16 kHz two samples
/// arrive in that time, and the FIFO holds eight.
const DRAIN_EVERY_US: u64 = 110;
/// The interrupt line the second executor runs on. Nothing in io-local enables it; the part of
/// the chip that would raise it (audio from the DSP core) is never started.
const DRAIN_IRQ: u16 = 76;
/// The word taken to be the FIFO's level (0 to 8 on the glasses), and its sticky flags
/// (bit 0: it overflowed; bit 8: it was read while empty).
const FIFO_LEVEL: u32 = mic::CODEC + 0x714;
const FIFO_FLAGS: u32 = mic::CODEC + 0x70C;
const FIFO_DEPTH: u32 = 8;

const NONE: u8 = 0;
/// The microphone is being read.
const RECORDING: u8 = 1;
/// An update began: the reader stops.
const GONE: u8 = 4;

/// The ring of samples between the interrupt and the listening task: half a second.
const PCM_SAMPLES: usize = 8192;
static mut PCM: [i16; PCM_SAMPLES] = [0; PCM_SAMPLES];
/// Samples ever put in (by the interrupt) and ever taken out (by the task).
static PCM_IN: AtomicU32 = AtomicU32::new(0);
static PCM_OUT: AtomicU32 = AtomicU32::new(0);
/// Samples that found the ring full and were let go.
static PCM_DROPPED: AtomicU32 = AtomicU32::new(0);
/// Looks that found the FIFO full, and about how many samples that cost (from how long the
/// FIFO had been left).
static OVERRUNS: AtomicU32 = AtomicU32::new(0);
static OVERRUN_SAMPLES: AtomicU32 = AtomicU32::new(0);
/// Processor cycles spent in the reader's interrupt, counted by the core's cycle counter.
static READER_CYCLES: AtomicU32 = AtomicU32::new(0);
const DWT_CYCCNT: *const u32 = 0xE000_1004 as *const u32;

/// Two channels are open (the test that sets the bone-conduction pickup beside the left
/// microphone): the FIFO gives a word of channel 0, then one of channel 1, and so on, and the
/// ring holds them in that order from an even place.
static TWO: AtomicBool = AtomicBool::new(false);
/// Words taken out of the FIFO since two channels were started: an even one is channel 0's.
static TWO_WORDS: AtomicU32 = AtomicU32::new(0);
static STATE: AtomicU8 = AtomicU8::new(NONE);
static LOOKS: AtomicU32 = AtomicU32::new(0);
static FAULTS: AtomicU32 = AtomicU32::new(0);
/// The longest time between two looks at the FIFO, in microseconds.
static LONGEST_GAP_US: AtomicU32 = AtomicU32::new(0);
static LAST_LOOK_TICKS: AtomicU32 = AtomicU32::new(0);

static DRAIN_EXECUTOR: InterruptExecutor = InterruptExecutor::new();
static DRAIN_STARTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

#[derive(Clone, Copy)]
struct DrainIrq;

// SAFETY: 76 is an interrupt number this chip has (its vector is in `io-local-boot`'s table).
unsafe impl cortex_m::interrupt::InterruptNumber for DrainIrq {
    fn number(self) -> u16 {
        DRAIN_IRQ
    }
}

/// The vector for interrupt 76 (`io-local-boot` names it; the linker script gives it a default
/// that this replaces). Only ever pended by the second executor's own wake-ups.
#[unsafe(no_mangle)]
pub extern "C" fn io_local_irq_audio_rx() {
    if DRAIN_STARTED.load(Relaxed) {
        // SAFETY: the core's cycle counter, read only (it stands still unless `count_cycles`
        // switched it on); and this is the interrupt the executor was started on.
        unsafe {
            let from = DWT_CYCCNT.read_volatile();
            DRAIN_EXECUTOR.on_interrupt();
            READER_CYCLES.fetch_add(DWT_CYCCNT.read_volatile().wrapping_sub(from), Relaxed);
        }
    }
}

/// Take what is waiting in the FIFO into the ring of samples. Runs to the end without being
/// interleaved with another call: it is only called from the interrupt.
fn drain() {
    if STATE.load(Relaxed) != RECORDING || DMA_ON.load(Relaxed) {
        return;
    }
    // This runs eight thousand times a second: the time is one read of the fast counter's low
    // half (6 MHz), not the whole 64-bit clock and its division.
    let now = fast_ticks_low();
    let since = now.wrapping_sub(LAST_LOOK_TICKS.swap(now, Relaxed)) / 6;
    if LOOKS.fetch_add(1, Relaxed) > 0 && since > LONGEST_GAP_US.load(Relaxed) {
        LONGEST_GAP_US.store(since, Relaxed);
    }
    let Some(level) = word(FIFO_LEVEL) else {
        FAULTS.fetch_add(1, Relaxed);
        return;
    };
    let two = TWO.load(Relaxed);
    if level >= FIFO_DEPTH {
        // It holds half a millisecond (a quarter with two channels); what came after that
        // while it was left is gone. Counted as moments of sound, whatever the channels.
        OVERRUNS.fetch_add(1, Relaxed);
        OVERRUN_SAMPLES.fetch_add(since.saturating_sub(if two { 250 } else { 500 }).min(1_000_000) * 16 / 1000, Relaxed);
    }
    if level == 0 {
        return;
    }
    let taken = PCM_OUT.load(Relaxed);
    let mut put = PCM_IN.load(Relaxed);
    let mut words = TWO_WORDS.load(Relaxed);
    for _ in 0..level.min(2 * FIFO_DEPTH) {
        let Some(sample) = word(mic::FIFO) else {
            FAULTS.fetch_add(1, Relaxed);
            break;
        };
        // With two channels a word only goes where its own channel belongs: after a word
        // had to be let go, the next is let go too, and the two stay in step in the ring.
        let in_step = !two || (put ^ words) & 1 == 0;
        words = words.wrapping_add(1);
        if !in_step || put.wrapping_sub(taken) as usize >= PCM_SAMPLES {
            PCM_DROPPED.fetch_add(1, Relaxed);
        } else {
            // SAFETY: only this function writes the ring, and only the part the task has
            // taken or not yet been given.
            unsafe { (&raw mut PCM).cast::<i16>().add(put as usize % PCM_SAMPLES).write(sample as u16 as i16) };
            put = put.wrapping_add(1);
        }
    }
    PCM_IN.store(put, Relaxed);
    if two {
        TWO_WORDS.store(words, Relaxed);
    }
}

#[embassy_executor::task]
async fn drain_task() {
    while STATE.load(Relaxed) == RECORDING {
        drain();
        Timer::after(Duration::from_micros(DRAIN_EVERY_US)).await;
    }
}

/// An update begins: the reader stops, and listening with it (the task sees the update).
pub fn give_up_buffer() {
    STATE.store(GONE, Relaxed);
}

/// Whether the microphone is being read right now.
pub fn busy() -> bool {
    STATE.load(Relaxed) == RECORDING
}

/// What became of starting the reader, for the log.
#[derive(Clone, Copy)]
pub struct Recording {
    pub why_not: &'static str,
    /// 1: emptied from the interrupt. 2: the interrupt could not be had. 3: read by the DMA unit.
    pub how: u8,
}

impl Recording {
    pub const fn new() -> Self {
        Self { why_not: "", how: 0 }
    }
}

/// Start emptying the FIFO into the ring of samples, for listening. Call just before the step
/// that starts the codec's stream. `false`, with nothing started, if it cannot be.
pub fn begin_stream(rec: &mut Recording) -> bool {
    if busy() {
        rec.why_not = "the reader is still running";
        return false;
    }
    TWO.store(false, Relaxed);
    begin(rec)
}

fn begin(rec: &mut Recording) -> bool {
    PCM_OUT.store(PCM_IN.load(Relaxed), Relaxed);
    for counter in [&LOOKS, &FAULTS, &LONGEST_GAP_US, &LAST_LOOK_TICKS] {
        counter.store(0, Relaxed);
    }
    start_reader(rec) && rec.how == 1
}

/// As `begin_stream`, for two channels: the ring is given a word of each in turn, and
/// `take_pair` takes them apart again. Only the timer reads two channels.
pub fn begin_stream_two(rec: &mut Recording) -> bool {
    if busy() {
        rec.why_not = "the reader is still running";
        return false;
    }
    // From an even place, so that channel 0's words are the even ones.
    PCM_IN.store(PCM_IN.load(Relaxed).wrapping_add(1) & !1, Relaxed);
    TWO_WORDS.store(0, Relaxed);
    TWO.store(true, Relaxed);
    begin(rec)
}

/// One frame of each channel, if both are whole: channel 0 (the left microphone) and channel
/// 1 (the bone-conduction pickup), taken at the same moments.
pub fn take_pair(left: &mut [i16; mic_stream::FRAME], other: &mut [i16; mic_stream::FRAME]) -> bool {
    if !TWO.load(Relaxed) || DMA_ON.load(Relaxed) {
        return false;
    }
    let taken = PCM_OUT.load(Relaxed);
    if PCM_IN.load(Relaxed).wrapping_sub(taken) < 2 * mic_stream::FRAME as u32 {
        return false;
    }
    // SAFETY: as in `take_frame`.
    let word = |at: u32| unsafe { (&raw const PCM).cast::<i16>().add(taken.wrapping_add(at) as usize % PCM_SAMPLES).read() };
    for at in 0..mic_stream::FRAME {
        left[at] = word(2 * at as u32);
        other[at] = word(2 * at as u32 + 1);
    }
    PCM_OUT.store(taken.wrapping_add(2 * mic_stream::FRAME as u32), Relaxed);
    true
}

/// One frame of sound for the listening task, if a whole one is waiting. Also `false` once
/// listening has been stopped from elsewhere (an update took over).
pub fn take_frame(frame: &mut [i16; mic_stream::FRAME]) -> bool {
    if TWO.load(Relaxed) {
        // Two channels are in the ring: nothing there is one microphone's frame.
        return false;
    }
    if DMA_ON.load(Relaxed) {
        return dma_take(frame);
    }
    let taken = PCM_OUT.load(Relaxed);
    if PCM_IN.load(Relaxed).wrapping_sub(taken) < mic_stream::FRAME as u32 {
        return false;
    }
    for (at, sample) in frame.iter_mut().enumerate() {
        // SAFETY: the interrupt has finished writing everything below `PCM_IN` and does not
        // write it again until `PCM_OUT` has passed it.
        *sample = unsafe { (&raw const PCM).cast::<i16>().add(taken.wrapping_add(at as u32) as usize % PCM_SAMPLES).read() };
    }
    PCM_OUT.store(taken.wrapping_add(mic_stream::FRAME as u32), Relaxed);
    true
}

// ---- The microphone read by the DMA unit (`io_local_hal::mic_dma`) ----

static DMA_ON: AtomicBool = AtomicBool::new(false);
static DMA_CHANNEL: AtomicU8 = AtomicU8::new(0);
/// Where the unit was in its ring at the last look, when that was, and how many samples
/// behind that the task has not taken yet.
static DMA_SEEN: AtomicU32 = AtomicU32::new(0);
static DMA_LOOK_US: AtomicU32 = AtomicU32::new(0);
static DMA_WAITING: AtomicU32 = AtomicU32::new(0);
static mut DMA_FOUND: Option<mic_dma::Found> = None;
/// The stages of this start's try, for the lines said every minute.
static mut DMA_RUNS: [Option<Run>; 3] = [None; 3];

/// Keep how a stage of the try went.
pub fn dma_note(stage: usize, run: Run) {
    // SAFETY: only the microphone's task reads or writes this, and `stage` is below three.
    unsafe { (&raw mut DMA_RUNS).cast::<Option<Run>>().add(stage % 3).write(Some(run)) };
}

/// What the minute's line calls the reader.
pub fn read_by() -> &'static str {
    if DMA_ON.load(Relaxed) { "DMA" } else { "the timer" }
}

/// The try as it stands and each stage as it went: the log only holds a minute.
pub fn dma_say() {
    log_println!(
        "[MIC] dma: the cheaper reader {}",
        match probe::dma_tried_read() {
            Tried::Never => "has not been tried since the cold start",
            Tried::Trying => "is being tried",
            Tried::Parked => "is PARKED until the next cold start (no stage delivered, or a try was cut short); the timer reads",
            Tried::Good(_) => "delivered",
        }
    );
    // SAFETY: only the microphone's task reads or writes this.
    for (stage, run) in unsafe { (&raw const DMA_RUNS).read() }.iter().enumerate() {
        if let Some(run) = run {
            log_println!("[MIC] dma: stage {} of 3: {}", stage + 1, run);
        }
    }
}

/// A stage of the try delivers: the listening task takes its frames from the unit's ring from
/// here, and the timer is not started. `found` is the unit as it was, for `end`.
pub fn begin_stream_dma(rec: &mut Recording, channel: u8, found: mic_dma::Found) {
    TWO.store(false, Relaxed);
    for counter in [&LOOKS, &FAULTS, &LONGEST_GAP_US, &DMA_WAITING] {
        counter.store(0, Relaxed);
    }
    DMA_SEEN.store(mic_dma::position(&mut Registers, channel).unwrap_or(0), Relaxed);
    DMA_LOOK_US.store(now_us() as u32, Relaxed);
    DMA_CHANNEL.store(channel, Relaxed);
    // SAFETY: only the microphone's task reads or writes this.
    unsafe { (&raw mut DMA_FOUND).write(Some(found)) };
    // The FIFO's flags, read as they always were before a start; nothing is kept of them.
    let _ = word(FIFO_FLAGS);
    rec.how = 3;
    STATE.store(RECORDING, Relaxed);
    DMA_ON.store(true, Relaxed);
}

/// A frame from the unit's ring, if a whole one is waiting. The ring is 240 ms: a task that
/// stayed away longer, or fell that far behind, has lost what was there and starts from now.
fn dma_take(frame: &mut [i16; mic_stream::FRAME]) -> bool {
    if !busy() {
        return false;
    }
    let Some(at) = mic_dma::position(&mut Registers, DMA_CHANNEL.load(Relaxed)) else {
        FAULTS.fetch_add(1, Relaxed);
        return false;
    };
    let now = now_us() as u32;
    let since = now.wrapping_sub(DMA_LOOK_US.swap(now, Relaxed));
    if since > LONGEST_GAP_US.load(Relaxed) {
        LONGEST_GAP_US.store(since, Relaxed);
    }
    let moved = (at + mic_dma::SAMPLES - DMA_SEEN.swap(at, Relaxed)) % mic_dma::SAMPLES;
    if moved != 0 {
        // What the listening task watches: a unit that stops moving is not waited for.
        LOOKS.fetch_add(1, Relaxed);
    }
    let mut waiting = DMA_WAITING.load(Relaxed) + moved;
    if since > 200_000 || waiting >= mic_dma::SAMPLES {
        PCM_DROPPED.fetch_add(if since > 200_000 { since / 1000 * 16 } else { waiting }, Relaxed);
        waiting = 0;
    }
    let whole = waiting >= mic_stream::FRAME as u32;
    if whole {
        let mut pair = 0u32;
        for (n, sample) in frame.iter_mut().enumerate() {
            let index = (at + mic_dma::SAMPLES - waiting + n as u32) % mic_dma::SAMPLES;
            if n == 0 || index % 2 == 0 {
                pair = word(mic_dma::RING + 2 * (index & !1)).unwrap_or_else(|| {
                    FAULTS.fetch_add(1, Relaxed);
                    0
                });
            }
            *sample = (pair >> (16 * (index % 2))) as u16 as i16;
        }
        waiting -= mic_stream::FRAME as u32;
    }
    DMA_WAITING.store(waiting, Relaxed);
    whole
}

/// What the reader has counted since listening began: looks that found the FIFO full, about
/// how many samples those cost, samples let go because the task fell behind, the longest wait
/// between looks, faults, and the cycles spent in the reader's interrupt.
pub fn stream_counts() -> [u32; 6] {
    [
        OVERRUNS.load(Relaxed),
        OVERRUN_SAMPLES.load(Relaxed),
        PCM_DROPPED.load(Relaxed),
        LONGEST_GAP_US.load(Relaxed),
        FAULTS.load(Relaxed),
        READER_CYCLES.load(Relaxed),
    ]
}

/// How many looks the reader has had at the FIFO.
pub fn looks() -> u32 {
    LOOKS.load(Relaxed)
}

/// Switch the core's cycle counter on (`true`) or back off, for measuring what the reader and
/// the encoder cost. Returns whether this core has one.
pub fn count_cycles(on: bool) -> bool {
    const DEMCR: *mut u32 = 0xE000_EDFC as *mut u32;
    const DWT_CTRL: *mut u32 = 0xE000_1000 as *mut u32;
    // SAFETY: the core's own debug registers: trace and the cycle counter, nothing else.
    unsafe {
        if on {
            DEMCR.write_volatile(DEMCR.read_volatile() | (1 << 24));
            DWT_CTRL.write_volatile(DWT_CTRL.read_volatile() | 1);
            DWT_CTRL.read_volatile() & (1 << 25) == 0
        } else {
            DWT_CTRL.write_volatile(DWT_CTRL.read_volatile() & !1);
            DEMCR.write_volatile(DEMCR.read_volatile() & !(1 << 24));
            true
        }
    }
}

/// The cycle counter now.
pub fn cycles() -> u32 {
    // SAFETY: a read of the core's cycle counter.
    unsafe { DWT_CYCCNT.read_volatile() }
}

/// Start the reader.
fn start_reader(rec: &mut Recording) -> bool {
    // The FIFO's flags, read as they always were before a start; nothing is kept of them.
    let _ = word(FIFO_FLAGS);
    STATE.store(RECORDING, Relaxed);

    if !DRAIN_STARTED.load(Relaxed) {
        // The interrupt must be one nothing has enabled and nothing is raising.
        let (enabled, pending) = io_local_hal::probe::nvic_state(DRAIN_IRQ);
        if enabled || pending {
            log_println!("[MIC] reader: interrupt {} is in use (en={} pend={}); the microphone is not read", DRAIN_IRQ, enabled, pending);
            rec.how = 2;
            return true;
        }
        // Above every ordinary task, level with the time driver's own interrupt, below the rest.
        // SAFETY: one byte of the interrupt controller: the priority of interrupt 76.
        unsafe { core::ptr::write_volatile((0xE000_E400 + DRAIN_IRQ as u32) as *mut u8, 0x80) };
        // Once per start of the firmware; later openings use the same executor again.
        let _ = DRAIN_EXECUTOR.start(DrainIrq);
        DRAIN_STARTED.store(true, Relaxed);
    } else {
        // SAFETY: the line this executor was started on, masked by `end` at the last close.
        unsafe { cortex_m::peripheral::NVIC::unmask(DrainIrq) };
    }
    // If the last reader had not run to its end before the line was masked it is still
    // there, sees RECORDING and carries on; then there is nothing to start.
    if let Ok(task) = drain_task() {
        DRAIN_EXECUTOR.spawner().spawn(task);
    }
    rec.how = 1;
    true
}

/// Stop reading. Call before the codec's stream is stopped.
pub fn end() {
    let _ = STATE.compare_exchange(RECORDING, NONE, Relaxed, Relaxed);
    if DMA_ON.swap(false, Relaxed) {
        // The channel stopped and given back as stock does, and the unit as it was found.
        mic_dma::stop(&mut Registers, DMA_CHANNEL.load(Relaxed));
        // SAFETY: only the microphone's task reads or writes this.
        if let Some(found) = unsafe { (&raw mut DMA_FOUND).replace(None) } {
            mic_dma::close(&mut Registers, &found);
        }
    }
    // Time for the reader to wake once more, see that it is over and finish, before its line is
    // masked (it runs above this task).
    delay_us(500);
    cortex_m::peripheral::NVIC::mask(DrainIrq);
    // The FIFO's flags, read as they always were at the end; nothing is kept of them.
    let _ = word(FIFO_FLAGS);
}

/// Say why the reader was not started, if it was not. Nothing is read.
pub fn say(rec: &Recording) {
    if !rec.why_not.is_empty() {
        log_println!("[MIC] reader not started: {}", rec.why_not);
    }
}

/// The processor's clock, counted: core cycles (the debug unit's cycle counter) over twenty
/// milliseconds of the 6 MHz counter every time in io-local is taken from, and the slow counter's
/// ticks over the same time. `None` for the cycles if this core has no cycle counter.
pub fn core_clock() -> (Option<u32>, u32, u32) {
    const DEMCR: *mut u32 = 0xE000_EDFC as *mut u32;
    const DWT_CTRL: *mut u32 = 0xE000_1000 as *mut u32;
    const DWT_CYCCNT: *const u32 = 0xE000_1004 as *const u32;
    const SLOW_TICKS: *const u32 = (io_local_pac::base::AON_CMU + io_local_pac::cmu::AON_SLOW_TICKS) as *const u32;
    // SAFETY: the core's own debug registers: trace on, cycle counter on, and back as they were.
    unsafe {
        let (demcr, ctrl) = (DEMCR.read_volatile(), DWT_CTRL.read_volatile());
        DEMCR.write_volatile(demcr | (1 << 24));
        let has_counter = DWT_CTRL.read_volatile() & (1 << 25) == 0;
        DWT_CTRL.write_volatile(DWT_CTRL.read_volatile() | 1);
        let (fast0, slow0, cycles0) =
            (io_local_hal::time::read_fast_ticks_6mhz(), SLOW_TICKS.read_volatile(), DWT_CYCCNT.read_volatile());
        let mut fast1 = fast0;
        while fast1.wrapping_sub(fast0) < 120_000 {
            fast1 = io_local_hal::time::read_fast_ticks_6mhz();
        }
        let (slow1, cycles1) = (SLOW_TICKS.read_volatile(), DWT_CYCCNT.read_volatile());
        DWT_CTRL.write_volatile(ctrl);
        DEMCR.write_volatile(demcr);
        let fast = fast1.wrapping_sub(fast0) as u32;
        let cycles = cycles1.wrapping_sub(cycles0);
        let hz = (has_counter && cycles != 0).then(|| (cycles as u64 * 6_000_000 / fast as u64) as u32);
        (hz, fast, slow1.wrapping_sub(slow0))
    }
}
