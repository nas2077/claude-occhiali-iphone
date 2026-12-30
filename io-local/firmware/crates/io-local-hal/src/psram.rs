//! The extra memory (PSRAM): 64 MiB behind the controller at `0x4032_0000`, which stock brings
//! up in its own early start and which io-local, started after BOOT2, finds not brought up.
//!
//! Everything here is stock 1.0.8.22's own order of words (its `hal_psram` start at file offset
//! 0x11E1C of the main image, emulated and read from the disassembly): the analog side on the
//! internal bus (slave 5), the PHY at `0x4032_8000`, the controller, the chip's resets and mode
//! registers, the search for the delays at which data reads back, and the last words. Nothing
//! is moved into this memory here; a trial in the firmware only proves that it works.
//!
//! Some of stock's words are in the clock blocks that every part of the chip shares
//! (`0x4000_0000` and `0x4008_0000`). Those are written only when
//! [`WRITE_SHARED_CLOCK_WORDS`] says so, and it says no.

use Op::*;

/// Whether the words in the shared clock blocks may be written: the memory's clock switched
/// on, its speed chosen, the PLL asked for. Without them the memory is brought up only if its
/// clock is found on already and slow (24 MHz), and then at that speed.
pub const WRITE_SHARED_CLOCK_WORDS: bool = false;

pub const CONTROLLER: u32 = 0x4032_0000;
pub const PHY: u32 = 0x4032_8000;
pub const CMU: u32 = 0x4000_0000;
pub const AON: u32 = 0x4008_0000;
/// The whole of the memory as the main processor sees it without its cache, and how much
/// room the map gives it.
pub const BASE: u32 = 0x3800_0000;
pub const ROOM: u32 = 0x0400_0000;
const STATUS: u32 = CONTROLLER + 0x404;
/// The analog side's word that says whether its delay line has locked (bit 6), with the
/// count of taps in its low six bits.
const LOCK: u8 = 0x51;

/// The registers and the memory, as the steps see them.
pub trait Bus {
    fn read(&mut self, addr: u32) -> u32;
    fn write(&mut self, addr: u32, value: u32);
    /// A word of the analog side (slave 5 of the internal bus); `None` if it did not answer.
    fn analog_read(&mut self, reg: u8) -> Option<u16>;
    fn analog_write(&mut self, reg: u8, value: u16) -> bool;
    fn wait_us(&mut self, us: u32);
    /// A word of the memory itself.
    fn mem_read(&mut self, addr: u32) -> u32;
    fn mem_write(&mut self, addr: u32, value: u32);
    /// What was written has left the processor (stock's `dsb`).
    fn settle(&mut self) {}
}

/// One step of a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Write a word: address, value.
    W(u32, u32),
    /// Read a word, clear these bits, set those, write it back: address, clear, set.
    M(u32, u32, u32),
    /// The same on the analog side: register, clear, set.
    A(u8, u16, u16),
    /// Wait this many microseconds.
    Us(u32),
    /// Read a word until these bits of it read as this: address, bits, value.
    Until(u32, u32, u32),
}

/// Why the memory was not brought up, or stopped being.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// A word in a shared clock block would have been written, and that is not allowed.
    SharedWord(u32),
    /// The memory's clock is off, and switching it on is a shared clock word.
    ClockOff,
    /// The two words that gate the memory's pads are not as stock leaves them: which, and it.
    GatesNotSet(u32, u32),
    /// The memory's clock is on but not the slow one, and changing it is a shared clock word.
    ClockNotSlow(u32),
    /// A word of the analog side did not answer.
    NoAnswer(u8),
    /// A word never read as it had to: address, and what it read last.
    Stuck(u32, u32),
    /// The delay line did not lock: the lock word as last read.
    NotLocked(u16),
    /// Data read back at too few delays: how many steps wide and high the best patch was.
    WindowTooSmall(u8, u8),
}

/// A word in the clock blocks that the whole chip shares.
pub const fn is_shared(addr: u32) -> bool {
    let block = addr & 0xFFFF_F000;
    block == CMU || block == AON
}

fn put(bus: &mut impl Bus, shared: bool, addr: u32, value: u32) -> Result<(), Refused> {
    if is_shared(addr) && !shared {
        return Err(Refused::SharedWord(addr));
    }
    bus.write(addr, value);
    Ok(())
}

fn analog(bus: &mut impl Bus, reg: u8, clear: u16, set: u16) -> Result<(), Refused> {
    let old = bus.analog_read(reg).ok_or(Refused::NoAnswer(reg))?;
    if bus.analog_write(reg, (old & !clear) | set) { Ok(()) } else { Err(Refused::NoAnswer(reg)) }
}

/// Read a word until `bits` of it are `want`: stock waits for ever, this for 20 ms.
fn until(bus: &mut impl Bus, addr: u32, bits: u32, want: u32) -> Result<(), Refused> {
    let mut last = 0;
    for _ in 0..2000 {
        last = bus.read(addr);
        if last & bits == want {
            return Ok(());
        }
        bus.wait_us(10);
    }
    Err(Refused::Stuck(addr, last))
}

/// Make the steps in order. `shared` says whether words in the shared clock blocks may be
/// written; if not, the first one stops the run with nothing written to it.
pub fn run(bus: &mut impl Bus, steps: &[Op], shared: bool) -> Result<(), Refused> {
    for step in steps {
        match *step {
            W(addr, value) => put(bus, shared, addr, value)?,
            M(addr, clear, set) => {
                if is_shared(addr) && !shared {
                    return Err(Refused::SharedWord(addr));
                }
                let old = bus.read(addr);
                bus.write(addr, (old & !clear) | set);
            }
            A(reg, clear, set) => analog(bus, reg, clear, set)?,
            Us(us) => bus.wait_us(us),
            Until(addr, bits, want) => until(bus, addr, bits, want)?,
        }
    }
    Ok(())
}

/// What is there before anything is written: only reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// Controller words 0x00, 0x20, 0x24, 0xA4, 0xE8 and its status (0x404).
    pub control: [u32; 6],
    /// PHY words 0x44 and 0x50.
    pub phy: [u32; 2],
    /// Shared clock words, read only, all of them words stock itself reads: AON 0x4C (speed),
    /// 0x150, 0x1A8 (gates), 0x184 (bit 13: the memory's clock is on), 0x188 and CMU 0x180
    /// (bits 13 and 21: resets).
    pub clock: [u32; 6],
    /// Analog words 0x51 (lock and count), 0x52, 0x05, 0x06 (the delays in use), 0x15, 0x16
    /// (stock's second set of them); `None` if one did not answer.
    pub analog: [Option<u16>; 6],
    /// Controller words 0xB0, 0x288, 0x290, 0x298, 0x2A0: stock's last five before the three
    /// that say it is done.
    pub last: [u32; 5],
}

/// The speed the memory's clock is set to, from the speed word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    /// The crystal, 24 MHz.
    Slow,
    /// The PLL, 200 MHz.
    Fast,
    Other,
}

pub fn look(bus: &mut impl Bus) -> Look {
    let control = [0x00, 0x20, 0x24, 0xA4, 0xE8, 0x404].map(|at| bus.read(CONTROLLER + at));
    let phy = [0x44, 0x50].map(|at| bus.read(PHY + at));
    let clock = [AON + 0x4C, AON + 0x150, AON + 0x1A8, AON + 0x184, AON + 0x188, CMU + 0x180].map(|at| bus.read(at));
    let analog = [LOCK, 0x52, 0x05, 0x06, 0x15, 0x16].map(|reg| bus.analog_read(reg));
    let last = [0xB0, 0x288, 0x290, 0x298, 0x2A0].map(|at| bus.read(CONTROLLER + at));
    Look { control, phy, clock, analog, last }
}

impl Look {
    /// The delay line has locked and counts taps.
    pub fn locked(&self) -> bool {
        self.analog[0].is_some_and(|word| word & 0x40 != 0 && word & 0x3F != 0)
    }

    /// Stock's start has been through: its three last words are there and the line is locked.
    pub fn brought_up(&self) -> bool {
        self.control[2] == 0x0A && self.control[3] == 0x7D0 && self.control[4] & 0x1F == 0 && self.locked()
    }

    /// Stock's start has been through and the delay line was then stopped, which is how stock
    /// itself leaves it: its search ends by clearing the line's two run bits (PHY 0x50 bits 28
    /// and 29), after which the lock bit reads 0 while the count of taps stays. The delays in
    /// use are fixed numbers of taps in analog 05/06 and need no running line. So: stock's
    /// three last words, the clock on with its gates, the line stopped, a count, delays set.
    pub fn finished(&self) -> bool {
        self.control[2] == 0x0A
            && self.control[3] == 0x7D0
            && self.control[4] & 0x1F == 0
            && self.clock_on()
            && self.gates_set()
            && self.run_hz().is_some()
            && self.phy[1] & 0x3000_0000 == 0
            && self.analog[0].is_some_and(|word| word & 0x3F != 0)
            && self.delays().is_some_and(|taps| taps != [0; 3])
    }

    /// The delays in use (stock's kinds 1, 2 and 0x40), in taps.
    pub fn delays(&self) -> Option<[u8; 3]> {
        let (a, b) = (self.analog[2]?, self.analog[3]?);
        Some([(a & 0x1F) as u8, (a >> 5 & 0x1F) as u8, (b >> 5 & 0x1F) as u8])
    }

    /// The two gate words are as stock leaves them.
    pub fn gates_set(&self) -> bool {
        self.clock[1] & 0x2100 == 0x2100 && self.clock[2] & 0x3190 == 0x3190
    }

    /// The speed the memory's clock is set to, if it is one of stock's two.
    pub fn run_hz(&self) -> Option<u32> {
        match self.speed() {
            Speed::Slow => Some(24_000_000),
            Speed::Fast => Some(200_000_000),
            Speed::Other => None,
        }
    }

    /// The memory's clock is on (the bit stock itself looks at before it changes the speed).
    pub fn clock_on(&self) -> bool {
        self.clock[3] & 0x2000 != 0
    }

    pub fn speed(&self) -> Speed {
        match self.clock[0] & 0x6780_0000 {
            0 => Speed::Slow,
            0x0080_0000 => Speed::Fast,
            _ => Speed::Other,
        }
    }
}

/// How the memory is to be brought up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// As stock: clock on, set up at 24 MHz, run at 200 MHz. Needs the shared clock words.
    Stock,
    /// With no shared clock word: the clock is on and slow already, and stays so.
    SlowAsFound,
}

impl Plan {
    pub const fn run_hz(self) -> u32 {
        match self {
            Plan::Stock => 200_000_000,
            Plan::SlowAsFound => 24_000_000,
        }
    }
}

/// What to do with what was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Brought up and locked: io-local's start took it for its fonts. Read only.
    InUse,
    /// Stock's start has been through before io-local and stopped the line: try the memory as
    /// it is, writing nothing but the memory itself; the clock runs at this speed.
    AsFound(u32),
    /// Not set up: stock's set-up, as far as the shared clock words allow.
    SetUp(Plan),
    Refuse(Refused),
}

pub fn next(look: &Look, shared: bool) -> Next {
    if look.brought_up() {
        return Next::InUse;
    }
    match (look.finished(), look.run_hz()) {
        (true, Some(hz)) => Next::AsFound(hz),
        _ => match plan(look, shared) {
            Ok(plan) => Next::SetUp(plan),
            Err(why) => Next::Refuse(why),
        },
    }
}

/// What can be done with what was found.
pub fn plan(look: &Look, shared: bool) -> Result<Plan, Refused> {
    if shared {
        return Ok(Plan::Stock);
    }
    if !look.clock_on() {
        return Err(Refused::ClockOff);
    }
    if look.clock[1] & 0x2100 != 0x2100 {
        return Err(Refused::GatesNotSet(AON + 0x150, look.clock[1]));
    }
    if look.clock[2] & 0x3190 != 0x3190 {
        return Err(Refused::GatesNotSet(AON + 0x1A8, look.clock[2]));
    }
    match look.speed() {
        Speed::Slow => Ok(Plan::SlowAsFound),
        _ => Err(Refused::ClockNotSlow(look.clock[0])),
    }
}

/// Stock's clock start for the memory (file offset 0xAF04): clocks on, reset let go.
/// Every word is a shared clock word.
pub const CLOCK_ON: &[Op] = &[
    W(AON + 0x04, 0x30), W(AON + 0x180, 0x2000), W(CMU, 0x0004_0000),
    W(CMU + 0x178, 0x0820_0000), W(AON + 0x194, 0x2000), W(CMU + 0x38, 0x1004_0000),
    W(CMU + 0x18C, 0x0820_0000), M(AON + 0x188, 0x2000, 0), M(CMU + 0x180, 0x0020_0000, 0),
];

/// The two gate words stock sets before it speaks to the analog side (file offset 0xB144).
/// Shared clock words.
pub const GATES: &[Op] = &[
    W(AON + 0x150, 0x100), M(AON + 0x150, 0, 0x2000), W(AON + 0x1A8, 0x190), M(AON + 0x1A8, 0, 0x3000),
];

/// Stock's change of the memory's speed (file offset 0xB020): the clock is stopped round the
/// change if it was running, and the PLL asked for above 104 MHz. Shared clock words all.
pub fn set_speed(bus: &mut impl Bus, hz: u32, shared: bool) -> Result<(), Refused> {
    if !shared {
        return Err(Refused::SharedWord(AON + 0x4C));
    }
    let running = bus.read(AON + 0x184) & 0x2000 != 0;
    if running {
        run(bus, &[W(CMU + 0x04, 0x0004_0000), W(CMU + 0x17C, 0x0820_0000), W(AON + 0x184, 0x2000), W(AON + 0x08, 0x10)], shared)?;
    }
    let choice = match hz {
        0..=6_000_000 => 0x6000_0000,
        6_000_001..=13_000_000 => 0x2000_0000,
        13_000_001..=26_000_000 => 0,
        26_000_001..=52_000_000 => 0x0100_0000,
        52_000_001..=104_000_000 => 0x0200_0000,
        _ => 0x0080_0000,
    };
    if choice == 0x0080_0000 {
        run(bus, &[M(AON + 0x4C, 0, 0x0040_0000), W(CMU + 0xE4, 2), Us(20), W(CMU + 0xE4, 0x20), M(AON + 0x4C, 0x6780_0000, choice)], shared)?;
    } else {
        let was_fast = bus.read(AON + 0x4C) & 0x0080_0000 != 0;
        run(bus, &[M(AON + 0x4C, 0x6780_0000, choice)], shared)?;
        if was_fast {
            // The PLL given back (seen in stock's run when it was in use; the test is inferred).
            run(bus, &[W(CMU + 0xE8, 0x20), W(CMU + 0xE8, 2)], shared)?;
        }
    }
    if running {
        run(bus, &[W(AON + 0x180, 0x2000), W(CMU, 0x0004_0000), W(CMU + 0x178, 0x0820_0000), W(AON + 0x04, 0x10)], shared)?;
    }
    Ok(())
}

/// The range stock gives the delay line for a speed.
pub const fn line_range(hz: u32) -> u8 {
    if hz <= 250_000_000 {
        3
    } else if hz <= 350_000_000 {
        1
    } else {
        0
    }
}

/// Stock's start of the delay line at one range, and how it came out: 0 locked, 1 the line ran
/// out (a wider range is wanted), 2 locked with its second flag, 3 never locked.
fn start_line(bus: &mut impl Bus, range: u8) -> Result<u8, Refused> {
    run(bus, &[M(PHY + 0x50, 0, 1 << 28), M(PHY + 0x58, 1 << 19, 0), M(PHY + 0x50, 0, 1 << 29), M(PHY + 0x58, 1 << 16, 0)], false)?;
    analog(bus, 0x52, 0x1800, (range as u16 & 3) << 11)?;
    run(bus, &[M(PHY + 0x50, 0, 1 << 29), M(PHY + 0x58, 0, 1 << 16), M(PHY + 0x50, 0, 1 << 28), M(PHY + 0x58, 0, 1 << 19)], false)?;
    // Two milliseconds for the lock, as stock gives it.
    let mut word = 0;
    for _ in 0..100 {
        word = bus.analog_read(LOCK).ok_or(Refused::NoAnswer(LOCK))?;
        if word & 0x40 != 0 {
            break;
        }
        bus.wait_us(20);
    }
    run(bus, &[M(PHY + 0x50, 1 << 29, 0), M(PHY + 0x50, 1 << 28, 0)], false)?;
    Ok(if word & 0x40 == 0 {
        3
    } else if word & 0x100 != 0 {
        1
    } else {
        ((word >> 7) & 1) as u8 * 2
    })
}

/// Stock's `hal_psram_phy_dll_range_dyn_config`: lock the line for this speed, widening the
/// range while it runs out, and say how many taps it counts (at most 31).
pub fn lock_line(bus: &mut impl Bus, hz: u32) -> Result<u8, Refused> {
    let mut range = line_range(hz);
    loop {
        let came = start_line(bus, range.min(3))?;
        let word = bus.analog_read(LOCK).ok_or(Refused::NoAnswer(LOCK))?;
        if came == 3 {
            return Err(Refused::NotLocked(word));
        }
        let count = (word & 0x3F) as u8;
        if (came == 1 || count > 0x1F) && range <= 2 {
            range += 1;
            continue;
        }
        return Ok(count.min(0x1F));
    }
}

/// The four delays stock sets, in each of its two sets of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delay {
    /// Stock's kind 1.
    First,
    /// Kind 2.
    Second,
    /// Kind 4.
    Third,
    /// Kind 0x40.
    Read,
}

/// Set one delay (0 to 31) in set 0 (analog words 05/25 and 06/26) or set 1 (15/35, 16/36).
pub fn set_delay(bus: &mut impl Bus, set: u8, delay: Delay, taps: u8) -> Result<(), Refused> {
    let (reg, shift) = match delay {
        Delay::First => (0x05, 0),
        Delay::Second => (0x05, 5),
        Delay::Third => (0x05, 10),
        Delay::Read => (0x06, 5),
    };
    let reg = reg + if set == 0 { 0 } else { 0x10 };
    let (clear, value) = (0x1Fu16 << shift, (taps as u16 & 0x1F) << shift);
    analog(bus, reg, clear, value)?;
    analog(bus, reg + 0x20, clear, value)
}

/// Everything stock does before the search for the delays: the controller's first word, the
/// clock (if the plan has it), the gates, the analog side, the delay line with half its count
/// as every delay, the PHY, the controller, the chip's resets and mode registers, and the
/// clock at the speed it will run at.
pub fn set_up(bus: &mut impl Bus, plan: Plan, shared: bool) -> Result<(), Refused> {
    let stock = plan == Plan::Stock;
    if stock {
        run(bus, CLOCK_ON, shared)?;
    }
    bus.write(CONTROLLER + 0xE8, 0x1F);
    if stock {
        set_speed(bus, 24_000_000, shared)?;
        run(bus, GATES, shared)?;
    }
    run(bus, ANALOG_SETUP, false)?;
    let came = start_line(bus, 3)?;
    let word = bus.analog_read(LOCK).ok_or(Refused::NoAnswer(LOCK))?;
    if came == 3 {
        // Stock goes on regardless; nothing good comes of a line that is not locked.
        return Err(Refused::NotLocked(word));
    }
    let half = (word & 0x3F) as u8 / 2;
    set_delay(bus, 0, Delay::First, half)?;
    set_delay(bus, 0, Delay::Second, half)?;
    set_delay(bus, 0, Delay::Third, 0)?;
    set_delay(bus, 0, Delay::Read, half)?;
    run(bus, if stock { CONTROLLER_200 } else { CONTROLLER_24 }, false)?;
    if stock {
        set_speed(bus, 200_000_000, shared)?;
    }
    Ok(())
}

/// Stock's test of the memory at one setting of the delays: 256 words at the start of the
/// memory and 256 a megabyte on, written, let through, read back.
pub fn reads_back(bus: &mut impl Bus) -> Result<bool, Refused> {
    let mut seed = 0u32;
    for word in 0..256u32 {
        bus.mem_write(BASE + word * 4, seed ^ 0xFF00_FF00);
        bus.mem_write(BASE + 0x10_0000 + word * 4, seed ^ 0x00FF_FF00);
        seed = seed.wrapping_add(0x0101_0101);
    }
    bus.settle();
    until(bus, STATUS, 0xF800, 0)?;
    until(bus, STATUS, 1, 0)?;
    let mut seed = 0u32;
    for word in 0..256u32 {
        if bus.mem_read(BASE + word * 4) != seed ^ 0xFF00_FF00 || bus.mem_read(BASE + 0x10_0000 + word * 4) != seed ^ 0x00FF_FF00 {
            return Ok(false);
        }
        seed = seed.wrapping_add(0x0101_0101);
    }
    Ok(true)
}

/// Stock's choice of the patch of settings to stand in the middle of (file offset 0x2F69B8),
/// checked against the original on 660 tables. `rows[r]` bit `c` says that row `r`, column
/// `c` read back; `n` rows and columns. Returns first column, first row, last column, last
/// row.
pub fn window(rows: &[u32; 32], n: usize) -> [u8; 4] {
    let n = n.min(32);
    let pass = |row: usize, col: usize| rows[row] >> col & 1 != 0;
    let (mut out, mut best, mut floor) = ([0u8; 4], (0usize, 0usize), 0usize);
    for row in 0..n {
        for col in 0..n {
            if !pass(row, col) {
                continue;
            }
            // The largest square of passes with this corner.
            let mut k = 0;
            loop {
                if !(0..=k).all(|i| pass(row + i, col + k) && pass(row + k, col + i)) {
                    k = k.saturating_sub(1);
                    break;
                }
                if row + k + 1 >= n || col + k + 1 >= n {
                    break;
                }
                k += 1;
            }
            if floor > k {
                continue;
            }
            // The square, drawn out downwards or to the right, whichever goes further.
            let mut below = row + k + 1;
            while below < n && (col..=col + k).all(|c| pass(below, c)) {
                below += 1;
            }
            let mut right = col + k + 1;
            while right < n && (row..=row + k).all(|r| pass(r, right)) {
                right += 1;
            }
            let (mut wide, mut high) = (right - col - 1, below - row - 1);
            if high > wide {
                wide = k;
            } else {
                high = k;
            }
            floor = k;
            let (small, large) = (wide.min(high), wide.max(high));
            let (best_small, best_large) = (best.0.min(best.1), best.0.max(best.1));
            if small > best_small || (small == best_small && large > best_large) {
                best = (wide, high);
                out = [col as u8, row as u8, (col + wide) as u8, (row + high) as u8];
            }
        }
    }
    out
}

/// The delays found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tuned {
    /// Taps the delay line counts, and the step the search went in.
    pub count: u8,
    pub step: u8,
    /// The patch that read back, in steps: first column, first row, last column, last row.
    pub patch: [u8; 4],
    /// The delays set: kinds 1, 2 and 0x40.
    pub delays: [u8; 3],
}

/// Stock's `psram_xopi_calib` (file offset 0x1212C), a row of settings at a time.
pub struct Search {
    count: u8,
    step: u8,
    row: u8,
    rows: [u32; 32],
}

impl Search {
    /// Lock the delay line for the speed the memory runs at and start from the first row.
    pub fn begin(bus: &mut impl Bus, hz: u32) -> Result<Self, Refused> {
        let count = lock_line(bus, hz)?;
        let step = if count > 7 { count >> 3 } else { 1 };
        set_delay(bus, 0, Delay::Third, 0)?;
        Ok(Self { count, step, row: 0, rows: [0; 32] })
    }

    const fn first(second: u8) -> u8 {
        if second > 4 { second - 4 } else { second }
    }

    /// Try one row of settings (the second delay fixed, the read delay stepped through).
    /// `true` while there are rows left.
    pub fn row(&mut self, bus: &mut impl Bus) -> Result<bool, Refused> {
        let second = self.row * self.step;
        if second > self.count {
            return Ok(false);
        }
        let mut read = 0;
        while read <= self.count {
            set_delay(bus, 0, Delay::First, Self::first(second))?;
            set_delay(bus, 0, Delay::Second, second)?;
            set_delay(bus, 0, Delay::Read, read)?;
            bus.settle();
            if reads_back(bus)? {
                self.rows[self.row as usize] |= 1 << (read / self.step);
            }
            read += self.step;
        }
        self.row += 1;
        Ok(self.row * self.step <= self.count)
    }

    /// Stand in the middle of the best patch, in both of stock's sets of delays.
    pub fn finish(self, bus: &mut impl Bus) -> Result<Tuned, Refused> {
        let patch = window(&self.rows, (self.count / self.step) as usize + 1);
        let (wide, high) = (patch[2] - patch[0], patch[3] - patch[1]);
        if wide.min(high) <= 1 {
            return Err(Refused::WindowTooSmall(wide, high));
        }
        let middle = |a: u8, b: u8| ((a as u32 + b as u32) * self.step as u32 / 2) as u8;
        let (second, read) = (middle(patch[3], patch[1]), middle(patch[2], patch[0]));
        let first = Self::first(second);
        for set in 0..2 {
            if set == 1 {
                set_delay(bus, set, Delay::Third, 0)?;
            }
            set_delay(bus, set, Delay::First, first)?;
            set_delay(bus, set, Delay::Second, second)?;
            set_delay(bus, set, Delay::Read, read)?;
        }
        Ok(Tuned { count: self.count, step: self.step, patch, delays: [first, second, read] })
    }
}

/// Stock's last words: the controller's idle timers, then the three that say it is done.
pub const LAST: &[Op] = &[
    W(CONTROLLER + 0xB0, 8), W(CONTROLLER + 0x288, 0x00FA_C688), W(CONTROLLER + 0x290, 0x001F_58D1),
    W(CONTROLLER + 0x298, 0x001F_58D1), W(CONTROLLER + 0x2A0, 3), W(CONTROLLER + 0x24, 0x0A),
    W(CONTROLLER + 0xA4, 0x7D0), M(CONTROLLER + 0xE8, 0x1F, 0),
];

/// How much memory answers: a word is written at every power of two from 64 KiB up, and the
/// first that lands on the word at the start, or does not keep what it was given, is the size.
pub fn size(bus: &mut impl Bus) -> u32 {
    bus.mem_write(BASE, 0x5A5A_0000);
    let mut at = 0x1_0000;
    while at < ROOM {
        bus.mem_write(BASE + at, at);
        bus.settle();
        if bus.mem_read(BASE) != 0x5A5A_0000 || bus.mem_read(BASE + at) != at {
            return at;
        }
        at <<= 1;
    }
    ROOM
}

/// Where the first try of the memory is made: six words in its first 64 KiB, so that they are
/// six different words however little of the memory answers.
pub const PROBE_AT: [u32; 6] = [0, 4, 0x100, 0x7FFC, 0x8000, 0xFFFC];

/// Write two patterns to a few words and read them back, leaving the words as they were. All
/// the words are written before any is read, so that what is read comes from the memory and
/// not from the word last sent to it.
pub fn probe(bus: &mut impl Bus, at: &[u32; 6]) -> Result<(), Bad> {
    let kept = at.map(|off| bus.mem_read(BASE + off));
    let mut bad = None;
    for turn in [0u32, !0] {
        for &off in at {
            bus.mem_write(BASE + off, (0xA5C3_0F96 ^ off.rotate_left(7)) ^ turn);
        }
        bus.settle();
        for &off in at {
            let (read, want) = (bus.mem_read(BASE + off), (0xA5C3_0F96 ^ off.rotate_left(7)) ^ turn);
            if read != want && bad.is_none() {
                bad = Some(Bad { addr: BASE + off, read, want });
            }
        }
    }
    for (&off, &word) in at.iter().zip(&kept) {
        bus.mem_write(BASE + off, word);
    }
    bus.settle();
    match bad {
        Some(bad) => Err(bad),
        None => Ok(()),
    }
}

/// [`size`], with the words it writes put back afterwards.
pub fn size_kept(bus: &mut impl Bus) -> u32 {
    let at = |n: usize| if n == 0 { 0 } else { 0x8000u32 << n };
    let mut kept = [0u32; 11];
    for (n, word) in kept.iter_mut().enumerate() {
        *word = bus.mem_read(BASE + at(n));
    }
    let size = size(bus);
    // Words that are one and the same word were read as the same before anything was written.
    for (n, &word) in kept.iter().enumerate().rev() {
        bus.mem_write(BASE + at(n), word);
    }
    bus.settle();
    size
}

/// A test of a stretch of the memory that leaves it as it was, sixteen words at a time: each
/// is given its own address and read back, then the same with every bit turned over, then
/// what it held before.
pub struct Sweep {
    from: u32,
    len: u32,
    at: u32,
}

impl Sweep {
    /// `from` and `len` in bytes, both multiples of 64.
    pub const fn new(from: u32, len: u32) -> Self {
        Self { from, len, at: 0 }
    }

    pub fn done_permille(&self) -> u32 {
        (self.at as u64 * 1000 / self.len.max(1) as u64) as u32
    }

    /// Up to `groups` more groups of sixteen words. `Ok(true)` while there is more to do.
    pub fn step(&mut self, bus: &mut impl Bus, groups: u32) -> Result<bool, Bad> {
        for _ in 0..groups {
            if self.at >= self.len {
                return Ok(false);
            }
            let first = self.from + self.at;
            let mut kept = [0u32; 16];
            for (n, word) in kept.iter_mut().enumerate() {
                *word = bus.mem_read(first + n as u32 * 4);
            }
            let mut bad = None;
            for turn in [0u32, !0] {
                for n in 0..16 {
                    bus.mem_write(first + n * 4, (first + n * 4) ^ turn);
                }
                bus.settle();
                for n in 0..16 {
                    let (addr, want) = (first + n * 4, (first + n * 4) ^ turn);
                    let read = bus.mem_read(addr);
                    if read != want && bad.is_none() {
                        bad = Some(Bad { addr, read, want });
                    }
                }
            }
            for (n, &word) in kept.iter().enumerate() {
                bus.mem_write(first + n as u32 * 4, word);
            }
            if let Some(bad) = bad {
                return Err(bad);
            }
            self.at += 64;
        }
        bus.settle();
        Ok(self.at < self.len)
    }
}

/// The four analog words that hold the delays in use (05, 25, 06, 26), to be put back if a
/// new search for them comes to nothing.
pub fn delays_kept(bus: &mut impl Bus) -> Result<[u16; 4], Refused> {
    let mut kept = [0u16; 4];
    for (word, reg) in kept.iter_mut().zip([0x05u8, 0x25, 0x06, 0x26]) {
        *word = bus.analog_read(reg).ok_or(Refused::NoAnswer(reg))?;
    }
    Ok(kept)
}

pub fn put_delays(bus: &mut impl Bus, kept: &[u16; 4]) {
    for (&word, reg) in kept.iter().zip([0x05u8, 0x25, 0x06, 0x26]) {
        let _ = bus.analog_write(reg, word);
    }
}

/// A word that did not read back: where, what it read, what it should have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bad {
    pub addr: u32,
    pub read: u32,
    pub want: u32,
}

/// A test of a stretch of the memory, a piece at a time: every word given its own address and
/// read back, then the same with every bit turned over.
pub struct Test {
    from: u32,
    len: u32,
    at: u32,
    pass: u8,
}

impl Test {
    /// `from` and `len` in bytes, both multiples of four.
    pub const fn new(from: u32, len: u32) -> Self {
        Self { from, len, at: 0, pass: 0 }
    }

    /// How far it has got, in thousandths.
    pub fn done_permille(&self) -> u32 {
        ((self.pass as u64 * self.len as u64 + self.at as u64) * 1000 / (4 * self.len.max(1) as u64)) as u32
    }

    /// Up to `words` more words. `Ok(true)` while there is more to do.
    pub fn step(&mut self, bus: &mut impl Bus, words: u32) -> Result<bool, Bad> {
        for _ in 0..words {
            if self.pass >= 4 {
                return Ok(false);
            }
            let addr = self.from + self.at;
            let want = if self.pass < 2 { addr } else { !addr };
            if self.pass & 1 == 0 {
                bus.mem_write(addr, want);
            } else {
                let read = bus.mem_read(addr);
                if read != want {
                    return Err(Bad { addr, read, want });
                }
            }
            self.at += 4;
            if self.at >= self.len {
                (self.at, self.pass) = (0, self.pass + 1);
                bus.settle();
            }
        }
        Ok(self.pass < 4)
    }
}

/// Stock's first words to the analog side (slave 5), then a millisecond's wait.
pub const ANALOG_SETUP: &[Op] = &[
    A(0x01, 0x0043, 0x0000), A(0x02, 0x0001, 0x0006), A(0x04, 0x16D0, 0x0920),
    A(0x20, 0x0001, 0x0002), A(0x21, 0x0043, 0x0000), A(0x22, 0x0001, 0x0006),
    A(0x24, 0x16D0, 0x0920), A(0x40, 0x0001, 0x0002), A(0x53, 0x0003, 0x0000),
    Us(1000),
];

/// Stock's controller set-up for a 200 MHz run: the PHY, the controller at 24 MHz, the chip's
/// resets and mode registers 8, 0 and 4, then the timings for 200 MHz.
pub const CONTROLLER_200: &[Op] = &[
    W(0x4032_8050, 0xC000_0000), W(0x4032_8040, 0x0000_BD40), Until(0x4032_8044, 0x1E00_0000, 0x0600_0000),
    W(0x4032_8020, 0x0002_00AE), W(0x4032_8004, 0x0000_03A0), W(0x4032_0038, 0x0000_0000),
    W(0x4032_0048, 0x0000_0001), W(0x4032_0000, 0x0070_1E14), W(0x4032_0140, 0xC040_8000),
    W(0x4032_0150, 0xFF00_0000), W(0x4032_0160, 0x0000_0000), W(0x4032_0020, 0x0201_E00D),
    W(0x4032_0030, 0x0000_0000), W(0x4032_0034, 0x0000_000B), W(0x4032_0040, 0x0000_0000),
    W(0x4032_0044, 0x0000_0000), W(0x4032_00E0, 0x0000_001F), W(0x4032_009C, 0x0000_0400),
    W(0x4032_00A0, 0x0000_0003), W(0x4032_000C, 0x0000_2301), W(0x4032_0010, 0x0000_FFFE),
    M(0x4032_000C, 0x0000_0000, 0x0000_6000), W(0x4032_0028, 0x0000_030C), W(0x4032_002C, 0x0000_140B),
    W(0x4032_0224, 0x140B_030C), M(0x4032_009C, 0x00FF_0000, 0x0000_0000), M(0x4032_0020, 0x7000_0000, 0x0C00_0000),
    W(0x4032_004C, 0x0000_0000), W(0x4032_0050, 0x0000_0002), W(0x4032_0054, 0x0000_0000),
    W(0x4032_0058, 0x0000_0001), W(0x4032_005C, 0x0000_0001), W(0x4032_0060, 0x0000_0001),
    W(0x4032_0064, 0x0000_0001), W(0x4032_0068, 0x0000_0001), W(0x4032_006C, 0x0000_0014),
    W(0x4032_0070, 0x0000_0060), W(0x4032_0074, 0x0000_0030), W(0x4032_0078, 0x0000_0002),
    W(0x4032_007C, 0x0000_0002), W(0x4032_0080, 0x0000_0E10), W(0x4032_0084, 0x0000_0003),
    W(0x4032_0088, 0x0000_12C0), W(0x4032_008C, 0x0000_0000), W(0x4032_0090, 0x0000_0000),
    W(0x4032_0094, 0x0000_0000), W(0x4032_0098, 0x0000_0000), W(0x4032_8008, 0x0000_0000),
    M(0x4032_8048, 0xFF9F_0000, 0x0060_0000), W(0x4032_804C, 0x0054_000C), M(0x4032_8050, 0x0000_FFB2, 0x0000_004D),
    W(0x4032_0400, 0x0000_0001), W(0x4032_0004, 0x0000_0020), Until(0x4032_0404, 0x0000_0001, 0x0000_0000),
    W(0x4032_0004, 0x0000_0040), Until(0x4032_0404, 0x0000_0001, 0x0000_0000), Us(5),
    W(0x4032_0004, 0x0000_0080), Until(0x4032_0404, 0x0000_0001, 0x0000_0000), W(0x4032_0004, 0x0000_00FF),
    Until(0x4032_0404, 0x0000_0001, 0x0000_0000), Until(0x4032_0404, 0x0000_0001, 0x0000_0000), W(0x4032_001C, 0x0000_0003),
    Until(0x4032_0404, 0x0000_0001, 0x0000_0000), W(0x4032_0014, 0x0000_0043), W(0x4032_0010, 0x0000_FFFE),
    W(0x4032_0008, 0x0000_0008), W(0x4032_0004, 0x0000_0005), Until(0x4032_0404, 0x0000_0001, 0x0000_0000),
    Until(0x4032_0404, 0x0000_0780, 0x0000_0400), Until(0x4032_0404, 0x0000_0001, 0x0000_0000), Us(10),
    Until(0x4032_0404, 0x0000_0001, 0x0000_0000), W(0x4032_001C, 0x0000_0003), Until(0x4032_0404, 0x0000_0001, 0x0000_0000),
    W(0x4032_0014, 0x0000_001C), W(0x4032_0010, 0x0000_FFFE), W(0x4032_0008, 0x0000_0000),
    W(0x4032_0004, 0x0000_0005), Until(0x4032_0404, 0x0000_0001, 0x0000_0000), Until(0x4032_0404, 0x0000_0780, 0x0000_0400),
    Until(0x4032_0404, 0x0000_0001, 0x0000_0000), Us(10), Until(0x4032_0404, 0x0000_0001, 0x0000_0000),
    W(0x4032_001C, 0x0000_0003), Until(0x4032_0404, 0x0000_0001, 0x0000_0000), W(0x4032_0014, 0x0000_0098),
    W(0x4032_0010, 0x0000_FFFE), W(0x4032_0008, 0x0000_0004), W(0x4032_0004, 0x0000_0005),
    Until(0x4032_0404, 0x0000_0001, 0x0000_0000), Until(0x4032_0404, 0x0000_0780, 0x0000_0400), Until(0x4032_0404, 0x0000_0001, 0x0000_0000),
    Us(10), W(0x4032_0028, 0x0000_030E), W(0x4032_002C, 0x0000_190D),
    W(0x4032_0224, 0x190D_030E), M(0x4032_009C, 0x00F3_0000, 0x000C_0000), M(0x4032_0020, 0x7000_0000, 0x0C00_0000),
    W(0x4032_004C, 0x0000_0000), W(0x4032_0050, 0x0000_000C), W(0x4032_0054, 0x0000_0000),
    W(0x4032_0058, 0x0000_0006), W(0x4032_005C, 0x0000_0006), W(0x4032_0060, 0x0000_0006),
    W(0x4032_0064, 0x0000_0006), W(0x4032_0068, 0x0000_0006), W(0x4032_006C, 0x0000_0014),
    W(0x4032_0070, 0x0000_0320), W(0x4032_0074, 0x0000_0190), W(0x4032_0078, 0x0000_000C),
    W(0x4032_007C, 0x0000_000C), W(0x4032_0080, 0x0000_7530), W(0x4032_0084, 0x0000_000C),
    W(0x4032_0088, 0x0000_9C40), W(0x4032_008C, 0x0000_0000), W(0x4032_0090, 0x0000_0000),
    W(0x4032_0094, 0x0000_0000), W(0x4032_0098, 0x0000_0000), W(0x4032_8008, 0x0000_0000),
    M(0x4032_8048, 0xFCDF_0000, 0x0320_0000), W(0x4032_804C, 0x02BC_0064), M(0x4032_8050, 0x0000_FF5F, 0x0000_00A0),
    W(0x4032_0200, 0x0000_000E), W(0x4032_0204, 0x0004_0008), W(0x4032_020C, 0x0098_1C43),
    W(0x4032_0224, 0x1009_030A), W(0x4032_0228, 0x0000_0006), W(0x4032_022C, 0x0000_0000),
    W(0x4032_0230, 0x0000_0003), W(0x4032_0234, 0x0000_0000), W(0x4032_0238, 0x0000_0001),
    W(0x4032_023C, 0x0000_0001), W(0x4032_0240, 0x0000_0001), W(0x4032_0244, 0x0000_0001),
    W(0x4032_0248, 0x0000_0001), W(0x4032_024C, 0x0000_0014), W(0x4032_0250, 0x0000_00C0),
    W(0x4032_0254, 0x0000_0060), W(0x4032_0258, 0x0000_0003), W(0x4032_025C, 0x0000_0003),
    W(0x4032_0260, 0x0000_1C20), W(0x4032_0264, 0x0000_0003), W(0x4032_0268, 0x0000_2580),
    W(0x4032_026C, 0x0000_0000), W(0x4032_0270, 0x0000_0000), W(0x4032_0274, 0x0000_0000),
    W(0x4032_0278, 0x0000_0000), W(0x4032_0214, 0x0004_0008), W(0x4032_021C, 0x00B8_0C43),
];

/// The same with stock told to run at 24 MHz (its own code, a different run speed).
pub const CONTROLLER_24: &[Op] = &[
    W(0x4032_8050, 0xC000_0000), W(0x4032_8040, 0x0000_BD40), Until(0x4032_8044, 0x1E00_0000, 0x0600_0000),
    W(0x4032_8020, 0x0002_00AE), W(0x4032_8004, 0x0000_03A0), W(0x4032_0038, 0x0000_0000),
    W(0x4032_0048, 0x0000_0001), W(0x4032_0000, 0x0070_1E14), W(0x4032_0140, 0xC040_8000),
    W(0x4032_0150, 0xFF00_0000), W(0x4032_0160, 0x0000_0000), W(0x4032_0020, 0x0201_E00D),
    W(0x4032_0030, 0x0000_0000), W(0x4032_0034, 0x0000_000B), W(0x4032_0040, 0x0000_0000),
    W(0x4032_0044, 0x0000_0000), W(0x4032_00E0, 0x0000_001F), W(0x4032_009C, 0x0000_0400),
    W(0x4032_00A0, 0x0000_0003), W(0x4032_000C, 0x0000_2301), W(0x4032_0010, 0x0000_FFFE),
    M(0x4032_000C, 0x0000_0000, 0x0000_6000), W(0x4032_0028, 0x0000_030C), W(0x4032_002C, 0x0000_140B),
    W(0x4032_0224, 0x140B_030C), M(0x4032_009C, 0x00FF_0000, 0x0000_0000), M(0x4032_0020, 0x7000_0000, 0x0C00_0000),
    W(0x4032_004C, 0x0000_0000), W(0x4032_0050, 0x0000_0002), W(0x4032_0054, 0x0000_0000),
    W(0x4032_0058, 0x0000_0001), W(0x4032_005C, 0x0000_0001), W(0x4032_0060, 0x0000_0001),
    W(0x4032_0064, 0x0000_0001), W(0x4032_0068, 0x0000_0001), W(0x4032_006C, 0x0000_0014),
    W(0x4032_0070, 0x0000_0060), W(0x4032_0074, 0x0000_0030), W(0x4032_0078, 0x0000_0002),
    W(0x4032_007C, 0x0000_0002), W(0x4032_0080, 0x0000_0E10), W(0x4032_0084, 0x0000_0003),
    W(0x4032_0088, 0x0000_12C0), W(0x4032_008C, 0x0000_0000), W(0x4032_0090, 0x0000_0000),
    W(0x4032_0094, 0x0000_0000), W(0x4032_0098, 0x0000_0000), W(0x4032_8008, 0x0000_0000),
    M(0x4032_8048, 0xFF9F_0000, 0x0060_0000), W(0x4032_804C, 0x0054_000C), M(0x4032_8050, 0x0000_FFB2, 0x0000_004D),
    W(0x4032_0400, 0x0000_0001), W(0x4032_0004, 0x0000_0020), Until(0x4032_0404, 0x0000_0001, 0x0000_0000),
    W(0x4032_0004, 0x0000_0040), Until(0x4032_0404, 0x0000_0001, 0x0000_0000), Us(5),
    W(0x4032_0004, 0x0000_0080), Until(0x4032_0404, 0x0000_0001, 0x0000_0000), W(0x4032_0004, 0x0000_00FF),
    Until(0x4032_0404, 0x0000_0001, 0x0000_0000), Until(0x4032_0404, 0x0000_0001, 0x0000_0000), W(0x4032_001C, 0x0000_0003),
    Until(0x4032_0404, 0x0000_0001, 0x0000_0000), W(0x4032_0014, 0x0000_0043), W(0x4032_0010, 0x0000_FFFE),
    W(0x4032_0008, 0x0000_0008), W(0x4032_0004, 0x0000_0005), Until(0x4032_0404, 0x0000_0001, 0x0000_0000),
    Until(0x4032_0404, 0x0000_0780, 0x0000_0400), Until(0x4032_0404, 0x0000_0001, 0x0000_0000), Us(10),
    Until(0x4032_0404, 0x0000_0001, 0x0000_0000), W(0x4032_001C, 0x0000_0003), Until(0x4032_0404, 0x0000_0001, 0x0000_0000),
    W(0x4032_0014, 0x0000_0008), W(0x4032_0010, 0x0000_FFFE), W(0x4032_0008, 0x0000_0000),
    W(0x4032_0004, 0x0000_0005), Until(0x4032_0404, 0x0000_0001, 0x0000_0000), Until(0x4032_0404, 0x0000_0780, 0x0000_0400),
    Until(0x4032_0404, 0x0000_0001, 0x0000_0000), Us(10), Until(0x4032_0404, 0x0000_0001, 0x0000_0000),
    W(0x4032_001C, 0x0000_0003), Until(0x4032_0404, 0x0000_0001, 0x0000_0000), W(0x4032_0014, 0x0000_0038),
    W(0x4032_0010, 0x0000_FFFE), W(0x4032_0008, 0x0000_0004), W(0x4032_0004, 0x0000_0005),
    Until(0x4032_0404, 0x0000_0001, 0x0000_0000), Until(0x4032_0404, 0x0000_0780, 0x0000_0400), Until(0x4032_0404, 0x0000_0001, 0x0000_0000),
    Us(10), W(0x4032_0028, 0x0000_0309), W(0x4032_002C, 0x0000_0E08),
    W(0x4032_0224, 0x0E08_0309), M(0x4032_009C, 0x00FC_0000, 0x0003_0000), M(0x4032_0020, 0x7000_0000, 0x0C00_0000),
    W(0x4032_004C, 0x0000_0000), W(0x4032_0050, 0x0000_0002), W(0x4032_0054, 0x0000_0000),
    W(0x4032_0058, 0x0000_0001), W(0x4032_005C, 0x0000_0001), W(0x4032_0060, 0x0000_0001),
    W(0x4032_0064, 0x0000_0001), W(0x4032_0068, 0x0000_0001), W(0x4032_006C, 0x0000_0014),
    W(0x4032_0070, 0x0000_0060), W(0x4032_0074, 0x0000_0030), W(0x4032_0078, 0x0000_0002),
    W(0x4032_007C, 0x0000_0002), W(0x4032_0080, 0x0000_0E10), W(0x4032_0084, 0x0000_0003),
    W(0x4032_0088, 0x0000_12C0), W(0x4032_008C, 0x0000_0000), W(0x4032_0090, 0x0000_0000),
    W(0x4032_0094, 0x0000_0000), W(0x4032_0098, 0x0000_0000), W(0x4032_8008, 0x0000_0000),
    M(0x4032_8048, 0xFF9F_0000, 0x0060_0000), W(0x4032_804C, 0x0054_000C), M(0x4032_8050, 0x0000_FFB2, 0x0000_004D),
    W(0x4032_0200, 0x0000_000E), W(0x4032_0204, 0x0004_0008), W(0x4032_020C, 0x0098_1C43),
    W(0x4032_0224, 0x1009_030A), W(0x4032_0228, 0x0000_0006), W(0x4032_022C, 0x0000_0000),
    W(0x4032_0230, 0x0000_0003), W(0x4032_0234, 0x0000_0000), W(0x4032_0238, 0x0000_0001),
    W(0x4032_023C, 0x0000_0001), W(0x4032_0240, 0x0000_0001), W(0x4032_0244, 0x0000_0001),
    W(0x4032_0248, 0x0000_0001), W(0x4032_024C, 0x0000_0014), W(0x4032_0250, 0x0000_00C0),
    W(0x4032_0254, 0x0000_0060), W(0x4032_0258, 0x0000_0003), W(0x4032_025C, 0x0000_0003),
    W(0x4032_0260, 0x0000_1C20), W(0x4032_0264, 0x0000_0003), W(0x4032_0268, 0x0000_2580),
    W(0x4032_026C, 0x0000_0000), W(0x4032_0270, 0x0000_0000), W(0x4032_0274, 0x0000_0000),
    W(0x4032_0278, 0x0000_0000), W(0x4032_0214, 0x0004_0008), W(0x4032_021C, 0x00B8_0C43),
];

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::boxed::Box;
    use std::collections::BTreeMap;
    use std::vec::Vec;

    /// Registers that keep what is written, an analog side, and a memory that takes data only
    /// at the delays `works` allows and comes round again after `size` bytes.
    struct Fake {
        words: BTreeMap<u32, u32>,
        analog: BTreeMap<u8, u16>,
        mem: BTreeMap<u32, u32>,
        writes: Vec<(u32, u32)>,
        analog_writes: Vec<(u8, u16)>,
        lock: u16,
        status: u32,
        size: u32,
        works: Box<dyn Fn(u8, u8, u8) -> bool>,
        stuck: Option<(u32, u32)>,
        mute: Option<u8>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                words: BTreeMap::new(),
                analog: BTreeMap::new(),
                mem: BTreeMap::new(),
                writes: Vec::new(),
                analog_writes: Vec::new(),
                lock: 0x54,
                status: 0x400,
                size: ROOM,
                works: Box::new(|_, _, _| true),
                stuck: None,
                mute: None,
            }
        }

        /// As the plan without shared words needs it: clock on and slow, gates set.
        fn clock_found_on(mut self) -> Self {
            self.words.extend([(AON + 0x184, 0x2000), (AON + 0x150, 0x2100), (AON + 0x1A8, 0x3190), (AON + 0x4C, 0)]);
            self
        }

        fn delays(&self) -> (u8, u8, u8) {
            let (a, b) = (self.analog.get(&0x05).copied().unwrap_or(0), self.analog.get(&0x06).copied().unwrap_or(0));
            ((a & 0x1F) as u8, (a >> 5 & 0x1F) as u8, (b >> 5 & 0x1F) as u8)
        }

        fn set(&mut self, addr: u32, value: u32) {
            self.words.insert(addr, value);
        }

        fn analog_of(&self, reg: u8) -> u16 {
            self.analog.get(&reg).copied().unwrap_or(0)
        }
    }

    impl Bus for Fake {
        fn read(&mut self, addr: u32) -> u32 {
            match addr {
                STATUS => self.status,
                a if a == PHY + 0x44 => 0x0600_0000,
                _ => self.words.get(&addr).copied().unwrap_or(0),
            }
        }
        fn write(&mut self, addr: u32, value: u32) {
            self.words.insert(addr, value);
            self.writes.push((addr, value));
        }
        fn analog_read(&mut self, reg: u8) -> Option<u16> {
            if self.mute == Some(reg) {
                return None;
            }
            Some(if reg == LOCK { self.lock } else { self.analog_of(reg) })
        }
        fn analog_write(&mut self, reg: u8, value: u16) -> bool {
            self.analog.insert(reg, value);
            self.analog_writes.push((reg, value));
            true
        }
        fn wait_us(&mut self, _us: u32) {}
        fn mem_read(&mut self, addr: u32) -> u32 {
            let word = self.mem.get(&((addr - BASE) % self.size)).copied().unwrap_or(0xDEAD_BEEF);
            match self.stuck {
                Some((at, bits)) if at == addr => word | bits,
                _ => word,
            }
        }
        fn mem_write(&mut self, addr: u32, value: u32) {
            let (first, second, read) = self.delays();
            // At delays that do not work the data arrives, wrong.
            let value = if (self.works)(first, second, read) { value } else { value ^ 0xFFFF };
            self.mem.insert((addr - BASE) % self.size, value);
        }
    }

    #[test]
    fn nothing_shared_is_written_unless_allowed() {
        let mut bus = Fake::new();
        assert_eq!(set_up(&mut bus, Plan::Stock, false), Err(Refused::SharedWord(AON + 0x04)));
        assert!(bus.writes.is_empty() && bus.analog_writes.is_empty());
        assert_eq!(set_speed(&mut bus, 200_000_000, false), Err(Refused::SharedWord(AON + 0x4C)));
        assert_eq!(run(&mut bus, GATES, false), Err(Refused::SharedWord(AON + 0x150)));
        assert_eq!(run(&mut bus, &[M(CMU + 0x180, 1, 0)], false), Err(Refused::SharedWord(CMU + 0x180)));
        assert!(bus.writes.is_empty());

        let mut bus = Fake::new().clock_found_on();
        let found = look(&mut bus);
        assert_eq!(plan(&found, false), Ok(Plan::SlowAsFound));
        set_up(&mut bus, Plan::SlowAsFound, false).unwrap();
        let mut search = Search::begin(&mut bus, 24_000_000).unwrap();
        while search.row(&mut bus).unwrap() {}
        search.finish(&mut bus).unwrap();
        run(&mut bus, LAST, false).unwrap();
        assert!(!bus.writes.is_empty());
        assert!(bus.writes.iter().all(|&(addr, _)| !is_shared(addr)), "a shared clock word was written");
        assert!(look(&mut bus).brought_up());
    }

    #[test]
    fn the_plan_follows_what_was_found() {
        let found = |change: &dyn Fn(&mut Fake)| {
            let mut bus = Fake::new().clock_found_on();
            change(&mut bus);
            look(&mut bus)
        };
        assert_eq!(plan(&found(&|_| {}), true), Ok(Plan::Stock));
        assert_eq!(plan(&found(&|bus| bus.set(AON + 0x184, 0)), false), Err(Refused::ClockOff));
        assert_eq!(plan(&found(&|bus| bus.set(AON + 0x150, 0x100)), false), Err(Refused::GatesNotSet(AON + 0x150, 0x100)));
        assert_eq!(plan(&found(&|bus| bus.set(AON + 0x1A8, 0x190)), false), Err(Refused::GatesNotSet(AON + 0x1A8, 0x190)));
        assert_eq!(plan(&found(&|bus| bus.set(AON + 0x4C, 0x0080_0000)), false), Err(Refused::ClockNotSlow(0x0080_0000)));
        assert_eq!(found(&|bus| bus.set(AON + 0x4C, 0x0080_0000)).speed(), Speed::Fast);
        assert!(!found(&|_| {}).brought_up());
    }

    /// The words stock's own code wrote when it was run in an emulator with every register
    /// reading zero and the lock word reading 0x54.
    #[test]
    fn set_up_is_stocks_order() {
        let mut bus = Fake::new();
        set_up(&mut bus, Plan::Stock, true).unwrap();
        let head: &[(u32, u32)] = &[
            (AON + 0x04, 0x30), (AON + 0x180, 0x2000), (CMU, 0x0004_0000), (CMU + 0x178, 0x0820_0000),
            (AON + 0x194, 0x2000), (CMU + 0x38, 0x1004_0000), (CMU + 0x18C, 0x0820_0000), (AON + 0x188, 0), (CMU + 0x180, 0),
            (CONTROLLER + 0xE8, 0x1F), (AON + 0x4C, 0),
            (AON + 0x150, 0x100), (AON + 0x150, 0x2100), (AON + 0x1A8, 0x190), (AON + 0x1A8, 0x3190),
            (PHY + 0x50, 0x1000_0000), (PHY + 0x58, 0), (PHY + 0x50, 0x3000_0000), (PHY + 0x58, 0),
            (PHY + 0x50, 0x3000_0000), (PHY + 0x58, 0x0001_0000), (PHY + 0x50, 0x3000_0000), (PHY + 0x58, 0x0009_0000),
            (PHY + 0x50, 0x1000_0000), (PHY + 0x50, 0),
            (PHY + 0x50, 0xC000_0000), (PHY + 0x40, 0xBD40), (PHY + 0x20, 0x0002_00AE), (PHY + 0x04, 0x3A0),
            (CONTROLLER + 0x38, 0), (CONTROLLER + 0x48, 1), (CONTROLLER, 0x0070_1E14),
        ];
        assert_eq!(&bus.writes[..head.len()], head);
        let tail: &[(u32, u32)] = &[
            (CONTROLLER + 0x214, 0x0004_0008), (CONTROLLER + 0x21C, 0x00B8_0C43),
            (AON + 0x4C, 0x0040_0000), (CMU + 0xE4, 2), (CMU + 0xE4, 0x20), (AON + 0x4C, 0x00C0_0000),
        ];
        assert_eq!(&bus.writes[bus.writes.len() - tail.len()..], tail);
        let analog: &[(u8, u16)] = &[
            (0x01, 0), (0x02, 6), (0x04, 0x920), (0x20, 2), (0x21, 0), (0x22, 6), (0x24, 0x920), (0x40, 2), (0x53, 0),
            (0x52, 0x1800), (0x05, 0x000A), (0x25, 0x000A), (0x05, 0x014A), (0x25, 0x014A), (0x05, 0x014A), (0x25, 0x014A),
            (0x06, 0x0140), (0x26, 0x0140),
        ];
        assert_eq!(bus.analog_writes, analog);
        // The chip's mode registers 8, 0 and 4, as stock gives them for 200 MHz and for 24.
        let modes = |bus: &Fake| bus.writes.iter().filter(|w| w.0 == CONTROLLER + 0x14).map(|w| w.1).collect::<Vec<_>>();
        assert_eq!(modes(&bus), [0x43, 0x1C, 0x98]);
        let mut slow = Fake::new().clock_found_on();
        set_up(&mut slow, Plan::SlowAsFound, false).unwrap();
        assert_eq!(modes(&slow), [0x43, 0x08, 0x38]);
        assert_eq!(slow.writes.len() + 9 + 1 + 4 + 4, bus.writes.len());
    }

    #[test]
    fn the_speed_is_changed_as_stock_changes_it() {
        // Stock's run with the clock running and every register reading ones.
        let mut bus = Fake::new();
        bus.words.extend([(AON + 0x184, 0x2000), (AON + 0x4C, 0xFFFF_FFFF)]);
        set_speed(&mut bus, 24_000_000, true).unwrap();
        assert_eq!(
            bus.writes,
            [
                (CMU + 0x04, 0x0004_0000), (CMU + 0x17C, 0x0820_0000), (AON + 0x184, 0x2000), (AON + 0x08, 0x10),
                (AON + 0x4C, 0x987F_FFFF), (CMU + 0xE8, 0x20), (CMU + 0xE8, 2),
                (AON + 0x180, 0x2000), (CMU, 0x0004_0000), (CMU + 0x178, 0x0820_0000), (AON + 0x04, 0x10),
            ]
        );
        assert_eq!((line_range(200_000_000), line_range(300_000_000), line_range(400_000_000)), (3, 1, 0));
    }

    #[test]
    fn the_search_ends_where_stocks_did() {
        // Stock's run with a memory that always reads back: 20 taps, 11 by 11 settings.
        let mut bus = Fake::new();
        let mut search = Search::begin(&mut bus, 200_000_000).unwrap();
        let mut rows = 1;
        while search.row(&mut bus).unwrap() {
            rows += 1;
        }
        let tuned = search.finish(&mut bus).unwrap();
        assert_eq!(rows, 11);
        assert_eq!(tuned, Tuned { count: 20, step: 2, patch: [0, 0, 10, 10], delays: [6, 10, 10] });
        for reg in [0x05, 0x25, 0x15, 0x35] {
            assert_eq!(bus.analog_of(reg), 0x0146);
        }
        for reg in [0x06, 0x26, 0x16, 0x36] {
            assert_eq!(bus.analog_of(reg), 0x0140);
        }
        assert_eq!(bus.analog_writes.iter().filter(|w| w.0 == 0x06).count(), 122);
        assert_eq!(bus.analog_writes.len(), 743);
        assert!(bus.writes.iter().all(|&(addr, _)| addr == PHY + 0x50 || addr == PHY + 0x58));
    }

    #[test]
    fn the_search_stands_in_the_middle_of_what_reads_back() {
        let mut bus = Fake::new();
        bus.works = Box::new(|_, second, read| (8..=16).contains(&second) && (4..=12).contains(&read));
        let mut search = Search::begin(&mut bus, 200_000_000).unwrap();
        while search.row(&mut bus).unwrap() {}
        let tuned = search.finish(&mut bus).unwrap();
        assert_eq!((tuned.patch, tuned.delays), ([2, 4, 6, 8], [8, 12, 8]));

        let mut bus = Fake::new();
        bus.works = Box::new(|_, second, read| second == 10 && (4..=12).contains(&read));
        let mut search = Search::begin(&mut bus, 200_000_000).unwrap();
        while search.row(&mut bus).unwrap() {}
        assert!(matches!(search.finish(&mut bus), Err(Refused::WindowTooSmall(..))));
    }

    #[test]
    fn what_does_not_answer_stops_it() {
        let mut bus = Fake::new();
        bus.lock = 0x0020;
        assert_eq!(set_up(&mut bus, Plan::SlowAsFound, false), Err(Refused::NotLocked(0x0020)));
        assert_eq!(Search::begin(&mut bus, 24_000_000).err(), Some(Refused::NotLocked(0x0020)));
        let mut bus = Fake::new();
        bus.mute = Some(0x04);
        assert_eq!(set_up(&mut bus, Plan::SlowAsFound, false), Err(Refused::NoAnswer(0x04)));
        let mut bus = Fake::new();
        bus.status = 0x401;
        assert_eq!(set_up(&mut bus, Plan::SlowAsFound, false), Err(Refused::Stuck(STATUS, 0x401)));
    }

    #[test]
    fn the_window_is_stocks() {
        // Tables given to stock's own routine in an emulator, and what it answered.
        let cases: &[(&[&str], [u8; 4])] = &[
            (&[".........", ".........", ".........", ".........", ".....###.", ".....###.", ".....###.", ".....###.", "........."], [5, 4, 7, 7]),
            (&[".....", ".....", "..###", "..###", "..###"], [2, 2, 4, 4]),
            (&["...####.", "...#####", ".#######", ".#######", "..#####.", "...###..", "....#...", "........"], [3, 0, 6, 4]),
            (&[".......#", "......##", ".....###", "....####", "...#####", "..######", "...#####", "....####"], [4, 3, 7, 7]),
            (&[".........", ".........", ".........", ".........", "####.....", "####.....", "####.....", "####.....", "........."], [0, 4, 3, 7]),
            (&["...........", "...........", "...........", "...........", "##.........", "###........", "####.......", "#####......", "######.....", "#######....", "#######...."], [0, 6, 3, 10]),
            (&["####.", "#####", "#####", "#####", "#####"], [0, 0, 3, 4]),
            (&["........", "........", "........", "........", "........", "...####.", "...####.", "...####."], [3, 5, 6, 7]),
            (&["######..", "######..", "######..", "######..", "######..", "#####...", "####....", "#......."], [0, 0, 5, 4]),
            (&["######..", "######..", "######..", "........", "........", "........", "........", "........"], [0, 0, 5, 2]),
            (&["...........", "...........", "...........", "..#######..", "..#######..", "..#######..", "...........", "...........", "...........", "...........", "..........."], [2, 3, 8, 5]),
            (&["...........", "...........", "...........", "..........#", ".........##", "........###", ".......####", ".......####", "........###", ".........##", "..........#"], [8, 5, 10, 8]),
            (&[".###...#", ".#...#.#", "##.#.#..", "##.#...#", "#.##.###", ".#####.#", "#.#.##..", "..#.##.#"], [4, 5, 5, 7]),
            (&["##########.#", "############", "##########.#", "############", "############", "############", "######.#####", ".#########..", "..########..", "...#.####...", "....####....", ".....##....."], [0, 0, 9, 5]),
        ];
        for (table, want) in cases {
            let mut rows = [0u32; 32];
            for (r, line) in table.iter().enumerate() {
                for (c, ch) in line.bytes().enumerate() {
                    rows[r] |= ((ch == b'#') as u32) << c;
                }
            }
            assert_eq!(window(&rows, table.len()), *want, "{:?}", table);
        }
        assert_eq!(window(&[u32::MAX; 32], 32), [0, 0, 31, 31]);
        assert_eq!(window(&[0; 32], 32), [0; 4]);
    }

    /// What the glasses read on 27 December (io-local 261227.0700), before anything was written.
    fn as_the_glasses_were(bus: &mut Fake) {
        for (at, word) in [(0x00, 0x0070_1E14), (0x20, 0x0E01_E00D), (0x24, 0x0A), (0xA4, 0x7D0), (0xE8, 0)] {
            bus.set(CONTROLLER + at, word);
        }
        bus.set(PHY + 0x50, 0xC000_00A0);
        for (at, word) in [(AON + 0x4C, 0x00E2_1DAF), (AON + 0x150, 0x2100), (AON + 0x1A8, 0x3190), (AON + 0x184, 0xFFFF)] {
            bus.set(at, word);
        }
        bus.status = 0x0301_0402;
        bus.lock = 0x0020;
        bus.analog.extend([(0x52, 0x5AB2), (0x05, 0x02B1), (0x06, 0x01A0), (0x25, 0x02B1), (0x26, 0x01A0)]);
    }

    #[test]
    fn what_the_glasses_read_is_stocks_finished_state() {
        let mut bus = Fake::new();
        as_the_glasses_were(&mut bus);
        let found = look(&mut bus);
        assert!(!found.locked() && !found.brought_up() && found.finished());
        assert_eq!((found.speed(), found.delays()), (Speed::Fast, Some([17, 21, 13])));
        assert_eq!(next(&found, false), Next::AsFound(200_000_000));
        // Stock's own search gives those delays for a line of 31 taps (steps of 3) and a patch
        // whose rows add up to 14 and columns to 9: kind 1 is kind 2 less 4.
        assert_eq!(((14 * 3) / 2, (9 * 3) / 2, 21 - 4), (21, 13, 17));
        assert!(bus.writes.is_empty() && bus.analog_writes.is_empty() && bus.mem.is_empty());

        // Anything short of it is not taken for finished.
        let short = |change: &dyn Fn(&mut Fake)| {
            let mut bus = Fake::new();
            as_the_glasses_were(&mut bus);
            change(&mut bus);
            next(&look(&mut bus), false)
        };
        assert_eq!(short(&|bus| bus.set(CONTROLLER + 0x24, 0)), Next::Refuse(Refused::ClockNotSlow(0x00E2_1DAF)));
        assert_eq!(short(&|bus| bus.set(PHY + 0x50, 0xD000_00A0)), Next::Refuse(Refused::ClockNotSlow(0x00E2_1DAF)));
        assert_eq!(short(&|bus| bus.set(AON + 0x184, 0)), Next::Refuse(Refused::ClockOff));
        assert_eq!(short(&|bus| drop(bus.analog.insert(0x05, 0))), Next::AsFound(200_000_000));
        assert!(matches!(short(&|bus| drop(bus.analog.extend([(0x05, 0), (0x06, 0)]))), Next::Refuse(_)));
        assert!(matches!(short(&|bus| bus.lock = 0), Next::Refuse(_)));
        assert_eq!(short(&|bus| bus.lock = 0x0060), Next::InUse);
        assert_eq!(next(&look(&mut Fake::new().clock_found_on()), false), Next::SetUp(Plan::SlowAsFound));
        assert_eq!(next(&look(&mut Fake::new()), true), Next::SetUp(Plan::Stock));
    }

    #[test]
    fn the_first_try_and_the_sweep_leave_the_memory_as_it_was() {
        let mut bus = Fake::new();
        bus.size = 0x0200_0000;
        for word in 0..0x1_0000u32 {
            bus.mem.insert(word * 4, word.wrapping_mul(0x9E37_79B9));
        }
        bus.mem.extend([(0x0100_0000, 7), (0x0080_0000, 8)]);
        let before = bus.mem.clone();
        assert_eq!(probe(&mut bus, &PROBE_AT), Ok(()));
        assert_eq!(size_kept(&mut bus), 0x0200_0000);
        let mut sweep = Sweep::new(BASE, 0x4_0000);
        let mut steps = 0;
        while sweep.step(&mut bus, 512).unwrap() {
            steps += 1;
        }
        assert_eq!((steps, sweep.done_permille()), (7, 1000));
        // (A word never written reads as the fake's filler, and is put back as that.)
        assert!(bus.mem.iter().all(|(at, word)| *word == before.get(at).copied().unwrap_or(0xDEAD_BEEF)), "a word was changed");
        assert!(bus.mem.len() >= before.len());
        assert!(bus.writes.is_empty() && bus.analog_writes.is_empty());

        // A dead memory and a stuck bit are both seen, and what was there is put back.
        let mut dead = Fake::new();
        dead.works = Box::new(|_, _, _| false);
        assert!(probe(&mut dead, &PROBE_AT).is_err());
        let mut bus = Fake::new();
        bus.stuck = Some((BASE + 0x7FFC, 1));
        assert_eq!(probe(&mut bus, &PROBE_AT).map_err(|bad| bad.addr), Err(BASE + 0x7FFC));
        let mut bus = Fake::new();
        bus.mem.insert(0x2040, 0x1234_5678);
        bus.stuck = Some((BASE + 0x2044, 1 << 4));
        let mut sweep = Sweep::new(BASE, 0x1_0000);
        let bad = loop {
            match sweep.step(&mut bus, 8) {
                Ok(true) => {}
                Ok(false) => panic!("the stuck bit was not seen"),
                Err(bad) => break bad,
            }
        };
        assert_eq!((bad.addr, bus.mem[&0x2040]), (BASE + 0x2044, 0x1234_5678));
    }

    #[test]
    fn a_new_search_as_found_writes_only_the_memorys_own_words() {
        let mut bus = Fake::new();
        as_the_glasses_were(&mut bus);
        bus.lock = 0x005F;
        let kept = delays_kept(&mut bus).unwrap();
        assert_eq!(kept, [0x02B1, 0x02B1, 0x01A0, 0x01A0]);
        let mut search = Search::begin(&mut bus, 200_000_000).unwrap();
        while search.row(&mut bus).unwrap() {}
        let tuned = search.finish(&mut bus).unwrap();
        assert_eq!((tuned.count, tuned.step), (31, 3));
        assert!(bus.writes.iter().all(|&(addr, _)| addr == PHY + 0x50 || addr == PHY + 0x58));
        assert!(bus.analog_writes.iter().all(|&(reg, _)| [0x52, 0x05, 0x25, 0x06, 0x26, 0x15, 0x35, 0x16, 0x36].contains(&reg)));
        // The line is left stopped, as it was found.
        assert_eq!(bus.words[&(PHY + 0x50)] & 0x3000_0000, 0);
        put_delays(&mut bus, &kept);
        assert_eq!((bus.analog_of(0x05), bus.analog_of(0x26)), (0x02B1, 0x01A0));
    }

    #[test]
    fn the_size_is_where_the_memory_comes_round() {
        for size in [0x0010_0000, 0x0200_0000, ROOM] {
            let mut bus = Fake::new();
            bus.size = size;
            assert_eq!(super::size(&mut bus), size);
        }
        // Nothing there at all.
        let mut bus = Fake::new();
        bus.works = Box::new(|_, _, _| false);
        assert_eq!(super::size(&mut bus), 0x1_0000);
    }

    #[test]
    fn the_test_names_the_word_that_fails() {
        let mut bus = Fake::new();
        let mut test = Test::new(BASE + 0x1000, 0x400);
        let mut steps = 0;
        while test.step(&mut bus, 100).unwrap() {
            steps += 1;
        }
        assert_eq!((steps, test.done_permille()), (10, 1000));
        assert_eq!(bus.mem.len(), 0x100);

        let mut bus = Fake::new();
        bus.stuck = Some((BASE + 0x1234, 1 << 3));
        let mut test = Test::new(BASE, 0x2000);
        let bad = loop {
            match test.step(&mut bus, 64) {
                Ok(true) => {}
                Ok(false) => panic!("the stuck bit was not seen"),
                Err(bad) => break bad,
            }
        };
        // The address has that bit clear, so the first pass (the address itself) reads wrong.
        assert_eq!(bad, Bad { addr: BASE + 0x1234, read: (BASE + 0x1234) | 1 << 3, want: BASE + 0x1234 });
        assert!(reads_back(&mut Fake::new()).unwrap());
        let mut none = Fake::new();
        none.works = Box::new(|_, _, _| false);
        assert!(!reads_back(&mut none).unwrap());
    }
}
