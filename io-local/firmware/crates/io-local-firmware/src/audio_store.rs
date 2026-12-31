//! The glasses' side of keeping sound while the phone is away: the log in
//! `io_local_storage::audio_log`, joined to the real NAND chip, and the one-block test that must
//! pass on a pair of glasses before anything else is written to them.
//!
//! This file and `io_local_storage::nand::audio_*` are the only code in io-local that changes the
//! NAND chip. What they can send it: write enable (`0x06`), block erase (`0xD8`), program load
//! (`0x02`, `0x84`), program execute (`0x10`), and the reads the backup uses (`0x13`, `0x0B`,
//! `0x0F`), and one set-feature, once a start, that takes the chip's block lock off as stock
//! does (`nand::clear_protection`). If the lock stays on nothing is written and the test says
//! so, but what is stored can still be read. Only blocks 465..=1003 (stock's data partition) can
//! be reached, and of those only the ones the block map has not replaced.
//!
//! Nothing is kept on the chip until two things have happened: the one-block test has passed
//! since the glasses were last switched on, and the phone has said to keep sound here (kind 27,
//! the switch in Lens). That second step is the one that cannot be undone: it erases the two
//! blocks stock's filesystem starts from, so stock finds no filesystem and makes itself a new,
//! empty one if it ever runs again (proved from stock's code: see the store's notes). It is
//! logged, and it leaves the log's mark on the chip, which is what "kept" means from then on:
//! there is no other flag. Switching it off erases the log and the mark.
//!
//! Nothing here is called from an interrupt, and nothing waits with interrupts off: every
//! critical section is one command or at most 64 bytes on the wire (about 0.2 ms).
//!
//! For the microphone task: see `scratchpad/audiostore/API.md`.

// The calls for the microphone task are not used until it spills to the store.
#![allow(dead_code)]

use core::cell::UnsafeCell;
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use io_local_pac::{mem, read32, write32};
use io_local_storage::audio_log::{self, AudioChip, AudioLog, BlockTest, ChipFault, LogError, PageCache, TestPhase, MAX_BLOCKS, PAGE};
use io_local_storage::nand::{self, EccClass};
use io_local_storage::saved_log::{DASH_FIRST, Reserve, RESERVE_BLOCKS, RESERVE_FIRST};
use io_local_storage::NandFlash;

pub const KIND_TEST: u32 = 24;
pub const KIND_STATUS: u32 = 25;
pub const KIND_FORGET: u32 = 26;
/// Whether sound is kept on the chip: asked, switched on (the takeover), or switched off.
pub const KIND_KEEP: u32 = 27;
/// The phone reads stored sound, says what it has, and says what its clock reads.
pub const KIND_READ: u32 = 28;

/// Where stock's data partition starts, how many blocks it has, and where its table of
/// physical blocks is in a record of the block map.
const DATA_FIRST: u16 = 465;
const DATA_BLOCKS: usize = 539;
const DATA_TABLE: usize = 0x4C8;
/// Stock's filesystem keeps its root in the partition's first two blocks. The log never writes
/// them; it erases them, so that stock finds no filesystem (and makes a new one) rather than
/// one whose files have been written over.
const KEPT_BLANK: usize = 2;
/// Nothing is written until the boot latch has been re-armed.
const QUIET_AFTER_BOOT_MS: u64 = 75_000;

/// The note that survives a warm reset: a magic word, where the test got to, and the block.
const NOTE: u32 = mem::BOOT_RECORD_ADDR + 0x1800;
const NOTE_MAGIC: u32 = 0x4F53_5454; // "OSTT"
const NOTE_RUNNING: u32 = 1;
const NOTE_PASSED: u32 = 2;
const NOTE_FAILED: u32 = 3;
/// A test was running when the glasses restarted. It is not run again without being told to.
const NOTE_CUT_SHORT: u32 = 4;

fn note() -> (u32, u32) {
    // SAFETY: three words of retained RAM that nothing else uses (see the API note).
    unsafe {
        if read32(NOTE) == NOTE_MAGIC { (read32(NOTE + 4), read32(NOTE + 8)) } else { (0, 0) }
    }
}

fn set_note(state: u32, block: u32) {
    // SAFETY: as above.
    unsafe {
        write32(NOTE, NOTE_MAGIC);
        write32(NOTE + 4, state);
        write32(NOTE + 8, block);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Not allowed to write now: not tested, too soon after boot, an update is running, or the chip is locked.
    Off,
    /// Called while another call was in progress.
    Busy,
    NoRoom,
    Missing,
    Damaged,
}

impl From<LogError> for Error {
    fn from(error: LogError) -> Self {
        match error {
            LogError::NoRoom => Self::NoRoom,
            LogError::Missing => Self::Missing,
            LogError::Damaged => Self::Damaged,
        }
    }
}

static NAND: NandFlash = NandFlash::new();

/// How long an erase and a page program are waited for: twice the slowest a chip of this kind takes (10 ms and under
/// 1 ms). Everything else on the glasses stands still meanwhile.
const ERASE_LIMIT_MS: u64 = 20;
const PROGRAM_LIMIT_MS: u64 = 5;
/// Times in a row the chip was waited for in vain. At the third it is left alone until the next start: each try costs
/// the picture a few frames, and what is on it can still be read if it comes back.
static SILENT: AtomicU8 = AtomicU8::new(0);
const SILENT_MOST: u8 = 3;

struct Chip;

impl Chip {
    /// Waits for an erase or program with interrupts on, and gives the chip's status.
    fn wait(limit_ms: u64) -> Result<u8, ChipFault> {
        let began = io_local_hal::time::now_ms();
        loop {
            match nand::audio_busy() {
                Ok(Some(status)) => {
                    SILENT.store(0, Ordering::Relaxed);
                    return Ok(status);
                }
                Ok(None) if io_local_hal::time::now_ms().wrapping_sub(began) <= limit_ms => {}
                _ => return Self::silent(),
            }
        }
    }

    fn silent<R>() -> Result<R, ChipFault> {
        if SILENT.fetch_add(1, Ordering::Relaxed) + 1 >= SILENT_MOST && UNLOCKED.swap(false, Ordering::Relaxed) {
            crate::log_println!("[NAND] the chip does not answer: nothing more is written to it until the next start");
        }
        Err(ChipFault::Failed)
    }

    /// `failed`: the chip's failure bit for what was just done. A locked block fails the same
    /// way as a worn one, so the first failure of a start looks at the lock again (reads it
    /// only: it is taken off at the start and at no other time). If it is back, writing stops.
    fn outcome(failed: u8) -> Result<(), ChipFault> {
        if failed == 0 {
            return Ok(());
        }
        if !RECHECKED.swap(true, Ordering::Relaxed)
            && let Ok(now) = NAND.get_feature(nand::FEATURE_PROTECT)
        {
            crate::log_println!("[NAND] a write failed; protection is 0x{:02x}", now);
            if now & nand::PROTECT_BLOCKS != 0 {
                UNLOCKED.store(false, Ordering::Relaxed);
            }
        }
        Err(ChipFault::Failed)
    }
}

impl AudioChip for Chip {
    fn erase(&mut self, block: u16) -> Result<(), ChipFault> {
        if !UNLOCKED.load(Ordering::Relaxed) {
            return Err(ChipFault::Failed);
        }
        nand::audio_erase_begin(block as u32).or_else(|_| Self::silent())?;
        Self::outcome(Self::wait(ERASE_LIMIT_MS)? & nand::AUDIO_ERASE_FAILED)
    }

    fn program(&mut self, page: u32, data: &[u8; PAGE]) -> Result<(), ChipFault> {
        if !UNLOCKED.load(Ordering::Relaxed) {
            return Err(ChipFault::Failed);
        }
        for (index, piece) in data.chunks(nand::AUDIO_PIECE).enumerate() {
            nand::audio_program_load((index * nand::AUDIO_PIECE) as u16, piece, index == 0).or_else(|_| Self::silent())?;
        }
        nand::audio_program_begin(page).or_else(|_| Self::silent())?;
        Self::outcome(Self::wait(PROGRAM_LIMIT_MS)? & nand::AUDIO_PROGRAM_FAILED)
    }

    fn read(&mut self, page: u32, col: u16, out: &mut [u8]) -> Result<bool, ChipFault> {
        // The page goes into the chip's buffer in a stretch of its own, so that no stretch with
        // interrupts off has both that wait and bytes to move.
        NAND.read_page_slice_status(page, 0, &mut []).map_err(|_| ChipFault::Uncorrectable)?;
        let mut worst = EccClass::Clean;
        for (index, piece) in out.chunks_mut(nand::AUDIO_PIECE).enumerate() {
            let status = NAND
                .read_page_slice_status(page, col + (index * nand::AUDIO_PIECE) as u16, piece)
                .map_err(|_| ChipFault::Uncorrectable)?;
            worst = worst.worse(EccClass::from_status(status));
        }
        match worst {
            EccClass::Failed => Err(ChipFault::Uncorrectable),
            EccClass::Clean => Ok(false),
            _ => Ok(true),
        }
    }
}

struct State {
    /// The log and the test are held in place (the log is 15 KB): `has_log` and `has_test` say
    /// whether they have been set up. Everything here starts as zeros, so none of it is carried
    /// in the firmware's image.
    log: AudioLog,
    has_log: bool,
    test: BlockTest,
    has_test: bool,
    /// Stock's two root blocks have been seen (or made) blank in this boot.
    taken: bool,
    /// The headers of an earlier boot were found: the storage was tested and taken before.
    found: bool,
    /// The page the phone is reading.
    cache: PageCache,
    /// The microphone block on its way from the ring in memory to the chip.
    spill: [u8; PAGE],
    /// Which of the four blocks set aside for saved settings, and of the four before them set
    /// aside for dashboards, the block map has not replaced.
    reserve: [bool; RESERVE_BLOCKS],
    dash_reserve: [bool; RESERVE_BLOCKS],
}

struct Shared(UnsafeCell<State>);
impl State {
    fn log(&self) -> Option<&AudioLog> {
        self.has_log.then_some(&self.log)
    }

    fn log_mut(&mut self) -> Option<&mut AudioLog> {
        if self.has_log { Some(&mut self.log) } else { None }
    }

    fn test(&self) -> Option<&BlockTest> {
        self.has_test.then_some(&self.test)
    }
}

// SAFETY: only ever entered through `with`, which lets one caller in at a time.
unsafe impl Sync for Shared {}

static STATE: Shared = Shared(UnsafeCell::new(State { log: AudioLog::empty(), has_log: false, test: BlockTest::idle(), has_test: false, taken: false, found: false, cache: PageCache::new(), spill: [0; PAGE], reserve: [false; RESERVE_BLOCKS], dash_reserve: [false; RESERVE_BLOCKS] }));
static BUSY: AtomicBool = AtomicBool::new(false);
static PASSED: AtomicBool = AtomicBool::new(false);
/// 0 not looked at, 1 can be read, 2 not usable (no chip, no block map, or no error correction).
static CHIP: AtomicU8 = AtomicU8::new(0);
/// The chip's block lock is off: it can be written as well as read. Set by `look`.
static UNLOCKED: AtomicBool = AtomicBool::new(false);
/// The lock has been looked at again after a failed write (once a start).
static RECHECKED: AtomicBool = AtomicBool::new(false);
/// How far `look` got when the chip was found not usable.
static WHY_NOT: AtomicU8 = AtomicU8::new(0);

fn why_not_usable() -> &'static str {
    match WHY_NOT.load(Ordering::Relaxed) {
        3 => "the storage chip has its error correction off",
        4 => "the storage chip's block map could not be read",
        _ => "the storage chip did not answer",
    }
}

fn with<R>(work: impl FnOnce(&mut State) -> R) -> Result<R, Error> {
    if BUSY.swap(true, Ordering::Acquire) {
        return Err(Error::Busy);
    }
    // SAFETY: BUSY admits one caller, and nothing here is reached from an interrupt.
    let result = work(unsafe { &mut *STATE.0.get() });
    BUSY.store(false, Ordering::Release);
    Ok(result)
}

/// The blocks the log may use: stock's data partition, less its first two and less any block
/// the block map has replaced with a spare (a bad one). `None` if the map cannot be read.
fn ring() -> Option<([u16; MAX_BLOCKS], usize)> {
    let mut best: Option<(u32, u32)> = None;
    for slot in 0..32u32 {
        let mut head = [0u8; 12];
        NAND.read_page_slice_status(slot * 2, 0, &mut head).ok()?;
        let word = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        if word(0) == 0x4E41_4E44 && word(4) == 2 && word(8) != u32::MAX && best.is_none_or(|(_, seq)| word(8) > seq) {
            best = Some((slot, word(8)));
        }
    }
    let (slot, _) = best?;
    let mut blocks = [0u16; MAX_BLOCKS];
    let mut count = 0;
    for index in KEPT_BLANK..DATA_BLOCKS {
        // The table crosses from the record's first page into its second.
        let at = DATA_TABLE + index * 2;
        let mut entry = [0u8; 2];
        NAND.read_page_slice_status(slot * 2 + (at / PAGE) as u32, (at % PAGE) as u16, &mut entry).ok()?;
        if u16::from_le_bytes(entry) == DATA_FIRST + index as u16 {
            blocks[count] = DATA_FIRST + index as u16;
            count += 1;
        }
    }
    (count >= 16).then_some((blocks, count))
}

/// Looks at the chip once: is it there and correcting errors, and is there a log on it. Takes
/// its block lock off first; if that fails the chip can still be read (see [`refused`]).
fn look(state: &mut State) -> bool {
    match CHIP.load(Ordering::Relaxed) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    let usable = (|| {
        WHY_NOT.store(1, Ordering::Relaxed);
        if !crate::store_backup::nand_ready() {
            return None;
        }
        // The chip comes out of power-on with every block locked (seen on the glasses after a
        // full power reset); a warm restart keeps it as it was. It has been reset and has
        // given its name by now (`nand_ready`), so it is ready for this.
        match nand::clear_protection() {
            Ok(lock) => {
                crate::log_println!("[NAND] protection was 0x{:02x} now 0x{:02x}", lock.was, lock.now);
                UNLOCKED.store(!lock.locked(), Ordering::Relaxed);
            }
            Err(_) => crate::log_println!("[NAND] protection could not be read or cleared"),
        }
        // Error correction (B0 bit 4) must be on. It is not changed here.
        WHY_NOT.store(3, Ordering::Relaxed);
        if NAND.get_feature(0xB0).ok()? & 0x10 == 0 {
            return None;
        }
        WHY_NOT.store(4, Ordering::Relaxed);
        let (blocks, count) = ring()?;
        state.log.reset(&blocks[..count]);
        // The last four blocks are the saved settings' (`crate::saved`) and the four before them
        // the dashboards' (`crate::dash`): the log writes none of them from here on, and only
        // finishes with sound an earlier firmware left there.
        state.log.retire_from(DASH_FIRST);
        for (at, usable) in state.dash_reserve.iter_mut().enumerate() {
            *usable = blocks[..count].contains(&(DASH_FIRST + at as u16));
        }
        for (at, usable) in state.reserve.iter_mut().enumerate() {
            *usable = blocks[..count].contains(&(RESERVE_FIRST + at as u16));
        }
        state.found = state.log.scan(&mut Chip);
        state.has_log = true;
        Some(())
    })()
    .is_some();
    CHIP.store(if usable { 1 } else { 2 }, Ordering::Relaxed);
    usable
}

fn quiet() -> Option<&'static str> {
    if io_local_hal::time::now_ms() < QUIET_AFTER_BOOT_MS {
        Some("too soon after starting")
    } else if io_local_bt::bulk::paused() {
        Some("an update is running")
    } else {
        None
    }
}

/// Why nothing may be written now, if so. Reading needs only `look`.
fn refused(state: &mut State) -> Option<&'static str> {
    if let Some(why) = quiet() {
        Some(why)
    } else if !look(state) {
        Some(why_not_usable())
    } else if !UNLOCKED.load(Ordering::Relaxed) {
        Some("the storage chip is locked against writing")
    } else {
        None
    }
}

/// The one-block test has passed since the glasses were last switched on.
fn tested(state: &State) -> bool {
    let _ = state;
    PASSED.load(Ordering::Relaxed) || note().0 == NOTE_PASSED
}

/// The phone has said to keep sound here, now or before: the chip carries the log's mark.
fn kept(state: &State) -> bool {
    state.log().is_some_and(|log| log.kept())
}

/// Whether sound may be stored now.
pub fn ready() -> bool {
    with(|state| refused(state).is_none() && kept(state)).unwrap_or(false)
}

/// Makes sure stock's two root blocks are blank, once a boot, before the first write. The
/// first time ever this is the takeover (see `keep`); later it only finds them blank, unless
/// stock has run in between and made itself a new filesystem, which is then taken again: the
/// log is about to write over that filesystem's blocks, and stock must not find a root that
/// points into them.
fn take(state: &mut State, first: bool) -> Result<(), Error> {
    if state.taken {
        return Ok(());
    }
    for block in DATA_FIRST..DATA_FIRST + KEPT_BLANK as u16 {
        let mut start = [0u8; 32];
        let read = Chip.read(block as u32 * 64, 0, &mut start);
        if read.is_err() || start.iter().any(|&byte| byte != 0xFF) {
            if first {
                crate::log_println!("[STORE] taking over stock's data area: erasing block {} (stock's filesystem root)", block);
            } else {
                crate::log_println!("[STORE] stock has run and made a filesystem since: erasing block {} again", block);
            }
            Chip.erase(block).map_err(|_| Error::NoRoom)?;
        }
    }
    state.taken = true;
    Ok(())
}

fn writing<R>(work: impl FnOnce(&mut AudioLog) -> Result<R, LogError>) -> Result<R, Error> {
    with(|state| {
        if refused(state).is_some() || !kept(state) {
            return Err(Error::Off);
        }
        take(state, false)?;
        state.cache.clear();
        let log = state.log_mut().ok_or(Error::Off)?;
        log.set_uptime(io_local_hal::time::now_ms());
        work(log).map_err(Error::from)
    })?
}

/// The phone's switch. On: the takeover, once, if the test has passed. Off: everything stored
/// and the mark are erased, a block a call. `Ok(true)`: it is now as asked.
fn keep(state: &mut State, on: bool) -> Result<bool, &'static str> {
    if let Some(why) = refused(state) {
        return Err(why);
    }
    if on {
        if kept(state) {
            return Ok(true);
        }
        if !tested(state) {
            return Err("the storage test has not passed since the glasses were switched on");
        }
        crate::log_println!("[STORE] the phone says to keep sound on the glasses: taking over stock's data area (blocks 465 to 1003), once");
        take(state, true).map_err(|_| "a block of stock's filesystem root would not erase")?;
        let log = state.log_mut().ok_or("no log")?;
        log.set_uptime(io_local_hal::time::now_ms());
        log.mark(&mut Chip).map_err(|_| "no block would take the log's mark")?;
        crate::log_println!("[STORE] taken: {} blocks for sound; stock will make itself an empty data area if it runs", log.counts().blocks);
        Ok(true)
    } else {
        state.cache.clear();
        let Some(log) = state.log_mut() else { return Ok(true) };
        if !log.kept() {
            return Ok(true);
        }
        let done = log.unmark(&mut Chip);
        if done {
            crate::log_println!("[STORE] the phone says not to keep sound on the glasses: everything stored is erased");
        }
        Ok(done)
    }
}

/// Whether one of the four blocks set aside for saved settings carries that store's header:
/// four short reads, made only when a setting is to be written while no sound is kept.
fn store_block(state: &State) -> bool {
    (0..RESERVE_BLOCKS).any(|at| {
        let mut head = [0u8; 20];
        state.reserve[at]
            && Chip.read((RESERVE_FIRST as u32 + at as u32) * 64, 0, &mut head).is_ok()
            && io_local_storage::saved_log::is_block_header(&head)
    })
}

/// For the saved settings (`crate::saved`), which live in the last four blocks of this area:
/// the chip, what is known of those four, and a page to build in (the one the microphone's
/// blocks pass through, free between two of them). One caller at a time, the same as
/// everything here. Reading needs only a chip that answers, locked or not. Writing needs all that storing
/// sound needs: not too soon after starting, no update running, and the area taken from
/// stock: sound kept here now, or kept once and the store begun then. Switching sound-keeping
/// off afterwards does not stop settings being saved. Until the first time, the area is still
/// stock's filesystem and nothing is written.
pub(crate) fn saved_access<R>(writing: bool, work: impl FnOnce(&mut dyn AudioChip, Reserve, &mut [u8; PAGE]) -> R) -> Result<R, &'static str> {
    access(RESERVE_FIRST, writing, work)
}

/// The same for the dashboards made in Lens (`crate::dash`), in the four blocks before those.
pub(crate) fn dash_access<R>(writing: bool, work: impl FnOnce(&mut dyn AudioChip, Reserve, &mut [u8; PAGE]) -> R) -> Result<R, &'static str> {
    access(DASH_FIRST, writing, work)
}

/// Another has the chip: it is free again in a moment.
pub(crate) const IN_USE: &str = "the storage chip is in use";

fn access<R>(first: u16, writing: bool, work: impl FnOnce(&mut dyn AudioChip, Reserve, &mut [u8; PAGE]) -> R) -> Result<R, &'static str> {
    with(|state| {
        if !look(state) {
            return Err(why_not_usable());
        }
        if writing {
            if let Some(why) = refused(state) {
                return Err(why);
            }
            // Sound kept now, or kept once and a block of the store's own written then: the
            // area is not stock's any more (`saved_log::may_write`). Otherwise it still is.
            if !io_local_storage::saved_log::may_write(kept(state), store_block(state)) {
                return Err("sound has never been kept on these glasses, so the storage is still stock's");
            }
            take(state, false).map_err(|_| "a block of stock's filesystem root would not erase")?;
        }
        let mut held = [false; RESERVE_BLOCKS];
        for (at, held) in held.iter_mut().enumerate() {
            *held = state.log.holds(first + at as u16);
        }
        let usable = if first == DASH_FIRST { state.dash_reserve } else { state.reserve };
        Ok(work(&mut Chip, Reserve { usable, held }, &mut state.spill))
    })
    .unwrap_or(Err(IN_USE))
}

/// Whether the phone has said to keep sound on the glasses (and they can).
pub fn keeping() -> bool {
    with(|state| look(state) && keeps(state)).unwrap_or(false)
}

/// As [`kept`], and the chip can be written: what the phone is told, so that it goes on asking
/// (and is told why not) while the chip is locked.
fn keeps(state: &State) -> bool {
    UNLOCKED.load(Ordering::Relaxed) && kept(state)
}

/// How long the phone must not have read before the microphone's blocks go to the chip.
pub const SPILL_AFTER_MS: u32 = 5_000;

/// For the listening task, a call a pass while the phone is not reading: moves the oldest
/// block the phone has not had from the ring in memory to the chip. `oldest` copies that block
/// into the buffer it is given and says its number (`None`: there is none); `stored` is told
/// the number once the block is on the chip and has read back right, and only then, so the
/// ring lets go of nothing that is not safely kept. Does nothing unless the phone has switched
/// keeping on.
///
/// Each call does one thing to the chip, 7 ms at the most (an erase, every 63 pages, usually 3 and never more than
/// [`ERASE_LIMIT_MS`]), and a block takes three or four calls. While something moves on the display it waits, unless the
/// ring in memory is filling up (`urgent`): there is a minute's room, and an animation is over in half a second.
pub fn spill(urgent: bool, oldest: impl FnOnce(&mut [u8; PAGE]) -> Option<u32>, stored: impl FnOnce(u32)) {
    static AGAIN_MS: AtomicU32 = AtomicU32::new(0);
    let now = io_local_hal::time::now_ms();
    if (!urgent && crate::dash::moving()) || (AGAIN_MS.load(Ordering::Relaxed).wrapping_sub(now as u32) as i32) > 0 {
        return;
    }
    let _ = with(|state| {
        if refused(state).is_some() || !kept(state) {
            return;
        }
        let failed = if !state.taken {
            take(state, false).is_err()
        } else if let Some(number) = oldest(&mut state.spill) {
            state.cache.clear();
            state.log.set_uptime(now);
            match state.log.append_numbered(&mut Chip, number, &state.spill) {
                Ok(Some(_)) => {
                    stored(number);
                    false
                }
                Ok(None) => false,
                Err(_) => true,
            }
        } else {
            false
        };
        if failed {
            // Not at once again, a hundred times a second.
            AGAIN_MS.store((now as u32).wrapping_add(5_000), Ordering::Relaxed);
        }
    });
}

/// Stores one microphone block. See the API note for what the cursor is.
pub fn append(block: &[u8; PAGE]) -> Result<u32, Error> {
    writing(|log| log.append(&mut Chip, block))
}

pub fn read(cursor: u32, out: &mut [u8; PAGE]) -> Result<(), Error> {
    with(|state| {
        if !look(state) {
            return Err(Error::Off);
        }
        state.log_mut().ok_or(Error::Off)?.read(&mut Chip, cursor, out).map_err(Error::from)
    })?
}

pub fn next(cursor: u32) -> Option<u32> {
    with(|state| state.log().and_then(|log| log.next(cursor))).ok().flatten()
}

pub fn oldest() -> Option<u32> {
    with(|state| if look(state) { state.log().and_then(|log| log.oldest()) } else { None }).ok().flatten()
}

pub fn end() -> u32 {
    with(|state| if look(state) { state.log().map_or(0, |log| log.end()) } else { 0 }).unwrap_or(0)
}

pub fn lost() -> u32 {
    with(|state| state.log().map_or(0, |log| log.lost())).unwrap_or(0)
}

/// The phone has everything below `below`. Erases at most one block; returns true when done.
pub fn acknowledge(below: u32) -> bool {
    writing(|log| Ok(log.acknowledge(&mut Chip, below))).unwrap_or(true)
}

/// Erases what is stored, a block a call. Returns true when nothing is left.
pub fn forget() -> bool {
    // Glasses that hold nothing are not written to for the asking.
    if with(|state| look(state) && state.log().is_some_and(|log| log.counts().used == 0)).unwrap_or(false) {
        return true;
    }
    match writing(|log| log.forget(&mut Chip)) {
        Ok(done) => done,
        // Never tested, or no chip: nothing was ever stored.
        Err(Error::Off) => with(|state| !kept(state)).unwrap_or(false),
        Err(_) => false,
    }
}

/// Answers the storage test, status, forget, keep and read requests (`0xF3` kinds 24..=28).
pub fn answer(kind: u32, meta: &[u8], json: &mut heapless::String<192>, data: &mut [u8; io_local_storage::backup::CHUNK]) -> usize {
    let get = |key: &str| io_local_storage::backup::json_u32(meta, key);
    let asked = |key: &str| get(key).unwrap_or(0);
    if kind == KIND_READ {
        // What the phone has may go, a block a request, if writing is allowed now.
        if let Some(below) = get("ack") {
            let _ = acknowledge(below);
        }
        return with(|state| {
            if !look(state) {
                let _ = write!(json, "{{\"ok\":1,\"c\":0,\"off\":0,\"size\":0,\"next\":0,\"end\":0}}");
                return 0;
            }
            let log = &mut state.log;
            if let Some(wall) = get("ws") {
                log.set_wall(io_local_hal::time::now_ms(), wall, asked("wm") as u16);
            }
            audio_log::answer_read(log, &mut Chip, &mut state.cache, asked("c"), asked("off"), json, data)
        })
        .unwrap_or_else(|_| {
            let _ = write!(json, "{{\"ok\":0,\"err\":\"busy\"}}");
            0
        });
    }
    let _ = match kind {
        KIND_KEEP => with(|state| {
            let result = match get("set") {
                Some(on) => keep(state, on == 1).map(|done| (on == 1, done)),
                None => {
                    look(state);
                    Ok((keeps(state), true))
                }
            };
            match result {
                Ok((on, done)) => write!(
                    json,
                    "{{\"ok\":1,\"keep\":{},\"done\":{},\"tested\":{},\"chip\":{}}}",
                    keeps(state) as u8, (done && keeps(state) == on) as u8, tested(state) as u8, (CHIP.load(Ordering::Relaxed) == 1 && UNLOCKED.load(Ordering::Relaxed)) as u8
                ),
                Err(why) => write!(json, "{{\"ok\":1,\"keep\":{},\"done\":1,\"why\":\"{}\"}}", keeps(state) as u8, why),
            }
        })
        .unwrap_or_else(|_| write!(json, "{{\"ok\":0,\"err\":\"busy\"}}")),
        KIND_TEST => match with(|state| test_step(state, asked("again") == 1)) {
            Ok(()) => with(|state| test_report(state, json)).unwrap_or(Ok(())),
            Err(_) => write!(json, "{{\"ok\":0,\"err\":\"busy\"}}"),
        },
        KIND_STATUS => with(|state| {
            let usable = look(state) && UNLOCKED.load(Ordering::Relaxed);
            let counts = state.log().map(|log| log.counts()).unwrap_or_default();
            let (first, end) = state.log().map_or((0, 0), |log| (log.oldest().unwrap_or(log.end()), log.end()));
            write!(
                json,
                "{{\"ok\":1,\"chip\":{},\"tested\":{},\"blocks\":{},\"used\":{},\"bad\":{},\"written\":{},\"lost\":{},\"erases\":{},\"fixed\":{},\"first\":{},\"end\":{}}}",
                usable as u8, (tested(state) || kept(state)) as u8, counts.blocks, counts.used, counts.bad, counts.written, counts.lost, counts.erases, counts.corrected, first, end
            )
        })
        .unwrap_or_else(|_| write!(json, "{{\"ok\":0,\"err\":\"busy\"}}")),
        KIND_FORGET => write!(json, "{{\"ok\":1,\"done\":{}}}", forget() as u8),
        _ => write!(json, "{{\"ok\":0,\"err\":\"unsupported\"}}"),
    };
    0
}

fn test_step(state: &mut State, again: bool) {
    if state.has_test && !state.test.finished() {
        let test = &mut state.test;
        let mut clock = || embassy_time::Instant::now().as_micros();
        let phase = test.step(&mut Chip, &mut clock);
        match phase {
            TestPhase::Passed => {
                PASSED.store(true, Ordering::Relaxed);
                set_note(NOTE_PASSED, test.block() as u32);
                crate::log_println!("[STORE] test passed: block {} erase {} us, program {} us, {} pages corrected", test.block(), test.erase_us, test.program_us, test.corrected);
            }
            TestPhase::Failed(why, page) => {
                set_note(NOTE_FAILED, test.block() as u32);
                crate::log_println!("[STORE] test failed: {} at block {} page {}", why, test.block(), page);
            }
            TestPhase::Erase => set_note(NOTE_RUNNING, test.block() as u32),
            _ => {}
        }
        return;
    }
    if state.has_test && !again {
        // Finished: the answer is repeated until a new test is asked for.
        return;
    }
    // A new test. Refused if the last one was cut short by a restart, unless told to go again.
    let (was, block) = note();
    if was == NOTE_RUNNING {
        set_note(NOTE_CUT_SHORT, block);
    }
    state.has_test = false;
    if (note().0 == NOTE_CUT_SHORT && !again) || refused(state).is_some() {
        return;
    }
    if let Some((blocks, count)) = ring() {
        // Never one of the eight blocks set aside for dashboards and saved settings (they are
        // the list's last).
        let count = blocks[..count].iter().filter(|&&block| block < DASH_FIRST).count();
        state.test.reset(&blocks[..count]);
        state.has_test = true;
    }
}

fn test_report(state: &mut State, json: &mut heapless::String<192>) -> core::fmt::Result {
    let Some(test) = state.test() else {
        let why = if note().0 == NOTE_CUT_SHORT {
            "the glasses restarted during the last test"
        } else {
            refused(state).unwrap_or_else(why_not_usable)
        };
        return write!(json, "{{\"ok\":1,\"done\":1,\"pass\":0,\"why\":\"{}\",\"block\":{}}}", why, note().1);
    };
    match test.phase() {
        TestPhase::Passed => write!(
            json,
            "{{\"ok\":1,\"done\":1,\"pass\":1,\"block\":{},\"eraseUs\":{},\"programUs\":{},\"fixed\":{}}}",
            test.block(), test.erase_us, test.program_us, test.corrected
        ),
        TestPhase::Failed(why, page) => write!(json, "{{\"ok\":1,\"done\":1,\"pass\":0,\"why\":\"{}\",\"block\":{},\"page\":{}}}", why, test.block(), page),
        phase => write!(json, "{{\"ok\":1,\"done\":0,\"phase\":\"{}\",\"block\":{},\"page\":{}}}", phase.name(), test.block(), test.page()),
    }
}
