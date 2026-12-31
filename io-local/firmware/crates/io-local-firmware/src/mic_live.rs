//! Listening: the microphone read for as long as the phone wants it, and what is said kept in
//! blocks until the phone has them.
//!
//! The phone says whether to listen (it is one switch there; a pause stops it here too). Sound
//! is read from the codec's FIFO by `mic_clip`'s reader into a ring of samples; this task takes
//! it out twenty milliseconds at a time and puts it through `io_local_hal::mic_stream`: a silence
//! gate, the encoder, blocks, and a ring of blocks the phone reads from and acknowledges.
//! Nothing is shown on the glasses.
//!
//! The encoder is ADPCM, which costs the processor little.
//!
//! The ring of blocks is in the update staging buffer, from `RING_AT` on.
//! It is ordinary memory that has always been there; no flash and no PSRAM is touched. An update
//! takes the buffer, and with it whatever had not been read.
//!
//! Nothing is opened before the start's own work is done and io-local has asked to be started
//! again, nor during an update, nor after a reset that cut the microphone short in its first
//! minute.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};

use embassy_futures::yield_now;
use embassy_time::{Duration, Timer};
use io_local_bt::MIC_CLIP_CHUNK;
use io_local_hal::log_println;
use io_local_bt::bulk;
use io_local_hal::mic_stream::{
    self, BLOCK, CODEC_ADPCM, FRAME, LIVE_FRAMES, LOUD_OFF_FRAMES, LOUD_OFF_RMS, LOUD_ON_FRAMES, LOUD_ON_RMS, Levels, PUSH_BUSINESS, PUSH_WINDOW, Pipeline, Pusher,
    Ring, Status,
};
use io_local_hal::probe;
use io_local_hal::time::now_ms;

use crate::mic_capture::{self, Report};
use crate::mic_clip;

/// The processor's clock: as the glasses measured it (`[MIC] core clock 47,997,650 Hz`), or
/// half that while the display is off and half pace is allowed.
#[inline]
fn core_hz() -> u64 {
    io_local_hal::clock::core_hz() as u64
}
/// Where in the staging buffer the ring starts. (What is before it was the microphone test's
/// clip; the ring stays where it has always been.)
const RING_AT: usize = 131_072;

/// What the phone last asked for. Off after every start until it says otherwise.
static WANT: AtomicBool = AtomicBool::new(false);
static CAPTURING: AtomicBool = AtomicBool::new(false);
/// A number for this start of the glasses, made the first time it is needed. Never zero.
static BOOT: AtomicU32 = AtomicU32::new(0);
/// The microphone could not be opened or stopped delivering: not tried again before this time.
static FAULT_UNTIL_MS: AtomicU32 = AtomicU32::new(0);
/// Thousandths of the processor: the reader's interrupt, and gate plus encoder.
static READER_SHARE: AtomicU32 = AtomicU32::new(0);
static ENCODER_SHARE: AtomicU32 = AtomicU32::new(0);
/// When the phone last read, and the block it has read up to.
static LAST_READ_MS: AtomicU32 = AtomicU32::new(0);
static READ_UP_TO: AtomicU32 = AtomicU32::new(0);
/// The number the next ring starts at, so that numbers are never used twice in one start.
static NEXT_BLOCK: AtomicU32 = AtomicU32::new(0);

/// Whether the phone has asked to be sent blocks as they are made (it then need not ask for
/// each); which connection that was said on; and the sender. Only the listening task's own
/// passes touch the sender.
static PUSH_ON: AtomicBool = AtomicBool::new(false);
static PUSH_EPOCH: AtomicU32 = AtomicU32::new(0);
static PUSH_RESTART: AtomicBool = AtomicBool::new(false);
static mut PUSHER: Pusher = Pusher::new();
/// Pieces and bytes pushed, for the status line.
static PUSHED: [AtomicU32; 3] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];

/// The phone asks to be sent blocks unasked (or not), and says which blocks it has.
pub fn push_settings(push: Option<bool>, phone_boot: Option<u32>, ack: Option<u32>) {
    if let Some(push) = push {
        PUSH_EPOCH.store(bulk::epoch(), Relaxed);
        if PUSH_ON.swap(push, Relaxed) != push {
            PUSH_RESTART.store(true, Relaxed);
            log_println!("[MIC] live: the phone {} blocks as they are made", if push { "is sent" } else { "asks for" });
        }
    }
    if let (Some(phone_boot), Some(ack)) = (phone_boot, ack) {
        if phone_boot == boot() {
            let _ = with_ring(|ring| ring.ack(ack));
            LAST_READ_MS.store(now_ms() as u32, Relaxed);
        }
    }
}

/// Whether blocks are being sent to a phone as they are made.
fn pushing() -> bool {
    PUSH_ON.load(Relaxed) && bulk::link_ready()
}

/// Send what there is to send and room for: finished blocks, oldest first, as pieces on the
/// link's bulk path. Called by the listening task each pass, and by its idle loop, so that
/// what was said before a pause still goes. Never waits.
pub fn push_step() {
    if !PUSH_ON.load(Relaxed) {
        return;
    }
    if bulk::epoch() != PUSH_EPOCH.load(Relaxed) {
        // Another connection: that phone has not asked, and may be one that cannot take these.
        PUSH_ON.store(false, Relaxed);
        PUSH_RESTART.store(true, Relaxed);
        return;
    }
    let room = bulk::max_payload().min(bulk::FRAME_MAX);
    if room == 0 {
        return;
    }
    // SAFETY: only the listening task's passes come here, one at a time.
    let pusher = unsafe { &mut *(&raw mut PUSHER) };
    // Gone and back between two of these calls: the phone has asked again by now, and nothing else tells.
    pusher.on_link(bulk::epoch());
    if PUSH_RESTART.swap(false, Relaxed) {
        pusher.restart();
    }
    let mut piece = [0u8; bulk::FRAME_MAX];
    let mut waiting = 0;
    while bulk::free_slots() > 0 {
        let Some(len) = with_ring(|ring| {
            waiting = ring.head() - ring.tail();
            pusher.piece(ring, &mut piece[..room])
        }) else {
            break;
        };
        if len == 0 || bulk::try_send(io_local_bt::rnlink::Business::Other(PUSH_BUSINESS), &piece[..len]).is_err() {
            break;
        }
        let _ = with_ring(|ring| pusher.sent(ring, len));
    }
    // A phone that is being sent blocks and is taking them is a phone that is reading: nothing
    // goes to the glasses' own storage behind its back. One that has stopped saying it has
    // them is not, once the window is full.
    if waiting < PUSH_WINDOW {
        LAST_READ_MS.store(now_ms() as u32, Relaxed);
    }
    PUSHED[0].store(pusher.pieces, Relaxed);
    PUSHED[1].store(pusher.bytes, Relaxed);
    PUSHED[2].store(pusher.blocks, Relaxed);
}

/// Whether the phone has everything finished so far, so that what is said now is what it waits for.
fn push_caught_up() -> bool {
    // SAFETY: only read, by the listening task.
    let pusher = unsafe { &*(&raw const PUSHER) };
    pushing() && with_ring(|ring| pusher.caught_up(ring)).unwrap_or(false)
}

/// Whether finished blocks are waiting to be sent to a phone: anything less pressing waits then.
pub fn owes() -> bool {
    pushing() && !push_caught_up()
}

unsafe extern "C" {
    static _stack_limit: u8;
    static _stack_top: u8;
}
/// What the unused part of the stack is filled with, to see afterwards how deep it went.
const STACK_PAINT: u32 = 0x5AFE_C0DE;

/// Fill the stack below where it is now with a pattern. (An interrupt that comes meanwhile
/// uses that memory and is done with it before this carries on.)
#[inline(never)]
fn stack_paint() {
    let here = 0u32;
    let top = (&raw const here as usize & !3).saturating_sub(512);
    let mut at = &raw const _stack_limit as usize;
    while at < top {
        // SAFETY: between the stack's limit and well below this function's own frame: memory
        // that is the stack's and holds nothing live.
        unsafe { (at as *mut u32).write_volatile(STACK_PAINT) };
        at += 4;
    }
}

/// The most of the stack that has been used since it was painted, in bytes.
fn stack_deepest() -> u32 {
    let (mut at, top) = (&raw const _stack_limit as usize, &raw const _stack_top as usize);
    // SAFETY: reads inside the stack's own memory.
    while at < top && unsafe { (at as *const u32).read_volatile() } == STACK_PAINT {
        at += 4;
    }
    (top - at) as u32
}

/// The ring of blocks. Used by this task and by the Bluetooth task, which run in turn on one
/// executor and never in the middle of each other; the flag makes that a check and not a hope.
static mut RING: Option<Ring> = None;
static RING_BUSY: AtomicU8 = AtomicU8::new(0);

/// Do something with the ring, if there is one. `None` if there is none, or (never, on one
/// executor) if it is in use.
fn with_ring<T>(act: impl FnOnce(&mut Ring) -> T) -> Option<T> {
    if RING_BUSY.swap(1, Relaxed) != 0 {
        return None;
    }
    // SAFETY: the flag says nothing else holds the ring.
    let out = unsafe { (*(&raw mut RING)).as_mut().map(act) };
    RING_BUSY.store(0, Relaxed);
    out
}

fn boot() -> u32 {
    let boot = BOOT.load(Relaxed);
    if boot != 0 {
        return boot;
    }
    // When the phone first asks is not the same twice.
    let made = ((io_local_hal::time::now_us() as u32) ^ mic_clip::cycles().rotate_left(13)).wrapping_mul(0x9E37_79B1) | 1;
    BOOT.store(made, Relaxed);
    made
}

pub fn wanted() -> bool {
    WANT.load(Relaxed)
}

/// Whether the microphone is open and being listened to right now.
pub fn capturing() -> bool {
    CAPTURING.load(Relaxed)
}

/// Why the microphone is not open although it is wanted: a word for the phone. Empty if it may be.
fn why_not(update_running: bool) -> &'static str {
    if update_running {
        "update"
    } else if crate::vpu_test::running() && !CAPTURING.load(Relaxed) {
        // The ten seconds of the bone-conduction microphone's test: listening is back after it.
        "test"
    } else if mic_capture::blocked() {
        "blocked"
    } else if !mic_capture::may_change() {
        "early"
    } else if (now_ms() as u32) < FAULT_UNTIL_MS.load(Relaxed) {
        "fault"
    } else if crate::rest::resting() {
        // rest: folded for a while, or lying still: nobody is wearing them ("folded", "still").
        // Opened or moved, listening starts by itself.
        crate::rest::word()
    } else {
        ""
    }
}

/// Whether the task should open the microphone now.
pub fn should_run(update_running: bool) -> bool {
    wanted() && why_not(update_running).is_empty()
}

/// The phone says whether to listen, or only asks how things stand. The answer goes into `json`.
pub fn control(on: Option<bool>, update_running: bool, json: &mut heapless::String<192>) {
    if let Some(on) = on {
        if WANT.swap(on, Relaxed) != on {
            log_println!("[MIC] live: the phone says {}", if on { "listen" } else { "stop" });
        }
    }
    let (tail, head, lost) = with_ring(|ring| (ring.tail(), ring.head(), ring.lost))
        .unwrap_or((NEXT_BLOCK.load(Relaxed), NEXT_BLOCK.load(Relaxed), 0));
    Status {
        want: wanted(),
        capturing: CAPTURING.load(Relaxed),
        why: why_not(update_running),
        boot: boot(),
        now_ms: now_ms() as u32,
        tail,
        head,
        lost,
        overruns: mic_clip::stream_counts()[0],
        codec: CODEC_ADPCM,
        push: PUSH_ON.load(Relaxed),
        reader: READER_SHARE.load(Relaxed),
        encoder: ENCODER_SHARE.load(Relaxed),
    }
    .write(json);
}

/// The phone reads a piece of a block and says which blocks it has.
pub fn read(
    asked: (u32, u32, u32, u32),
    json: &mut heapless::String<192>,
    data: &mut [u8; MIC_CLIP_CHUNK],
) -> usize {
    use core::fmt::Write;
    LAST_READ_MS.store(now_ms() as u32, Relaxed);
    let capturing = CAPTURING.load(Relaxed);
    let our_boot = boot();
    let size = with_ring(|ring| {
        let size = mic_stream::answer_read(ring, our_boot, capturing, asked, json, data);
        // Which block that was is in the answer; all that matters here is how far the phone is.
        let (seq, off) = if asked.0 == our_boot && asked.2 >= ring.tail() { (asked.2, asked.3) } else { (ring.tail(), 0) };
        if size > 0 && off as usize + size >= BLOCK {
            READ_UP_TO.fetch_max(seq + 1, Relaxed);
        }
        size
    });
    size.unwrap_or_else(|| {
        let next = NEXT_BLOCK.load(Relaxed);
        let _ = write!(
            json,
            "{{\"ok\":1,\"boot\":{},\"seq\":{},\"off\":0,\"size\":0,\"tail\":{},\"head\":{},\"cap\":{}}}",
            our_boot, next, next, next, capturing as u8
        );
        0
    })
}

/// An update is about to use the staging buffer: the blocks in it are gone. Listening stops by
/// itself (the task sees the update).
pub fn give_up_buffer() {
    if RING_BUSY.swap(1, Relaxed) == 0 {
        // SAFETY: the flag says nothing else holds the ring.
        unsafe {
            if let Some(ring) = (*(&raw mut RING)).take() {
                NEXT_BLOCK.store(ring.head(), Relaxed);
                if ring.head() != ring.tail() {
                    log_println!("[MIC] live: {} blocks not yet read are gone, an update has the buffer", ring.head() - ring.tail());
                }
            }
        }
        RING_BUSY.store(0, Relaxed);
    }
}

/// Make the ring in the staging buffer if there is none.
fn regulator_pin_high() -> bool {
    io_local_hal::gpio::read_bank_words(REGULATOR_PIN)[2] & (1 << (REGULATOR_PIN % 32)) != 0
}

fn make_ring(buffer: (*mut u8, usize)) -> bool {
    if with_ring(|_| ()).is_some() {
        return true;
    }
    let from = RING_AT;
    if buffer.0.is_null() || buffer.1 < from + 8 * BLOCK || RING_BUSY.swap(1, Relaxed) != 0 {
        return false;
    }
    // SAFETY: the part of the staging buffer from `RING_AT` on, which nothing else uses
    // unless an update runs; an update calls `give_up_buffer` first, which drops the ring.
    unsafe {
        let storage = core::slice::from_raw_parts_mut(buffer.0.add(from), buffer.1 - from);
        *(&raw mut RING) = Some(Ring::new(storage, NEXT_BLOCK.load(Relaxed)));
    }
    RING_BUSY.store(0, Relaxed);
    true
}

/// Whether to tell the phone, unasked, that there are blocks it has not read: at most once a
/// second, and only if it has not read for a second. Returns the ring's head to tell it.
fn nudge(last: &mut u32) -> Option<u32> {
    let now = now_ms() as u32;
    if PUSH_ON.load(Relaxed) {
        // It is sent the blocks themselves.
        return None;
    }
    let head = with_ring(|ring| ring.head())?;
    if head > READ_UP_TO.load(Relaxed)
        && now.wrapping_sub(LAST_READ_MS.load(Relaxed)) >= 1_000
        && now.wrapping_sub(*last) >= 1_000
    {
        *last = now;
        Some(head)
    } else {
        None
    }
}

/// Listen until `stop` says to stop. Opens the microphone, takes sound until then, and puts
/// everything back. `tell` is called with the ring's head when the phone should be told there
/// is something to read.
pub async fn run(report: &mut Report, buffer: (*mut u8, usize), stop: impl Fn() -> bool, tell: impl Fn(u32)) {
    *report = Report::new();
    if !make_ring(buffer) {
        log_println!("[MIC] live: no room for the ring of blocks");
        FAULT_UNTIL_MS.store(now_ms() as u32 + 60_000, Relaxed);
        return;
    }
    // The glasses' own storage is looked at now (a third of a second, once), not while listening.
    let _ = crate::audio_store::keeping();
    let Some(open) = mic_capture::open(report).await else {
        log_println!("[MIC] live: the microphone could not be opened; trying again in a minute");
        FAULT_UNTIL_MS.store(now_ms() as u32 + 60_000, Relaxed);
        return;
    };
    let counting = mic_clip::count_cycles(true);
    CAPTURING.store(true, Relaxed);
    let capacity = with_ring(|ring| ring.capacity()).unwrap_or(0);
    log_println!("[MIC] live: listening; room for {} blocks ({} KB)", capacity, capacity as usize * BLOCK / 1024);

    stack_paint();
    let stack_before = stack_deepest();
    let mut longest_frame = 0u32;

    let mut pipeline = Pipeline::new(boot());
    let mut frame = [0i16; FRAME];
    let began_ms = now_ms() as u32;
    let counts_at_start = mic_clip::stream_counts();
    // Samples taken, for the time of each frame: sound that was lost still took its time.
    let mut samples = 0u32;
    let mut encoder_cycles = 0u32;
    let (mut window_ms, mut window_reader) = (began_ms, counts_at_start[5]);
    let (mut looks, mut looks_ms) = (mic_clip::looks(), began_ms);
    let (mut said_ms, mut steady, mut told) = (began_ms, false, 0u32);
    let mut why = "asked to stop";
    let (mut levels, mut heard) = ([Loudness::NONE; 2], 0u32);
    // Frames loud enough at the microphone to be the wearer's own speech are marked so in
    // the blocks (a hint for the desktop; it costs nothing, so it is always on).
    pipeline.mark_by_loudness();
    let mut own = OwnSpeech::new();
    'listening: while !stop() {
        let mut taken = 0;
        while mic_clip::take_frame(&mut frame) {
            let counts = mic_clip::stream_counts();
            let lost = counts[1].wrapping_sub(counts_at_start[1]) + counts[2].wrapping_sub(counts_at_start[2]);
            let at_ms = began_ms.wrapping_add((samples.wrapping_add(lost)) / 16);
            let live = push_caught_up();
            // A phone that has everything so far is waiting for this: short blocks, sent as
            // they close. Otherwise full ones.
            pipeline.limit(live.then_some(LIVE_FRAMES));
            // The bone-conduction test measures one second of this microphone first, as it
            // comes: the frame is kept aside before the gate uses it as working space.
            let measured = crate::vpu_test::reference_wanted().then_some(frame);
            let from = mic_clip::cycles();
            if with_ring(|ring| pipeline.push(&mut frame, at_ms, ring)).is_none() {
                why = "the ring of blocks is gone";
                break 'listening;
            }
            if let Some(measured) = measured {
                crate::vpu_test::reference(&measured, pipeline.last_marked());
            }
            let took = mic_clip::cycles().wrapping_sub(from);
            longest_frame = longest_frame.max(took);
            encoder_cycles = encoder_cycles.wrapping_add(took);
            let speech = pipeline.heard();
            if speech != heard {
                // For the dashboard's listening mark: that speech is heard, and how loud.
                crate::heard::note(pipeline.last_rms());
            }
            levels[regulator_pin_high() as usize].add(pipeline.last_rms(), speech != heard);
            own.add(pipeline.last_rms(), speech != heard, pipeline.last_marked());
            heard = speech;
            samples = samples.wrapping_add(FRAME as u32);
            taken += 1;
            push_step();
            if taken % 4 == 0 {
                yield_now().await;
            }
        }

        push_step();
        let now = now_ms() as u32;
        // The phone is away or not reading: the oldest block it has not had goes to the glasses'
        // own storage, one a pass, if the phone has switched that on (`audio_store::spill`).
        if now.wrapping_sub(LAST_READ_MS.load(Relaxed)) >= crate::audio_store::SPILL_AFTER_MS {
            // Over half full, it no longer waits for the display to be still.
            let filling = with_ring(|ring| (ring.head() - ring.tail()) * 2 > ring.capacity()).unwrap_or(false);
            crate::audio_store::spill(
                filling,
                |block| with_ring(|ring| (ring.read(ring.tail(), 0, block).2 == BLOCK).then(|| ring.tail())).flatten(),
                |number| {
                    let _ = with_ring(|ring| ring.ack(number + 1));
                },
            );
        }
        // The reader must keep looking: one that has stopped is not waited for.
        if now.wrapping_sub(looks_ms) >= 1_000 {
            let seen = mic_clip::looks();
            if seen == looks {
                why = "the reader stopped";
                FAULT_UNTIL_MS.store(now + 60_000, Relaxed);
                break;
            }
            (looks, looks_ms) = (seen, now);
        }
        // Every ten seconds: what the reader and the encoder cost. (The encoder's part includes
        // the reader's interrupts that fell inside it.)
        if now.wrapping_sub(window_ms) >= 10_000 {
            // The whole is the time gone by at the processor's measured clock, not the cycle
            // counter, which may stand still while the processor sleeps.
            let all = (now.wrapping_sub(window_ms) as u64 * (core_hz() / 1000)).max(1);
            let reader = mic_clip::stream_counts()[5];
            if counting {
                READER_SHARE.store((reader.wrapping_sub(window_reader) as u64 * 1000 / all) as u32, Relaxed);
                ENCODER_SHARE.store((encoder_cycles as u64 * 1000 / all) as u32, Relaxed);
            }
            (window_ms, window_reader, encoder_cycles) = (now, reader, 0);
        }
        if !steady && now.wrapping_sub(began_ms) >= 60_000 {
            steady = true;
            probe::marker_write(probe::MARKER_STEADY);
            probe::cut_count_write(0);
        }
        if now.wrapping_sub(said_ms) >= 60_000 {
            said_ms = now;
            say(&pipeline, &counts_at_start, &mut levels);
            own.say(&pipeline);
            say_encoder(&pipeline, &mut longest_frame, stack_before);
        }
        if let Some(head) = nudge(&mut told) {
            tell(head);
        }
        Timer::after(Duration::from_millis(10)).await;
    }

    if crate::vpu_test::switching() {
        why = "the bone-conduction microphone's test";
    }
    let _ = with_ring(|ring| pipeline.stop(ring));
    CAPTURING.store(false, Relaxed);
    log_println!("[MIC] live: stopping ({}) after {} s", why, (now_ms() as u32).wrapping_sub(began_ms) / 1000);
    say(&pipeline, &counts_at_start, &mut levels);
    own.say(&pipeline);
    say_encoder(&pipeline, &mut longest_frame, stack_before);
    mic_capture::close(report, open).await;
    mic_clip::count_cycles(false);
    READER_SHARE.store(0, Relaxed);
    ENCODER_SHARE.store(0, Relaxed);
}

/// Pin 0x4D: stock drives it high at start-up for the microphones' regulator and leaves it;
/// io-local's display driver has it as the right panel's reset and drives it low while the
/// display is off. It is only read here, to set the microphone's level beside it.
const REGULATOR_PIN: u8 = 0x4D;

/// How loud the microphone was over the frames taken while the pin was one way.
#[derive(Clone, Copy)]
struct Loudness {
    frames: u32,
    /// The sum of each frame's RMS, and the largest.
    sum: u32,
    loudest: u32,
    /// Frames the gate took for speech.
    speech: u32,
}

impl Loudness {
    const NONE: Self = Self { frames: 0, sum: 0, loudest: 0, speech: 0 };

    fn add(&mut self, rms: u32, speech: bool) {
        self.frames += 1;
        self.sum = self.sum.saturating_add(rms);
        self.loudest = self.loudest.max(rms);
        self.speech += speech as u32;
    }

    fn mean(&self) -> u32 {
        self.sum / self.frames.max(1)
    }
}

/// What the encoder made and what it cost: bytes for the frames kept, the longest single frame
/// (gate, encoder and whatever interrupted them), and how deep the stack went.
fn say_encoder(pipeline: &Pipeline, longest_frame: &mut u32, stack_before: u32) {
    log_println!(
        "[MIC] live: encoder ADPCM: {} bytes for {} frames kept ({} bit/s while speech); longest frame {} us; stack deepest {} bytes of 65536 ({} before listening)",
        pipeline.bytes,
        pipeline.kept,
        pipeline.bytes as u64 * 8 * 50 / pipeline.kept.max(1) as u64,
        *longest_frame as u64 * 1_000_000 / core_hz(),
        stack_deepest(),
        stack_before
    );
    *longest_frame = 0;
}

/// A whole minute with the supply pin low and next to nothing at the microphone: no supply,
/// not a quiet room (a quiet room reads 15 to 36 with the pin high; no supply reads about 2).
fn deaf(levels: &[Loudness; 2]) -> bool {
    levels[1].frames == 0 && levels[0].frames >= 2500 && levels[0].mean() < 4
}

fn say(pipeline: &Pipeline, at_start: &[u32; 6], levels: &mut [Loudness; 2]) {
    // Since the last line, not since the start: so one minute can be set beside the next.
    log_println!(
        "[MIC] live: at the microphone (rms of a 20 ms frame, out of 32768), pin 4D high: {} frames, mean {} loudest {}, {} taken for speech; pin 4D low: {} frames, mean {} loudest {}, {} taken for speech; the pin is now {} (its output latch {}, display {})",
        levels[1].frames,
        levels[1].mean(),
        levels[1].loudest,
        levels[1].speech,
        levels[0].frames,
        levels[0].mean(),
        levels[0].loudest,
        levels[0].speech,
        if regulator_pin_high() { "high" } else { "low" },
        (io_local_hal::gpio::read_bank_words(REGULATOR_PIN)[0] >> (REGULATOR_PIN % 32)) & 1,
        if io_local_hal::silicon::display_clocks_active() { "on" } else { "off" }
    );
    log_println!("[MIC] live: supply pin 4D at the last opening: {}", crate::mic_capture::supply_helped().words());
    if deaf(levels) {
        log_println!(
            "[MIC] live: DEAF: the microphones had no supply this whole minute (pin 4D low for {} frames, mean level {}): nothing is being heard",
            levels[0].frames,
            levels[0].mean()
        );
        crate::mic_capture::supply_help_again();
    }
    *levels = [Loudness::NONE; 2];
    let counts = mic_clip::stream_counts();
    let (tail, head, lost) = with_ring(|ring| (ring.tail(), ring.head(), ring.lost)).unwrap_or((0, 0, 0));
    let (reader, encoder) = (READER_SHARE.load(Relaxed), ENCODER_SHARE.load(Relaxed));
    log_println!(
        "[MIC] live: read by {}; {}; blocks {}..{} ({} lost), frames kept {} let go {}, the gate has opened {} times; FIFO full {} times (~{} samples), {} samples dropped, longest wait {} us, {} faults; reader {}.{}% encoder {}.{}% of the processor; batteries {}",
        mic_clip::read_by(),
        PushSaid(pushing()),
        tail,
        head,
        lost,
        pipeline.kept,
        pipeline.quiet,
        pipeline.opened(),
        counts[0].wrapping_sub(at_start[0]),
        counts[1].wrapping_sub(at_start[1]),
        counts[2].wrapping_sub(at_start[2]),
        counts[3],
        counts[4],
        reader / 10,
        reader % 10,
        encoder / 10,
        encoder % 10,
        BatterySaid(crate::power_log::battery_tenth_ma())
    );
    mic_clip::dma_say();
}

/// The loudness hint since the last line: frames marked loud and not, and how loud the frames
/// the gate took for speech were on each side of the line, so the line can be set from the log.
struct OwnSpeech {
    frames: u32,
    marked: u32,
    speech: [Levels; 2],
}

impl OwnSpeech {
    const fn new() -> Self {
        Self { frames: 0, marked: 0, speech: [Levels::new(), Levels::new()] }
    }

    fn add(&mut self, rms: u32, speech: bool, marked: bool) {
        self.frames += 1;
        self.marked += marked as u32;
        if speech {
            self.speech[marked as usize].add(rms);
        }
    }

    fn say(&mut self, pipeline: &Pipeline) {
        let [not, loud] = &self.speech;
        log_println!(
            "[MIC] live: own speech by loudness (on at rms {} for {} frames, off under {} for {}): since the last line {} frames marked and {} not; speech frames marked: {}, rms median {} p90 {}; speech frames not marked: {}, rms median {} p90 {}; of the frames kept so far {} marked and {} not",
            LOUD_ON_RMS,
            LOUD_ON_FRAMES,
            LOUD_OFF_RMS,
            LOUD_OFF_FRAMES,
            self.marked,
            self.frames - self.marked,
            loud.frames(),
            loud.percentile(50),
            loud.percentile(90),
            not.frames(),
            not.percentile(50),
            not.percentile(90),
            pipeline.marks_own,
            pipeline.marks_kept - pipeline.marks_own
        );
        *self = Self::new();
    }
}

/// What the batteries give, for the log.
struct BatterySaid(Option<i32>);

impl core::fmt::Display for BatterySaid {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(tenths) => write!(f, "{} mA", crate::power_log::Tenths(tenths)),
            None => f.write_str("not read yet"),
        }
    }
}

/// How blocks reach the phone, for the log.
struct PushSaid(bool);

impl core::fmt::Display for PushSaid {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let [pieces, bytes, blocks] = [PUSHED[0].load(Relaxed), PUSHED[1].load(Relaxed), PUSHED[2].load(Relaxed)];
        if self.0 {
            write!(f, "sent to the phone as made: {} blocks in {} pieces, {} bytes so far", blocks, pieces, bytes)
        } else {
            write!(f, "the phone asks for each block ({} blocks were sent unasked before)", blocks)
        }
    }
}
