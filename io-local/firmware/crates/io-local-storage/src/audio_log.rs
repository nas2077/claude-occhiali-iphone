//! A log of microphone blocks on the NAND chip, for the hours the phone is away.
//!
//! One NAND page holds one 2,048-byte block exactly as the microphone made it (it carries its
//! own boot number, sequence, time and checksum; this module never looks inside). The log lives
//! in the blocks of stock's data partition and nowhere else. Page 0 of every block it uses is
//! its own header with a generation number that only grows, so after a restart the log is found
//! again by reading one header from each block, and a place in it is a *cursor*:
//! `generation << 6 | page`, pages 1 to 63.
//!
//! Blocks are used in a ring. A block is always erased before it is written; every page is read
//! back and compared after it is programmed. A block whose erase or program fails is left alone
//! for the rest of this boot: nothing here ever touches stock's bad-block map or its spare
//! blocks. When the ring is full the oldest block is erased and what the phone had not taken
//! from it is counted as lost. A power cut can leave at most the page being written torn; the
//! next boot starts a new block and never writes into a block it did not just erase.

/// Bytes in a page, and in a microphone block.
pub const PAGE: usize = 2048;
/// Pages in a block; the first is the header.
pub const PAGES: u32 = 64;
/// Most blocks a log may span (stock's data partition has 539).
pub const MAX_BLOCKS: usize = 539;
const MAGIC: u32 = 0x4455_414F; // "OAUD"
const VERSION: u32 = 2;
/// Bytes of a block's first page that are its header.
pub const HEADER: usize = 40;

/// What the chip did not do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipFault {
    /// The chip said the erase or program failed, or did not answer.
    Failed,
    /// The page could not be corrected when read.
    Uncorrectable,
}

/// The chip as the log needs it. `block` and `page` are physical.
pub trait AudioChip {
    fn erase(&mut self, block: u16) -> Result<(), ChipFault>;
    fn program(&mut self, page: u32, data: &[u8; PAGE]) -> Result<(), ChipFault>;
    /// Reads `out.len()` bytes of a page from `col`. `Ok(true)`: the chip had to correct it.
    fn read(&mut self, page: u32, col: u16, out: &mut [u8]) -> Result<bool, ChipFault>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogError {
    /// No block could be made ready to write: every one failed.
    NoRoom,
    /// Nothing is stored at that cursor (never written, acknowledged, or overwritten).
    Missing,
    /// The page is there and the chip could not read it right.
    Damaged,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Slot {
    /// Not known to be erased: erased before use.
    Unknown = 0,
    /// Erased in this boot and not written since.
    Erased,
    /// Holds a header and pages.
    Used,
    /// An erase or program failed here in this boot.
    Bad,
}

/// What a write in steps left to be read back: see [`AudioLog::append_step`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Check {
    None,
    /// The header of this slot's block, as it was written.
    Header { slot: usize, stamp: Stamp },
    /// The page last programmed, from this byte on.
    Page { from: usize },
}

/// How many bytes are read back in one step: a quarter of what a page takes, about 3 ms.
const CHECK_STEP: usize = PAGE / 2;
/// How many blocks in a row may refuse before a write is given up. One worn block is nothing; when none works it is the
/// chip that is not answering, and trying all five hundred would hold everything still for half a minute.
const MOST_REFUSED: u8 = 4;

/// Counts for the report.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub blocks: u16,
    pub used: u16,
    pub bad: u16,
    pub erases: u32,
    pub written: u32,
    pub lost: u32,
    pub corrected: u32,
    pub rewrites: u32,
}

pub struct AudioLog {
    blocks: [u16; MAX_BLOCKS],
    state: [Slot; MAX_BLOCKS],
    generation: [u32; MAX_BLOCKS],
    /// How many pages of the block hold (or held) data: 0 for a block found at boot means "ask the chip".
    count: usize,
    /// The block being written, the next page in it (64: full), and whether one is open.
    head: usize,
    head_page: u32,
    open: bool,
    next_generation: u32,
    /// Where the newest block found at boot stops (0: nothing was found, or it has gone).
    found_end: u32,
    /// Everything below this cursor has been taken by the phone.
    acked: u32,
    counts: Counts,
    /// What each block's header says of time: see [`Stamp`].
    stamp: [Stamp; MAX_BLOCKS],
    /// This start of the glasses: one more than the highest number found on the chip.
    boot: u32,
    /// Seconds since this start, as last told.
    uptime_s: u32,
    /// The phone's clock when this start's clock read 0, once the phone has said.
    wall0: Option<(u32, u16)>,
    /// The latest moment an earlier start knew had passed (0: none did).
    earlier_floor_s: u32,
    /// Blocks numbered this and up are never written: see [`AudioLog::retire_from`]. 0: none.
    retired_from: u16,
    /// A write under way: what is still to be read back, how many places have failed it, and how many blocks in a row.
    check: Check,
    attempt: u8,
    refused: u8,
    /// Which block [`Self::append_numbered`] is storing.
    number: u32,
}

/// What a block's header says about when it was written. The glasses have no clock that keeps
/// going while they are off, so every start counts time from 0; the phone says what its clock
/// reads, and from then on headers carry the phone's time at this start's 0.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    /// Which start of the glasses wrote the block: 1, 2, 3... in order, kept on the chip.
    boot: u32,
    /// Seconds since that start when the header was written.
    uptime_s: u32,
    /// The phone's clock (seconds since 1970, and milliseconds) at that start's 0. 0: not known then.
    wall0_s: u32,
    wall0_ms: u16,
    /// A moment (seconds since 1970) known to have passed when the header was written: the
    /// phone's time if known, else the last such moment of an earlier start plus this start's
    /// uptime. Time spent switched off is not in it. 0: nothing known.
    floor_s: u32,
}

/// When the sound at a cursor was recorded, as well as the glasses can say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct When {
    /// Which start of the glasses.
    pub boot: u32,
    /// The phone's clock at that start's 0: seconds since 1970 and milliseconds. 0 if nothing is known.
    pub wall0_s: u32,
    pub wall0_ms: u16,
    /// True: the phone set the clock during that start. False: `wall0_s` is only the earliest
    /// it can have been (the glasses were off for an unknown time before it).
    pub sure: bool,
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

fn header(generation: u32, stamp: Stamp) -> [u8; PAGE] {
    // The rest of the page is zeros, not blank, so a header page never looks erased.
    let mut page = [0u8; PAGE];
    let words = [MAGIC, VERSION, generation, !generation, stamp.boot, stamp.uptime_s, stamp.wall0_s, stamp.wall0_ms as u32, stamp.floor_s];
    for (at, word) in words.iter().enumerate() {
        page[at * 4..at * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    let sum = crc32(&page[..HEADER - 4]);
    page[HEADER - 4..HEADER].copy_from_slice(&sum.to_le_bytes());
    page
}

/// Whether these bytes, the start of a block's first page, are the log's header.
pub fn is_header(head: &[u8; HEADER]) -> bool {
    header_read(head).is_some()
}

fn header_read(head: &[u8; HEADER]) -> Option<(u32, Stamp)> {
    let word = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    if word(0) != MAGIC || word(4) != VERSION || word(12) != !word(8) || word(HEADER - 4) != crc32(&head[..HEADER - 4]) {
        return None;
    }
    Some((word(8), Stamp { boot: word(16), uptime_s: word(20), wall0_s: word(24), wall0_ms: word(28) as u16, floor_s: word(32) }))
}

/// The cursor of `page` in the block of `generation`.
pub const fn cursor(generation: u32, page: u32) -> u32 {
    (generation << 6) + page
}

impl AudioLog {
    /// A log over `blocks` (physical, in ring order). Nothing is read yet: see [`Self::scan`].
    pub fn new(blocks: &[u16]) -> Self {
        let mut log = Self::empty();
        log.reset(blocks);
        log
    }

    /// A log over no blocks, every byte of it zero: what a static holds (it is 15 KB, too much
    /// to make on a stack or to carry in the firmware's image) until [`Self::reset`].
    pub const fn empty() -> Self {
        Self {
            blocks: [0; MAX_BLOCKS],
            state: [Slot::Unknown; MAX_BLOCKS],
            generation: [0; MAX_BLOCKS],
            count: 0,
            head: 0,
            head_page: 0,
            open: false,
            next_generation: 0,
            found_end: 0,
            acked: 0,
            counts: Counts { blocks: 0, used: 0, bad: 0, erases: 0, written: 0, lost: 0, corrected: 0, rewrites: 0 },
            stamp: [Stamp { boot: 0, uptime_s: 0, wall0_s: 0, wall0_ms: 0, floor_s: 0 }; MAX_BLOCKS],
            boot: 0,
            uptime_s: 0,
            wall0: None,
            earlier_floor_s: 0,
            retired_from: 0,
            check: Check::None,
            attempt: 0,
            refused: 0,
            number: 0,
        }
    }

    /// Makes this, in place, a log over `blocks` with nothing read yet.
    pub fn reset(&mut self, blocks: &[u16]) {
        let count = blocks.len().min(MAX_BLOCKS);
        self.blocks[..count].copy_from_slice(&blocks[..count]);
        self.state.fill(Slot::Unknown);
        self.generation.fill(0);
        self.stamp.fill(Stamp::default());
        self.count = count;
        // The ring is entered at its first block: the one after this.
        self.head = count.saturating_sub(1);
        self.head_page = PAGES;
        self.open = false;
        self.next_generation = 1;
        self.found_end = 0;
        self.acked = 0;
        self.counts = Counts { blocks: count as u16, ..Counts::default() };
        self.boot = 1;
        self.uptime_s = 0;
        self.wall0 = None;
        self.earlier_floor_s = 0;
        self.retired_from = 0;
        self.check = Check::None;
        (self.attempt, self.refused) = (0, 0);
    }

    /// Blocks numbered `first` and up are no longer the log's to write (they are set aside for
    /// `crate::saved_log`). Call after [`Self::reset`], before [`Self::scan`]. Sound an earlier
    /// firmware left in them is still found, read and, once the phone has it, erased; no
    /// header and no page is ever programmed there again, and a block there without the log's
    /// header is not touched at all.
    pub fn retire_from(&mut self, first: u16) {
        self.retired_from = first;
        self.counts.blocks = self.blocks[..self.count].iter().filter(|&&block| block < first).count() as u16;
    }

    /// Whether `block` holds sound of the log's (it carried the log's header when the log was
    /// found, and has not been erased since).
    pub fn holds(&self, block: u16) -> bool {
        (0..self.count).any(|slot| self.blocks[slot] == block && self.state[slot] == Slot::Used)
    }

    fn retired(&self, slot: usize) -> bool {
        self.retired_from != 0 && self.blocks[slot] >= self.retired_from
    }

    /// How long the glasses have been on, told before anything is written.
    pub fn set_uptime(&mut self, uptime_ms: u64) {
        self.uptime_s = (uptime_ms / 1000) as u32;
    }

    /// The phone says what its clock reads now (seconds since 1970, and milliseconds), with the
    /// glasses on for `uptime_ms`. Headers written from now on carry it.
    pub fn set_wall(&mut self, uptime_ms: u64, wall_s: u32, wall_ms: u16) {
        let wall = wall_s as u64 * 1000 + wall_ms as u64;
        if wall_s < 1_600_000_000 || wall <= uptime_ms {
            return;
        }
        let at_zero = wall - uptime_ms;
        self.uptime_s = (uptime_ms / 1000) as u32;
        self.wall0 = Some(((at_zero / 1000) as u32, (at_zero % 1000) as u16));
    }

    /// Which start of the glasses this is, counted on the chip.
    pub fn boot(&self) -> u32 {
        self.boot
    }

    fn stamp_now(&self) -> Stamp {
        let (wall0_s, wall0_ms) = self.wall0.unwrap_or((0, 0));
        let floor_s = if wall0_s != 0 {
            wall0_s.saturating_add(self.uptime_s)
        } else if self.earlier_floor_s != 0 {
            self.earlier_floor_s.saturating_add(self.uptime_s)
        } else {
            0
        };
        Stamp { boot: self.boot, uptime_s: self.uptime_s, wall0_s, wall0_ms, floor_s }
    }

    /// When the sound at `at` was recorded. `None` if nothing is stored there.
    pub fn when(&self, at: u32) -> Option<When> {
        let own = self.stamp[self.slot_of(at >> 6)?];
        // The phone may have set the clock after this block was begun: any block of the same
        // start that knows the time knows it for all of them. So does this start itself.
        let known = (0..self.count)
            .filter(|&slot| self.state[slot] == Slot::Used && self.stamp[slot].boot == own.boot && self.stamp[slot].wall0_s != 0)
            .map(|slot| (self.stamp[slot].wall0_s, self.stamp[slot].wall0_ms))
            .next()
            .or(if own.boot == self.boot { self.wall0 } else { None });
        Some(match known {
            Some((wall0_s, wall0_ms)) => When { boot: own.boot, wall0_s, wall0_ms, sure: true },
            None => When { boot: own.boot, wall0_s: own.floor_s.saturating_sub(own.uptime_s), wall0_ms: 0, sure: false },
        })
    }

    /// Whether the chip carries the log's mark: at least one block with its header.
    pub fn kept(&self) -> bool {
        self.counts.used > 0
    }

    /// Puts the mark down if there is none: one erased block with a header and nothing after it.
    pub fn mark<C: AudioChip>(&mut self, chip: &mut C) -> Result<(), LogError> {
        if self.kept() { Ok(()) } else { self.open_next(chip) }
    }

    /// Takes everything away, the mark too: one block a call, the newest last. True when no
    /// block carries a header any more.
    pub fn unmark<C: AudioChip>(&mut self, chip: &mut C) -> bool {
        self.abandon(());
        self.acked = self.end();
        if let Some(slot) = self.oldest_slot() {
            self.erase(chip, slot);
        }
        !self.kept()
    }

    /// Finds what an earlier boot left: one short read from each block. Returns whether any
    /// block carries the log's header, which is also the sign that the storage was once tested
    /// and taken for this.
    pub fn scan<C: AudioChip>(&mut self, chip: &mut C) -> bool {
        let mut newest: Option<usize> = None;
        self.counts.used = 0;
        self.boot = 1;
        self.earlier_floor_s = 0;
        for slot in 0..self.count {
            let mut head = [0u8; HEADER];
            self.state[slot] = Slot::Unknown;
            if chip.read(self.blocks[slot] as u32 * PAGES, 0, &mut head).is_err() {
                continue;
            }
            if let Some((generation, stamp)) = header_read(&head) {
                self.state[slot] = Slot::Used;
                self.generation[slot] = generation;
                self.stamp[slot] = stamp;
                self.boot = self.boot.max(stamp.boot.saturating_add(1));
                self.earlier_floor_s = self.earlier_floor_s.max(stamp.floor_s);
                self.counts.used += 1;
                if newest.is_none_or(|at| generation > self.generation[at]) {
                    newest = Some(slot);
                }
            }
        }
        self.open = false;
        self.head_page = PAGES;
        self.found_end = 0;
        if let Some(at) = newest {
            // Writing goes on after the newest block, in a block erased for it.
            self.head = at;
            self.next_generation = self.generation[at] + 1;
            // Pages are written in order, so the newest block ends at its first blank page.
            let mut fill = 1;
            while fill < PAGES {
                let mut start = [0u8; 32];
                let read = chip.read(self.blocks[at] as u32 * PAGES + fill, 0, &mut start);
                if read.is_ok() && start.iter().all(|&byte| byte == 0xFF) {
                    break;
                }
                fill += 1;
            }
            self.found_end = cursor(self.generation[at], fill);
        }
        newest.is_some()
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    fn slot_of(&self, generation: u32) -> Option<usize> {
        (0..self.count).find(|&slot| self.state[slot] == Slot::Used && self.generation[slot] == generation)
    }

    fn oldest_slot(&self) -> Option<usize> {
        (0..self.count).filter(|&slot| self.state[slot] == Slot::Used).min_by_key(|&slot| self.generation[slot])
    }

    /// One past the newest page.
    pub fn end(&self) -> u32 {
        if self.open {
            cursor(self.generation[self.head], self.head_page)
        } else if self.found_end != 0 {
            self.found_end
        } else {
            cursor(self.next_generation, 1)
        }
    }

    /// The first page the phone has not taken, if anything is stored.
    pub fn oldest(&self) -> Option<u32> {
        let slot = self.oldest_slot()?;
        let first = cursor(self.generation[slot], 1).max(self.acked);
        if first >= self.end() { None } else if first & 63 == 0 { self.next(first) } else { Some(first) }
    }

    /// The next cursor after `after` that can hold a page, in order.
    pub fn next(&self, after: u32) -> Option<u32> {
        let (generation, page) = (after >> 6, after & 63);
        if page + 1 < PAGES && self.slot_of(generation).is_some() && cursor(generation, page + 1) < self.end() {
            return Some(cursor(generation, page + 1));
        }
        let following = (0..self.count)
            .filter(|&slot| self.state[slot] == Slot::Used && self.generation[slot] > generation)
            .map(|slot| self.generation[slot])
            .min()?;
        let first = cursor(following, 1);
        (first < self.end()).then_some(first)
    }

    pub fn lost(&self) -> u32 {
        self.counts.lost
    }

    fn erase<C: AudioChip>(&mut self, chip: &mut C, slot: usize) -> bool {
        if self.state[slot] == Slot::Used {
            self.counts.used -= 1;
        }
        self.counts.erases += 1;
        if slot == self.head {
            self.open = false;
            self.head_page = PAGES;
        }
        if self.found_end >> 6 == self.generation[slot] {
            self.found_end = 0;
        }
        if chip.erase(self.blocks[slot]).is_ok() {
            self.state[slot] = Slot::Erased;
            true
        } else {
            self.state[slot] = Slot::Bad;
            self.counts.bad += 1;
            false
        }
    }

    /// Whether these bytes of a page read back as they were written.
    fn same<C: AudioChip>(&mut self, chip: &mut C, page: u32, data: &[u8; PAGE], bytes: core::ops::Range<usize>) -> bool {
        let mut back = [0u8; 64];
        for at in bytes.step_by(back.len()) {
            match chip.read(page, at as u16, &mut back) {
                Ok(corrected) => {
                    if corrected && at == 0 {
                        self.counts.corrected += 1;
                    }
                }
                Err(_) => return false,
            }
            if back != data[at..at + back.len()] {
                return false;
            }
        }
        true
    }

    fn give_up_on(&mut self, slot: usize) -> Result<(), LogError> {
        if self.state[slot] != Slot::Bad {
            self.state[slot] = Slot::Bad;
            self.counts.bad += 1;
        }
        self.refused += 1;
        if self.refused >= MOST_REFUSED { self.abandon(Err(LogError::NoRoom)) } else { Ok(()) }
    }

    /// The write under way ends here, done or not: the next one starts from nothing.
    fn abandon<R>(&mut self, result: R) -> R {
        if let Check::Header { slot, .. } = self.check {
            // Its first page is written and not known to be right: erased before it is used.
            self.state[slot] = Slot::Unknown;
        }
        self.check = Check::None;
        (self.attempt, self.refused) = (0, 0);
        result
    }

    /// One step towards the next block of the ring being ready: an erase, or its header written, or its header read
    /// back. The oldest block is given up for it when the ring is full. True when it is ready.
    fn open_step<C: AudioChip>(&mut self, chip: &mut C) -> Result<bool, LogError> {
        self.open = false;
        if let Check::Header { slot, stamp } = self.check {
            let generation = self.next_generation;
            self.check = Check::None;
            if !self.same(chip, self.blocks[slot] as u32 * PAGES, &header(generation, stamp), 0..PAGE) {
                return self.give_up_on(slot).map(|()| false);
            }
            self.next_generation += 1;
            self.state[slot] = Slot::Used;
            self.generation[slot] = generation;
            self.stamp[slot] = stamp;
            self.counts.used += 1;
            self.head = slot;
            self.head_page = 1;
            self.open = true;
            self.found_end = 0;
            self.refused = 0;
            return Ok(true);
        }
        let next = (1..=self.count).map(|step| (self.head + step) % self.count).find(|&slot| self.state[slot] != Slot::Bad && !self.retired(slot));
        let Some(slot) = next else {
            return self.abandon(Err(LogError::NoRoom));
        };
        if self.state[slot] != Slot::Erased {
            if self.state[slot] == Slot::Used {
                // Full circle: this is the oldest. What the phone had not taken from it is lost.
                let first = cursor(self.generation[slot], 1);
                let last = cursor(self.generation[slot], PAGES);
                self.counts.lost += last.saturating_sub(first.max(self.acked)).min(PAGES - 1);
            }
            return if self.erase(chip, slot) { Ok(false) } else { self.give_up_on(slot).map(|()| false) };
        }
        let stamp = self.stamp_now();
        if chip.program(self.blocks[slot] as u32 * PAGES, &header(self.next_generation, stamp)).is_err() {
            return self.give_up_on(slot).map(|()| false);
        }
        self.check = Check::Header { slot, stamp };
        Ok(false)
    }

    /// Makes the next block of the ring ready in one go: see [`Self::open_step`].
    fn open_next<C: AudioChip>(&mut self, chip: &mut C) -> Result<(), LogError> {
        self.abandon(());
        while !self.open_step(chip)? {}
        Ok(())
    }

    /// Stores one block and returns its cursor. A page that does not read back as written is
    /// left behind (it will fail the microphone's own checksum) and the block is written again
    /// in the next place, twice at most.
    pub fn append<C: AudioChip>(&mut self, chip: &mut C, data: &[u8; PAGE]) -> Result<u32, LogError> {
        self.abandon(());
        loop {
            if let Some(at) = self.append_step(chip, data)? {
                return Ok(at);
            }
        }
    }

    /// Un passo di [`Self::append`]: una cosa sola fatta al chip, sette millisecondi al più (una cancellazione di solito
    /// tre), così fra un passo e l'altro si disegna. Va richiamato con lo stesso blocco, il numero `number`, finché non dà
    /// il cursore; con un altro numero si ricomincia da quello.
    pub fn append_numbered<C: AudioChip>(&mut self, chip: &mut C, number: u32, data: &[u8; PAGE]) -> Result<Option<u32>, LogError> {
        if self.number != number {
            self.abandon(());
            self.number = number;
        }
        self.append_step(chip, data)
    }

    fn append_step<C: AudioChip>(&mut self, chip: &mut C, data: &[u8; PAGE]) -> Result<Option<u32>, LogError> {
        if let Check::Page { from } = self.check {
            let page = self.blocks[self.head] as u32 * PAGES + self.head_page - 1;
            if self.same(chip, page, data, from..from + CHECK_STEP) {
                if from + CHECK_STEP < PAGE {
                    self.check = Check::Page { from: from + CHECK_STEP };
                    return Ok(None);
                }
                self.counts.written += 1;
                let at = cursor(self.generation[self.head], self.head_page - 1);
                return self.abandon(Ok(Some(at)));
            }
            return self.torn();
        }
        if !self.open || self.head_page >= PAGES {
            return self.open_step(chip).map(|_| None);
        }
        let page = self.blocks[self.head] as u32 * PAGES + self.head_page;
        self.head_page += 1;
        if chip.program(page, data).is_err() {
            return self.torn();
        }
        self.check = Check::Page { from: 0 };
        Ok(None)
    }

    /// The page just written is not right.
    fn torn(&mut self) -> Result<Option<u32>, LogError> {
        self.check = Check::None;
        self.counts.rewrites += 1;
        self.attempt += 1;
        if self.attempt == 2 {
            // Twice in one block: stop using it. What it holds stays readable.
            self.head_page = PAGES;
        }
        if self.attempt >= 3 { self.abandon(Err(LogError::NoRoom)) } else { Ok(None) }
    }

    /// Reads the page at `at`. The caller checks the microphone's checksum: a page torn by a
    /// power cut, or erased by stock since, reads without a chip error and fails that.
    pub fn read<C: AudioChip>(&mut self, chip: &mut C, at: u32, out: &mut [u8; PAGE]) -> Result<(), LogError> {
        let (generation, page) = (at >> 6, at & 63);
        let slot = self.slot_of(generation).ok_or(LogError::Missing)?;
        if page == 0 || at >= self.end() || at < self.acked {
            return Err(LogError::Missing);
        }
        let physical = self.blocks[slot] as u32 * PAGES + page;
        let mut blank = true;
        for start in (0..PAGE).step_by(64) {
            match chip.read(physical, start as u16, &mut out[start..start + 64]) {
                Ok(corrected) => {
                    if corrected && start == 0 {
                        self.counts.corrected += 1;
                    }
                }
                Err(_) => return Err(LogError::Damaged),
            }
            blank &= out[start..start + 64].iter().all(|&byte| byte == 0xFF);
        }
        if blank { Err(LogError::Missing) } else { Ok(()) }
    }

    /// The phone has everything below `below`. Blocks wholly below it are erased, one a call
    /// (an erase takes a few milliseconds), and once the phone has everything, the block being
    /// written as well. Returns true when none is left to erase.
    pub fn acknowledge<C: AudioChip>(&mut self, chip: &mut C, below: u32) -> bool {
        self.abandon(());
        self.acked = self.acked.max(below.min(self.end()));
        let done = |log: &Self, slot: usize| {
            log.state[slot] == Slot::Used && !(log.open && slot == log.head) && cursor(log.generation[slot], PAGES) <= log.acked
        };
        if let Some(slot) = (0..self.count).find(|&slot| done(self, slot)) {
            self.erase(chip, slot);
            return !(0..self.count).any(|slot| done(self, slot)) && self.acked < self.end();
        }
        // The phone has all of it: the block being written goes too, or a restart would offer
        // its pages again. An empty block with a header stays, as the mark.
        if self.acked >= self.end() && self.kept() && !(self.open && self.head_page == 1 && self.counts.used == 1) {
            return self.forget(chip).unwrap_or(true);
        }
        true
    }

    /// Erases one stored block a call, the newest header last, so a power cut part-way leaves a
    /// shorter log and not a confused one. Returns true when only an empty, headed block is
    /// left: the mark that the storage was taken for this, with nothing in it.
    pub fn forget<C: AudioChip>(&mut self, chip: &mut C) -> Result<bool, LogError> {
        self.abandon(());
        self.acked = self.end();
        let keep = if self.open && self.head_page == 1 { Some(self.head) } else { None };
        if let Some(slot) = (0..self.count).find(|&slot| self.state[slot] == Slot::Used && Some(slot) != keep) {
            if keep.is_none() && self.counts.used == 1 {
                // The last one: put the empty mark down before taking this away.
                self.open_next(chip)?;
                self.acked = self.end();
                return Ok(false);
            }
            self.erase(chip, slot);
            return Ok(false);
        }
        if keep.is_none() {
            self.open_next(chip)?;
            self.acked = self.end();
        }
        Ok(true)
    }
}

/// The page last read for the phone, so the four pieces of it it asks for cost one read.
pub struct PageCache {
    cursor: u32,
    page: [u8; PAGE],
}

impl PageCache {
    pub const fn new() -> Self {
        Self { cursor: 0, page: [0; PAGE] }
    }

    /// Forget the page: something was erased.
    pub fn clear(&mut self) {
        self.cursor = 0;
    }
}

/// Most bytes of a page in one answer: with the answer's words (125 bytes at most) and the
/// link's own wrapping it has to fit one reply of 640 bytes.
pub const READ_PIECE: usize = 448;

/// Answers the phone reading stored sound. It asks for `off` bytes into the page at cursor `c`
/// (0: the oldest); the answer says which page it is really for (one that is gone or damaged is
/// passed over), the cursor after it (`next`, 0 when it is the last), one past the newest
/// (`end`), and when it was recorded (`n`, `w`, `wm`, `sure`: see [`When`]). `size` 0 with
/// `c` 0 means nothing is stored.
pub fn answer_read<C: AudioChip, W: core::fmt::Write>(
    log: &mut AudioLog,
    chip: &mut C,
    cache: &mut PageCache,
    asked: u32,
    off: u32,
    json: &mut W,
    data: &mut [u8],
) -> usize {
    let mut at = if asked == 0 { log.oldest() } else { Some(asked) };
    // A page that is not there is passed over, a few a request so no request takes long.
    for _ in 0..8 {
        let Some(cursor) = at else { break };
        if cache.cursor != cursor {
            cache.cursor = 0;
            match log.read(chip, cursor, &mut cache.page) {
                Ok(()) => cache.cursor = cursor,
                Err(_) => {
                    at = log.next(cursor);
                    continue;
                }
            }
        }
        let off = if cursor == asked { (off as usize).min(PAGE) } else { 0 };
        let size = (PAGE - off).min(READ_PIECE).min(data.len());
        data[..size].copy_from_slice(&cache.page[off..off + size]);
        let when = log.when(cursor).unwrap_or(When { boot: 0, wall0_s: 0, wall0_ms: 0, sure: false });
        let _ = write!(
            json,
            "{{\"ok\":1,\"c\":{},\"off\":{},\"size\":{},\"next\":{},\"end\":{},\"n\":{},\"w\":{},\"wm\":{},\"sure\":{}}}",
            cursor, off, size, log.next(cursor).unwrap_or(0), log.end(), when.boot, when.wall0_s, when.wall0_ms, when.sure as u8
        );
        return size;
    }
    // Nothing there, or eight in a row were gone: the phone asks again from `next`.
    let _ = write!(json, "{{\"ok\":1,\"c\":0,\"off\":0,\"size\":0,\"next\":{},\"end\":{}}}", at.unwrap_or(0), log.end());
    0
}

/// The first erase and program this firmware ever does on a chip: one block, proved blank,
/// erased, filled with a pattern, read back, and erased again. It is done a little at a time
/// (`step` does at most two pages) so nothing else on the glasses waits long.
pub struct BlockTest {
    candidates: [u16; 24],
    count: usize,
    at: usize,
    phase: TestPhase,
    page: u32,
    /// Longest erase and longest page program seen, in microseconds, and pages the chip corrected.
    pub erase_us: u32,
    pub program_us: u32,
    pub corrected: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestPhase {
    /// Looking for a block with nothing in it.
    Pick,
    Erase,
    Program,
    Verify,
    EraseAgain,
    CheckBlank,
    Passed,
    /// What went wrong, and at which page of the block.
    Failed(&'static str, u32),
}

impl TestPhase {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Pick => "pick",
            Self::Erase => "erase",
            Self::Program => "program",
            Self::Verify => "verify",
            Self::EraseAgain => "erase again",
            Self::CheckBlank => "check blank",
            Self::Passed => "passed",
            Self::Failed(why, _) => why,
        }
    }
}

fn test_pattern(block: u16, page: u32, out: &mut [u8; PAGE]) {
    // Different in every page and at every byte, so a page written to the wrong place or a
    // column that slipped is seen; never all ones, so nothing is mistaken for blank.
    let mut state = (block as u32) << 16 | page << 8 | 0xA5;
    for byte in out.iter_mut() {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *byte = (state >> 24) as u8;
    }
    out[0] = 0x5A;
}

/// Whether a page looks never written: its first and last bytes, read in two short pieces.
fn page_blank<C: AudioChip>(chip: &mut C, page: u32) -> Result<bool, ChipFault> {
    let mut piece = [0u8; 32];
    chip.read(page, 0, &mut piece)?;
    let start = piece.iter().all(|&byte| byte == 0xFF);
    chip.read(page, (PAGE - 32) as u16, &mut piece)?;
    Ok(start && piece.iter().all(|&byte| byte == 0xFF))
}

impl BlockTest {
    /// `blocks`: the log's blocks. The test looks from the last of them backwards, where a
    /// filesystem that fills from the front is least likely to be.
    pub fn new(blocks: &[u16]) -> Self {
        let mut test = Self::idle();
        test.reset(blocks);
        test
    }

    /// A test of nothing, for a static to hold until [`Self::reset`].
    pub const fn idle() -> Self {
        Self { candidates: [0; 24], count: 0, at: 0, phase: TestPhase::Pick, page: 0, erase_us: 0, program_us: 0, corrected: 0 }
    }

    /// Makes this, in place, a new test over the last of `blocks`.
    pub fn reset(&mut self, blocks: &[u16]) {
        *self = Self::idle();
        self.count = blocks.len().min(self.candidates.len());
        for (slot, block) in self.candidates.iter_mut().zip(blocks.iter().rev()) {
            *slot = *block;
        }
    }

    pub fn phase(&self) -> TestPhase {
        self.phase
    }

    /// The block under test (meaningful once past `Pick`).
    pub fn block(&self) -> u16 {
        self.candidates[self.at.min(self.candidates.len() - 1)]
    }

    pub fn page(&self) -> u32 {
        self.page
    }

    pub fn finished(&self) -> bool {
        matches!(self.phase, TestPhase::Passed | TestPhase::Failed(..))
    }

    /// Does the next small piece of the test. `now_us` is a clock, for the timings.
    pub fn step<C: AudioChip>(&mut self, chip: &mut C, now_us: &mut dyn FnMut() -> u64) -> TestPhase {
        if self.at >= self.count {
            self.phase = TestPhase::Failed("no blank block", 0);
        }
        let block = self.block();
        let first = block as u32 * PAGES;
        let fail = |why: &'static str, page: u32| TestPhase::Failed(why, page);
        self.phase = match self.phase {
            TestPhase::Pick | TestPhase::CheckBlank => {
                // Sixteen pages a step. A block with anything in it is never touched.
                let checking = self.phase;
                let mut next = checking;
                for _ in 0..16 {
                    match page_blank(chip, first + self.page) {
                        Ok(true) => self.page += 1,
                        Ok(false) if checking == TestPhase::Pick => {
                            self.at += 1;
                            self.page = 0;
                            break;
                        }
                        Ok(false) => {
                            next = fail("not blank after erase", self.page);
                            break;
                        }
                        Err(_) => {
                            next = fail("read", self.page);
                            break;
                        }
                    }
                    if self.page == PAGES {
                        self.page = 0;
                        next = if checking == TestPhase::Pick { TestPhase::Erase } else { TestPhase::Passed };
                        break;
                    }
                }
                next
            }
            TestPhase::Erase | TestPhase::EraseAgain => {
                let began = now_us();
                let erased = chip.erase(block);
                self.erase_us = self.erase_us.max((now_us() - began) as u32);
                match (erased, self.phase) {
                    (Err(_), _) => fail("erase", 0),
                    (Ok(()), TestPhase::Erase) => TestPhase::Program,
                    (Ok(()), _) => TestPhase::CheckBlank,
                }
            }
            TestPhase::Program => {
                let mut data = [0u8; PAGE];
                test_pattern(block, self.page, &mut data);
                let began = now_us();
                let programmed = chip.program(first + self.page, &data);
                self.program_us = self.program_us.max((now_us() - began) as u32);
                if programmed.is_err() {
                    fail("program", self.page)
                } else {
                    self.page += 1;
                    if self.page == PAGES {
                        self.page = 0;
                        TestPhase::Verify
                    } else {
                        TestPhase::Program
                    }
                }
            }
            TestPhase::Verify => {
                let mut data = [0u8; PAGE];
                test_pattern(block, self.page, &mut data);
                let mut back = [0u8; 64];
                let mut next = TestPhase::Verify;
                for at in (0..PAGE).step_by(back.len()) {
                    match chip.read(first + self.page, at as u16, &mut back) {
                        Ok(corrected) => self.corrected += (corrected && at == 0) as u32,
                        Err(_) => {
                            next = fail("read back", self.page);
                            break;
                        }
                    }
                    if back != data[at..at + back.len()] {
                        next = fail("read back differs", self.page);
                        break;
                    }
                }
                if next == TestPhase::Verify {
                    self.page += 1;
                    if self.page == PAGES {
                        self.page = 0;
                        next = TestPhase::EraseAgain;
                    }
                }
                next
            }
            done => done,
        };
        // A failure after the first erase leaves a pattern behind: take it away if the chip lets us.
        if let TestPhase::Failed(why, _) = self.phase {
            if why != "no blank block" && why != "erase" && why != "read" {
                let _ = chip.erase(block);
            }
        }
        self.phase
    }
}

#[cfg(test)]
mod tests;
