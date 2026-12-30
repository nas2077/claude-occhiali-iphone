//! The microphone: opened, read and put back, for listening (`mic_live`), for as long as it
//! is wanted. Nothing here runs unless asked, except putting back what a reset had cut short.
//!
//! Opens the codec's power, clock and reset, switches on the codec's crystal clock bit in the
//! analog chip, sets the codec up for one digital microphone at 16 kHz the way stock does,
//! switches its supply on in the PMU, routes its two pads, reads (`mic_clip`), and puts
//! everything back. This is the order that gave speech on the glasses; it is kept exactly.
//!
//! The pin stock's start-up drives for the microphones' regulator (0x4D) is not touched: speech
//! was recognised from a clip taken with it as it is found. A journal from an older build that
//! says the pin was changed is still put back.
//!
//! The ten-second test of the bone-conduction microphone (`vpu_test`) opens that pickup in place
//! of the left microphone, by the same steps: `open_from` with `Source::Vpu`. Two things differ,
//! as they do in stock: the field of codec word 0xC8 that names the microphone (5, not 0), and
//! the pads routed, which are that pickup's own (0x46 and 0x47, not 0x42 and 0x43). Those pads
//! are noted in the journal's second pair, so the same `undo`, and the same putting back after
//! a reset, covers them.
//!
//! The test that sets the two side by side (`vpu2_test`) opens both: `open_from` with
//! `Source::Both`. The left microphone is ADC channel 0 on its own pads, exactly as alone; the
//! pickup is ADC channel 1 on pads 0x46 and 0x47; and pad 0x44 is parked as an input with its
//! pull-up, as stock parks it when it opens these two together (`io_local_hal::mic::two`).
//! The pickup's pads and the parked pad are noted in the journal before any is written. The
//! timer reads the two channels; the DMA reader is not tried for them.
//!
//! The steps are in `io_local_hal::mic`; this file is the order they are made in, the real
//! registers they are made on, and the log. Whatever happens, the way out is through `undo`.

use embassy_time::{Duration, Timer};
use io_local_boot::probe_read32 as word;
use io_local_hal::log_println;
use io_local_hal::mic::{self, Bus, Journal, Op, PinBefore, Source, SpiStep, Stopped, ops};
use io_local_hal::mic_dma::{self, Tried, Verdict};
use io_local_hal::probe::{self, Reg, Word};
use io_local_hal::time::{delay_us, now_us};

use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

use crate::mic_clip::{self, Recording};

/// Nothing that changes the chip is done before this long after the start: by then io-local has
/// asked to be started again, so a hang ends in io-local and not in stock.
pub const CHANGE_AFTER_MS: u64 = 75_000;
/// The task has done what it does at the start (and put back what a reset had cut short).
static READY: AtomicBool = AtomicBool::new(false);
/// The microphone was cut short by a reset; it is not opened again until the note about it
/// is gone.
static BLOCKED: AtomicBool = AtomicBool::new(false);

/// The task is ready; `blocked` if the microphone was cut short by a reset.
pub fn ready(blocked: bool) {
    BLOCKED.store(blocked, Relaxed);
    READY.store(true, Relaxed);
}

/// Whether the microphone was cut short by a reset, so that nothing is opened again for now.
pub fn blocked() -> bool {
    BLOCKED.load(Relaxed)
}

/// Whether the start's own work is done, enough time has gone by and io-local has asked to be
/// started again: the three things every change waits for.
pub fn may_change() -> bool {
    READY.load(Relaxed)
        && io_local_boot::guard::trial_elapsed_ms() >= CHANGE_AFTER_MS
        && io_local_boot::boot_latch_armed() != Some(false)
}

const CODEC_WORDS: [u32; 8] = [0x000, 0x080, 0x0C4, 0x0C8, 0x700, 0x780, 0x7B0, 0x7C0];

/// The real registers. Every read is the guarded one, so a word that is not there is an answer
/// and not a crash; a change to a word is made with interrupts held off, as stock makes them.
pub(crate) struct Registers;

impl Bus for Registers {
    fn read(&mut self, addr: u32) -> Option<u32> {
        word(addr)
    }
    fn write(&mut self, addr: u32, value: u32) {
        // SAFETY: `mic::run` reads every word before it writes it, and the gate's words are the
        // ones `mic_probe_task` has already written on these glasses.
        unsafe { core::ptr::write_volatile(addr as *mut u32, value) };
        cortex_m::asm::dsb();
    }
    fn wait_us(&mut self, us: u32) {
        delay_us(us);
    }
    fn modify(&mut self, addr: u32, clear: u32, set: u32) -> Option<(u32, u32)> {
        critical_section::with(|_| {
            let old = word(addr)?;
            let new = (old & !clear) | set;
            self.write(addr, new);
            Some((old, new))
        })
    }
}

/// The whole capture, as it is told in the log and told again.
#[derive(Clone, Copy)]
pub struct Report {
    pub ran: bool,
    pub pmu_ids: [Option<u16>; 2],
    pub pmu_kind: Option<u8>,
    /// Words written while setting up, or where it stopped: which list, and the step.
    pub setup: Result<u32, (&'static str, Stopped)>,
    /// Why it went no further, if it did not get to listening.
    pub stop: Option<&'static str>,
    /// The codec words read back once started.
    pub codec: [Option<u32>; 8],
    /// The supply registers and the analog chip's clock register, read back once started.
    pub spi: [Option<u16>; 3],
    /// The recording.
    pub rec: Recording,
    /// Things not put back, if any. Zero is the only good value.
    pub not_undone: u32,
    /// Power word, the shared clock word, the reset word, the clock status, the codec's first
    /// word, after everything was put back.
    pub end: [Option<u32>; 5],
    /// The two-microphone test's gain words (codec 0x084, 0x088, 0x0B4) as read after they
    /// were put back, if the gain had been put on.
    pub gain_after: Option<[u32; 3]>,
}

impl Report {
    pub const fn new() -> Self {
        Self {
            ran: false,
            pmu_ids: [None; 2],
            pmu_kind: None,
            setup: Ok(0),
            stop: None,
            codec: [None; 8],
            spi: [None; 3],
            rec: Recording::new(),
            not_undone: 0,
            end: [None; 5],
            gain_after: None,
        }
    }
}

/// Say the result. The same words the first time and every time after; nothing is read.
pub fn say(report: &Report) {
    if !report.ran {
        return;
    }
    log_println!(
        "[MIC] cap pmu id={}/{} type={}",
        Reg(report.pmu_ids[0]),
        Reg(report.pmu_ids[1]),
        report.pmu_kind.unwrap_or(0)
    );
    match (report.setup, report.stop) {
        (Err((list, stopped)), _) => log_println!(
            "[MIC] cap cfg stopped in {} at step {}, word {:08X} did not answer",
            list, stopped.step, stopped.addr
        ),
        (Ok(_), Some(why)) => log_println!("[MIC] cap stopped: {}", why),
        (Ok(words), None) => log_println!("[MIC] cap cfg ok, {} words", words),
    }
    let c = &report.codec;
    log_println!(
        "[MIC] cap regs 000={} 080={} 0C4={} 0C8={} 700={} 780={} 7B0={} 7C0={}",
        Word(c[0]), Word(c[1]), Word(c[2]), Word(c[3]), Word(c[4]), Word(c[5]), Word(c[6]), Word(c[7])
    );
    log_println!(
        "[MIC] cap pmu 3B={} 39={} s1.06={}",
        Reg(report.spi[0]),
        Reg(report.spi[1]),
        Reg(report.spi[2])
    );
    mic_clip::say(&report.rec);
    let e = &report.end;
    log_println!(
        "[MIC] cap end psc6C={} aon58={} aonCC={} cmu17C={} codec000={}, {} not put back",
        Word(e[0]), Word(e[1]), Word(e[2]), Word(e[3]), Word(e[4]), report.not_undone
    );
}

/// What this run has changed, kept where the next start can find it.
struct Changes {
    journal: Journal,
    /// The codec has had words written and must be stopped and closed.
    codec_touched: bool,
    /// The FIFO's threshold word (0x708) as it read before the cheaper reader's try wrote it.
    threshold: Option<u32>,
    /// Two microphones were set up (`Source::Both`): the stop is the one for two channels.
    two: bool,
    /// The two-microphone test put stock's gain on both channels: the three codec words as
    /// they were before, to be put back before anything else is undone.
    gain: Option<[u32; 3]>,
    /// Those words as read after they were put back.
    gain_after: Option<[u32; 3]>,
}

/// Put stock's 12 dB digital gain on both channels of a microphone opened with
/// `Source::Both` (`mic::two::gain_on`: the gain field of codec words 0x084 and 0x088, and
/// their latch bits in 0x0B4). Only the two-microphone test calls this, once its first
/// second is measured. The words as they were are kept with the rest of what was changed,
/// and `undo` puts them back first, on every way out. Returns the words before and now;
/// `None`, with nothing written, if this is not that opening or a word does not answer.
pub fn gain_on(open: &mut Open) -> Option<([u32; 3], [u32; 3])> {
    if !open.changes.two || open.changes.gain.is_some() {
        return None;
    }
    let (before, during) = mic::two::gain_on(&mut Registers)?;
    open.changes.gain = Some(before);
    Some((before, during))
}


/// The pad parked while two microphones are open, put back as it was found.
fn park_back(packed: u8) {
    let (function, pulls) = mic::park_unpack(packed);
    probe::pad_set(mic::PARKED_PAD, function, pulls);
    log_println!("[MIC] cap pad back {:02X}={:X}", mic::PARKED_PAD, probe::pad_function(mic::PARKED_PAD));
}

fn pads2_back(clock_pad: u8, packed: u16) {
    let (clock_fn, data_fn, pulls) = mic::pads_unpack(packed);
    probe::pad_set(clock_pad, clock_fn, (pulls[0], pulls[1]));
    probe::pad_set(clock_pad + 1, data_fn, (pulls[2], pulls[3]));
    log_println!(
        "[MIC] cap pads back {:02X}={:X} {:02X}={:X}",
        clock_pad,
        probe::pad_function(clock_pad),
        clock_pad + 1,
        probe::pad_function(clock_pad + 1)
    );
}

impl Changes {
    fn keep(&self) {
        probe::journal_write(&self.journal);
    }

    /// One register change on the internal SPI: read it, note what it was where a reset cannot
    /// lose it, then write. A register that does not answer is not written.
    fn spi_on(&mut self, step: SpiStep) -> bool {
        let Some(old) = probe::spi_reg(step.slave, step.reg).0 else {
            log_println!("[MIC] cap spi s{}.{:02X} did not answer: not written", step.slave, step.reg);
            return false;
        };
        if !self.journal.note_spi(step, old) {
            return false;
        }
        self.keep();
        match probe::spi_change(step) {
            Some((was, now)) => {
                log_println!("[MIC] cap spi s{}.{:02X} {:04X}->{:04X}", step.slave, step.reg, was, now);
                true
            }
            None => {
                log_println!("[MIC] cap spi s{}.{:02X} did not answer: not written", step.slave, step.reg);
                false
            }
        }
    }
}

/// Put back one register change, trying a few times. `false` if it could not be.
async fn spi_off(step: SpiStep, before: u16) -> bool {
    for _ in 0..3 {
        if let Some((was, now)) = probe::spi_put_back(step, before) {
            log_println!("[MIC] cap spi s{}.{:02X} {:04X}->{:04X} (back)", step.slave, step.reg, was, now);
            return true;
        }
        Timer::after(Duration::from_millis(5)).await;
    }
    log_println!("[MIC] cap spi s{}.{:02X} NOT put back (wanted {:04X})", step.slave, step.reg, before);
    false
}

/// A microphone's two pads as they stand: the clock pad given and the data pad after it.
fn pads_now(clock_pad: u8) -> u16 {
    let (clock, data) = (probe::pad_pulls(clock_pad), probe::pad_pulls(clock_pad + 1));
    mic::pads_pack(
        probe::pad_function(clock_pad),
        probe::pad_function(clock_pad + 1),
        [clock.0, clock.1, data.0, data.1],
    )
}

fn pads_back(packed: u16) {
    let (clock_fn, data_fn, pulls) = mic::pads_unpack(packed);
    probe::pad_set(mic::PDM_CLOCK_PAD, clock_fn, (pulls[0], pulls[1]));
    probe::pad_set(mic::PDM_DATA_PAD, data_fn, (pulls[2], pulls[3]));
    log_println!(
        "[MIC] cap pads back 42={:X} 43={:X}",
        probe::pad_function(mic::PDM_CLOCK_PAD),
        probe::pad_function(mic::PDM_DATA_PAD)
    );
}

/// Run a list of codec steps; say where it stopped if it did.
fn steps(name: &'static str, list: &[Op]) -> Result<u32, (&'static str, Stopped)> {
    mic::run(&mut Registers, list).map_err(|stopped| (name, stopped))
}

/// Set up and start, with the reader running. Returns whether sound is being read; whatever
/// `changes` says has been changed either way, and `undo` follows.
async fn setup(r: &mut Report, changes: &mut Changes, source: Source) -> bool {
    // Stock's order: the clock bit in the analog chip, the gate (open already), the codec, the
    // supply, the start.
    if !changes.spi_on(mic::CRYSTAL_CLOCK_ON) {
        r.stop = Some("the analog chip's clock register did not answer");
        return false;
    }

    changes.codec_touched = true;
    let mut written = 0u32;
    // The setup is stock's list with the microphone named in its one field (`mic::setup_for`).
    let done = steps("open", ops::OPEN).and_then(|opened| {
        mic::setup_for(&mut Registers, source).map(|set_up| opened + set_up).map_err(|stopped| ("setup", stopped))
    });
    match done {
        Ok(n) => written += n,
        Err(stopped) => {
            r.setup = Err(stopped);
            return false;
        }
    }

    // The microphone supply in the PMU, then the millisecond stock gives it (two here).
    for step in mic::VMIC_ON {
        if !changes.spi_on(step) {
            r.stop = Some("the PMU did not answer: supply not switched on");
            return false;
        }
    }
    Timer::after(Duration::from_millis(2)).await;

    match steps("start", ops::START_A) {
        Ok(n) => written += n,
        Err(stopped) => {
            r.setup = Err(stopped);
            return false;
        }
    }

    // The two pads: clock out, data in, no pulls, as stock sets them for this microphone.
    // The left microphone's are noted in the journal's first pair, the bone-conduction
    // pickup's in its second; `undo` puts either back.
    let clock_pad = source.clock_pad();
    let before = pads_now(clock_pad);
    match source {
        Source::Left | Source::Both => changes.journal.pads = Some(before),
        Source::Vpu => changes.journal.pads2 = Some((clock_pad, before)),
    }
    if source == Source::Both {
        // With both open stock also routes the bone-conduction pickup's two pads and parks
        // pad 0x44 as an input with its pull-up. All three are noted before any is written.
        changes.journal.pads2 = Some((mic::VPU_CLOCK_PAD, pads_now(mic::VPU_CLOCK_PAD)));
        changes.journal.park = Some(mic::park_pack(probe::pad_function(mic::PARKED_PAD), probe::pad_pulls(mic::PARKED_PAD)));
    }
    changes.keep();
    probe::pad_set(clock_pad, mic::PDM_PAD_FUNCTION, (false, false));
    if source == Source::Both {
        // Stock's order: 42, 44, 46, then the data pads 43 and 47.
        probe::pad_set(mic::PARKED_PAD, 0, (true, false));
        probe::pad_set(mic::VPU_CLOCK_PAD, mic::PDM_PAD_FUNCTION, (false, false));
    }
    probe::pad_set(clock_pad + 1, mic::PDM_PAD_FUNCTION, (false, false));
    if source == Source::Both {
        probe::pad_set(mic::VPU_CLOCK_PAD + 1, mic::PDM_PAD_FUNCTION, (false, false));
        log_println!(
            "[MIC] cap pads 44={:X} pull-up {}, 46={:X} 47={:X}",
            probe::pad_function(mic::PARKED_PAD),
            probe::pad_pulls(mic::PARKED_PAD).0 as u8,
            probe::pad_function(mic::VPU_CLOCK_PAD),
            probe::pad_function(mic::VPU_CLOCK_PAD + 1)
        );
    }
    let (was_clock, was_data, _) = mic::pads_unpack(before);
    log_println!(
        "[MIC] cap pads {:02X} {:X}->{:X}, {:02X} {:X}->{:X}",
        clock_pad,
        was_clock,
        probe::pad_function(clock_pad),
        clock_pad + 1,
        was_data,
        probe::pad_function(clock_pad + 1)
    );
    // The reader is started before the stream, so that the FIFO is never left to fill.
    if source == Source::Both {
        // Two channels are read by the timer only: the DMA reader is not tried, and its note
        // of what it found is left as it is.
        changes.two = true;
        let reading = mic_clip::begin_stream_two(&mut r.rec);
        match steps("start", mic::two::START_B) {
            Ok(n) => written += n,
            Err(stopped) => {
                r.setup = Err(stopped);
                mic_clip::end();
                return false;
            }
        }
        r.setup = Ok(written);
        log_println!("[MIC] cap cfg ok, {} words, two channels", written);
        return reading;
    }
    if dma_try(r, changes).await {
        r.setup = Ok(written);
        log_println!("[MIC] cap cfg ok, {} words, then the start with DMA", written);
        return true;
    }
    let reading = mic_clip::begin_stream(&mut r.rec);
    match steps("start", ops::START_B) {
        Ok(n) => written += n,
        Err(stopped) => {
            r.setup = Err(stopped);
            mic_clip::end();
            return false;
        }
    }
    r.setup = Ok(written);
    log_println!("[MIC] cap cfg ok, {} words", written);
    reading
}

/// The cheaper reader: the DMA unit tried in place of the timer, once per cold start
/// (`io_local_hal::mic_dma`). Each stage arms its channel before the codec is started, starts the
/// codec in stock's order with its DMA request on, and looks four times in a fifth of a second.
/// One that delivers is kept (`true`: the listening task reads the unit's ring, and `undo` and
/// `mic_clip::end` put everything back at the close). One that does not has the codec's start
/// and the unit put back before the next; after the last the timer reads as it always has, and
/// nothing is tried again until a cold start. A stage that delivered is used again at each
/// opening, by the same test.
async fn dma_try(r: &mut Report, changes: &mut Changes) -> bool {
    let tried = probe::dma_tried_read();
    let Some(threshold) = word(mic::CODEC + 0x708).filter(|_| tried != Tried::Parked && !mic_clip::busy()) else {
        return false;
    };
    let stages = match tried {
        Tried::Good(stage) => stage as usize..stage as usize + 1,
        _ => 0..mic_dma::STAGES.len(),
    };
    if tried != Tried::Never {
        // A reset may have left a channel of ours running.
        for channel in 0..2 {
            if mic_dma::ours(&mut Registers, channel) {
                mic_dma::stop(&mut Registers, channel);
                log_println!("[MIC] dma: channel {} was still running from before the reset: stopped", channel);
            }
        }
    }
    if tried == Tried::Trying {
        probe::dma_tried_write(Tried::Parked);
        log_println!("[MIC] dma: the last start was cut short during the try: the cheaper reader is parked until the next cold start");
        return false;
    }
    probe::dma_tried_write(Tried::Trying);
    // The unit's interrupt bits as stock has them, unless its line is enabled on this processor.
    let interrupts = !probe::nvic_state(mic_dma::UNIT_IRQ).0;
    for at in stages {
        let stage = mic_dma::STAGES[at];
        let mut run = mic_dma::Run::new(stage);
        let found = mic_dma::open(&mut Registers);
        if found.is_none() {
            run.verdict = Verdict::Silent;
        } else if run.arm(&mut Registers, interrupts) {
            if steps("start", ops::START_B_DMA).is_ok() {
                for look in 0..4 {
                    Timer::after(Duration::from_millis(50)).await;
                    run.look(&mut Registers, look, now_us() as u32);
                }
                run.judge(&mut Registers);
            } else {
                run.verdict = Verdict::Silent;
            }
        }
        log_println!("[MIC] dma: stage {} of 3, unit+30 found {}: {}", at + 1, Word(found.map(|found| found.unit)), run);
        mic_clip::dma_note(at, run);
        let Some(found) = found else {
            continue;
        };
        if run.verdict == Verdict::Delivers {
            probe::dma_tried_write(Tried::Good(at as u8));
            changes.threshold.get_or_insert(threshold);
            mic_clip::begin_stream_dma(&mut r.rec, stage.channel, found);
            return true;
        }
        // Back to where the codec was before its start, so that the next stage, or the timer,
        // starts it whole: stock's stop of the stream (`STOP_A`'s first four steps), the
        // threshold, the FIFO emptied, the master off; then the channel stopped and given back
        // and the unit as it was found.
        let back = [
            Op::M(0x700, 0x0000_01FF, 0),
            Op::M(0x700, 0x0010_0000, 0),
            Op::M(0x780, 0x0000_0001, 0),
            Op::M(0x7B0, 0x01FE_0001, 0),
            Op::M(0x708, 0x0000_000F, threshold & 0xF),
            Op::M(0x704, 0, 0x0000_00FF),
            Op::Us(2),
            Op::M(0x704, 0x0000_00FF, 0),
            Op::M(0x080, 0x0000_0001, 0),
        ];
        let _ = steps("stop", &back);
        mic_dma::stop(&mut Registers, stage.channel);
        mic_dma::close(&mut Registers, &found);
    }
    probe::dma_tried_write(Tried::Parked);
    log_println!("[MIC] dma: no stage delivered: the cheaper reader is PARKED until the next cold start; the timer reads");
    false
}

static SUPPLY_HELPED: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// How the supply pin came to read high at the last opening (for the minute's line).
pub fn supply_helped() -> mic::Helped {
    mic::Helped::from_u8(SUPPLY_HELPED.load(core::sync::atomic::Ordering::Relaxed))
}

/// A deaf minute: the pin is helped once more, as at the opening, and the result kept and said.
pub fn supply_help_again() {
    let helped = mic::supply_help();
    SUPPLY_HELPED.store(helped as u8, core::sync::atomic::Ordering::Relaxed);
    log_println!("[MIC] supply pin 4D helped again after a deaf minute: {}", helped.words());
}

/// The supply pin as it stands (and as it was, when given): pad function, pulls, direction,
/// output latch, level, and the bank's latch, direction and level words. Reads only. A latch
/// that is 1 beside a level that is 0 is a pin driven high that something holds down or that
/// has no supply of its own; a latch still 0 is a write that did not take.
fn say_supply_pin(when: &str, was: Option<(mic::PinBefore, bool)>) {
    let now = probe::pin_before(mic::MIC_LDO_PIN);
    let bank = probe::pin_bank_words(mic::MIC_LDO_PIN);
    let screen = if io_local_hal::silicon::display_clocks_active() { "on" } else { "off" };
    match was {
        Some((was, level)) => log_println!(
            "[MIC] supply pin 4D {}: was fn={:X} up={} down={} dir={} latch={} level={}; now fn={:X} up={} down={} dir={} latch={} level={}; bank out={:08X} dir={:08X} levels={:08X}; display clocks {}",
            when,
            was.function, was.pull_up as u8, was.pull_down as u8, was.output as u8, was.high as u8, level as u8,
            now.function, now.pull_up as u8, now.pull_down as u8, now.output as u8, now.high as u8,
            probe::pin_level(mic::MIC_LDO_PIN) as u8,
            bank[0], bank[1], bank[2], screen
        ),
        None => log_println!(
            "[MIC] supply pin 4D {}: fn={:X} up={} down={} dir={} latch={} level={}; bank out={:08X} dir={:08X} levels={:08X}; display clocks {}",
            when,
            now.function, now.pull_up as u8, now.pull_down as u8, now.output as u8, now.high as u8,
            probe::pin_level(mic::MIC_LDO_PIN) as u8,
            bank[0], bank[1], bank[2], screen
        ),
    }
}

/// Put back everything `changes` holds, in stock's order of stopping: the stream, the pads,
/// the rest of the stop, the regulator's pin, the supply, the codec's own close, its power,
/// and last the analog chip's clock bit. Returns how many things could not be put back.
async fn undo(changes: &mut Changes) -> u32 {
    mic::supply_hold(false);
    let mut failed = 0u32;
    if let Some(before) = changes.gain.take() {
        // The test's gain: back to the words as they were found, while the codec still runs.
        changes.gain_after = mic::two::gain_back(&mut Registers, &before);
        if changes.gain_after != Some(before) {
            log_println!("[MIC] cap undo: the gain words did not go back as they were");
            failed += 1;
        }
    }
    let stop = |name: &'static str, list: &[Op]| -> u32 {
        match steps(name, list) {
            Ok(_) => 0,
            Err((_, stopped)) => {
                log_println!("[MIC] cap undo: {} stopped at step {}, word {:08X}", name, stopped.step, stopped.addr);
                1
            }
        }
    };
    if let Some(threshold) = changes.threshold.take() {
        // The cheaper reader's try wrote the FIFO's threshold: back to what it read.
        failed += stop("stop", &[Op::M(0x708, 0xF, threshold & 0xF)]);
        log_println!("[MIC] cap: 708 back: {}", Word(word(mic::CODEC + 0x708)));
    }
    if changes.codec_touched {
        failed += stop("stop", if changes.two { mic::two::STOP_A } else { ops::STOP_A });
    }
    if let Some(before) = changes.journal.pads.take() {
        pads_back(before);
    }
    // The bone-conduction pickup's pads, after its test (or from a journal an older build
    // left, whose two-microphone test changed a second pair as well).
    if let Some((clock_pad, before)) = changes.journal.pads2.take() {
        pads2_back(clock_pad, before);
    }
    if let Some(before) = changes.journal.park.take() {
        park_back(before);
    }
    if changes.codec_touched {
        failed += stop("stop", ops::STOP_B);
        if changes.two {
            // The second channel's fields back to what they are for one microphone.
            failed += stop("stop", mic::two::BACK);
            changes.two = false;
        }
    }
    if let Some(packed) = changes.journal.supply_pin.take() {
        let before = PinBefore::unpack(packed);
        probe::pin_put_back(mic::MIC_LDO_PIN, before);
        log_println!(
            "[MIC] cap ldo pin 4D back: fn={:X} level={}",
            probe::pad_function(mic::MIC_LDO_PIN),
            probe::pin_level(mic::MIC_LDO_PIN) as u8
        );
    }
    // The supply: the PMU's registers, latest first.
    for at in (0..changes.journal.spi.len()).rev() {
        if let Some((step, before)) = changes.journal.spi[at]
            && step.slave == 0
        {
            if spi_off(step, before).await {
                changes.journal.spi[at] = None;
            } else {
                failed += 1;
            }
        }
    }
    Timer::after(Duration::from_millis(2)).await;
    if changes.codec_touched {
        failed += stop("close", ops::CLOSE);
        changes.codec_touched = false;
    }
    if changes.journal.gate {
        if mic::gate_close(&mut Registers).is_err() {
            log_println!("[MIC] cap undo: the codec's power word did not answer; power left as it is");
            failed += 1;
        } else {
            changes.journal.gate = false;
        }
    }
    for at in (0..changes.journal.spi.len()).rev() {
        if let Some((step, before)) = changes.journal.spi[at] {
            if spi_off(step, before).await {
                changes.journal.spi[at] = None;
            } else {
                failed += 1;
            }
        }
    }
    changes.keep();
    failed
}

/// The microphone, open and being read. Whatever becomes of it, it goes back through `close`.
pub struct Open {
    changes: Changes,
}

/// Open the microphone and start reading it. `None`, with everything put back and the reason
/// in `report` and the log, if it could not be.
///
/// The opening is the one that has worked on the glasses, write for write: the codec's own power
/// domain, then its clock and its reset, in the order stock's codec open makes them. Every bit
/// written belongs to the codec alone; the crystal is the only clock it needs. A note that
/// survives a reset is written before the first change, so that what a reset cuts short is put
/// back on the next start.
pub async fn open(report: &mut Report) -> Option<Open> {
    open_from(report, Source::Left).await
}

/// `open`, for the microphone named. Only the bone-conduction test asks for another than the
/// left one, and it closes it again within seconds.
pub async fn open_from(report: &mut Report, source: Source) -> Option<Open> {
    const PSC_CODEC: u32 = 0x4008_506C;
    const PSC_SYNC: u32 = 0x4008_5000;
    const AON_58: u32 = 0x4008_0058;
    let pause = || Timer::after(Duration::from_millis(200));

    // Reads only, guarded: every word the opening writes, and the codec's own.
    let cmu = [word(AON_58), word(0x4008_00CC), word(0x4000_0000)];
    let power = word(PSC_CODEC);
    let codec = [0x000u32, 0x080, 0x0C4, 0x700, 0x780].map(|offset| word(mic::CODEC + offset));
    let faults = probe::faults(&cmu) + probe::faults(&[power]) + probe::faults(&codec);
    log_println!(
        "[MIC] open: before aon58={} aonCC={} cmu00={} psc6C={} codec000={}, {} reads faulted",
        Word(cmu[0]), Word(cmu[1]), Word(cmu[2]), Word(power), Word(codec[0]), faults
    );
    let (0, Some(power)) = (faults, power) else {
        log_println!("[MIC] open: nothing changed, a word did not answer");
        report.stop = Some("not tried: a word the opening needs did not answer");
        return None;
    };
    // The microphones' supply pin, which the display would otherwise take low when it sleeps:
    // made what stock makes it, and said before and after, with the bank's own words.
    let pin_was = (probe::pin_before(mic::MIC_LDO_PIN), probe::pin_level(mic::MIC_LDO_PIN));
    mic::supply_hold(true);
    let helped = mic::supply_help();
    SUPPLY_HELPED.store(helped as u8, core::sync::atomic::Ordering::Relaxed);
    say_supply_pin("at open", Some(pin_was));
    log_println!("[MIC] supply pin 4D at open: {}", helped.words());

    // From here things are changed: say so where a reset cannot lose it, before the first write.
    probe::marker_write(probe::MARKER_CAPTURING);
    let mut changes = Changes { journal: Journal { gate: true, ..Journal::default() }, codec_touched: false, threshold: None, two: false, gain: None, gain_after: None };
    changes.keep();
    log_println!("[MIC] waking the codec side: power, clock, then reset");
    // SAFETY (all the writes below): each word was read above without a fault, and these are the
    // values and the order of stock's own codec open, on bits that are the codec's alone.
    let put = |addr: u32, value: u32| unsafe { core::ptr::write_volatile(addr as *mut u32, value) };
    let settle = || {
        let _ = word(PSC_SYNC);
        cortex_m::asm::dsb();
    };
    if power & 0x008 != 0 {
        put(PSC_CODEC, 0xCAFE_03F7);
        settle();
        Timer::after(Duration::from_millis(2)).await;
    }
    if power & 0x100 != 0 {
        put(PSC_CODEC, 0xCAFE_02F7);
        settle();
        Timer::after(Duration::from_millis(2)).await;
    }
    if power & 0x004 != 0 {
        put(PSC_CODEC, 0xCAFE_02F3);
    }
    if power & 0x002 != 0 {
        put(PSC_CODEC, 0xCAFE_02F1);
    }
    if power & 0x001 != 0 {
        put(PSC_CODEC, 0xCAFE_02F0);
    }
    settle();
    log_println!("[MIC] power asked for, psc6C={}", Word(word(PSC_CODEC)));
    pause().await;
    say_supply_pin("200 ms later", None);

    // One word shared with other clocks: changed a bit at a time with interrupts held off, as stock does.
    let change = |clear: u32, set: u32| {
        critical_section::with(|_| {
            let now = unsafe { core::ptr::read_volatile(AON_58 as *const u32) };
            put(AON_58, (now & !clear) | set);
        })
    };
    change(0x0020_0000, 0);
    put(0x4000_0178, 0x400);
    put(0x4000_018C, 0x400);
    change(0, 0x0020_0000);
    change(0, 0x0003_F000);
    change(0x0000_2000, 0);
    put(0x4008_00A0, 0xE);
    put(0x4000_0178, 0x400);
    let _ = word(0x4000_0000);
    cortex_m::asm::dsb();
    put(0x4008_00CC, 0x2);
    put(0x4000_018C, 0x400);
    let _ = word(0x4000_0000);
    cortex_m::asm::dsb();
    pause().await;

    // Open if aonCC now ends in AF, cmu17C has bit 10, and the codec words stop all being the same.
    let after_gate = [word(PSC_CODEC), word(AON_58), word(0x4008_00CC), word(0x4000_017C), word(0x4008_00A0)];
    let after_codec = [0x000u32, 0x080, 0x0C4, 0x700, 0x780].map(|offset| word(mic::CODEC + offset));
    log_println!(
        "[MIC] after psc6C={} aon58={} aonCC={} cmu17C={} aonA0={}",
        Word(after_gate[0]), Word(after_gate[1]), Word(after_gate[2]), Word(after_gate[3]), Word(after_gate[4])
    );
    log_println!(
        "[MIC] after codec 000={} 080={} 0C4={} 700={} 780={}",
        Word(after_codec[0]), Word(after_codec[1]), Word(after_codec[2]), Word(after_codec[3]), Word(after_codec[4])
    );

    report.ran = true;
    report.pmu_ids = [probe::spi_reg(0, 0x00).0, probe::spi_reg(0, 0x01).0];
    report.pmu_kind = match report.pmu_ids {
        [Some(id0), Some(id1)] => mic::pmu_kind(id0, id1),
        _ => None,
    };
    let reading = if !mic::alive(after_gate[2], &after_codec) {
        report.stop = Some("not tried: the codec did not answer after the gate");
        false
    } else if report.pmu_kind != Some(6) {
        // The supply steps were read out of stock for this kind of PMU only.
        report.stop = Some("not tried: not the PMU these steps were read out for");
        false
    } else {
        setup(report, &mut changes, source).await
    };
    let open = Open { changes };
    if reading {
        Some(open)
    } else {
        close(report, open).await;
        None
    }
}

/// Stop reading, put everything back, and say what happened.
pub async fn close(report: &mut Report, mut open: Open) {
    mic_clip::end();
    // Read back what a silent result would need explained.
    report.codec = CODEC_WORDS.map(|offset| word(mic::CODEC + offset));
    report.spi = [probe::spi_reg(0, 0x3B).0, probe::spi_reg(0, 0x39).0, probe::spi_reg(1, 0x06).0];
    report.not_undone += undo(&mut open.changes).await;
    report.gain_after = open.changes.gain_after;

    Timer::after(Duration::from_millis(5)).await;
    report.end = [
        word(0x4008_506C),
        word(0x4008_0058),
        word(0x4008_00CC),
        word(0x4000_017C),
        word(mic::CODEC),
    ];
    probe::marker_write(probe::MARKER_FINISHED);
    say(report);
}

/// Whether a capture cut short by a reset left something changed that has not been put back,
/// and this start may still try to.
pub fn recovery_due() -> bool {
    matches!(probe::journal_read(), Some(journal) if !journal.is_empty() && journal.tries < mic::PUT_BACK_TRIES)
}

/// A capture on an earlier start was cut short by a reset. Put back what its journal says it
/// had changed: the PMU and analog registers to the bits they had, the pads, the regulator's
/// pin, and the codec's power. Only undoes; reads each register before writing it. Tried on at
/// most two starts, so that if putting back is itself what hangs, it stops.
pub async fn recover() {
    let Some(mut journal) = probe::journal_read() else {
        log_println!("[MIC] cap recover: no journal, nothing put back");
        return;
    };
    if journal.is_empty() {
        log_println!("[MIC] cap recover: nothing had been changed");
        return;
    }
    journal.tries = journal.tries.saturating_add(1);
    probe::journal_write(&journal);
    log_println!("[MIC] cap recover: putting back what the capture cut short had changed (try {})", journal.tries);
    // The codec's words went with the reset or go with its power; only the outside is put back.
    let mut changes = Changes { journal, codec_touched: false, threshold: None, two: false, gain: None, gain_after: None };
    let failed = undo(&mut changes).await;
    log_println!(
        "[MIC] cap recover: done, {} not put back; psc6C={} aonCC={}",
        failed,
        Word(word(0x4008_506C)),
        Word(word(0x4008_00CC))
    );
}
