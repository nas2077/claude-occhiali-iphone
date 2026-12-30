//! The microphone read by the chip's DMA unit, as stock reads it, in place of a timer that
//! wakes nine thousand times a second: a try, in three stages, once per cold start.
//!
//! What is known (stock 1.0.8.22, the M33 image; unit at `0x5013_0000`, PL080-like):
//! - the codec's FIFO (`0x5030_071C`) asks on line 6 (id 0x61) and on line 7 (id 0x62);
//! - stock's open (fo 0x2eab0): the eight channel configurations to 0, both interrupt clears
//!   to all ones, `+0x30 = (old & !0x800F_F006) | 9`;
//! - taking a channel sets `+0x30` bit `12 + channel`, and freeing it clears that bit. The
//!   runs before this one never set it;
//! - a 16-bit stream: control `0x0824_9000 | count` (bit 31 on the last stretch), config
//!   `line << 1 | 2 << 11 | 0xC000 | 1 << 19`, then again with bit 0;
//! - the stop (`hal_dma_stop`): halt, wait for the channel to go idle, enable off, interrupt
//!   bits cleared, halt off.
//! No clock or reset is written anywhere on stock's path, and none is here.
//!
//! The memory is the M33 side's (`0x2320_0000`): one stretch that leads back to itself, then
//! 240 ms of 16-bit samples.

use core::fmt;

use crate::mic::{self, Bus};
use crate::probe::Word;

pub const UNIT: u32 = 0x5013_0000;
/// The unit's interrupt line; its interrupt bits are written only while that line is off here.
pub const UNIT_IRQ: u16 = 29;
pub const STRETCH: u32 = 0x2320_0000;
pub const RING: u32 = STRETCH + 16;
/// Samples in the ring: 240 ms.
pub const SAMPLES: u32 = 3840;

const CLEAR_TC: u32 = UNIT + 0x008;
const CLEAR_ERR: u32 = UNIT + 0x010;
const RAW_ERR: u32 = UNIT + 0x018;
const UNIT_CONFIG: u32 = UNIT + 0x030;
const ENABLE: u32 = 1;
const ACTIVE: u32 = 1 << 17;
const HALT: u32 = 1 << 18;
const LEVEL: u32 = mic::CODEC + 0x714;
const FLAGS: u32 = mic::CODEC + 0x70C;
/// The FIFO holds eight and asks at four: more than this waiting and nothing is taking them.
const LEVEL_MOST: u32 = 6;

const fn channel_words(channel: u8) -> u32 {
    UNIT + 0x100 + 0x20 * channel as u32
}

/// One stage of the try: the asking line and the unit's channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stage {
    pub line: u8,
    pub channel: u8,
}

pub const STAGES: [Stage; 3] = [Stage { line: 6, channel: 0 }, Stage { line: 7, channel: 0 }, Stage { line: 6, channel: 1 }];

pub const fn control(samples: u32, last: bool) -> u32 {
    0x0824_9000 | (samples & 0xFFF) | if last { 1 << 31 } else { 0 }
}

/// The channel's configuration without its enable bit.
pub const fn config(line: u8, interrupts: bool) -> u32 {
    ((line as u32) << 1) | (2 << 11) | (1 << 19) | if interrupts { 0xC000 } else { 0 }
}

/// The unit as it was before the open, for putting back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub unit: u32,
    pub configs: [u32; 8],
}

/// Stock's open. `None`, with nothing written, if a word did not answer.
pub fn open(bus: &mut impl Bus) -> Option<Found> {
    let unit = bus.read(UNIT_CONFIG)?;
    let mut configs = [0u32; 8];
    for (channel, config) in configs.iter_mut().enumerate() {
        *config = bus.read(channel_words(channel as u8) + 0x10)?;
    }
    for channel in 0..8 {
        bus.write(channel_words(channel) + 0x10, 0);
    }
    bus.write(CLEAR_TC, 0xFFFF_FFFF);
    bus.write(CLEAR_ERR, 0xFFFF_FFFF);
    bus.write(UNIT_CONFIG, (unit & !0x800F_F006) | 9);
    Some(Found { unit, configs })
}

/// The unit as it was found. After [`stop`].
pub fn close(bus: &mut impl Bus, found: &Found) {
    bus.write(UNIT_CONFIG, found.unit);
    for (channel, config) in found.configs.iter().enumerate() {
        bus.write(channel_words(channel as u8) + 0x10, *config);
    }
}

/// Stop the channel as stock does and clear its enable bit in the unit. Writes nothing if the
/// channel does not answer.
pub fn stop(bus: &mut impl Bus, channel: u8) {
    let config = channel_words(channel) + 0x10;
    if bus.modify(config, 0, HALT).is_none() {
        return;
    }
    for _ in 0..50 {
        match bus.read(config) {
            Some(word) if word & ACTIVE != 0 => bus.wait_us(10),
            _ => break,
        }
    }
    let _ = bus.modify(config, ENABLE, 0);
    bus.write(CLEAR_TC, 1 << channel);
    bus.write(CLEAR_ERR, 1 << channel);
    let _ = bus.modify(config, HALT, 0);
    let _ = bus.modify(UNIT_CONFIG, 1 << (12 + channel), 0);
}

/// Whether the channel is running a transfer from the microphone: for the start after a reset.
pub fn ours(bus: &mut impl Bus, channel: u8) -> bool {
    let words = channel_words(channel);
    bus.read(words) == Some(mic::FIFO) && bus.read(words + 0x10).is_some_and(|word| word & ENABLE != 0)
}

/// How many samples into the ring the channel has got.
pub fn position(bus: &mut impl Bus, channel: u8) -> Option<u32> {
    let at = bus.read(channel_words(channel) + 4)?.wrapping_sub(RING);
    (at % 2 == 0 && at / 2 <= SAMPLES).then_some(at / 2 % SAMPLES)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pending,
    Delivers,
    /// A word of the unit or the codec did not answer.
    Silent,
    /// The M33 side's memory did not keep what was written.
    Memory,
    Nothing,
    UnitError,
    Full,
    Overflowed,
    Rate,
    Flat,
}

impl Verdict {
    pub const fn words(self) -> &'static str {
        match self {
            Verdict::Pending => "not judged",
            Verdict::Delivers => "DELIVERS",
            Verdict::Silent => "no: a word did not answer",
            Verdict::Memory => "no: the ring's memory did not hold",
            Verdict::Nothing => "no: nothing moved",
            Verdict::UnitError => "no: the unit reported an error",
            Verdict::Full => "no: the FIFO stayed full",
            Verdict::Overflowed => "no: the FIFO overflowed",
            Verdict::Rate => "no: not 16,000 samples a second",
            Verdict::Flat => "no: every sample the same",
        }
    }
}

/// One stage as it went, for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub stage: Stage,
    /// `+0x30` read back after the channel's enable bit was set.
    pub unit: Option<u32>,
    /// The FIFO's flags before the codec was started.
    pub flags_before: u32,
    /// The FIFO's level and flags words at each look.
    pub looks: [(u32, u32); 4],
    pub position: u32,
    pub rate: u32,
    pub verdict: Verdict,
    moved: u32,
    first: (u32, u32),
    last_us: u32,
}

impl Run {
    pub const fn new(stage: Stage) -> Self {
        Self {
            stage,
            unit: None,
            flags_before: 0,
            looks: [(0, 0); 4],
            position: 0,
            rate: 0,
            verdict: Verdict::Pending,
            moved: 0,
            first: (0, 0),
            last_us: 0,
        }
    }

    /// Take the channel and arm it, the codec not yet started: the enable bit, the ring's first
    /// and last words tried, the stretch, then the channel's words in stock's order. `false`,
    /// with the verdict set, if it could not be; [`stop`] is safe after either.
    pub fn arm(&mut self, bus: &mut impl Bus, interrupts: bool) -> bool {
        self.verdict = Verdict::Silent;
        let channel = self.stage.channel;
        if bus.modify(UNIT_CONFIG, 0, 1 << (12 + channel)).is_none() {
            return false;
        }
        self.unit = bus.read(UNIT_CONFIG);
        let control = control(SAMPLES, interrupts);
        let memory = [
            (RING, 0x5A5A_A5A5),
            (RING + 2 * SAMPLES - 4, 0xA5A5_5A5A),
            (STRETCH, mic::FIFO),
            (STRETCH + 4, RING),
            (STRETCH + 8, STRETCH),
            (STRETCH + 12, control),
        ];
        for (at, value) in memory {
            if bus.read(at).is_none() {
                return false;
            }
            bus.write(at, value);
            if bus.read(at) != Some(value) {
                self.verdict = Verdict::Memory;
                return false;
            }
        }
        // Nothing of the test is left where the samples go.
        bus.write(RING, 0);
        bus.write(RING + 2 * SAMPLES - 4, 0);
        let words = channel_words(channel);
        if bus.modify(UNIT + 0x210 + 0x20 * channel as u32, 3, 0).is_none() {
            return false;
        }
        bus.write(CLEAR_TC, 1 << channel);
        bus.write(CLEAR_ERR, 1 << channel);
        bus.write(words, mic::FIFO);
        bus.write(words + 4, RING);
        bus.write(words + 8, STRETCH);
        bus.write(words + 0xC, control);
        let config = config(self.stage.line, interrupts);
        bus.write(words + 0x10, config);
        bus.write(words + 0x10, config | ENABLE);
        self.flags_before = bus.read(FLAGS).unwrap_or(0);
        self.verdict = Verdict::Pending;
        true
    }

    /// One of the four looks while the codec runs, `us` being the time now.
    pub fn look(&mut self, bus: &mut impl Bus, n: usize, us: u32) {
        let (Some(at), Some(level), Some(flags)) = (position(bus, self.stage.channel), bus.read(LEVEL), bus.read(FLAGS)) else {
            self.verdict = Verdict::Silent;
            return;
        };
        self.moved += (at + SAMPLES - self.position) % SAMPLES;
        self.position = at;
        self.looks[n] = (level, flags);
        if n == 0 {
            self.first = (us, self.moved);
        }
        self.last_us = us;
    }

    /// After the looks: accepted only at the microphone's rate, with sound that varies, no
    /// error, the FIFO kept low and no overflow that was not there before.
    pub fn judge(&mut self, bus: &mut impl Bus) {
        let span = self.last_us.wrapping_sub(self.first.0);
        self.rate = ((self.moved - self.first.1) as u64 * 1_000_000 / span.max(1) as u64) as u32;
        if self.verdict != Verdict::Pending {
            return;
        }
        let error = bus.read(RAW_ERR).is_none_or(|word| word & (1 << self.stage.channel) != 0);
        let first = bus.read(RING);
        let varies = (1..self.moved.min(256) / 2).any(|at| bus.read(RING + 4 * at) != first);
        self.verdict = if self.moved == 0 {
            Verdict::Nothing
        } else if error {
            Verdict::UnitError
        } else if self.looks.iter().any(|look| look.0 & 0xF > LEVEL_MOST) {
            Verdict::Full
        } else if self.looks.iter().any(|look| look.1 & !self.flags_before & 1 != 0) {
            Verdict::Overflowed
        } else if !(15_200..=16_800).contains(&self.rate) {
            Verdict::Rate
        } else if !varies {
            Verdict::Flat
        } else {
            Verdict::Delivers
        };
    }
}

impl fmt::Display for Run {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {} channel {}, unit+30={} with its enable bit: {} samples/s, position {}, 714/70C",
            self.stage.line,
            self.stage.channel,
            Word(self.unit),
            self.rate,
            self.position
        )?;
        for look in self.looks {
            write!(f, " {:02X}/{:03X}", look.0 & 0xFF, look.1 & 0xFFF)?;
        }
        write!(f, " (70C before {:03X}): {}", self.flags_before & 0xFFF, self.verdict.words())
    }
}

/// What has become of the try, kept where a warm reset does not lose it and a cold start does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tried {
    Never,
    /// Being tried: found after a reset, the try is what cut the start short.
    Trying,
    /// No stage delivered, or a try was cut short: the timer reads until the next cold start.
    Parked,
    /// This stage (0 to 2) delivered.
    Good(u8),
}

const TRIED_MARK: u32 = 0x444D_4A00;

impl Tried {
    pub const fn pack(self) -> u32 {
        TRIED_MARK
            | match self {
                Tried::Never => 0,
                Tried::Trying => 1,
                Tried::Parked => 2,
                Tried::Good(stage) => 4 + (stage & 3) as u32,
            }
    }

    /// Anything that is not the note reads as never.
    pub const fn unpack(word: u32) -> Self {
        match word ^ TRIED_MARK {
            1 => Tried::Trying,
            2 => Tried::Parked,
            state @ 4..=6 => Tried::Good(state as u8 - 4),
            _ => Tried::Never,
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::collections::BTreeMap;
    use std::format;
    use std::vec::Vec;

    #[derive(Default)]
    struct Words {
        held: BTreeMap<u32, u32>,
        writes: Vec<(u32, u32)>,
        /// The M33 side's memory is not there.
        no_memory: bool,
    }

    impl Bus for Words {
        fn read(&mut self, addr: u32) -> Option<u32> {
            Some(self.held.get(&addr).copied().unwrap_or(0))
        }
        fn write(&mut self, addr: u32, value: u32) {
            self.writes.push((addr, value));
            if !(self.no_memory && addr >= STRETCH) {
                self.held.insert(addr, value);
            }
        }
        fn wait_us(&mut self, _us: u32) {}
    }

    /// The unit as io-local finds it.
    fn found() -> Words {
        let mut words = Words::default();
        words.held.insert(UNIT_CONFIG, 0x800F_F000);
        words
    }

    #[test]
    fn the_words_are_stocks() {
        assert_eq!(control(3840, true), 0x8824_9F00);
        assert_eq!(control(3840, false), 0x0824_9F00);
        assert_eq!(config(6, true) | 1, 0x0008_D00D);
        assert_eq!(config(7, true) | 1, 0x0008_D00F);
        assert_eq!(config(6, false) | 1, 0x0008_100D);
        assert!(RING + 2 * SAMPLES <= 0x2326_0000 && SAMPLES <= 0xFFF);
    }

    #[test]
    fn a_channel_is_taken_with_its_enable_bit_and_given_back_without_it() {
        for stage in STAGES {
            let mut bus = found();
            let was = open(&mut bus).unwrap();
            assert_eq!(bus.held[&UNIT_CONFIG], 9);
            let mut run = Run::new(stage);
            assert!(run.arm(&mut bus, true));
            assert_eq!(run.unit, Some(9 | 1 << (12 + stage.channel)));
            let words = channel_words(stage.channel);
            assert_eq!(bus.held[&words], mic::FIFO);
            assert_eq!(bus.held[&(words + 4)], RING);
            assert_eq!(bus.held[&(words + 8)], STRETCH);
            // The configuration last, and its enable bit by a write of its own.
            let last: Vec<_> = bus.writes[bus.writes.len() - 2..].to_vec();
            assert_eq!(last, [(words + 0x10, config(stage.line, true)), (words + 0x10, config(stage.line, true) | 1)]);
            assert!(ours(&mut bus, stage.channel));
            stop(&mut bus, stage.channel);
            assert_eq!(bus.held[&UNIT_CONFIG], 9);
            assert_eq!(bus.held[&(words + 0x10)] & (ENABLE | HALT), 0);
            assert!(!ours(&mut bus, stage.channel));
            close(&mut bus, &was);
            assert_eq!(bus.held[&UNIT_CONFIG], 0x800F_F000);
        }
    }

    #[test]
    fn memory_that_does_not_hold_stops_the_stage_before_the_channel_is_armed() {
        let mut bus = found();
        bus.no_memory = true;
        open(&mut bus).unwrap();
        let mut run = Run::new(STAGES[0]);
        assert!(!run.arm(&mut bus, true));
        assert_eq!(run.verdict, Verdict::Memory);
        assert_eq!(bus.held.get(&(channel_words(0) + 0x10)).copied().unwrap_or(0) & ENABLE, 0);
    }

    /// Four looks 50 ms apart with the channel `per_look` samples further each time.
    fn looked(bus: &mut Words, per_look: u32, level: u32, flags: u32) -> Run {
        open(bus).unwrap();
        let mut run = Run::new(STAGES[0]);
        assert!(run.arm(bus, false));
        bus.held.insert(LEVEL, level);
        bus.held.insert(FLAGS, flags);
        for n in 0..4 {
            let at = (n as u32 + 1) * per_look % SAMPLES;
            bus.held.insert(channel_words(0) + 4, RING + 2 * at);
            run.look(bus, n, 1_000_000 + 50_000 * n as u32);
        }
        run.judge(bus);
        run
    }

    #[test]
    fn only_sound_at_the_microphones_rate_is_accepted() {
        let sound = |bus: &mut Words| {
            for at in 0..64 {
                bus.held.insert(RING + 4 * at, at * 0x0101_0003);
            }
        };
        let mut bus = found();
        sound(&mut bus);
        let run = looked(&mut bus, 800, 0x04, 0);
        assert_eq!((run.rate, run.verdict), (16_000, Verdict::Delivers));
        // What the run on the glasses showed: nothing moved, the FIFO full, an overflow.
        let run = looked(&mut found(), 0, 0x08, 1);
        assert_eq!((run.rate, run.position, run.verdict), (0, 0, Verdict::Nothing));
        let line = format!("{}", run);
        assert!(line.contains("line 6 channel 0, unit+30=00001009") && line.contains(" 08/001") && line.ends_with("no: nothing moved"), "{line}");
        // The right rate and nothing in it; another port's rate; a FIFO left to fill; an overflow.
        assert_eq!(looked(&mut found(), 800, 0x04, 0).verdict, Verdict::Flat);
        let mut bus = found();
        sound(&mut bus);
        assert_eq!(looked(&mut bus, 2400, 0x04, 0).verdict, Verdict::Rate);
        assert_eq!(looked(&mut bus, 800, 0x08, 0).verdict, Verdict::Full);
        assert_eq!(looked(&mut bus, 800, 0x04, 1).verdict, Verdict::Overflowed);
        bus.held.insert(RAW_ERR, 1);
        assert_eq!(looked(&mut bus, 800, 0x04, 0).verdict, Verdict::UnitError);
    }

    #[test]
    fn the_note_is_only_believed_with_its_mark() {
        for tried in [Tried::Never, Tried::Trying, Tried::Parked, Tried::Good(0), Tried::Good(2)] {
            assert_eq!(Tried::unpack(tried.pack()), tried);
        }
        assert_eq!(Tried::unpack(0), Tried::Never);
        assert_eq!(Tried::unpack(0xFFFF_FFFF), Tried::Never);
        // The note of the tries before this one is not this one's.
        assert_eq!(Tried::unpack(0x444D_4803), Tried::Never);
    }
}
