//! The trial of the extra memory (PSRAM), five steps made by hand from Lens's Maintenance: what
//! may be read and written at each, what must hold before one is made, and what its result says.
//! Nothing here touches the chip: the firmware's `extra_memory.rs` gives the readings, the
//! memory and the conditions; the tests give made-up ones.
//!
//! 1. Read: the registers in [`Values`], once while the display draws and once while it rests.
//! 2. Hold: the memory's clock (PLL1) is kept on, through io-local's own count of its users.
//! 3. Six words at [`FIRST_TOUCH`] are read, written, read back and put back.
//! 4. All 64 MiB are written and read ([`FullTest`]).
//! 5. Whether 1 MiB is still as written after a time without the clock ([`Retention`]).
//!
//! BOOT2 has brought the memory up before io-local starts. No word of its controller, of its
//! clock's choice or of the analog side is written: there is no set-up here. A read of the memory
//! while its clock is off never ends, and the watchdog does not end it either, so everything is
//! refused unless it is known to be right.

pub const CMU: u32 = 0x4000_0000;
pub const AON: u32 = 0x4008_0000;
pub const PSC: u32 = 0x4008_5000;
pub const CONTROLLER: u32 = 0x4032_0000;
/// The whole of the memory as the main processor sees it without its cache.
pub const BASE: u32 = 0x3800_0000;
pub const ROOM: u32 = 0x0400_0000;
/// 2 MiB in: clear of what BOOT2 keeps at the start and at 1 MiB.
pub const FIRST_TOUCH: u32 = BASE + 0x0020_0000;

/// PLL1 powered and its output on, in CMU+0xE4.
pub const PLL1_ON: u32 = 0x22;

/// Nothing before this long after the start. io-local asks to be started again at 60 s; that it
/// has is looked at as well ([`Conditions::latch`]).
pub const QUIET_MS: u64 = 75_000;
pub const LEAST_BATTERY_PCT: u8 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Step {
    Read = 1,
    Hold = 2,
    SixWords = 3,
    All = 4,
    Retain = 5,
}

impl Step {
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            1 => Some(Self::Read),
            2 => Some(Self::Hold),
            3 => Some(Self::SixWords),
            4 => Some(Self::All),
            5..=8 => Some(Self::Retain),
            _ => None,
        }
    }

    const fn at(self) -> usize {
        self as usize - 1
    }
}

/// Why a step is not made, or did not come out as it should.
/// The phone also has them by number (`psram_keep::Keep::note`): a new one goes at the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Why {
    /// Under [`QUIET_MS`] since the start.
    Early,
    /// The boot latch does not read as set again: a restart now would start stock.
    Latch,
    Update,
    Folded,
    /// Under [`LEAST_BATTERY_PCT`], or not known.
    Battery,
    /// At the level the wearer is warned at, or not known.
    Warm,
    /// A step is being made.
    Busy,
    /// The step before has not been made since the start, or not with the right result.
    Order,
    /// The clock is being held: let it go first.
    Held,
    /// The clock is not being held.
    NotHeld,
    /// A register did not answer.
    NoAnswer,
    /// The controller has no clock, or is in reset.
    Unclocked,
    /// The controller's or the clock's words are not as BOOT2 leaves them.
    NotSetUp,
    /// PLL1 did not read as on when it had to be.
    PllOff,
    /// PLL1 read as on with nobody using it: the study's explanation is then wrong.
    PllStaysOn,
    /// The display was not seen drawing, or not seen at rest, in the time given.
    NotSeen,
    /// A word did not read back.
    Word,
    /// The storage chip did not take the note that the memory is being tried.
    NoMark,
}

impl Why {
    /// For the phone and the log.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Early => "early",
            Self::Latch => "latch",
            Self::Update => "update",
            Self::Folded => "folded",
            Self::Battery => "battery",
            Self::Warm => "warm",
            Self::Busy => "busy",
            Self::Order => "order",
            Self::Held => "held",
            Self::NotHeld => "nothold",
            Self::NoAnswer => "silent",
            Self::Unclocked => "unclocked",
            Self::NotSetUp => "setup",
            Self::PllOff => "plloff",
            Self::PllStaysOn => "pllon",
            Self::NotSeen => "unseen",
            Self::Word => "word",
            Self::NoMark => "nomark",
        }
    }
}

/// How the glasses are, read at the moment of asking.
#[derive(Debug, Clone, Copy)]
pub struct Conditions {
    pub since_start_ms: u64,
    /// What the boot latch itself reads as now: `Some(true)` only when a restart starts io-local.
    pub latch: Option<bool>,
    pub updating: bool,
    pub folded: bool,
    /// The lower of the two batteries.
    pub battery_pct: Option<u8>,
    /// Whether the batteries are at the level of the temperature banner. `None`: not known.
    pub warm: Option<bool>,
    /// The setting "Extra memory" holds the clock and its check has passed (`psram_keep`): step 5
    /// may then be made without the steps before it.
    pub kept: bool,
}

impl Conditions {
    pub const fn against(&self) -> Option<Why> {
        if self.updating {
            Some(Why::Update)
        } else if self.since_start_ms < QUIET_MS {
            Some(Why::Early)
        } else if !matches!(self.latch, Some(true)) {
            Some(Why::Latch)
        } else if self.folded {
            Some(Why::Folded)
        } else if !matches!(self.battery_pct, Some(LEAST_BATTERY_PCT..)) {
            Some(Why::Battery)
        } else if !matches!(self.warm, Some(false)) {
            Some(Why::Warm)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Outcome {
    #[default]
    NotMade,
    Going,
    Passed,
    Failed(Why),
    /// Given up before its end; nothing wrong was found.
    Stopped(Why),
}

impl Outcome {
    /// For the phone: 0 not made, 1 going, 2 passed, 3 failed, 4 stopped.
    pub const fn number(self) -> u8 {
        match self {
            Self::NotMade => 0,
            Self::Going => 1,
            Self::Passed => 2,
            Self::Failed(_) => 3,
            Self::Stopped(_) => 4,
        }
    }

    pub const fn why(self) -> Option<Why> {
        match self {
            Self::Failed(why) | Self::Stopped(why) => Some(why),
            _ => None,
        }
    }
}

/// What has been done since the start. Kept in ordinary memory: every start begins with none.
#[derive(Debug, Clone, Copy, Default)]
pub struct Trial {
    outcomes: [Outcome; 5],
    held: bool,
    /// While step 5 is made: whether it wants the clock on, whatever `held` says.
    parted: Option<bool>,
}

impl Trial {
    pub const fn new() -> Self {
        Self { outcomes: [Outcome::NotMade; 5], held: false, parted: None }
    }

    pub const fn outcomes(&self) -> &[Outcome; 5] {
        &self.outcomes
    }

    pub const fn held(&self) -> bool {
        self.held
    }

    /// Whether the trial wants the clock on now.
    pub const fn holds(&self) -> bool {
        match self.parted {
            Some(on) => on,
            None => self.held,
        }
    }

    /// Step 5 wants the clock on, or off; `None`, as it was, is set by the step's end.
    pub fn part(&mut self, on: Option<bool>) {
        self.parted = on;
    }

    /// Step 5 waits with the clock off: nothing may hold it.
    pub fn parted(&self) -> bool {
        self.parted == Some(false)
    }

    pub fn going(&self) -> Option<Step> {
        self.outcomes.iter().position(|outcome| *outcome == Outcome::Going).and_then(|at| Step::from_number(at as u32 + 1))
    }

    /// What stands against a step with nothing yet going on.
    fn against(&self, step: Step, now: &Conditions) -> Option<Why> {
        if let Some(why) = now.against() {
            return Some(why);
        }
        if step == Step::Retain {
            let own = self.held && self.outcomes[Step::SixWords.at()] == Outcome::Passed;
            return if own || now.kept { None } else if self.held { Some(Why::Order) } else { Some(Why::NotHeld) };
        }
        if step != Step::Read {
            match self.outcomes[step.at() - 1] {
                Outcome::Passed => {}
                // The readings themselves say why nothing more may be done.
                Outcome::Failed(why) if step == Step::Hold => return Some(why),
                _ => return Some(Why::Order),
            }
        }
        match step {
            Step::Read | Step::Hold if self.held => Some(Why::Held),
            Step::SixWords | Step::All if !self.held => Some(Why::NotHeld),
            _ => None,
        }
    }

    /// A step is asked for. Taken up, it and every step after it have to be made again.
    pub fn ask(&mut self, step: Step, now: &Conditions) -> Result<(), Why> {
        if self.going().is_some() {
            return Err(Why::Busy);
        }
        if let Some(why) = self.against(step, now) {
            return Err(why);
        }
        self.outcomes[step.at()..].fill(Outcome::NotMade);
        self.outcomes[step.at()] = Outcome::Going;
        Ok(())
    }

    /// While a step is being made, before each piece of it: whether it may go on.
    pub fn go_on(&self, step: Step, now: &Conditions) -> Result<(), Why> {
        if self.going() != Some(step) {
            return Err(Why::Order);
        }
        match now.against() {
            Some(why) => Err(why),
            None if matches!(step, Step::SixWords | Step::All) && !self.held => Err(Why::NotHeld),
            None => Ok(()),
        }
    }

    pub fn finish(&mut self, step: Step, outcome: Outcome) {
        self.outcomes[step.at()] = outcome;
        self.parted = None;
    }

    /// The clock is held by step 2.
    pub fn hold(&mut self) {
        self.held = true;
    }

    /// The clock is to be let go. Refused in the middle of a step, whose clock it is.
    pub fn let_go(&mut self) -> Result<bool, Why> {
        if self.going().is_some() {
            return Err(Why::Busy);
        }
        Ok(core::mem::replace(&mut self.held, false))
    }

    /// Step 2 lets go of what it has just taken, because it did not come out right.
    pub fn undo_hold(&mut self) {
        self.held = false;
    }
}

/// What is known of the memory, for the phone.
#[derive(Debug, Clone, Copy, Default)]
pub struct Found {
    /// How far step 4 is.
    pub pct: u8,
    /// The size step 4 found, in KiB; 0 until it has.
    pub kib: u32,
    /// KiB a second written and read, once step 4 has finished.
    pub wrote: u32,
    pub read: u32,
    /// The address that did not read back.
    pub bad: Option<u32>,
    /// Step 5: what was not as written, and the seconds the clock was off of those asked for.
    pub changed: Changed,
    pub off_s: u32,
    pub want_s: u32,
}

impl Trial {
    /// The answer to the phone: `run` the step being made (0 none), `st` how each stands
    /// ([`Outcome::number`]), `hold` the clock held, and what there is of `pct`, `kib`,
    /// `wr`, `rd`, `why` (the step that did not pass), `at` (the address) and `no` (why what was just
    /// asked for is refused). Step 5, once made, has its own: `r5` how it stands, `off` and
    /// `want` the seconds without the clock, so far and asked for, `lies` while the pattern lies there,
    /// `chg` and `flip` the words and bits that changed, `w5` why it did not come to an end. 192 bytes at the most.
    pub fn answer(&self, found: &Found, refused: Option<Why>, out: &mut impl core::fmt::Write) -> core::fmt::Result {
        let [a, b, c, d, e] = self.outcomes.map(Outcome::number);
        let run = self.going().map_or(0, |step| step as u8);
        write!(out, "{{\"ok\":1,\"run\":{run},\"st\":[{a},{b},{c},{d}],\"hold\":{}", self.held as u8)?;
        if d > 0 {
            write!(out, ",\"pct\":{},\"kib\":{}", found.pct, found.kib)?;
        }
        if d == 2 {
            write!(out, ",\"wr\":{},\"rd\":{}", found.wrote, found.read)?;
        }
        if let Some(why) = self.outcomes[..4].iter().find_map(|outcome| outcome.why()) {
            write!(out, ",\"why\":\"{}\"", why.word())?;
            if let (Why::Word, Some(at)) = (why, found.bad) {
                write!(out, ",\"at\":\"{at:08X}\"")?;
            }
        }
        if e > 0 {
            write!(out, ",\"r5\":{e}")?;
        }
        if e == 1 || e == 2 {
            write!(out, ",\"off\":{},\"want\":{}", found.off_s, found.want_s)?;
        }
        if self.parted() {
            write!(out, ",\"lies\":1")?;
        }
        if e == 2 {
            write!(out, ",\"chg\":{},\"flip\":{}", found.changed.words, found.changed.bits)?;
        }
        if let Some(why) = self.outcomes[4].why() {
            write!(out, ",\"w5\":\"{}\"", why.word())?;
        }
        if let Some(why) = refused {
            write!(out, ",\"no\":\"{}\"", why.word())?;
        }
        out.write_char('}')
    }
}

/// Step 1's registers. `None` for one that gave a fault; `control` is empty if the reads
/// before it did not show the controller's clock on, and it was then not read at all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Values {
    /// CMU+0xE4: the three PLLs' requests. Bits 1 and 5 are PLL1's.
    pub pll: Option<u32>,
    /// AON+0x4C, 0x150, 0x184, 0x188, 0x1A8.
    pub aon: [Option<u32>; 5],
    /// CMU+0x180.
    pub resets: Option<u32>,
    /// PSC+0xD0, 0x17C.
    pub power: [Option<u32>; 2],
    /// Controller +0x00, 0x24, 0xA4, 0xE8, 0x404.
    pub control: Option<[Option<u32>; 5]>,
}

/// Every address step 1 reads, and nothing else in this file reads a register.
pub const CLOCK_READS: [u32; 9] = [
    AON + 0x184, AON + 0x188, CMU + 0x180, CMU + 0xE4, AON + 0x4C, AON + 0x150, AON + 0x1A8, PSC + 0xD0, PSC + 0x17C,
];
pub const CONTROL_READS: [u32; 5] = [CONTROLLER, CONTROLLER + 0x24, CONTROLLER + 0xA4, CONTROLLER + 0xE8, CONTROLLER + 0x404];

impl Values {
    /// The blocks io-local reads all the time come first (AON, CMU, then PSC). The controller is
    /// read only once those show it clocked and out of reset, as they did on 27 December 2026 when it
    /// was read without harm (184=FFFF, 188=DFFF, CMU 180=FFD807FF).
    pub fn read(mut read: impl FnMut(u32) -> Option<u32>) -> Self {
        let [on, reset, resets, pll, choice, gate_a, gate_b, power_a, power_b] = CLOCK_READS.map(&mut read);
        let mut values = Self {
            pll,
            aon: [choice, gate_a, on, reset, gate_b],
            resets,
            power: [power_a, power_b],
            control: None,
        };
        if values.clocked() {
            values.control = Some(CONTROL_READS.map(&mut read));
        }
        values
    }

    /// The controller's clock is on (the bit stock looks at) and its two resets are let go.
    pub fn clocked(&self) -> bool {
        self.aon[2].is_some_and(|word| word & 0x2000 != 0)
            && self.aon[3].is_some_and(|word| word & 0x2000 == 0)
            && self.resets.is_some_and(|word| word & 0x0020_0000 == 0)
    }

    pub fn pll_on(&self) -> bool {
        self.pll.is_some_and(|word| word & PLL1_ON == PLL1_ON)
    }

    /// The controller has nothing under way, no word still to be written, and has put the memory into
    /// its self-refresh (+0x404 bit 0, bits 15:11, bits 19:16): the clock may go.
    pub fn quiet(&self) -> bool {
        match self.control {
            Some([.., state]) => state.is_some_and(|word| word & 0xF801 == 0 && word >> 16 & 0xF == 1),
            None => true,
        }
    }

    /// Set up and finished, running from the PLL, as BOOT2 leaves it.
    pub fn set_up(&self) -> Result<(), Why> {
        if self.pll.is_none() || self.aon.contains(&None) || self.resets.is_none() {
            return Err(Why::NoAnswer);
        }
        if !self.clocked() {
            return Err(Why::Unclocked);
        }
        let [Some(choice), Some(gate_a), _, _, Some(gate_b)] = self.aon else {
            return Err(Why::NoAnswer);
        };
        let Some([Some(_), Some(mode), Some(refresh), Some(idle), Some(_)]) = self.control else {
            return Err(Why::NoAnswer);
        };
        let right = choice & 0x6780_0000 == 0x0080_0000
            && gate_a & 0x2100 == 0x2100
            && gate_b & 0x3190 == 0x3190
            && mode == 0x0A
            && refresh == 0x7D0
            && idle & 0x1F == 0;
        if right { Ok(()) } else { Err(Why::NotSetUp) }
    }
}

/// What step 1 comes to: set up both times, and PLL1 on with the display and off without.
pub fn judge(drawing: &Values, resting: &Values) -> Result<(), Why> {
    drawing.set_up()?;
    resting.set_up()?;
    if !drawing.pll_on() {
        return Err(Why::PllOff);
    }
    if resting.pll.is_none_or(|word| word & PLL1_ON != 0) {
        return Err(Why::PllStaysOn);
    }
    Ok(())
}

pub trait Memory {
    fn read(&mut self, addr: u32) -> u32;
    fn write(&mut self, addr: u32, value: u32);
    /// Everything written has left the processor.
    fn settle(&mut self);
}

/// A word that did not read back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bad {
    pub addr: u32,
    pub read: u32,
    pub want: u32,
}

/// Step 3, after the first word has been read by itself: the six words are read, given two
/// patterns, read back each time, and put back, which is checked too. What they held.
pub fn six_words(memory: &mut impl Memory) -> Result<[u32; 6], Bad> {
    let at = [0u32, 4, 8, 12, 16, 20].map(|off| FIRST_TOUCH + off);
    let held = at.map(|addr| memory.read(addr));
    let pattern = at.map(|addr| 0xA5C3_0F96 ^ addr.rotate_left(7));
    let mut bad = None;
    for words in [pattern, pattern.map(|word| !word), held] {
        // All are written before any is read, so that what is read comes from the memory.
        for (&addr, &word) in at.iter().zip(&words) {
            memory.write(addr, word);
        }
        memory.settle();
        for (&addr, &want) in at.iter().zip(&words) {
            let read = memory.read(addr);
            if read != want && bad.is_none() {
                bad = Some(Bad { addr, read, want });
            }
        }
    }
    bad.map_or(Ok(held), Err)
}

/// Step 5: every word is its own address with a number of this run's mixed in, so that what an
/// earlier run left cannot pass for it, and every second word is turned over, so that both ways
/// are tried side by side.
#[derive(Debug, Clone, Copy)]
pub struct Retention {
    seed: u32,
}

/// What step 5 found not to be as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Changed {
    pub words: u32,
    pub bits: u32,
}

impl Retention {
    /// 3 MiB in: clear of BOOT2's parts and of the six words. 1 MiB.
    pub const START: u32 = BASE + 0x0030_0000;
    pub const WORDS: u32 = 0x10_0000 / 4;

    pub const fn new(seed: u32) -> Self {
        Self { seed }
    }

    const fn word(&self, addr: u32) -> u32 {
        addr ^ self.seed ^ if addr & 4 == 0 { 0 } else { u32::MAX }
    }

    fn part(from: u32, words: u32) -> impl Iterator<Item = u32> {
        (from.min(Self::WORDS)..from.saturating_add(words).min(Self::WORDS)).map(|n| Self::START + 4 * n)
    }

    /// Write `words` words from the `from`th, and read them back.
    pub fn write(&self, memory: &mut impl Memory, from: u32, words: u32) -> Result<(), Bad> {
        Self::part(from, words).for_each(|addr| memory.write(addr, self.word(addr)));
        memory.settle();
        for addr in Self::part(from, words) {
            let (read, want) = (memory.read(addr), self.word(addr));
            if read != want {
                return Err(Bad { addr, read, want });
            }
        }
        Ok(())
    }

    /// Of `words` words from the `from`th: added to `changed` what is not as written.
    pub fn compare(&self, memory: &mut impl Memory, from: u32, words: u32, changed: &mut Changed) {
        for addr in Self::part(from, words) {
            let bits = (memory.read(addr) ^ self.word(addr)).count_ones();
            changed.words += (bits != 0) as u32;
            changed.bits += bits;
        }
    }
}

/// The number the phone sends to have step 5's pattern read back at once.
pub const CHECK_NOW: u32 = 9;

/// How long step 5 leaves the clock off, by the number it is asked for with; 0, until
/// [`CHECK_NOW`].
pub const fn off_time_ms(number: u32) -> Option<u64> {
    match number {
        5 => Some(30_000),
        6 => Some(600_000),
        7 => Some(3_600_000),
        8 => Some(0),
        _ => None,
    }
}

/// Step 5's wait. The glasses are used as ever meanwhile, and the display takes the clock when it
/// draws; only the time in which it was off counts.
#[derive(Debug, Clone, Copy, Default)]
pub struct OffWait {
    pub want_ms: u64,
    pub off_ms: u64,
    asked: bool,
    last: Option<(u64, u32)>,
}

impl OffWait {
    pub const fn new(want_ms: u64) -> Self {
        Self { want_ms, off_ms: 0, asked: false, last: None }
    }

    /// Not to wait any longer.
    pub fn check_now(&mut self) {
        self.asked = true;
    }

    /// `pll` is CMU+0xE4 as read now, `used` whether anyone holds PLL1, `starts` how often it has
    /// been switched on: the time since the last look counts only if it was off then and has not been on
    /// since. Whether the pattern is to be read back.
    pub fn look(&mut self, now_ms: u64, pll: u32, used: bool, starts: u32) -> bool {
        let off = !used && pll & PLL1_ON == 0;
        if let (true, Some((then, was))) = (off, self.last) {
            if was == starts {
                self.off_ms += now_ms.saturating_sub(then);
            }
        }
        self.last = off.then_some((now_ms, starts));
        self.asked || (self.want_ms > 0 && self.off_ms >= self.want_ms)
    }
}

/// What step 4 found wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrong {
    /// Two addresses this many bytes apart are the same word.
    Shared { bad: Bad, apart: u32 },
    Word(Bad),
}

/// Step 4, a piece at a time. First the size: a mark at every power of two, the start last, so
/// that where the memory comes round again the start's mark is read. Then every word of that
/// size gets its own address, all are read back, and the same with every bit turned over. The
/// whole is written before any of it is read, so a word shared by two addresses cannot hide.
#[derive(Debug, Clone, Copy)]
pub struct FullTest {
    size: u32,
    pass: u8,
    at: u32,
}

/// Marks are not the address of any word of the memory, nor one turned over.
const fn mark(off: u32) -> u32 {
    0x5A00_0000 | off >> 2
}

impl FullTest {
    /// Find the size (about thirty words touched).
    pub fn begin(memory: &mut impl Memory) -> Result<Self, Bad> {
        const LEAST: u32 = 0x1_0000;
        let mut off = ROOM / 2;
        while off >= LEAST {
            memory.write(BASE + off, mark(off));
            off /= 2;
        }
        memory.write(BASE, mark(0));
        memory.settle();
        let first = memory.read(BASE);
        if first != mark(0) {
            return Err(Bad { addr: BASE, read: first, want: mark(0) });
        }
        let mut off = LEAST;
        while off < ROOM {
            let read = memory.read(BASE + off);
            if read == mark(0) {
                break;
            }
            if read != mark(off) {
                return Err(Bad { addr: BASE + off, read, want: mark(off) });
            }
            off *= 2;
        }
        Ok(Self { size: off, pass: 0, at: 0 })
    }

    /// How many bytes there are, however many addresses there are for them.
    pub const fn size(&self) -> u32 {
        self.size
    }

    /// 0 and 2 write, 1 and 3 read; 4 is the end.
    pub const fn pass(&self) -> u8 {
        self.pass
    }

    pub fn done_pct(&self) -> u8 {
        ((u64::from(self.pass) * u64::from(self.size) + u64::from(self.at)) * 100 / (4 * u64::from(self.size.max(1)))) as u8
    }

    /// Up to `words` more words of this pass. `Ok(true)` while there is more to do.
    pub fn step(&mut self, memory: &mut impl Memory, words: u32) -> Result<bool, Wrong> {
        if self.pass >= 4 {
            return Ok(false);
        }
        let turned = if self.pass < 2 { 0 } else { u32::MAX };
        let end = self.size.min(self.at.saturating_add(words.saturating_mul(4)));
        while self.at < end {
            let addr = BASE + self.at;
            if self.pass & 1 == 0 {
                memory.write(addr, addr ^ turned);
            } else {
                let read = memory.read(addr);
                if read != addr ^ turned {
                    let bad = Bad { addr, read, want: addr ^ turned };
                    let other = read ^ turned;
                    let shared = other & 3 == 0 && (BASE..BASE + self.size).contains(&other);
                    return Err(if shared { Wrong::Shared { bad, apart: other.abs_diff(addr) } } else { Wrong::Word(bad) });
                }
            }
            self.at += 4;
        }
        if self.at >= self.size {
            (self.at, self.pass) = (0, self.pass + 1);
            memory.settle();
        }
        Ok(self.pass < 4)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::collections::BTreeMap;
    use std::vec;
    use std::vec::Vec;

    const FINE: Conditions = Conditions {
        since_start_ms: QUIET_MS,
        latch: Some(true),
        updating: false,
        folded: false,
        battery_pct: Some(LEAST_BATTERY_PCT),
        warm: Some(false),
        kept: false,
    };

    /// As the glasses read on 27 December 2026, with PLL1 on.
    fn found() -> BTreeMap<u32, u32> {
        BTreeMap::from([
            (CMU + 0xE4, 0x22), (AON + 0x4C, 0x00E2_1DAF), (AON + 0x150, 0x2100), (AON + 0x184, 0xFFFF), (AON + 0x188, 0xDFFF),
            (AON + 0x1A8, 0x3190), (CMU + 0x180, 0xFFD8_07FF), (PSC + 0xD0, 0x2F0), (PSC + 0x17C, 0),
            (CONTROLLER, 0x0070_1E14), (CONTROLLER + 0x24, 0x0A), (CONTROLLER + 0xA4, 0x7D0), (CONTROLLER + 0xE8, 0),
            (CONTROLLER + 0x404, 0x0301_0402),
        ])
    }

    fn values(change: &[(u32, u32)]) -> Values {
        let mut words = found();
        words.extend(change.iter().copied());
        Values::read(|addr| words.get(&addr).copied())
    }

    #[test]
    fn only_the_approved_registers_are_read_and_the_controller_last() {
        let words = found();
        let mut read = Vec::new();
        Values::read(|addr| {
            read.push(addr);
            words.get(&addr).copied()
        });
        let mut sorted = read.clone();
        sorted.sort();
        assert_eq!(sorted, words.keys().copied().collect::<Vec<_>>());
        assert_eq!(read[9..], CONTROL_READS);
    }

    #[test]
    fn a_controller_without_a_clock_is_not_read() {
        for change in [(AON + 0x184, 0xDFFF), (AON + 0x188, 0xFFFF), (CMU + 0x180, 0xFFF8_07FF)] {
            let mut words = found();
            words.insert(change.0, change.1);
            let values = Values::read(|addr| {
                assert!(addr & 0xFFFF_0000 != CONTROLLER, "{addr:08X} was read");
                words.get(&addr).copied()
            });
            assert_eq!(values.control, None);
            assert_eq!(values.set_up(), Err(Why::Unclocked));
        }
        // Nor when the read that would say so gave a fault.
        let values = Values::read(|addr| {
            assert!(addr & 0xFFFF_0000 != CONTROLLER);
            found().get(&addr).copied().filter(|_| addr != AON + 0x184)
        });
        assert_eq!(values.set_up(), Err(Why::NoAnswer));
    }

    #[test]
    fn the_readings_are_judged() {
        let (on, off) = (values(&[]), values(&[(CMU + 0xE4, 0)]));
        assert_eq!(judge(&on, &off), Ok(()));
        assert_eq!(judge(&off, &off), Err(Why::PllOff));
        assert_eq!(judge(&on, &on), Err(Why::PllStaysOn));
        // Half on counts as neither.
        let half = values(&[(CMU + 0xE4, 0x20)]);
        assert_eq!(judge(&half, &off), Err(Why::PllOff));
        assert_eq!(judge(&on, &half), Err(Why::PllStaysOn));
        for change in [
            (AON + 0x4C, 0x0062_1DAF), (AON + 0x150, 0x100), (AON + 0x1A8, 0x190), (CONTROLLER + 0x24, 8), (CONTROLLER + 0xA4, 0),
            (CONTROLLER + 0xE8, 0x1F),
        ] {
            assert_eq!(judge(&values(&[change]), &off), Err(Why::NotSetUp), "{change:08X?}");
        }
    }

    #[test]
    fn each_condition_refuses_every_step() {
        let bad = [
            (Conditions { since_start_ms: QUIET_MS - 1, ..FINE }, Why::Early),
            (Conditions { latch: Some(false), ..FINE }, Why::Latch),
            (Conditions { latch: None, since_start_ms: u64::MAX, ..FINE }, Why::Latch),
            (Conditions { updating: true, ..FINE }, Why::Update),
            (Conditions { folded: true, ..FINE }, Why::Folded),
            (Conditions { battery_pct: Some(LEAST_BATTERY_PCT - 1), ..FINE }, Why::Battery),
            (Conditions { battery_pct: None, ..FINE }, Why::Battery),
            (Conditions { warm: Some(true), ..FINE }, Why::Warm),
            (Conditions { warm: None, ..FINE }, Why::Warm),
        ];
        for (now, why) in bad {
            for step in 1..=5 {
                let step = Step::from_number(step).unwrap();
                let mut trial = ready_for(step);
                assert_eq!(trial.ask(step, &now), Err(why), "{step:?}");
                assert_eq!(trial.going(), None);
                // And in the middle of one.
                trial.ask(step, &FINE).unwrap();
                assert_eq!(trial.go_on(step, &now), Err(why));
                assert_eq!(trial.go_on(step, &FINE), Ok(()));
            }
        }
    }

    /// Everything before `step` made and passed.
    fn ready_for(step: Step) -> Trial {
        let mut trial = Trial::new();
        for before in 1..step as u32 {
            let before = Step::from_number(before).unwrap();
            trial.ask(before, &FINE).unwrap();
            if before == Step::Hold {
                trial.hold();
            }
            trial.finish(before, Outcome::Passed);
        }
        trial
    }

    #[test]
    fn the_steps_go_in_order_and_only_after_a_good_one() {
        let mut trial = Trial::new();
        for step in [Step::Hold, Step::SixWords, Step::All] {
            assert_eq!(trial.ask(step, &FINE), Err(Why::Order));
        }
        trial.ask(Step::Read, &FINE).unwrap();
        for step in [Step::Read, Step::Hold, Step::SixWords, Step::All] {
            assert_eq!(trial.ask(step, &FINE), Err(Why::Busy));
        }
        assert_eq!(trial.let_go(), Err(Why::Busy));
        // The readings were wrong: the next step says so itself.
        trial.finish(Step::Read, Outcome::Failed(Why::Unclocked));
        assert_eq!(trial.ask(Step::Hold, &FINE), Err(Why::Unclocked));
        assert_eq!(trial.ask(Step::SixWords, &FINE), Err(Why::Order));

        let mut trial = ready_for(Step::All);
        trial.finish(Step::SixWords, Outcome::Failed(Why::Word));
        assert_eq!(trial.ask(Step::All, &FINE), Err(Why::Order));
        trial.finish(Step::SixWords, Outcome::Stopped(Why::Folded));
        assert_eq!(trial.ask(Step::All, &FINE), Err(Why::Order));
        // Asked again, a step puts the ones after it back to the beginning.
        let mut trial = ready_for(Step::All);
        trial.ask(Step::SixWords, &FINE).unwrap();
        trial.finish(Step::SixWords, Outcome::Passed);
        trial.ask(Step::All, &FINE).unwrap();
        trial.finish(Step::All, Outcome::Passed);
        trial.ask(Step::SixWords, &FINE).unwrap();
        assert_eq!(trial.outcomes()[3], Outcome::NotMade);
        assert_eq!(Step::from_number(0), None);
        assert_eq!(Step::from_number(9), None);
    }

    #[test]
    fn the_memory_is_touched_only_with_its_clock_held() {
        let mut trial = ready_for(Step::SixWords);
        assert_eq!(trial.let_go(), Ok(true));
        assert_eq!(trial.let_go(), Ok(false));
        assert_eq!(trial.ask(Step::SixWords, &FINE), Err(Why::NotHeld));
        let mut trial = ready_for(Step::All);
        assert_eq!(trial.ask(Step::Read, &FINE), Err(Why::Held));
        assert_eq!(trial.ask(Step::Hold, &FINE), Err(Why::Held));
        assert_eq!(trial.let_go(), Ok(true));
        assert_eq!(trial.ask(Step::All, &FINE), Err(Why::NotHeld));
        // Held again, the six words come first again.
        trial.ask(Step::Hold, &FINE).unwrap();
        trial.hold();
        trial.finish(Step::Hold, Outcome::Passed);
        assert_eq!(trial.ask(Step::All, &FINE), Err(Why::Order));
    }

    #[test]
    fn the_answer_says_how_it_stands_and_fits() {
        use std::string::String;
        let said = |trial: &Trial, found: Found, refused| {
            let mut out = String::new();
            trial.answer(&found, refused, &mut out).unwrap();
            assert!(out.len() <= 192, "{out}");
            out
        };
        assert_eq!(said(&Trial::new(), Found::default(), None), r#"{"ok":1,"run":0,"st":[0,0,0,0],"hold":0}"#);
        assert_eq!(said(&Trial::new(), Found::default(), Some(Why::Early)), r#"{"ok":1,"run":0,"st":[0,0,0,0],"hold":0,"no":"early"}"#);
        let mut trial = ready_for(Step::All);
        trial.ask(Step::All, &FINE).unwrap();
        let found = Found { pct: 37, kib: 65_536, ..Found::default() };
        assert_eq!(said(&trial, found, None), r#"{"ok":1,"run":4,"st":[2,2,2,1],"hold":1,"pct":37,"kib":65536}"#);
        trial.finish(Step::All, Outcome::Passed);
        let found = Found { pct: 100, kib: 65_536, wrote: u32::MAX, read: u32::MAX, ..Found::default() };
        said(&trial, found, Some(Why::Unclocked));
        trial.finish(Step::All, Outcome::Failed(Why::Word));
        let found = Found { pct: 80, kib: 65_536, bad: Some(0x3812_3450), ..Found::default() };
        assert_eq!(
            said(&trial, found, Some(Why::Order)),
            r#"{"ok":1,"run":0,"st":[2,2,2,3],"hold":1,"pct":80,"kib":65536,"why":"word","at":"38123450","no":"order"}"#
        );
        trial.finish(Step::All, Outcome::Stopped(Why::Folded));
        assert!(said(&trial, found, None).contains(r#""st":[2,2,2,4]"#));
        // Step 5 has its own words, and an older Lens still finds the four it knows.
        trial.ask(Step::Retain, &FINE).unwrap();
        trial.finish(Step::Retain, Outcome::Passed);
        let found = Found { changed: Changed { words: Retention::WORDS, bits: 32 * Retention::WORDS }, off_s: 99_999, want_s: 3_600, ..found };
        assert!(said(&trial, found, Some(Why::Unclocked)).contains(r#""r5":2,"off":99999,"want":3600,"chg":262144,"flip":8388608"#));
        trial.ask(Step::Retain, &FINE).unwrap();
        trial.part(Some(false));
        assert!(said(&trial, found, Some(Why::Unclocked)).contains(r#""r5":1,"off":99999,"want":3600,"lies":1"#));
        trial.finish(Step::All, Outcome::Failed(Why::Word));
        trial.finish(Step::Retain, Outcome::Stopped(Why::Unclocked));
        let said = said(&trial, Found { pct: 100, bad: Some(BASE), ..found }, Some(Why::Unclocked));
        assert!(said.contains(r#""st":[2,2,2,3]"#) && said.contains(r#""r5":4,"w5":"unclocked","no":"unclocked""#), "{said}");
    }

    /// A memory of `size` bytes behind 64 MiB of addresses. Words are made as they are written.
    struct Fake {
        size: u32,
        words: BTreeMap<u32, u32>,
        touched: Vec<(u32, bool)>,
        /// These bits of this address read as ones.
        stuck: Option<(u32, u32)>,
        /// Above this nothing is kept.
        dead: u32,
    }

    impl Fake {
        fn new(size: u32) -> Self {
            Self { size, words: BTreeMap::new(), touched: Vec::new(), stuck: None, dead: u32::MAX }
        }
    }

    impl Memory for Fake {
        fn read(&mut self, addr: u32) -> u32 {
            assert!((BASE..BASE + ROOM).contains(&addr) && addr & 3 == 0, "{addr:08X}");
            self.touched.push((addr, false));
            if addr - BASE >= self.dead {
                return 0xFFFF_FFFF;
            }
            let word = self.words.get(&((addr - BASE) % self.size)).copied().unwrap_or(0xDEAD_BEEF);
            self.stuck.filter(|(at, _)| *at == addr).map_or(word, |(_, bits)| word | bits)
        }
        fn write(&mut self, addr: u32, value: u32) {
            assert!((BASE..BASE + ROOM).contains(&addr) && addr & 3 == 0, "{addr:08X}");
            self.touched.push((addr, true));
            self.words.insert((addr - BASE) % self.size, value);
        }
        fn settle(&mut self) {}
    }

    #[test]
    fn six_words_are_tried_and_put_back() {
        let mut memory = Fake::new(ROOM);
        for n in 0..6 {
            memory.words.insert(0x20_0000 + 4 * n, 0x1111_0000 + n);
        }
        let before = memory.words.clone();
        assert_eq!(six_words(&mut memory), Ok([0, 1, 2, 3, 4, 5].map(|n| 0x1111_0000 + n)));
        assert_eq!(memory.words, before);
        assert!(memory.touched.iter().all(|(addr, _)| (FIRST_TOUCH..FIRST_TOUCH + 24).contains(addr)));
        assert_eq!(memory.touched[..6], [0, 4, 8, 12, 16, 20].map(|off| (FIRST_TOUCH + off, false)));

        // A bit that is always one is found by one of the two patterns; the rest is put back.
        let mut memory = Fake::new(ROOM);
        memory.words = before.clone();
        memory.stuck = Some((FIRST_TOUCH + 8, 0x10));
        assert_eq!(six_words(&mut memory).unwrap_err().addr, FIRST_TOUCH + 8);
        memory.words.remove(&0x20_0008);
        assert_eq!(memory.words, before.into_iter().filter(|(at, _)| *at != 0x20_0008).collect());
    }

    #[test]
    fn step_5_needs_the_clock_and_the_six_words_from_the_trial_or_from_the_setting() {
        assert_eq!(Trial::new().ask(Step::Retain, &FINE), Err(Why::NotHeld));
        assert_eq!(ready_for(Step::SixWords).ask(Step::Retain, &FINE), Err(Why::Order));
        assert_eq!(ready_for(Step::All).ask(Step::Retain, &FINE), Ok(()));
        let mut trial = Trial::new();
        trial.ask(Step::Retain, &Conditions { kept: true, ..FINE }).unwrap();
        // On for the pattern, off for the wait, on to read; and then as it was.
        for on in [true, false, true] {
            trial.part(Some(on));
            assert_eq!((trial.holds(), trial.parted()), (on, !on));
        }
        assert_eq!(trial.let_go(), Err(Why::Busy));
        trial.finish(Step::Retain, Outcome::Stopped(Why::Folded));
        assert_eq!((trial.holds(), trial.parted()), (false, false));
        let mut trial = ready_for(Step::All);
        trial.ask(Step::Retain, &FINE).unwrap();
        trial.part(Some(false));
        assert!(!trial.holds());
        trial.finish(Step::Retain, Outcome::Passed);
        assert!(trial.holds() && trial.held());
    }

    #[test]
    fn what_changed_without_the_clock_is_counted() {
        let mut memory = Fake::new(ROOM);
        let test = Retention::new(7);
        for from in (0..Retention::WORDS).step_by(2048) {
            test.write(&mut memory, from, 2048).unwrap();
        }
        let window = Retention::START..Retention::START + 0x10_0000;
        assert!(memory.touched.iter().all(|(addr, _)| window.contains(addr)));
        assert_eq!(memory.words.len(), Retention::WORDS as usize);
        let compared = |test: Retention, memory: &mut Fake, from, words| {
            let mut changed = Changed::default();
            test.compare(memory, from, words, &mut changed);
            changed
        };
        assert_eq!(compared(test, &mut memory, 0, Retention::WORDS), Changed::default());
        // Three words, five bits; and past the end there is nothing.
        for (at, bits) in [(0, 1), (0x8000, 0x8001), (0xF_FFFC, 0x30)] {
            *memory.words.get_mut(&(0x30_0000 + at)).unwrap() ^= bits;
        }
        assert_eq!(compared(test, &mut memory, 0, u32::MAX), Changed { words: 3, bits: 5 });
        assert_eq!(compared(test, &mut memory, Retention::WORDS, 1), Changed::default());
        // What another run left is not taken for this one's.
        assert_eq!(compared(Retention::new(8), &mut memory, 0, Retention::WORDS).words, Retention::WORDS);
        memory.stuck = Some((Retention::START + 4, u32::MAX));
        assert_eq!(test.write(&mut memory, 0, 2).unwrap_err().addr, Retention::START + 4);
    }

    #[test]
    fn the_wait_counts_only_time_with_the_clock_off() {
        assert_eq!([4, 5, 6, 7, 8, 9].map(off_time_ms), [None, Some(30_000), Some(600_000), Some(3_600_000), Some(0), None]);
        let mut wait = OffWait::new(30_000);
        assert!(!wait.look(1_000, 0, false, 1));
        assert!(!wait.look(30_999, 0, false, 1));
        // The display draws, or one bit still reads as on: none of that time counts.
        assert!(!wait.look(40_000, 0x22, true, 2));
        assert!(!wait.look(41_000, 0, false, 2));
        assert!(!wait.look(60_000, 0x20, false, 2));
        assert_eq!(wait.off_ms, 29_999);
        // Nor when it came and went between two looks.
        assert!(!wait.look(61_000, 0, false, 2));
        assert!(!wait.look(65_000, 0, false, 3));
        assert_eq!(wait.off_ms, 29_999);
        assert!(wait.look(65_001, 0, false, 3));
        // Until asked: however long.
        let mut wait = OffWait::new(0);
        assert!(!wait.look(0, 0, false, 1) && !wait.look(40_000_000, 0, false, 1));
        wait.check_now();
        assert!(wait.look(40_000_001, 0x22, true, 2));
        assert_eq!(wait.off_ms, 40_000_000);
    }

    #[test]
    fn the_clock_goes_only_from_a_controller_at_rest() {
        let quiet = |word| Values { control: Some([None, None, None, None, word]), ..values(&[]) }.quiet();
        assert!(quiet(Some(0x0301_0402)));
        // Busy, words not yet written, not in self-refresh, not readable.
        for word in [0x0301_0403, 0x0301_0C02, 0x0304_0402, 0x0300_0402, 0x0302_0402] {
            assert!(!quiet(Some(word)), "{word:08X}");
        }
        assert!(!quiet(None));
        // A controller without a clock has nothing under way, and is not asked.
        assert!(Values { control: None, ..values(&[]) }.quiet());
    }

    #[test]
    fn a_smaller_part_is_given_its_true_size() {
        for shift in 16..=26 {
            let size = 1 << shift;
            assert_eq!(FullTest::begin(&mut Fake::new(size)).unwrap().size(), size);
        }
        // Not coming round, only not there.
        let mut memory = Fake::new(ROOM);
        memory.dead = ROOM / 2;
        assert_eq!(FullTest::begin(&mut memory).unwrap_err().addr, BASE + ROOM / 2);
        memory.dead = 0;
        assert_eq!(FullTest::begin(&mut memory).unwrap_err().addr, BASE);
    }

    /// The passes over a plain array: quick enough for all 64 MiB.
    struct Plain(Vec<u32>, fn(u32) -> u32);

    impl Memory for Plain {
        fn read(&mut self, addr: u32) -> u32 {
            self.0[(self.1)(addr - BASE) as usize / 4]
        }
        fn write(&mut self, addr: u32, value: u32) {
            self.0[(self.1)(addr - BASE) as usize / 4] = value;
        }
        fn settle(&mut self) {}
    }

    fn run(memory: &mut Plain) -> Result<FullTest, Wrong> {
        let mut test = FullTest::begin(memory).map_err(Wrong::Word)?;
        let mut last = 0;
        while test.step(memory, 0x4_0000)? {
            assert!(test.done_pct() >= last && test.done_pct() <= 100);
            last = test.done_pct();
        }
        Ok(test)
    }

    #[test]
    fn all_of_it_is_written_and_read() {
        for size in [ROOM, ROOM / 2, ROOM / 4] {
            let map: fn(u32) -> u32 = match size {
                ROOM => |off| off,
                0x0200_0000 => |off| off % 0x0200_0000,
                _ => |off| off % 0x0100_0000,
            };
            let mut memory = Plain(vec![0; size as usize / 4], map);
            let test = run(&mut memory).unwrap();
            assert_eq!((test.size(), test.pass()), (size, 4));
            for (n, word) in memory.0.iter().enumerate() {
                assert_eq!(*word, !(BASE + 4 * n as u32));
            }
        }
    }

    #[test]
    fn two_addresses_that_share_a_word_are_found_wherever_they_are() {
        // An address line that does nothing, not one of the powers of two the size looks at
        // from the start: 3 MiB reads as 2 MiB would with bit 20 lost above 2 MiB.
        let mut memory = Plain(vec![0; ROOM as usize / 4], |off| if off & 0x20_0000 != 0 { off & !0x10_0000 } else { off });
        let Err(Wrong::Shared { bad, apart }) = run(&mut memory) else { panic!("not found") };
        assert_eq!((bad.addr, apart), (BASE + 0x20_0000, 0x10_0000));
        // A word that is merely wrong.
        struct Bent(Plain);
        impl Memory for Bent {
            fn read(&mut self, addr: u32) -> u32 {
                self.0.read(addr) & if addr == BASE + 0x123_4560 { !0x4000_0001 } else { u32::MAX }
            }
            fn write(&mut self, addr: u32, value: u32) {
                self.0.write(addr, value);
            }
            fn settle(&mut self) {}
        }
        let mut memory = Bent(Plain(vec![0; ROOM as usize / 4], |off| off));
        let mut test = FullTest::begin(&mut memory).unwrap();
        let wrong = loop {
            match test.step(&mut memory, 0x4_0000) {
                Ok(more) => assert!(more, "not found"),
                Err(wrong) => break wrong,
            }
        };
        assert!(matches!(wrong, Wrong::Word(Bad { addr, .. }) if addr == BASE + 0x123_4560), "{wrong:?}");
        assert_eq!(test.pass(), 3, "found when turned over");
    }
}
