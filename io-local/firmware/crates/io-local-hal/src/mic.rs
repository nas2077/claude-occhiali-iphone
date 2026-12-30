//! One microphone for two seconds: the register steps stock makes, and what is kept of the sound.
//!
//! Nothing here touches hardware. The steps are data (`ops`) run by `run` against a `Bus`, which
//! on the glasses is the real registers and in the tests is a table of words; the power, clock
//! and reset steps around them are `gate_open` and `gate_close`. What is kept of the sound is a
//! handful of numbers (`Level`), never the samples. Where each step comes from in stock 1.0.8.22
//! is written beside it as a file offset (`fo`) into `stock_nuttx_ap.bin`.
//!
//! What stock does that is left out, and why:
//! - its core-voltage refresh when the resample clock is switched (PMU 0x0D/0x46/0x72/0x74/0x115,
//!   fo 0x16b54 -> 0x15d74): it re-applies the voltage for the clock in use, which is unchanged;
//! - the DMA request bit and threshold (fo 0x300950): the samples are read by hand;
//! - parking the other microphones' clock pads, and the second analog chip's power and clock
//!   (ISPI slave 3, fo 0x2fbf20): they serve the analog inputs, and these microphones are digital;
//! - one codec write stock makes after the block's power is already off (fo 0x2ffd48).
//!
//! What stock does somewhere else, and is needed here: the microphones have their own regulator,
//! switched by a pin that stock's board start-up drives high once and leaves (`MIC_LDO_PIN`).

#[path = "mic_ops.rs"]
pub mod ops;

/// The codec's digital block.
pub const CODEC: u32 = 0x5030_0000;
/// Where captured samples of the second ADC block are read from, one word each.
pub const FIFO: u32 = CODEC + 0x71C;
/// Words beside the FIFO that are only looked at, to learn which one counts what is waiting.
pub const FIFO_STATUS: [u32; 4] = [CODEC + 0x70C, CODEC + 0x710, CODEC + 0x714, CODEC + 0x718];

const PSC_CODEC: u32 = 0x4008_506C;
const PSC_SYNC: u32 = 0x4008_5000;
const CMU: u32 = 0x4000_0000;
const AON: u32 = 0x4008_0000;
const AON_58: u32 = AON + 0x58;

/// The pad that carries the microphone clock out, and the one that brings its data in
/// (stock's pad table at fo 0x1cdc8, used by fo 0xd3cc), and the function that selects them.
pub const PDM_CLOCK_PAD: u8 = 0x42;
pub const PDM_DATA_PAD: u8 = 0x43;
pub const PDM_PAD_FUNCTION: u8 = 1;

/// Which microphone the codec's one channel listens to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The left microphone, as always.
    Left,
    /// The bone-conduction pickup in the frame, which hears the wearer's own voice (stock calls
    /// it the VPU). Only ever opened for its ten-second test (`mic_vpu`).
    Vpu,
    /// Both at once, for the test that sets one beside the other (`mic_vpu2`): the left
    /// microphone on ADC channel 0, exactly as when it is alone, and the bone-conduction
    /// pickup on ADC channel 1. The FIFO then gives a word of each in turn.
    Both,
}

/// The bits of codec word 0xC8 that say which digital microphone ADC channel 0 takes.
pub const SOURCE_BITS: u32 = 0x7;

impl Source {
    /// The digital microphone ADC channel 0 takes. Stock run in emulation with its channel map
    /// 0x1000 (the left microphone) writes 0 here, and with 0x20000 (the VPU alone) writes 5;
    /// nothing else in the codec differs between the two.
    pub const fn input(self) -> u32 {
        match self {
            Self::Left | Self::Both => 0,
            Self::Vpu => 5,
        }
    }

    /// The pad that carries this microphone's clock out. Its data comes in on the next pad.
    /// Both get function 1 and no pulls, in stock as here.
    pub const fn clock_pad(self) -> u8 {
        match self {
            Self::Left | Self::Both => PDM_CLOCK_PAD,
            Self::Vpu => VPU_CLOCK_PAD,
        }
    }
}

/// The bone-conduction pickup's clock pad; its data pad is the next.
pub const VPU_CLOCK_PAD: u8 = 0x46;
/// The clock pad of a microphone these glasses do not listen to. With two microphones open
/// stock makes it a plain input with its pull-up on (function 0; bit 4 of the pull-up word
/// 0x4008_6080), so that it carries no clock. The left microphone's own pads (0x42, 0x43) stay
/// its clock and data: stock's run with both open leaves them at function 1.
pub const PARKED_PAD: u8 = 0x44;

/// The steps for the left microphone and the bone-conduction pickup together, as stock makes
/// them for its channel map 0x21000 (run in emulation, as `ops` was made; every step here was
/// set against that run's writes). They are `ops`' lists with a second channel added: ADC
/// channel 1 takes digital microphone 5, and is set up, reset, enabled and let into the FIFO
/// beside channel 0. Nothing of channel 0 differs.
pub mod two {
    use super::Op::{self, *};
    use super::ops::FILTER;

    /// `ops::SETUP` with the second channel.
    pub static SETUP: &[Op] = &[
        M(0x0C8, 0x00000007, 0x00000000), // channel 0 takes digital mic 0 (0C8 <= 00000000)
        M(0x0C4, 0x00000000, 0x00000800), // (02180800)
        M(0x0C8, 0x00000038, 0x00000028), // + channel 1 takes digital mic 5 (0C8 <= 00000028)
        M(0x0C4, 0x00000000, 0x00001000), // + (02181800)
        M(0x744, 0x00000006, 0x00000001),
        M(0x7C0, 0x00100000, 0x00000000),
        Us(2),
        W(0x7D0, 0x3E800000),
        Us(2),
        M(0x7C0, 0x00000000, 0x00100000),
        M(0x7C0, 0x000E0000, 0x00020000), // + two channels (00120000; alone it is 00100000)
        W(0x7C4, 0x00000010),             // + channel 1 to slot 1 (alone it is 0)
        M(0x7C0, 0x00000000, 0x00200000), // (00320000)
        M(0x084, 0x00000010, 0x00000020),
        M(0x088, 0x00000010, 0x00000020), // + the same for channel 1 (088 <= 00000220)
        M(0x084, 0x00000180, 0x00000040),
        M(0x088, 0x00000180, 0x00000040), // + (088 <= 00000260)
        M(0x780, 0x60000000, 0x10000000),
        M(0x060, 0x00000000, 0x00800000),
        M(0x064, 0x00000000, 0x00800000),
        M(0x070, 0xCC000000, 0x20000000),
        M(0x7B0, 0x00000001, 0x00000000),
        Block(0x4400, &FILTER),
        M(0x7B0, 0x0000004E, 0x000001B0),
        M(0x7B0, 0x08000000, 0x06000000),
    ];

    /// `ops::START_B` (the start without DMA: the timer reads) with the second channel.
    pub static START_B: &[Op] = &[
        SkipIfAny(0x780, 0x00000001, 6),
        SkipIfAny(0x080, 0x00000002, 4),
        SkipIfAny(0x7A4, 0x00000001, 3),
        M(0x0AC, 0x00000000, 0x00000010),
        Us(2),
        M(0x0AC, 0x00000010, 0x00000000),
        M(0x780, 0x00000000, 0x00000001),
        M(0x700, 0x00000000, 0x00000002),
        M(0x0AC, 0x00000000, 0x00000020), // + channel 1's reset pulse
        Us(2),
        M(0x0AC, 0x00000020, 0x00000000), // +
        M(0x780, 0x00000000, 0x00000002), // + channel 1 on (10000003)
        M(0x700, 0x00000000, 0x00000004), // + channel 1 into the FIFO (00000006)
        M(0x7B0, 0x00000000, 0x00060001), // + bit 18 with the two stock sets alone (060601B1)
        M(0x704, 0x00000000, 0x000000FF),
        Us(2),
        M(0x704, 0x000000FF, 0x00000000),
        M(0x700, 0x00000000, 0x00000001),
        M(0x080, 0x00000000, 0x00000001),
    ];

    /// `ops::STOP_A` with the second channel switched off as well.
    pub static STOP_A: &[Op] = &[
        M(0x700, 0x000001FF, 0x00000000),
        M(0x700, 0x00100000, 0x00000000),
        M(0x780, 0x00000001, 0x00000000), // (10000002)
        M(0x780, 0x00000002, 0x00000000), // + channel 1 off (10000000)
        M(0x7B0, 0x01FE0001, 0x00000000),
        M(0x070, 0xAC000000, 0x40000000),
        M(0x064, 0x00800000, 0x00000000),
        M(0x060, 0x00800000, 0x00000000),
        M(0x0C4, 0x00000001, 0x00000000),
    ];

    /// The field of an ADC channel's word (0x084 for channel 0, 0x088 for channel 1) that is
    /// its digital gain: bits 10 to 29, a number with twelve bits after the point (0x1000 is
    /// times one).
    pub const GAIN_FIELD: u32 = 0x3FFF_FC00;
    /// 12 dB in that field, as stock works it out. Stock's table of microphones (file offset
    /// 0x1ea049) gives both of these volume 7; its table of volumes (0x260a69) makes 7 12 dB;
    /// its own dB-to-ratio routine (0x2feba8, run in emulation with 12.0) gives 3.9810719;
    /// times 4096 with the fraction dropped is 16,306 = 0x3FB2; and 0x3FB2 << 10 is this.
    pub const GAIN_12_DB: u32 = 0x00FE_C800;
    /// The bits of word 0x0B4 that make channels 0 and 1 take a new gain: stock clears a
    /// channel's bit, waits 2 us and sets it (its writer at file offset 0x2fea24).
    pub const GAIN_LATCH: [u32; 2] = [0x0040_0000, 0x0080_0000];
    /// The three words the gain touches, as offsets in the codec: the two channels' words
    /// and the word with the latch bits.
    pub const GAIN_WORDS: [u32; 3] = [0x084, 0x088, 0x0B4];

    /// Stock's steps for giving each channel a gain, one channel at a time as stock does
    /// (`hal_codec_set_chan_vol`, file offset 0x2fed80, once for each microphone).
    fn gain_steps(fields: [u32; 2]) -> [Op; 8] {
        let channel = |at: usize| {
            [M(GAIN_WORDS[at] as u16, GAIN_FIELD, fields[at] & GAIN_FIELD), M(0x0B4, GAIN_LATCH[at], 0), Us(2), M(0x0B4, 0, GAIN_LATCH[at])]
        };
        let (left, other) = (channel(0), channel(1));
        [left[0], left[1], left[2], left[3], other[0], other[1], other[2], other[3]]
    }

    /// The three words as they stand, or `None` if one does not answer.
    pub fn gain_read(bus: &mut impl super::Bus) -> Option<[u32; 3]> {
        Some([
            bus.read(super::CODEC + GAIN_WORDS[0])?,
            bus.read(super::CODEC + GAIN_WORDS[1])?,
            bus.read(super::CODEC + GAIN_WORDS[2])?,
        ])
    }

    /// Give both channels stock's 12 dB. Returns the three words as they were and as they
    /// are now; `None`, with nothing written, if one of them does not answer.
    pub fn gain_on(bus: &mut impl super::Bus) -> Option<([u32; 3], [u32; 3])> {
        let before = gain_read(bus)?;
        super::run(bus, &gain_steps([GAIN_12_DB; 2])).ok()?;
        Some((before, gain_read(bus)?))
    }

    /// Put the gains back to what `before` says they were, by the same steps, and then the
    /// latch bits themselves. Returns the three words as they are after it.
    pub fn gain_back(bus: &mut impl super::Bus, before: &[u32; 3]) -> Option<[u32; 3]> {
        let both = GAIN_LATCH[0] | GAIN_LATCH[1];
        super::run(bus, &gain_steps([before[0], before[1]])).ok()?;
        super::run(bus, &[M(0x0B4, both, before[2] & both)]).ok()?;
        gain_read(bus)
    }

    /// Not stock's: the fields the second channel set, put back to what they are for the
    /// left microphone alone, once the stream is stopped. The codec loses its words with its
    /// power at the close in any case; this is so that nothing rests on that.
    pub static BACK: &[Op] = &[
        M(0x0C8, 0x00000038, 0x00000000),
        M(0x0C4, 0x00001000, 0x00000000),
        M(0x7C0, 0x00020000, 0x00000000),
        W(0x7C4, 0x00000000),
        M(0x088, 0x00000060, 0x00000000),
    ];
}

/// Stock's capture setup (`ops::SETUP`) for a microphone: the same steps in the same order,
/// with the one field that names the microphone set for it. For the left microphone that is
/// the list as it stands.
pub fn setup_for(bus: &mut impl Bus, source: Source) -> Result<u32, Stopped> {
    if source == Source::Both {
        return run(bus, two::SETUP);
    }
    run_mapped(bus, ops::SETUP, |step| match step {
        Op::M(0x0C8, SOURCE_BITS, _) => Op::M(0x0C8, SOURCE_BITS, source.input()),
        other => other,
    })
}

/// The pin that switches the microphones' regulator on. Stock's board start-up (fo 0x7ca4b0)
/// calls `mic_ldo_enable_driver_open` (fo 0x8281b4), which makes this pin a GPIO with its
/// pull-up on, an output, and high (pin word 0x0001484D: fo 0x327248 -> 0x2c8696, then
/// fo 0x3272a6 -> hal_gpio_pin_set). Nothing in stock switches it off again.
pub const MIC_LDO_PIN: u8 = 0x4D;

/// The display driver uses the same pin as the right panel's reset and drives it low when the
/// display sleeps, which takes the microphones' supply away. While the microphone is open the
/// pin is held high instead, and what the display last asked of it is remembered so it can be
/// given back when the microphone closes.
static SUPPLY_HELD: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static PANEL_ASLEEP: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The microphone is opening (`true`) or has closed (`false`).
pub fn supply_hold(on: bool) {
    use core::sync::atomic::Ordering::Relaxed;
    if SUPPLY_HELD.swap(on, Relaxed) == on {
        return;
    }
    if on {
        supply_drive();
    } else {
        // Back to what the display leaves the pin as: no pull, and low if the display sleeps.
        crate::silicon::configure_pad(MIC_LDO_PIN, 0, crate::silicon::PinPull::None);
        if PANEL_ASLEEP.load(Relaxed) {
            crate::gpio::set_output(MIC_LDO_PIN, false);
        }
    }
}

/// What stock's `mic_ldo_enable_driver_open` does with the pin: a GPIO (pad function 0) with
/// its pull-up on, an output, high.
fn supply_drive() {
    crate::silicon::configure_pad(MIC_LDO_PIN, 0, crate::silicon::PinPull::Up);
    crate::gpio::set_output(MIC_LDO_PIN, true);
}

/// The display has just done something with the pin (its start pulses the pin low and takes
/// the pull-up off; its power-down switches the panels' supplies off): if the microphone is
/// open, make the pin what stock makes it again.
pub fn supply_reassert() {
    if SUPPLY_HELD.load(core::sync::atomic::Ordering::Relaxed) {
        supply_drive();
    }
}

/// How the pin came to read high when the microphone opened.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Helped {
    /// It read high two milliseconds after it was driven: nothing more was done.
    NotNeeded = 0,
    /// It read high once the left panel's reset was high too.
    LeftReset = 1,
    /// It read high once the panels' 1.8 V supply was on, and stayed high with it off again.
    Supply18 = 2,
    /// It needed the 1.2 V supply as well, and stayed high with both off again.
    Supplies = 3,
    /// It read high with a supply on and fell again when the supply went off.
    NotHeld = 4,
    /// Nothing tried made it read high.
    Nothing = 5,
    /// The display was on, so its pins were left alone, and the pin read low all the same.
    DisplayOn = 6,
}

impl Helped {
    pub const fn from_u8(n: u8) -> Self {
        match n {
            1 => Self::LeftReset,
            2 => Self::Supply18,
            3 => Self::Supplies,
            4 => Self::NotHeld,
            5 => Self::Nothing,
            6 => Self::DisplayOn,
            _ => Self::NotNeeded,
        }
    }

    /// Whether the pin read high at the end.
    pub const fn high(self) -> bool {
        matches!(self, Self::NotNeeded | Self::LeftReset | Self::Supply18 | Self::Supplies)
    }

    pub const fn words(self) -> &'static str {
        match self {
            Self::NotNeeded => "high without help",
            Self::LeftReset => "high once the left panel's reset was raised",
            Self::Supply18 => "high after the panels' 1.8 V supply was on for 2 ms",
            Self::Supplies => "high after the panels' 1.8 V and 1.2 V supplies were on for 2 ms",
            Self::NotHeld => "LOW: high only while a panel supply was on",
            Self::Nothing => "LOW: nothing tried raised it",
            Self::DisplayOn => "LOW with the display on",
        }
    }
}

fn supply_level() -> bool {
    crate::gpio::read_bank_words(MIC_LDO_PIN)[2] & (1 << (MIC_LDO_PIN % 32)) != 0
}

/// The pin has been driven high ([`supply_hold`]) and may still read low: seen on the glasses
/// whenever it is raised from low while the panels have no supply (it is the right panel's
/// reset too), though it stays high through the display's power-down. So what the display's
/// start does first is done here, a step at a time, only as far as the pin needs, and then
/// undone in the order of the display's power-down, which is known to leave the pin high:
///
/// 1. the left panel's reset high (the display's start raises both resets together);
/// 2. the pixel supply's pin low (the start's first step: the panels cannot light), then the
///    panels' 1.8 V supply on for 2 ms;
/// 3. the 1.2 V supply on as well for 2 ms;
///
/// then 1.8 V off, 1.2 V off, the left reset low. Every write is one the display driver makes
/// to the same pin with the same value. Nothing is done while the display is on. Blocks for
/// 4 to 12 ms.
pub fn supply_help() -> Helped {
    use crate::{gpio, silicon, time};
    use io_local_pac::pins;
    time::delay_ms(2);
    if supply_level() {
        return Helped::NotNeeded;
    }
    if PANEL_AWAKE.load(core::sync::atomic::Ordering::Relaxed) {
        return Helped::DisplayOn;
    }
    let pin_low = |pin: u8| {
        silicon::configure_pad(pin, 0, silicon::PinPull::None);
        gpio::set_output(pin, false);
    };
    silicon::configure_pad(pins::PANEL_RST_LEFT, 0, silicon::PinPull::None);
    gpio::set_output(pins::PANEL_RST_LEFT, true);
    time::delay_ms(2);
    let mut how = Helped::LeftReset;
    if !supply_level() {
        pin_low(pins::PANEL_PIXEL_EN);
        pin_low(pins::PANEL_1V2_EN);
        silicon::configure_pad(pins::PANEL_1V8_EN, 0, silicon::PinPull::None);
        gpio::set_output(pins::PANEL_1V8_EN, true);
        time::delay_ms(2);
        how = Helped::Supply18;
        if !supply_level() {
            gpio::set_output(pins::PANEL_1V2_EN, true);
            time::delay_ms(2);
            how = if supply_level() { Helped::Supplies } else { Helped::Nothing };
        }
        gpio::set_output(pins::PANEL_1V8_EN, false);
        time::delay_ms(1);
        gpio::set_output(pins::PANEL_1V2_EN, false);
        time::delay_ms(1);
    }
    gpio::set_output(pins::PANEL_RST_LEFT, false);
    supply_drive();
    time::delay_ms(2);
    if how != Helped::Nothing && !supply_level() {
        how = Helped::NotHeld;
    }
    how
}

static PANEL_AWAKE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The display is powering down and would drive the pin low. Returns whether it may.
pub fn panel_sleeps() -> bool {
    use core::sync::atomic::Ordering::Relaxed;
    PANEL_AWAKE.store(false, Relaxed);
    PANEL_ASLEEP.store(true, Relaxed);
    !SUPPLY_HELD.load(Relaxed)
}

/// The display is powering up and drives the pin itself again.
pub fn panel_wakes() {
    PANEL_AWAKE.store(true, core::sync::atomic::Ordering::Relaxed);
    PANEL_ASLEEP.store(false, core::sync::atomic::Ordering::Relaxed);
}
/// How long the regulator and the microphone are given before samples are believed. A PDM
/// microphone needs some tens of milliseconds from power and clock to valid output.
pub const MIC_LDO_SETTLE_MS: u32 = 100;

/// One step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Write a codec word: offset, value.
    W(u16, u32),
    /// Read a codec word, clear these bits, set those, write it back: offset, clear, set.
    M(u16, u32, u32),
    /// Wait this many microseconds.
    Us(u16),
    /// Skip the next `n` steps if any of these bits of a codec word read as set: offset, bits, n.
    SkipIfAny(u16, u32, u8),
    /// Write a run of words starting at this offset.
    Block(u16, &'static [u32]),
}

/// The registers, as the steps see them.
pub trait Bus {
    /// A word, or `None` if it is not there.
    fn read(&mut self, addr: u32) -> Option<u32>;
    fn write(&mut self, addr: u32, value: u32);
    fn wait_us(&mut self, us: u32);
    /// `(old & !clear) | set`, written back; `None`, and nothing written, if the read failed.
    fn modify(&mut self, addr: u32, clear: u32, set: u32) -> Option<(u32, u32)> {
        let old = self.read(addr)?;
        let new = (old & !clear) | set;
        self.write(addr, new);
        Some((old, new))
    }
}

/// A step that could not be made: which one, and the word that did not answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stopped {
    pub step: u16,
    pub addr: u32,
}

/// Make the steps in order. A word is read before it is written, always: one that does not
/// answer stops the run there, with nothing written to it. Returns how many words were written.
pub fn run(bus: &mut impl Bus, steps: &[Op]) -> Result<u32, Stopped> {
    run_mapped(bus, steps, |step| step)
}

/// As `run`, with each step passed through `map` first.
fn run_mapped(bus: &mut impl Bus, steps: &[Op], map: impl Fn(Op) -> Op) -> Result<u32, Stopped> {
    let mut written = 0u32;
    let mut at = 0usize;
    while at < steps.len() {
        let stopped = |addr: u32| Stopped { step: at as u16, addr };
        match map(steps[at]) {
            Op::W(offset, value) => {
                let addr = CODEC + offset as u32;
                bus.read(addr).ok_or(stopped(addr))?;
                bus.write(addr, value);
                written += 1;
            }
            Op::M(offset, clear, set) => {
                let addr = CODEC + offset as u32;
                bus.modify(addr, clear, set).ok_or(stopped(addr))?;
                written += 1;
            }
            Op::Us(us) => bus.wait_us(us as u32),
            Op::SkipIfAny(offset, bits, n) => {
                let addr = CODEC + offset as u32;
                if bus.read(addr).ok_or(stopped(addr))? & bits != 0 {
                    at += n as usize;
                }
            }
            Op::Block(offset, words) => {
                let first = CODEC + offset as u32;
                let last = first + 4 * (words.len() as u32).saturating_sub(1);
                bus.read(first).ok_or(stopped(first))?;
                bus.read(last).ok_or(stopped(last))?;
                for (i, word) in words.iter().enumerate() {
                    bus.write(first + 4 * i as u32, *word);
                }
                written += words.len() as u32;
            }
        }
        at += 1;
    }
    Ok(written)
}

/// Power, clock and reset for the codec, as stock's codec open makes them (fo 0x2ffa56..0x2ffa5e):
/// the power domain (fo 0x4ef0), the clock (fo 0xa6e8), the reset (fo 0xa78c).
pub fn gate_open(bus: &mut impl Bus) -> Result<(), Stopped> {
    let power = bus.read(PSC_CODEC).ok_or(Stopped { step: 0, addr: PSC_CODEC })?;
    // fo 0x4ef0: each keyed write only if the one first read has that bit; a millisecond after
    // the first two (16 ticks of the slow timer).
    for (bit, key, settle) in [
        (0x008u32, 0xCAFE_03F7u32, true),
        (0x100, 0xCAFE_02F7, true),
        (0x004, 0xCAFE_02F3, false),
        (0x002, 0xCAFE_02F1, false),
        (0x001, 0xCAFE_02F0, false),
    ] {
        if power & bit != 0 {
            bus.write(PSC_CODEC, key);
            if settle {
                let _ = bus.read(PSC_SYNC);
                bus.wait_us(2_000);
            }
        }
    }
    let _ = bus.read(PSC_SYNC);

    // fo 0xa6e8. One word shared with other clocks, changed a bit at a time.
    let aon58 = |bus: &mut dyn FnMut(u32, u32) -> Option<(u32, u32)>, clear: u32, set: u32| {
        bus(clear, set).map(|_| ()).ok_or(Stopped { step: 1, addr: AON_58 })
    };
    let mut change = |clear: u32, set: u32| bus.modify(AON_58, clear, set);
    aon58(&mut change, 0x0020_0000, 0)?;
    bus.write(CMU + 0x178, 0x400); // codec module clock on (write one to set)
    bus.write(CMU + 0x18C, 0x400); // codec module reset released (write one to clear)
    let mut change = |clear: u32, set: u32| bus.modify(AON_58, clear, set);
    aon58(&mut change, 0, 0x0020_0000)?;
    aon58(&mut change, 0, 0x0003_F000)?;
    aon58(&mut change, 0x0000_2000, 0)?;
    bus.write(AON + 0xA0, 0xE); // codec clocks from the crystal
    bus.write(CMU + 0x178, 0x400);
    let _ = bus.read(CMU);
    // fo 0xa78c
    bus.write(AON + 0xCC, 0x2); // codec reset released
    bus.write(CMU + 0x18C, 0x400);
    let _ = bus.read(CMU);
    Ok(())
}

/// The other way, as stock's codec close makes it (fo 0x2ffd30..0x2ffd38): reset (fo 0xa774),
/// clock off (fo 0xa750), power domain off (fo 0x4f64). Stock leaves `AON+0x58` as the open
/// left it, and so does this.
pub fn gate_close(bus: &mut impl Bus) -> Result<(), Stopped> {
    bus.write(CMU + 0x188, 0x400); // codec module reset (write one to set)
    bus.write(AON + 0xC8, 0x2); // codec reset
    bus.write(CMU + 0x17C, 0x400); // codec module clock off
    bus.write(AON + 0xA4, 0xE); // codec clocks off
    let power = bus.read(PSC_CODEC).ok_or(Stopped { step: 0, addr: PSC_CODEC })?;
    for key in [0xCAFE_02F1u32, 0xCAFE_02F3, 0xCAFE_02F7, 0xCAFE_03F7, 0xCAFE_03FF] {
        bus.write(PSC_CODEC, power | key);
    }
    Ok(())
}

/// Whether the codec answers after the gate was opened: its reset reads released (bit 1 of
/// `AON+0xCC`), no word faulted, and the words are not all the same (a block without power
/// answers every read with one constant).
pub fn alive(aon_cc: Option<u32>, codec: &[Option<u32>]) -> bool {
    let released = matches!(aon_cc, Some(v) if v & 0x2 != 0);
    let all_there = codec.iter().all(|w| w.is_some());
    let all_same = codec.windows(2).all(|pair| pair[0] == pair[1]);
    released && all_there && !all_same
}

// ----------------------------------------------------------------------------------------------
// The PMU and the analog chip, over the internal SPI
// ----------------------------------------------------------------------------------------------

/// One register change on an internal-SPI slave: `(old & !clear) | set`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpiStep {
    pub slave: u8,
    pub reg: u16,
    pub clear: u16,
    pub set: u16,
}

impl SpiStep {
    /// The value to write, given the one read.
    pub const fn apply(&self, old: u16) -> u16 {
        (old & !self.clear) | self.set
    }

    /// The bits this step may change.
    pub const fn touched(&self) -> u16 {
        self.clear | self.set
    }
}

/// The microphone supply, as stock switches it on for this PMU (type 6) and the first supply
/// (fo 0x16880, reached from fo 0x2fc27c): the enable bit of that supply, then its bit in the
/// supplies-in-use register. Stock waits a millisecond afterwards. Off is the same two bits cleared.
pub const VMIC_ON: [SpiStep; 2] = [
    SpiStep { slave: 0, reg: 0x3B, clear: 0, set: 0x2000 },
    SpiStep { slave: 0, reg: 0x39, clear: 0, set: 0x0800 },
];

/// The codec's clock from the crystal, in the analog chip that Bluetooth shares (fo 0x2fc310).
/// Bit 8 already reads set under io-local; bit 6 is the one this adds. Only made if a first try
/// without it shows nothing moving.
pub const CRYSTAL_CLOCK_ON: SpiStep = SpiStep { slave: 1, reg: 0x06, clear: 0, set: 0x0140 };

/// The PMU kind as stock works it out (fo 0x12c0), from its two identification registers.
/// The steps above were read out for kind 6 only; anything else is `None`.
pub const fn pmu_kind(id0: u16, id1: u16) -> Option<u8> {
    if (id0 >> 4) != 0x18F {
        return None;
    }
    match id1 {
        0x0650 => Some(6),
        0x1050 => Some(7),
        _ => None,
    }
}

// ----------------------------------------------------------------------------------------------
// What was changed, kept where a reset does not wipe it
// ----------------------------------------------------------------------------------------------

/// What a capture has changed so far, so that a start that finds it can put it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Journal {
    /// The codec's power, clock or reset were touched.
    pub gate: bool,
    /// The pads were changed; their functions and pulls before, as `pads_pack` packs them.
    pub pads: Option<u16>,
    /// Register changes on the internal SPI, with the value read before each.
    pub spi: [Option<(SpiStep, u16)>; 3],
    /// How many times a later start has set about putting these back.
    pub tries: u8,
    /// The microphone regulator's pin was changed; how it was before, as `PinBefore::pack` packs it.
    pub supply_pin: Option<u8>,
    /// A second pickup's pads were changed: the clock pad (0x44 or 0x46; the data pad is the
    /// next) and how both were before, as `pads_pack` packs them. The bone-conduction
    /// microphone's test sets this for its ten seconds (pads 0x46 and 0x47); so did the
    /// two-microphone test of an older build, whose note is still read and put back.
    pub pads2: Option<(u8, u16)>,
    /// The pad parked while two microphones are open (`PARKED_PAD`) was changed: its function
    /// and pulls before, as `park_pack` packs them.
    pub park: Option<u8>,
}

/// A pad's function and pulls in six bits: the function, then pull-up, then pull-down.
pub const fn park_pack(function: u8, pulls: (bool, bool)) -> u8 {
    (function & 0xF) | ((pulls.0 as u8) << 4) | ((pulls.1 as u8) << 5)
}

pub const fn park_unpack(packed: u8) -> (u8, (bool, bool)) {
    (packed & 0xF, (packed & 0x10 != 0, packed & 0x20 != 0))
}

/// How a pin was before it was made an output: its pad function, its pulls, whether it was an
/// output already and what it was driving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinBefore {
    pub function: u8,
    pub pull_up: bool,
    pub pull_down: bool,
    pub output: bool,
    pub high: bool,
}

impl PinBefore {
    pub const fn pack(&self) -> u8 {
        (self.function & 0xF)
            | ((self.pull_up as u8) << 4)
            | ((self.pull_down as u8) << 5)
            | ((self.output as u8) << 6)
            | ((self.high as u8) << 7)
    }

    pub const fn unpack(packed: u8) -> Self {
        Self {
            function: packed & 0xF,
            pull_up: packed & 0x10 != 0,
            pull_down: packed & 0x20 != 0,
            output: packed & 0x40 != 0,
            high: packed & 0x80 != 0,
        }
    }
}

/// How many starts may try to put back what a capture cut short had changed.
pub const PUT_BACK_TRIES: u8 = 2;

pub const JOURNAL_WORDS: usize = 9;
const JOURNAL_MAGIC: u32 = 0x4D4A_0002; // "MJ", layout 2

impl Journal {
    /// Add a register change; `false` if there is no room (then it must not be made).
    pub fn note_spi(&mut self, step: SpiStep, old: u16) -> bool {
        for slot in self.spi.iter_mut() {
            if slot.is_none() {
                *slot = Some((step, old));
                return true;
            }
        }
        false
    }

    /// Nothing is noted as changed.
    pub fn is_empty(&self) -> bool {
        !self.gate
            && self.pads.is_none()
            && self.pads2.is_none()
            && self.park.is_none()
            && self.supply_pin.is_none()
            && self.spi.iter().all(|slot| slot.is_none())
    }

    pub fn pack(&self) -> [u32; JOURNAL_WORDS] {
        let mut words = [0u32; JOURNAL_WORDS];
        words[0] = JOURNAL_MAGIC;
        words[1] = (self.gate as u32)
            | ((self.pads.is_some() as u32) << 1)
            | ((self.tries as u32) << 8)
            | ((self.pads.unwrap_or(0) as u32) << 16);
        for (i, slot) in self.spi.iter().enumerate() {
            if let Some((step, old)) = slot {
                words[2 + 2 * i] = 0x8000_0000 | ((step.slave as u32) << 16) | step.reg as u32;
                words[3 + 2 * i] = ((step.touched() as u32) << 16) | *old as u32;
            }
        }
        if let Some(before) = self.supply_pin {
            words[8] = 0x100 | before as u32;
        }
        // The high half of the last word, which was always zero before there was a second pair:
        // a journal written by an earlier build reads as having none.
        if let Some((clock_pad, before)) = self.pads2 {
            words[8] |= 0x8000_0000 | (((clock_pad == 0x46) as u32) << 30) | ((before as u32 & 0xFFF) << 16);
        }
        // Bits 9 to 15 of the same word, which were always zero before a pad was parked.
        if let Some(before) = self.park {
            words[8] |= 0x200 | ((before as u32 & 0x3F) << 10);
        }
        words
    }

    /// What was noted, or `None` if these words are not a journal. A change read back carries
    /// only what putting it back needs: `clear` holds the bits that were touched.
    pub fn unpack(words: &[u32; JOURNAL_WORDS]) -> Option<Self> {
        if words[0] != JOURNAL_MAGIC {
            return None;
        }
        let mut journal = Self {
            gate: words[1] & 1 != 0,
            pads: (words[1] & 2 != 0).then_some((words[1] >> 16) as u16),
            spi: [None; 3],
            tries: (words[1] >> 8) as u8,
            supply_pin: (words[8] & 0x100 != 0).then_some(words[8] as u8),
            pads2: (words[8] & 0x8000_0000 != 0)
                .then_some((if words[8] & 0x4000_0000 != 0 { 0x46 } else { 0x44 }, ((words[8] >> 16) & 0xFFF) as u16)),
            park: (words[8] & 0x200 != 0).then_some(((words[8] >> 10) & 0x3F) as u8),
        };
        for i in 0..3 {
            let (a, b) = (words[2 + 2 * i], words[3 + 2 * i]);
            if a & 0x8000_0000 != 0 {
                let step = SpiStep { slave: ((a >> 16) & 0xF) as u8, reg: (a & 0x3FF) as u16, clear: (b >> 16) as u16, set: 0 };
                journal.spi[i] = Some((step, b as u16));
            }
        }
        Some(journal)
    }
}

/// The value that puts a register back: the bits that were touched as they were before, every
/// other bit as it is now.
pub const fn put_back(now: u16, touched: u16, before: u16) -> u16 {
    (now & !touched) | (before & touched)
}

/// The two pads' functions and pulls in one word: clock function, data function, then one bit
/// each for clock pull-up, clock pull-down, data pull-up, data pull-down.
pub const fn pads_pack(clock_fn: u8, data_fn: u8, pulls: [bool; 4]) -> u16 {
    (clock_fn as u16 & 0xF)
        | ((data_fn as u16 & 0xF) << 4)
        | ((pulls[0] as u16) << 8)
        | ((pulls[1] as u16) << 9)
        | ((pulls[2] as u16) << 10)
        | ((pulls[3] as u16) << 11)
}

pub const fn pads_unpack(packed: u16) -> (u8, u8, [bool; 4]) {
    (
        (packed & 0xF) as u8,
        ((packed >> 4) & 0xF) as u8,
        [packed & 0x100 != 0, packed & 0x200 != 0, packed & 0x400 != 0, packed & 0x800 != 0],
    )
}

// ----------------------------------------------------------------------------------------------
// What is kept of the sound
// ----------------------------------------------------------------------------------------------

/// How loud a run of samples was. The samples themselves are not kept.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    pub count: u32,
    pub min: i32,
    pub max: i32,
    sum: i64,
    squares: u64,
    /// Times the signal crossed its own slow average, counted inside a burst only.
    pub crossings: u32,
    average_q8: i32,
    last_side: i8,
}

/// The numbers that go in the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loudness {
    pub count: u32,
    pub min: i32,
    pub max: i32,
    /// The largest distance from zero.
    pub peak: u32,
    /// The mean: the offset the signal sits on.
    pub dc: i32,
    /// Root mean square around the mean.
    pub rms: u32,
    pub crossings: u32,
}

impl Level {
    pub const fn new() -> Self {
        Self { count: 0, min: 0, max: 0, sum: 0, squares: 0, crossings: 0, average_q8: 0, last_side: 0 }
    }

    /// The samples before and after this point are not next to each other in time.
    pub fn gap(&mut self) {
        self.last_side = 0;
    }

    pub fn push(&mut self, sample: i16) {
        let x = sample as i32;
        if self.count == 0 {
            self.min = x;
            self.max = x;
            self.average_q8 = x << 8;
        } else {
            self.min = self.min.min(x);
            self.max = self.max.max(x);
        }
        self.count += 1;
        self.sum += x as i64;
        self.squares += (x as i64 * x as i64) as u64;
        // A slow average (1/64 per sample) to cross, so an offset does not hide the crossings.
        self.average_q8 += ((x << 8) - self.average_q8) / 64;
        let side = if (x << 8) > self.average_q8 {
            1
        } else if (x << 8) < self.average_q8 {
            -1
        } else {
            self.last_side
        };
        if side != 0 && self.last_side != 0 && side != self.last_side {
            self.crossings += 1;
        }
        self.last_side = side;
    }

    /// Whether any two samples differed.
    pub fn varied(&self) -> bool {
        self.count > 1 && self.min != self.max
    }

    pub fn loudness(&self) -> Loudness {
        if self.count == 0 {
            return Loudness { count: 0, min: 0, max: 0, peak: 0, dc: 0, rms: 0, crossings: 0 };
        }
        let n = self.count as i128;
        let sum = self.sum as i128;
        // Variance times n squared, so nothing is lost to rounding before the root.
        let spread = (self.squares as i128 * n - sum * sum).max(0) as u128;
        Loudness {
            count: self.count,
            min: self.min,
            max: self.max,
            peak: self.min.unsigned_abs().max(self.max.unsigned_abs()),
            dc: (sum / n) as i32,
            rms: (isqrt(spread) / n as u128) as u32,
            crossings: self.crossings,
        }
    }
}

impl Default for Level {
    fn default() -> Self {
        Self::new()
    }
}

/// The whole root of `n`.
pub fn isqrt(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = 1u128 << (128 - n.leading_zeros()).div_ceil(2);
    loop {
        let next = (x + n / x) / 2;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// How many raw words are kept to show in the log.
pub const FIRST_WORDS: usize = 32;
/// How many different sample values are counted one by one before the rest are lumped together.
pub const DISTINCT: usize = 6;
/// The sizes samples are sorted into, by distance from zero: 0, 1, up to 7, up to 63, up to 511,
/// up to 4095, anything larger short of the rail, and the rail itself (32767 or -32768).
pub const SIZES: usize = 8;
/// How many equal spans of time the loudness is also kept for, to see it rise and fall.
pub const SPANS: usize = 4;

/// Which size a sample falls in.
pub const fn size_of(sample: i16) -> usize {
    if sample == i16::MAX || sample == i16::MIN {
        return 7;
    }
    match sample.unsigned_abs() {
        0 => 0,
        1 => 1,
        2..=7 => 2,
        8..=63 => 3,
        64..=511 => 4,
        512..=4095 => 5,
        _ => 6,
    }
}

/// Which bar of the FIFO-level count a level falls in: 0, 1, 2, 3, 4, up to 8, up to 16, more.
pub const fn level_bar(level: u32) -> usize {
    match level {
        0..=4 => level as usize,
        5..=8 => 5,
        9..=16 => 6,
        _ => 7,
    }
}

/// Everything kept of one capture. A FIFO word is 32 bits; the sample is its low 16 (the high
/// half read zero in every word of the first run on the glasses, and is still watched).
#[derive(Clone, Copy, Debug)]
pub struct Take {
    /// The low 16 bits of each word, as a signed sample.
    pub low: Level,
    /// The same, for each quarter of the time the capture was given.
    pub spans: [Level; SPANS],
    pub first: [u32; FIRST_WORDS],
    /// All words or-ed and and-ed together: which bits ever were one, and which always were.
    pub any: u32,
    pub all: u32,
    /// Words equal to the one before in the same burst.
    pub repeats: u32,
    /// How many samples were of each size.
    pub sizes: [u32; SIZES],
    /// The first few different values seen, and how often each; and how many samples were none of them.
    pub distinct: [(i16, u32); DISTINCT],
    pub distinct_used: u8,
    pub others: u32,
    /// Which sample was the first at the rail.
    pub first_rail: Option<u32>,
    previous: Option<u32>,
}

impl Take {
    pub const fn new() -> Self {
        Self {
            low: Level::new(),
            spans: [Level::new(); SPANS],
            first: [0; FIRST_WORDS],
            any: 0,
            all: 0xFFFF_FFFF,
            repeats: 0,
            sizes: [0; SIZES],
            distinct: [(0, 0); DISTINCT],
            distinct_used: 0,
            others: 0,
            first_rail: None,
            previous: None,
        }
    }

    /// A new burst begins: what follows is not next in time to what came before.
    pub fn gap(&mut self) {
        self.low.gap();
        for span in self.spans.iter_mut() {
            span.gap();
        }
        self.previous = None;
    }

    /// Take one word, read in span `span` of the capture's time.
    pub fn push(&mut self, word: u32, span: usize) {
        let at = self.low.count;
        if (at as usize) < FIRST_WORDS {
            self.first[at as usize] = word;
        }
        self.any |= word;
        self.all &= word;
        if self.previous == Some(word) {
            self.repeats += 1;
        }
        self.previous = Some(word);
        let sample = word as u16 as i16;
        self.low.push(sample);
        self.spans[span.min(SPANS - 1)].push(sample);
        let size = size_of(sample);
        self.sizes[size] += 1;
        if size == 7 && self.first_rail.is_none() {
            self.first_rail = Some(at);
        }
        let used = self.distinct_used as usize;
        match self.distinct[..used].iter_mut().find(|(value, _)| *value == sample) {
            Some((_, count)) => *count += 1,
            None if used < DISTINCT => {
                self.distinct[used] = (sample, 1);
                self.distinct_used += 1;
            }
            None => self.others += 1,
        }
    }

    pub fn count(&self) -> u32 {
        self.low.count
    }

    /// Whether the words changed at all: a FIFO that is being filled does; one that is not
    /// gives the same word every time.
    pub fn moved(&self) -> bool {
        self.count() > 1 && self.any != self.all
    }

    /// Whether this looks like a microphone hearing something, and not a line nobody drives:
    /// most samples are more than a count or two from zero, and few sit at the rail.
    pub fn heard(&self) -> bool {
        let n = self.count();
        let quiet = self.sizes[0] + self.sizes[1];
        n >= 64 && quiet < n / 2 && self.sizes[7] < n / 8
    }
}

impl Default for Take {
    fn default() -> Self {
        Self::new()
    }
}

/// Samples a second, in thousandths, given how many arrived in how many microseconds.
/// Zero if no time passed.
pub const fn rate_millihertz(samples: u32, microseconds: u32) -> u32 {
    if microseconds == 0 {
        return 0;
    }
    let rate = samples as u64 * 1_000_000_000 / microseconds as u64;
    if rate > u32::MAX as u64 { u32::MAX } else { rate as u32 }
}

/// How full the FIFO was found, each time it was asked, and what its status words showed.
#[derive(Clone, Copy, Debug, Default)]
pub struct FifoWatch {
    /// How often each level was found, as `level_bar` sorts them.
    pub bars: [u32; 8],
    pub highest: u32,
    /// The status word or-ed over every look: flags that were ever up.
    pub status_any: u32,
    /// Words read, and the microseconds spent reading without a break, for the rate.
    pub words: u32,
    pub busy_us: u64,
}

impl FifoWatch {
    pub fn saw(&mut self, level: u32, status: u32) {
        self.bars[level_bar(level)] += 1;
        self.highest = self.highest.max(level);
        self.status_any |= status;
    }

    /// Words a second, over the time spent reading without a break. 16000 is right.
    pub fn rate(&self) -> u32 {
        if self.busy_us == 0 {
            return 0;
        }
        (self.words as u64 * 1_000_000 / self.busy_us) as u32
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::collections::BTreeMap;
    use std::vec::Vec;

    /// Registers that keep what is written. Words not written yet read as their reset value
    /// if one is known from the real glasses, else zero; words in `missing` do not answer.
    #[derive(Default)]
    struct Words {
        held: BTreeMap<u32, u32>,
        missing: Vec<u32>,
        writes: Vec<(u32, u32)>,
        waited_us: u32,
    }

    impl Words {
        /// As the real glasses read after the gate opened (their log of 2026-12-25).
        fn after_gate() -> Self {
            let mut words = Self::default();
            words.held.insert(CODEC + 0x080, 0x0040_3E00);
            words.held.insert(CODEC + 0x0C4, 0x0200_0000);
            words
        }

        fn word(&self, addr: u32) -> u32 {
            self.held.get(&addr).copied().unwrap_or(0)
        }
    }

    impl Bus for Words {
        fn read(&mut self, addr: u32) -> Option<u32> {
            (!self.missing.contains(&addr)).then(|| self.word(addr))
        }
        fn write(&mut self, addr: u32, value: u32) {
            self.held.insert(addr, value);
            self.writes.push((addr, value));
        }
        fn wait_us(&mut self, us: u32) {
            self.waited_us += us;
        }
    }

    const ALL: [&[Op]; 8] =
        [ops::OPEN, ops::SETUP, ops::START_A, ops::START_B, ops::START_B_DMA, ops::STOP_A, ops::STOP_B, ops::CLOSE];

    #[test]
    fn a_write_and_a_change_do_what_they_say() {
        let mut bus = Words::default();
        bus.held.insert(CODEC + 0x10, 0xFFFF_0000);
        let written = run(&mut bus, &[Op::W(0x04, 7), Op::M(0x10, 0xF000_0000, 0x0000_00A5), Op::Us(3)]).unwrap();
        assert_eq!(written, 2);
        assert_eq!(bus.word(CODEC + 0x04), 7);
        assert_eq!(bus.word(CODEC + 0x10), 0x0FFF_00A5);
        assert_eq!(bus.waited_us, 3);
    }

    #[test]
    fn a_word_that_does_not_answer_stops_the_run_unwritten() {
        let mut bus = Words::default();
        bus.missing.push(CODEC + 0x20);
        let stopped = run(&mut bus, &[Op::W(0x04, 1), Op::W(0x20, 2), Op::W(0x24, 3)]).unwrap_err();
        assert_eq!(stopped, Stopped { step: 1, addr: CODEC + 0x20 });
        assert_eq!(bus.writes, [(CODEC + 0x04, 1)]);

        let mut bus = Words::default();
        bus.missing.push(CODEC + 0x20);
        assert_eq!(run(&mut bus, &[Op::M(0x20, 0, 1)]).unwrap_err().addr, CODEC + 0x20);
        assert!(bus.writes.is_empty());
    }

    #[test]
    fn a_skip_jumps_only_when_a_bit_is_set() {
        let steps = [Op::SkipIfAny(0x30, 0x2, 2), Op::W(0x40, 1), Op::W(0x44, 2), Op::W(0x48, 3)];
        let mut bus = Words::default();
        run(&mut bus, &steps).unwrap();
        assert_eq!(bus.writes.len(), 3);

        let mut bus = Words::default();
        bus.held.insert(CODEC + 0x30, 0x6);
        run(&mut bus, &steps).unwrap();
        assert_eq!(bus.writes, [(CODEC + 0x48, 3)]);
    }

    #[test]
    fn a_block_is_written_whole_or_not_at_all() {
        static RUN: [u32; 3] = [9, 8, 7];
        let mut bus = Words::default();
        assert_eq!(run(&mut bus, &[Op::Block(0x4400, &RUN)]).unwrap(), 3);
        assert_eq!(bus.word(CODEC + 0x4408), 7);

        let mut bus = Words::default();
        bus.missing.push(CODEC + 0x4408);
        assert!(run(&mut bus, &[Op::Block(0x4400, &RUN)]).is_err());
        assert!(bus.writes.is_empty());
    }

    #[test]
    fn the_steps_stay_inside_the_codec_and_never_touch_the_fifo() {
        for steps in ALL {
            for step in steps {
                let (offset, len) = match *step {
                    Op::W(o, _) | Op::M(o, _, _) | Op::SkipIfAny(o, _, _) => (o as u32, 1),
                    Op::Block(o, words) => (o as u32, words.len() as u32),
                    Op::Us(us) => {
                        assert!(us <= 10);
                        continue;
                    }
                };
                assert_eq!(offset & 3, 0);
                assert!(offset + 4 * len <= 0x8000, "{:?}", step);
                assert!(!(0x71C..0x720).contains(&offset), "{:?}", step);
                assert!(!(0x01C..0x020).contains(&offset), "{:?}", step);
            }
        }
        assert_eq!(ops::FILTER.len(), 216);
    }

    #[test]
    fn a_skip_never_jumps_past_the_end() {
        for steps in ALL {
            for (at, step) in steps.iter().enumerate() {
                if let Op::SkipIfAny(_, _, n) = step {
                    assert!(at + *n as usize + 1 <= steps.len());
                }
            }
        }
    }

    #[test]
    fn started_the_block_reads_as_stock_leaves_it() {
        let mut bus = Words::after_gate();
        for steps in [ops::OPEN, ops::SETUP, ops::START_A, ops::START_B] {
            run(&mut bus, steps).unwrap();
        }
        // The values of stock's own run in emulation from the same starting words, less the
        // DMA request bit (0x700 bit 20) and threshold (0x708), which are left out.
        for (offset, value) in [
            (0x000u32, 0x0000_0001u32),
            (0x054, 0x0402_0000),
            (0x060, 0x00FE_7FFF),
            (0x064, 0x1FFF_FFFF),
            (0x070, 0x2000_0000),
            (0x074, 0x0006_0000),
            (0x080, 0x0040_3E01),
            (0x084, 0x0000_0260),
            (0x0AC, 0x0000_0000),
            (0x0C4, 0x0218_0A49),
            (0x0C8, 0x2AA8_0000),
            (0x700, 0x0000_0003),
            (0x704, 0x0000_0000),
            (0x708, 0x0000_0000),
            (0x744, 0x0000_0001),
            (0x748, 0x3000_0000),
            (0x760, 0x002C_E000),
            (0x780, 0x1000_0001),
            (0x7B0, 0x0602_01B1),
            (0x7C0, 0x0031_0000),
            (0x7D0, 0x3E80_0000),
            (0x7F4, 0x1800_7FF0),
            (0x7F8, 0x0050_0201),
            (0x4400, 0xFFFF_FFFF),
            (0x4404, 0x0000_0070),
            (0x475C, 0xFFFF_FFFF),
        ] {
            assert_eq!(bus.word(CODEC + offset), value, "codec +{:03X}", offset);
        }
    }

    /// Every word written from the gate to a running stream, for one microphone.
    fn writes_to_running(source: Source) -> Words {
        let mut bus = Words::after_gate();
        run(&mut bus, ops::OPEN).unwrap();
        setup_for(&mut bus, source).unwrap();
        run(&mut bus, ops::START_A).unwrap();
        run(&mut bus, ops::START_B).unwrap();
        bus
    }

    #[test]
    fn the_left_microphone_is_set_up_by_the_list_as_it_stands() {
        let mut plain = Words::after_gate();
        let mut left = Words::after_gate();
        assert_eq!(run(&mut plain, ops::SETUP), setup_for(&mut left, Source::Left));
        assert_eq!(plain.writes, left.writes);
        assert_eq!(Source::Left.input(), 0);
        assert_eq!((Source::Left.clock_pad(), Source::Left.clock_pad() + 1), (PDM_CLOCK_PAD, PDM_DATA_PAD));
        // One step names the microphone, and it is the first, as in stock.
        let naming: Vec<usize> = ops::SETUP
            .iter()
            .enumerate()
            .filter(|(_, step)| matches!(step, Op::M(0x0C8, SOURCE_BITS, _)))
            .map(|(at, _)| at)
            .collect();
        assert_eq!(naming, [0]);
        assert_eq!(ops::SETUP[0], Op::M(0x0C8, SOURCE_BITS, 0));
    }

    #[test]
    fn the_bone_conduction_microphone_differs_in_one_field_of_one_word() {
        // Stock's own two runs in emulation (channel maps 0x1000 and 0x20000) write the same
        // codec words in the same order, but for word 0xC8: 0 then 2AA80000 for the left
        // microphone, 5 then 2AA80005 for the VPU.
        let (left, vpu) = (writes_to_running(Source::Left), writes_to_running(Source::Vpu));
        assert_eq!(left.writes.len(), vpu.writes.len());
        let mut differing = Vec::new();
        for (a, b) in left.writes.iter().zip(&vpu.writes) {
            assert_eq!(a.0, b.0, "the same words in the same order");
            if a.1 != b.1 {
                differing.push((a.0, a.1, b.1));
            }
        }
        assert_eq!(differing, [(CODEC + 0x0C8, 0, 5), (CODEC + 0x0C8, 0x2AA8_0000, 0x2AA8_0005)]);
        assert_eq!(vpu.word(CODEC + 0x0C4), 0x0218_0A49, "the clock word is the left microphone's");
        assert_eq!((Source::Vpu.clock_pad(), Source::Vpu.clock_pad() + 1), (0x46, 0x47));

        // A failed step says which step of the list it was, as `run` does.
        let mut bus = Words::after_gate();
        bus.missing.push(CODEC + 0x744);
        assert_eq!(setup_for(&mut bus, Source::Vpu).unwrap_err(), Stopped { step: 2, addr: CODEC + 0x744 });

        // Stopped and closed by the same lists, nothing is left running, and the next setup
        // for the left microphone puts the field back to 0 whatever it held.
        let mut bus = vpu;
        for steps in [ops::STOP_A, ops::STOP_B, ops::CLOSE] {
            run(&mut bus, steps).unwrap();
        }
        assert_eq!(bus.word(CODEC + 0x0C4) & 1, 0);
        assert_eq!(bus.word(CODEC + 0x700), 0);
        setup_for(&mut bus, Source::Left).unwrap();
        assert_eq!(bus.word(CODEC + 0x0C8) & SOURCE_BITS, 0);
        run(&mut bus, ops::START_A).unwrap();
        assert_eq!(bus.word(CODEC + 0x0C8), 0x2AA8_0000);
    }

    /// Stock's own writes to the codec for both microphones (its channel map 0x21000, run in
    /// emulation from the words the glasses read after the gate): the setup, then the start
    /// less the DMA threshold and request, which the timer's start leaves out.
    const STOCK_TWO: [(u32, u32); 48] = [
        (0x0C8, 0x0000_0000), (0x0C4, 0x0218_0800), (0x0C8, 0x0000_0028), (0x0C4, 0x0218_1800),
        (0x744, 0x0000_0001), (0x7C0, 0x0000_0000), (0x7D0, 0x3E80_0000), (0x7C0, 0x0010_0000),
        (0x7C0, 0x0012_0000), (0x7C4, 0x0000_0010), (0x7C0, 0x0032_0000),
        (0x084, 0x0000_0220), (0x088, 0x0000_0220), (0x084, 0x0000_0260), (0x088, 0x0000_0260),
        (0x780, 0x1000_0000), (0x060, 0x00FC_7FFF), (0x064, 0x1FFF_FFFF), (0x070, 0x2000_0000),
        (0x7B0, 0x0000_01B0), (0x7B0, 0x0600_01B0),
        // start
        (0x074, 0x0006_0000), (0x060, 0x00FE_7FFF), (0x064, 0x1FFF_FFFF), (0x7C0, 0x0033_0000),
        (0x0C8, 0x2AA8_0028), (0x0C4, 0x0218_1808), (0x0C4, 0x0218_1848), (0x0C4, 0x0218_1A48), (0x0C4, 0x0218_1A49),
        (0x0AC, 0x0000_0010), (0x0AC, 0x0000_0000), (0x780, 0x1000_0001), (0x700, 0x0000_0002),
        (0x0AC, 0x0000_0020), (0x0AC, 0x0000_0000), (0x780, 0x1000_0003), (0x700, 0x0000_0006),
        (0x7B0, 0x0606_01B1), (0x704, 0x0000_00FF), (0x704, 0x0000_0000),
        (0x700, 0x0000_0007), (0x080, 0x0040_3E01),
        // stop, as far as the pads
        (0x700, 0x0000_0000), (0x780, 0x1000_0002), (0x780, 0x1000_0000), (0x7B0, 0x0600_01B0), (0x070, 0x4000_0000),
    ];

    #[test]
    fn both_microphones_are_opened_by_the_writes_stock_makes() {
        let mut bus = Words::after_gate();
        run(&mut bus, ops::OPEN).unwrap();
        let from = bus.writes.len();
        setup_for(&mut bus, Source::Both).unwrap();
        run(&mut bus, ops::START_A).unwrap();
        run(&mut bus, two::START_B).unwrap();
        run(&mut bus, two::STOP_A).unwrap();
        // Words a step leaves as they were (stock writes those too) and the filter are left
        // out on both sides; the rest is stock's, value for value, in stock's order.
        let mut held = BTreeMap::new();
        let mut ours = Vec::new();
        for (addr, value) in &bus.writes[..from] {
            held.insert(*addr, *value);
        }
        for (addr, value) in &bus.writes[from..] {
            let offset = addr - CODEC;
            let was = held.insert(*addr, *value).unwrap_or(Words::after_gate().word(*addr));
            if !(0x4400..0x4800).contains(&offset) && (was != *value || matches!(offset, 0x7C0 | 0x7D0 | 0x064 | 0x060 | 0x0C8 | 0x700)) {
                ours.push((offset, *value));
            }
        }
        let mut stock: Vec<(u32, u32)> = STOCK_TWO.to_vec();
        // Our stop clears 700 in two steps (the second finds nothing to clear), as stock's does.
        stock.insert(44, (0x700, 0));
        // The stop's last three: the two clocks' words and the microphone clock off.
        stock.extend([(0x064, 0x1F7F_FFFF), (0x060, 0x007E_7FFF)]);
        assert_eq!(&ours[..stock.len()], &stock[..]);
        assert_eq!(ours[stock.len()..], [(0x0C4, 0x0218_1A48)]);
    }

    #[test]
    fn the_second_channel_is_only_added_to_the_lists_for_one() {
        // Take away what is marked as added and each list is the one for the left microphone.
        let less = |two: &[Op], added: &[Op], changed: &[(Op, Op)]| -> Vec<Op> {
            two.iter()
                .copied()
                .filter(|step| !added.contains(step))
                .map(|step| changed.iter().find(|(with, _)| *with == step).map_or(step, |(_, alone)| *alone))
                .collect()
        };
        assert_eq!(
            less(
                two::SETUP,
                &[Op::M(0x0C8, 0x38, 0x28), Op::M(0x0C4, 0, 0x1000), Op::M(0x088, 0x10, 0x20), Op::M(0x088, 0x180, 0x40)],
                &[(Op::M(0x7C0, 0xE0000, 0x20000), Op::M(0x7C0, 0xE0000, 0)), (Op::W(0x7C4, 0x10), Op::W(0x7C4, 0))],
            ),
            ops::SETUP
        );
        // (The pause between the reset pulse's two halves is in both; one is taken away here.)
        let mut start = less(
            two::START_B,
            &[Op::M(0x0AC, 0, 0x20), Op::M(0x0AC, 0x20, 0), Op::M(0x780, 0, 2), Op::M(0x700, 0, 4)],
            &[(Op::M(0x7B0, 0, 0x60001), Op::M(0x7B0, 0, 0x20001))],
        );
        let pauses: Vec<usize> = (0..start.len()).filter(|at| start[*at] == Op::Us(2)).collect();
        assert_eq!(pauses.len(), 3);
        start.remove(pauses[1]);
        assert_eq!(start, ops::START_B);
        assert_eq!(less(two::STOP_A, &[Op::M(0x780, 2, 0)], &[]), ops::STOP_A);
        // The left microphone is channel 0 with both open, as alone.
        assert_eq!((Source::Both.input(), Source::Both.clock_pad()), (0, PDM_CLOCK_PAD));
    }

    #[test]
    fn after_both_microphones_the_left_one_opens_as_it_always_does() {
        let mut bus = Words::after_gate();
        run(&mut bus, ops::OPEN).unwrap();
        setup_for(&mut bus, Source::Both).unwrap();
        for steps in [ops::START_A, two::START_B, two::STOP_A, ops::STOP_B, two::BACK] {
            run(&mut bus, steps).unwrap();
        }
        assert_eq!(bus.word(CODEC + 0x780) & 3, 0);
        assert_eq!(bus.word(CODEC + 0x700), 0);
        assert_eq!(bus.word(CODEC + 0x7B0) & 0x0004_0001, 0);
        // Even if the codec kept its words through the close, the next opening would find
        // them as the left microphone alone leaves them, and run as it always does.
        let mut alone = Words::after_gate();
        for steps in [ops::OPEN, ops::SETUP, ops::START_A, ops::START_B, ops::STOP_A, ops::STOP_B] {
            run(&mut alone, steps).unwrap();
        }
        for offset in [0x0C8u32, 0x0C4, 0x7C0, 0x7C4, 0x084, 0x088, 0x780, 0x700, 0x7B0] {
            assert_eq!(bus.word(CODEC + offset), alone.word(CODEC + offset), "codec +{offset:03X}");
        }
        run(&mut bus, ops::CLOSE).unwrap();
        for steps in [ops::OPEN, ops::SETUP, ops::START_A, ops::START_B] {
            run(&mut bus, steps).unwrap();
        }
        assert_eq!(bus.word(CODEC + 0x0C8), 0x2AA8_0000);
        assert_eq!(bus.word(CODEC + 0x0C4), 0x0218_0A49);
        assert_eq!(bus.word(CODEC + 0x7C0), 0x0031_0000);
        assert_eq!(bus.word(CODEC + 0x700), 3);
    }

    #[test]
    fn the_gain_is_stocks_12_db_latched_a_channel_at_a_time_and_goes_back_as_it_was() {
        // 12 dB is a ratio of 3.981; twelve bits after the point, the fraction dropped.
        assert_eq!(two::GAIN_12_DB, ((3.981_071_9_f64 * 4096.0) as u32) << 10);
        assert_eq!(two::GAIN_12_DB & !two::GAIN_FIELD, 0);
        for (left, other, latch) in [(0x0000_0260u32, 0x0000_0260u32, 0x3020_0000u32), (0x0040_0260, 0x0123_4660, 0x30E0_0000), (0xC000_03FF, 0, 0x0040_0000)] {
            let mut bus = Words::after_gate();
            for (offset, value) in [(0x084, left), (0x088, other), (0x0B4, latch)] {
                bus.held.insert(CODEC + offset, value);
            }
            let (from, waited) = (bus.writes.len(), bus.waited_us);
            let (before, during) = two::gain_on(&mut bus).unwrap();
            assert_eq!(before, [left, other, latch]);
            // Only the gain field changes in a channel's word; both latch bits end up set.
            assert_eq!(during, [(left & !two::GAIN_FIELD) | 0x00FE_C800, (other & !two::GAIN_FIELD) | 0x00FE_C800, latch | 0x00C0_0000]);
            // Stock's order: the word, its latch bit down, 2 us, the bit up; channel 0, then 1.
            let wrote: Vec<(u32, u32)> = bus.writes[from..].iter().map(|(addr, value)| (addr - CODEC, *value)).collect();
            let down0 = latch & !0x0040_0000;
            let up0 = latch | 0x0040_0000;
            assert_eq!(
                wrote,
                [(0x084, during[0]), (0x0B4, down0), (0x0B4, up0), (0x088, during[1]), (0x0B4, up0 & !0x0080_0000), (0x0B4, up0 | 0x0080_0000)]
            );
            assert_eq!(bus.waited_us - waited, 4);
            // A word that does not answer: nothing is written at all.
            let mut deaf = Words::after_gate();
            deaf.missing.push(CODEC + 0x0B4);
            assert!(two::gain_on(&mut deaf).is_none() && deaf.writes.is_empty());
            // And back: every bit of all three words as it was found.
            assert_eq!(two::gain_back(&mut bus, &before), Some(before));
            assert_eq!([bus.word(CODEC + 0x084), bus.word(CODEC + 0x088), bus.word(CODEC + 0x0B4)], [left, other, latch]);
            // Nothing but those three words was written.
            assert!(bus.writes[from..].iter().all(|(addr, _)| two::GAIN_WORDS.contains(&(addr - CODEC))));
        }
    }

    #[test]
    fn a_parked_pad_is_noted_beside_the_rest_and_an_older_note_has_none() {
        let mut journal = Journal { gate: true, pads: Some(0x0A51), supply_pin: Some(0xD7), pads2: Some((0x46, 0x0FFF)), ..Journal::default() };
        assert_eq!(Journal::unpack(&journal.pack()).unwrap().park, None);
        for before in [park_pack(0, (true, false)), park_pack(0xF, (false, true)), park_pack(1, (false, false))] {
            journal.park = Some(before);
            assert_eq!(Journal::unpack(&journal.pack()), Some(journal));
        }
        assert_eq!(park_unpack(park_pack(0xF, (false, true))), (0xF, (false, true)));
        assert!(!Journal { park: Some(0), ..Journal::default() }.is_empty());
    }

    #[test]
    fn stopped_and_closed_nothing_is_left_running() {
        let mut bus = Words::after_gate();
        for steps in ALL {
            run(&mut bus, steps).unwrap();
        }
        assert_eq!(bus.word(CODEC + 0x000), 0);
        assert_eq!(bus.word(CODEC + 0x060), 0);
        assert_eq!(bus.word(CODEC + 0x064), 0);
        assert_eq!(bus.word(CODEC + 0x700), 0);
        assert_eq!(bus.word(CODEC + 0x080), 0x0040_3E00);
        assert_eq!(bus.word(CODEC + 0x0C4) & 1, 0, "the microphone clock is off");
        assert_eq!(bus.word(CODEC + 0x780) & 1, 0);
        assert_eq!(bus.word(CODEC + 0x7B0) & 1, 0);
        assert_eq!(bus.word(CODEC + 0x7C0) & 0x1_0000, 0);
        assert_eq!(bus.word(CODEC + 0x054) & 0x0400_0000, 0);
    }

    #[test]
    fn a_channel_that_reads_in_use_gets_no_reset_pulse() {
        // Stock pulses the channel's reset only if no ADC block has it enabled (fo 0x3008c4..).
        let pulses = |bus: &Words| bus.writes.iter().filter(|(addr, _)| *addr == CODEC + 0x0AC).count();
        let mut bus = Words::after_gate();
        run(&mut bus, ops::START_B).unwrap();
        assert_eq!(pulses(&bus), 2);

        let mut bus = Words::after_gate();
        bus.held.insert(CODEC + 0x7A4, 1);
        run(&mut bus, ops::START_B).unwrap();
        assert_eq!(pulses(&bus), 0);
        assert_eq!(bus.word(CODEC + 0x780) & 1, 1);

        let mut bus = Words::after_gate();
        bus.held.insert(CODEC + 0x780, 1);
        run(&mut bus, ops::START_B).unwrap();
        assert_eq!(pulses(&bus), 0);
        assert!(!bus.writes.iter().any(|(addr, _)| *addr == CODEC + 0x780));
        assert_eq!(bus.word(CODEC + 0x700), 3);
    }

    #[test]
    fn the_start_with_dma_is_the_start_without_it_and_stocks_two_steps_more() {
        let extra = [Op::M(0x708, 0xF, 4), Op::M(0x700, 0, 0x0010_0000)];
        let without: Vec<Op> = ops::START_B_DMA.iter().copied().filter(|step| !extra.contains(step)).collect();
        assert_eq!(without, ops::START_B);
        // They come after the flush and before the interface is switched on, as in stock.
        let at = ops::START_B_DMA.iter().position(|step| *step == extra[0]).unwrap();
        assert_eq!(ops::START_B_DMA[at - 1], Op::M(0x704, 0xFF, 0));
        assert_eq!(ops::START_B_DMA[at + 1], extra[1]);
        assert_eq!(ops::START_B_DMA[at + 2], Op::M(0x700, 0, 1));
        let mut bus = Words::after_gate();
        bus.held.insert(CODEC + 0x708, 0x0000_0008);
        run(&mut bus, ops::START_B_DMA).unwrap();
        assert_eq!(bus.word(CODEC + 0x700), 0x0010_0003);
        assert_eq!(bus.word(CODEC + 0x708), 4);
        // Stock's stop takes the request bit away again.
        run(&mut bus, ops::STOP_A).unwrap();
        assert_eq!(bus.word(CODEC + 0x700), 0);
    }

    #[test]
    fn the_gate_opens_with_the_writes_the_glasses_already_made() {
        let mut bus = Words::default();
        bus.held.insert(PSC_CODEC, 0x0000_0BFF);
        bus.held.insert(AON_58, 0x2000_00A0);
        gate_open(&mut bus).unwrap();
        assert_eq!(
            bus.writes,
            [
                (PSC_CODEC, 0xCAFE_03F7),
                (PSC_CODEC, 0xCAFE_02F7),
                (PSC_CODEC, 0xCAFE_02F3),
                (PSC_CODEC, 0xCAFE_02F1),
                (PSC_CODEC, 0xCAFE_02F0),
                (AON_58, 0x2000_00A0),
                (CMU + 0x178, 0x400),
                (CMU + 0x18C, 0x400),
                (AON_58, 0x2020_00A0),
                (AON_58, 0x2023_F0A0),
                (AON_58, 0x2023_D0A0),
                (AON + 0xA0, 0xE),
                (CMU + 0x178, 0x400),
                (AON + 0xCC, 0x2),
                (CMU + 0x18C, 0x400),
            ]
        );
        assert_eq!(bus.waited_us, 4_000);
    }

    #[test]
    fn the_gate_leaves_a_domain_that_is_already_on_alone() {
        let mut bus = Words::default();
        bus.held.insert(PSC_CODEC, 0x0000_02F0);
        bus.held.insert(AON_58, 0x2023_D0A0);
        gate_open(&mut bus).unwrap();
        assert!(!bus.writes.iter().any(|(addr, _)| *addr == PSC_CODEC));
        assert_eq!(bus.word(AON_58), 0x2023_D0A0);
    }

    #[test]
    fn the_gate_closes_as_stock_does() {
        let mut bus = Words::default();
        bus.held.insert(PSC_CODEC, 0x0000_02F0);
        gate_close(&mut bus).unwrap();
        assert_eq!(
            bus.writes,
            [
                (CMU + 0x188, 0x400),
                (AON + 0xC8, 0x2),
                (CMU + 0x17C, 0x400),
                (AON + 0xA4, 0xE),
                (PSC_CODEC, 0xCAFE_02F1),
                (PSC_CODEC, 0xCAFE_02F3),
                (PSC_CODEC, 0xCAFE_02F7),
                (PSC_CODEC, 0xCAFE_03F7),
                (PSC_CODEC, 0xCAFE_03FF),
            ]
        );
    }

    #[test]
    fn a_gate_whose_power_word_is_missing_writes_no_power_key() {
        let mut bus = Words::default();
        bus.missing.push(PSC_CODEC);
        assert!(gate_open(&mut bus).is_err());
        assert!(bus.writes.is_empty());
        assert!(gate_close(&mut bus).is_err());
        assert!(!bus.writes.iter().any(|(addr, _)| *addr == PSC_CODEC));
    }

    #[test]
    fn alive_means_reset_released_and_words_that_differ() {
        let live = [Some(0), Some(0x0040_3E00), Some(0x0200_0000), Some(0), Some(0)];
        assert!(alive(Some(0x41AF), &live));
        assert!(!alive(Some(0x41AD), &live), "reset still held");
        assert!(!alive(None, &live));
        assert!(!alive(Some(0x41AF), &[Some(0x3131_322A); 5]), "no power: one constant");
        let mut faulted = live;
        faulted[2] = None;
        assert!(!alive(Some(0x41AF), &faulted));
    }

    #[test]
    fn the_supply_steps_are_the_two_bits_stock_sets() {
        // What the real glasses read, and what stock's run from those values wrote.
        assert_eq!(VMIC_ON[0].apply(0x141E), 0x341E);
        assert_eq!(VMIC_ON[1].apply(0x3000), 0x3800);
        assert_eq!(CRYSTAL_CLOCK_ON.apply(0x4100), 0x4140);
        // And back: only the touched bits, whatever else changed meanwhile.
        assert_eq!(put_back(0x341E, VMIC_ON[0].touched(), 0x141E), 0x141E);
        assert_eq!(put_back(0x3C01, VMIC_ON[1].touched(), 0x3000), 0x3401);
        assert_eq!(put_back(0x4140, CRYSTAL_CLOCK_ON.touched(), 0x4100), 0x4100);
        assert_eq!(put_back(0x4040, CRYSTAL_CLOCK_ON.touched(), 0x4100), 0x4100);
    }

    #[test]
    fn the_pmu_kind_is_read_as_stock_reads_it() {
        assert_eq!(pmu_kind(0x18F0, 0x0650), Some(6));
        assert_eq!(pmu_kind(0x18F3, 0x0650), Some(6));
        assert_eq!(pmu_kind(0x18F0, 0x1050), Some(7));
        assert_eq!(pmu_kind(0x18F0, 0x0000), None);
        assert_eq!(pmu_kind(0x1830, 0x0650), None);
        assert_eq!(pmu_kind(0, 0), None);
    }

    #[test]
    fn a_journal_comes_back_as_it_went() {
        let mut journal = Journal::default();
        assert!(journal.is_empty());
        assert_eq!(Journal::unpack(&journal.pack()), Some(journal));

        journal.gate = true;
        journal.pads = Some(pads_pack(0xF, 0xF, [false, true, true, false]));
        for pads2 in [Some((0x46, pads_pack(0xF, 0x3, [true, false, false, true]))), Some((0x44, 0)), None] {
            journal.pads2 = pads2;
            assert_eq!(Journal::unpack(&journal.pack()).unwrap().pads2, pads2);
        }
        assert!(!Journal { pads2: Some((0x44, 0)), ..Journal::default() }.is_empty());
        assert!(journal.note_spi(VMIC_ON[0], 0x141E));
        assert!(journal.note_spi(VMIC_ON[1], 0x3000));
        assert!(journal.note_spi(CRYSTAL_CLOCK_ON, 0x4100));
        assert!(!journal.note_spi(CRYSTAL_CLOCK_ON, 0x4100), "no fourth");
        journal.tries = 1;
        let pin = PinBefore { function: 0xF, pull_up: true, pull_down: false, output: false, high: true };
        journal.supply_pin = Some(pin.pack());
        let back = Journal::unpack(&journal.pack()).unwrap();
        assert_eq!(back.supply_pin.map(PinBefore::unpack), Some(pin));
        assert!(back.gate);
        assert_eq!(back.tries, 1);
        assert!(!back.is_empty());
        assert!(Journal { tries: 2, ..Journal::default() }.is_empty(), "tries alone are not a change");
        assert_eq!(back.pads, journal.pads);
        let (step, old) = back.spi[2].unwrap();
        assert_eq!((step.slave, step.reg, step.touched(), old), (1, 0x06, 0x0140, 0x4100));
        let (step, old) = back.spi[0].unwrap();
        assert_eq!((step.slave, step.reg, step.touched(), old), (0, 0x3B, 0x2000, 0x141E));
        assert_eq!(pads_unpack(back.pads.unwrap()), (0xF, 0xF, [false, true, true, false]));
    }

    #[test]
    fn words_that_are_not_a_journal_are_not_read_as_one() {
        assert_eq!(Journal::unpack(&[0; JOURNAL_WORDS]), None);
        assert_eq!(Journal::unpack(&[0xFFFF_FFFF; JOURNAL_WORDS]), None);
    }

    #[test]
    fn silence_is_flat() {
        let mut level = Level::new();
        for _ in 0..1000 {
            level.push(-37);
        }
        let l = level.loudness();
        assert_eq!((l.count, l.min, l.max, l.peak, l.dc, l.rms, l.crossings), (1000, -37, -37, 37, -37, 0, 0));
        assert!(!level.varied());
        assert_eq!(Level::new().loudness().count, 0);
    }

    #[test]
    fn a_square_wave_on_an_offset_is_measured_around_it() {
        let mut level = Level::new();
        for i in 0..1600 {
            // 500 Hz at 16 kHz: 16 samples up, 16 down, around 200.
            level.push(if (i / 16) % 2 == 0 { 1200 } else { -800 });
        }
        let l = level.loudness();
        assert_eq!((l.min, l.max, l.peak, l.dc, l.rms), (-800, 1200, 1200, 200, 1000));
        // 99 edges; the first is not counted, the signal not yet having been on either side.
        assert_eq!(l.crossings, 98);
    }

    #[test]
    fn full_scale_does_not_overflow() {
        let mut level = Level::new();
        for i in 0..40_000 {
            level.push(if i % 2 == 0 { i16::MAX } else { i16::MIN });
        }
        let l = level.loudness();
        assert_eq!((l.min, l.max, l.peak, l.dc), (-32768, 32767, 32768, 0));
        assert_eq!(l.rms, 32767);
    }

    #[test]
    fn crossings_are_not_counted_across_a_gap() {
        let mut level = Level::new();
        level.push(100);
        level.push(100);
        level.gap();
        level.push(-100);
        level.push(-100);
        assert_eq!(level.crossings, 0);
        level.push(100);
        assert_eq!(level.crossings, 1);
    }

    #[test]
    fn roots_are_whole_and_exact() {
        for n in [0u128, 1, 2, 3, 4, 15, 16, 17, 99, 100, 1 << 40, (1 << 40) + 1, u64::MAX as u128] {
            let r = isqrt(n);
            assert!(r * r <= n && (r + 1) * (r + 1) > n, "{}", n);
        }
    }

    #[test]
    fn a_pin_changed_alone_is_a_change_to_put_back() {
        let journal = Journal { supply_pin: Some(0), ..Journal::default() };
        assert!(!journal.is_empty());
        assert_eq!(Journal::unpack(&journal.pack()), Some(journal));
        for packed in [0u8, 0x1F, 0x4F, 0xFF, 0x80] {
            assert_eq!(PinBefore::unpack(packed).pack(), packed);
        }
    }

    #[test]
    fn the_regulator_pin_is_the_one_stock_drives() {
        // Stock's pin word 0x0001484D: pin in the low byte, pull in bits 11..13, direction in 14..15.
        let word = 0x0001_484Du32;
        assert_eq!(word as u8, MIC_LDO_PIN);
        assert_eq!((word >> 16) as u8, 1, "function: GPIO");
        assert_eq!((word >> 11) & 7, 1, "pull-up");
        assert_eq!((word >> 14) & 3, 1, "output");
    }

    #[test]
    fn a_take_keeps_the_first_words_and_sorts_by_size() {
        let mut take = Take::new();
        assert!(!take.moved());
        for i in 0..40u32 {
            take.push(0xFFFF & (0u32.wrapping_sub(i * 100)), (i / 10) as usize);
        }
        assert_eq!(take.count(), 40);
        assert_eq!(take.first[0], 0);
        assert_eq!(take.first[3], 0x0000_FED4);
        assert_eq!(take.first[31], 0xFFFF & 0u32.wrapping_sub(3100));
        assert_eq!((take.low.min, take.low.max), (-3900, 0));
        assert!(take.moved());
        assert_eq!(take.repeats, 0);
        // 0; 100..500; 600..3900
        assert_eq!(take.sizes, [1, 0, 0, 0, 5, 34, 0, 0]);
        assert_eq!(take.sizes.iter().sum::<u32>(), 40);
        assert_eq!(take.spans.map(|span| span.count), [10, 10, 10, 10]);
        assert_eq!(take.spans[3].max, -3000);
        assert_eq!(take.distinct_used as usize, DISTINCT);
        assert_eq!(take.distinct[1], (-100, 1));
        assert_eq!(take.others, 40 - DISTINCT as u32);
        assert!(!take.heard(), "too few to say");
    }

    #[test]
    fn sizes_are_sorted_at_their_edges() {
        for (sample, size) in [
            (0i16, 0usize),
            (1, 1),
            (-1, 1),
            (2, 2),
            (-7, 2),
            (8, 3),
            (63, 3),
            (-64, 4),
            (511, 4),
            (512, 5),
            (-4095, 5),
            (4096, 6),
            (32766, 6),
            (-32767, 6),
            (32767, 7),
            (-32768, 7),
        ] {
            assert_eq!(size_of(sample), size, "{}", sample);
        }
    }

    #[test]
    fn the_first_run_on_the_glasses_does_not_count_as_heard() {
        // 5768 words: nearly all 0 or -1, a few small, 47 at the rail.
        let mut take = Take::new();
        for i in 0..5768u32 {
            let word = match i {
                _ if i % 123 == 5 => 0x7FFF,
                _ if i % 200 == 7 => 0xFE9D, // -355
                _ if i % 3 == 0 => 0xFFFF,
                _ => 0,
            };
            take.push(word, 0);
        }
        assert!(take.moved());
        assert!(!take.heard());
        assert_eq!(take.sizes[7], 47);
        assert_eq!(take.first_rail, Some(5));
        assert_eq!(take.distinct_used, 4);
        assert_eq!(take.others, 0);
    }

    #[test]
    fn speech_counts_as_heard_and_a_stuck_line_does_not() {
        let mut speech = Take::new();
        let mut stuck = Take::new();
        let mut x = 12345u32;
        for i in 0..4000u32 {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let sample = ((x >> 16) as i16) / 16; // +-2048 noise
            speech.push(sample as u16 as u32, (i / 1000) as usize);
            stuck.push(0x7FFF, 0);
        }
        assert!(speech.heard());
        assert!(!stuck.heard());
        assert!(!Take::new().heard());
    }

    #[test]
    fn a_stuck_fifo_does_not_count_as_moving() {
        let mut take = Take::new();
        for _ in 0..10 {
            take.gap();
            for _ in 0..8 {
                take.push(0x0000_1234, 0);
            }
        }
        assert!(!take.moved());
        assert_eq!(take.repeats, 70, "seven in each burst of eight");
        assert_eq!((take.any, take.all), (0x1234, 0x1234));
        assert_eq!(take.distinct[0], (0x1234, 80));
    }

    #[test]
    fn a_rate_is_samples_over_time_to_the_thousandth() {
        assert_eq!(rate_millihertz(80_000, 5_000_000), 16_000_000);
        assert_eq!(rate_millihertz(79_992, 4_999_500), 16_000_000);
        assert_eq!(rate_millihertz(89_250, 5_000_000), 17_850_000);
        assert_eq!(rate_millihertz(1, 3), 333_333_333);
        assert_eq!(rate_millihertz(0, 5_000_000), 0);
        assert_eq!(rate_millihertz(80_000, 0), 0);
        assert_eq!(rate_millihertz(u32::MAX, 1), u32::MAX);
    }

    #[test]
    fn a_window_that_starts_on_a_full_fifo_reads_fast() {
        // Why the second run on the glasses measured 17850 a second: each 4 ms window began with
        // the eight samples that had piled up while other tasks ran, and they were counted too.
        let per_window = 64 + 8;
        assert_eq!(rate_millihertz(390 * per_window, 390 * 4_033) / 1000, 17_852);
    }

    #[test]
    fn the_fifo_watch_sorts_levels_and_works_out_the_rate() {
        let mut watch = FifoWatch::default();
        for level in [0u32, 0, 1, 4, 5, 8, 9, 16, 17, 200] {
            watch.saw(level, if level == 200 { 0x101 } else { 0x001 });
        }
        assert_eq!(watch.bars, [2, 1, 0, 0, 1, 2, 2, 2]);
        assert_eq!(watch.highest, 200);
        assert_eq!(watch.status_any, 0x101);
        assert_eq!(watch.rate(), 0, "no time, no rate");
        watch.words = 8_000;
        watch.busy_us = 500_000;
        assert_eq!(watch.rate(), 16_000);
    }
}
