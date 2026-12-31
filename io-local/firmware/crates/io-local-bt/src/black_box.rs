//! The last few things that happened to the glasses, kept so that the next start can say how
//! the run before it ended. The device's log lives in memory and goes with the very resets that
//! follow a failure.
//!
//! An event is one word: when (seconds since the start), what, and one byte more. Nothing else
//! can be put in: no text, names, addresses or places. [`Events`] is the list, kept by the
//! firmware (`black_box.rs` there) in memory that survives a warm restart and, now and then
//! ([`ChipPace`]), as one value of the saved settings, which survives everything.

use core::fmt::{self, Write};

/// How many are kept in memory, and how many of the newest go to the storage chip.
pub const KEPT: usize = 32;
pub const ON_CHIP: usize = 15;
/// The value on the storage chip: a version, how many, two bytes of nothing, and the events.
pub const VALUE_BYTES: usize = 4 + 4 * ON_CHIP;
/// The list in memory: [`MAGIC`] and the count, a sum, and the events.
pub const WORDS: usize = 2 + KEPT;
/// Of the run before, carried into the new list, so that a second restart soon after does not
/// lose it.
pub const CARRIED: usize = 10;

/// Dalla 2 il bit più alto dell'evento dice che è della seconda fila di numeri (da 16 in poi), e i secondi hanno un bit in meno.
const VERSION: u8 = 2;
const MAGIC: u32 = 0x4242_5900; // "BBY" + count
/// Come si scrivevano prima: si leggono ancora, coi secondi portati alla misura di adesso.
const VERSION_PRIMA: u8 = 1;
const MAGIC_PRIMA: u32 = 0x4242_5800; // "BBX" + count
const SECONDA_FILA: u32 = 1 << 31;
/// I secondi si fermano qui: sei giorni.
const FERMI_S: u32 = 0x7_FFFF;

/// Un evento scritto da una versione di prima.
const fn di_prima(word: u32) -> u32 {
    if word & SECONDA_FILA != 0 { FERMI_S << 12 | word & 0xFFF } else { word }
}

/// What happened. The numbers are written to the storage chip: never use one for another thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum What {
    /// A step of the extra memory's trial that touches the memory. More: the step times 16, and
    /// 1 begun, 2 done, 3 failed, 4 stopped. (With 0 there the word is no event at all.)
    Memory = 0,
    /// The glasses started. More: why, as the boot record had it (0xFF: that memory was lost).
    Started = 1,
    LinkUp = 2,
    /// More: the reason the controller gave.
    LinkLost = 3,
    /// The controller may sleep between its events, or stays awake again.
    SleepOn = 4,
    SleepOff = 5,
    /// It stays awake until the next start. More: the reason of the lost link, or 0.
    SleepGivenUp = 6,
    /// The controller did not answer. More: how many times running.
    Silent = 7,
    /// The watch's steps. More: 1 it helped, 0 not.
    AdvertisedAfresh = 8,
    ControllerAfresh = 9,
    /// The watch restarts the glasses. More: how many times running.
    RadioRestart = 10,
    /// It would have. More: 1 the boot latch is not set, 2 too many already.
    RestartRefused = 11,
    Resting = 12,
    Awake = 13,
    /// The radio did not come up at the start.
    RadioFailed = 14,
    /// Restarted on purpose (from the phone).
    RestartAsked = 15,
    /// Il chip grafico non ha finito un fotogramma. More: il genere (`GpuError::genere`) per 16, e cosa si disegnava
    /// ([`DISEGNO`]).
    PictureError = 16,
    /// Tre di fila: si spegne e riaccende tutto il disegno. More: la volta.
    PictureAgain = 17,
    /// L'immagine è tornata. More: con quanto è semplice il disegno.
    PictureBack = 18,
    /// Gli occhiali si riavviano per l'immagine. More: la volta.
    PictureRestart = 19,
    /// Servirebbe, ma no. More: 1 ripartirebbe il sistema di fabbrica, 2 già fatto troppe volte.
    PictureRefused = 20,
    /// Chi disegna non si fa più vivo. More: il punto dove è rimasto.
    PictureStalled = 21,
    /// I pannelli non hanno preso un fotogramma. More: quale errore del pannello.
    PanelError = 22,
}

/// Cosa c'era sulla lente quando il chip si è fermato: un bit per ognuna.
pub const DISEGNO: [&str; 4] = ["right eye", "hold ring", "page change", "banner or panel"];

impl What {
    fn from_code(code: u8) -> Option<Self> {
        const ALL: [What; 22] = [
            What::Started, What::LinkUp, What::LinkLost, What::SleepOn, What::SleepOff, What::SleepGivenUp, What::Silent,
            What::AdvertisedAfresh, What::ControllerAfresh, What::RadioRestart, What::RestartRefused, What::Resting, What::Awake,
            What::RadioFailed, What::RestartAsked, What::PictureError, What::PictureAgain, What::PictureBack, What::PictureRestart,
            What::PictureRefused, What::PictureStalled, What::PanelError,
        ];
        ALL.get(usize::from(code).wrapping_sub(1)).copied()
    }

    /// Whether it is worth a page of the storage chip by itself. The others go along.
    fn worth_saving(self, more: u8) -> bool {
        match self {
            // Saved at once, by itself.
            Self::Memory => false,
            Self::LinkUp | Self::SleepOff | Self::Resting | Self::Awake => false,
            Self::LinkLost => crate::radio_watch::lost_to_sleep(more),
            _ => true,
        }
    }
}

/// One event: la fila dei numeri nel bit più alto, seconds in 19 bits (they stop at six days), what in 4, more in 8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event(pub u32);

impl Event {
    pub const fn new(at_s: u32, what: What, more: u8) -> Self {
        let at_s = if at_s > FERMI_S { FERMI_S } else { at_s };
        let what = what as u32;
        Self((what >> 4) << 31 | at_s << 12 | (what & 0xF) << 8 | more as u32)
    }

    pub fn what(self) -> Option<What> {
        match (self.0 >> 8) as u8 & 0xF | ((self.0 & SECONDA_FILA != 0) as u8) << 4 {
            0 if self.0 as u8 != 0 => Some(What::Memory),
            code => What::from_code(code),
        }
    }
}

impl Event {
    pub const fn at_s(self) -> u32 {
        self.0 >> 12 & FERMI_S
    }
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let more = self.0 as u8;
        write!(f, "{}s ", self.at_s())?;
        match self.what() {
            Some(What::Started) => f.write_str(match more {
                0 => "STARTED (after a plain restart)",
                1 => "STARTED (after a panic)",
                2..=5 => "STARTED (after a fault)",
                6 => "STARTED (after the watchdog)",
                9 | 10 => "STARTED (after an update)",
                0xFF => "STARTED (after a full reset or no power)",
                _ => "STARTED (after some other end)",
            }),
            Some(What::LinkUp) => f.write_str("link up"),
            Some(What::LinkLost) => write!(f, "link lost 0x{more:02X}"),
            Some(What::SleepOn) => f.write_str("radio sleep on"),
            Some(What::SleepOff) => f.write_str("radio sleep off"),
            Some(What::SleepGivenUp) => write!(f, "radio sleep given up 0x{more:02X}"),
            Some(What::Silent) => write!(f, "controller silent x{more}"),
            Some(What::AdvertisedAfresh) => write!(f, "advertising afresh ok={more}"),
            Some(What::ControllerAfresh) => write!(f, "controller afresh ok={more}"),
            Some(What::RadioRestart) => write!(f, "RESTART for the radio, no. {more}"),
            Some(What::RestartRefused) => write!(f, "restart for the radio refused ({more})"),
            Some(What::Resting) => f.write_str("resting"),
            Some(What::Awake) => f.write_str("awake"),
            Some(What::RadioFailed) => f.write_str("radio did not start"),
            Some(What::RestartAsked) => f.write_str("restart asked for"),
            Some(What::Memory) => write!(
                f,
                "extra memory step {} {}",
                more >> 4,
                match more & 0xF {
                    1 => "BEGUN",
                    2 => "done",
                    3 => "failed",
                    5 => "WAITS",
                    6 => "done, NOT KEPT",
                    _ => "stopped",
                }
            ),
            Some(What::PictureError) => {
                f.write_str("IMAGE ERROR: ")?;
                f.write_str(match more >> 4 {
                    1 => "gpu clock",
                    2 => "gpu id",
                    3 => "gpu reset",
                    4 => "gpu did not finish",
                    5 => "gpu refused a command",
                    6 => "gpu bus",
                    7 => "too many commands",
                    8 => "gpu taken",
                    _ => "?",
                })?;
                for (n, cosa) in DISEGNO.iter().enumerate() {
                    if more >> n & 1 == 1 {
                        write!(f, ", {cosa}")?;
                    }
                }
                Ok(())
            }
            Some(What::PictureAgain) => write!(f, "image off and on again, no. {more}"),
            Some(What::PictureBack) => write!(f, "image back (simple {more})"),
            Some(What::PictureRestart) => write!(f, "RESTART for the image, no. {more}"),
            Some(What::PictureRefused) => write!(f, "restart for the image refused ({more})"),
            Some(What::PictureStalled) => write!(f, "IMAGE STUCK at {more}"),
            Some(What::PanelError) => write!(f, "PANEL ERROR {more}"),
            None => f.write_char('?'),
        }
    }
}

/// The newest events, oldest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Events {
    n: usize,
    list: [u32; KEPT],
}

impl Default for Events {
    fn default() -> Self {
        Self::new()
    }
}

impl Events {
    pub const fn new() -> Self {
        Self { n: 0, list: [0; KEPT] }
    }

    pub fn iter(&self) -> impl Iterator<Item = Event> + '_ {
        self.list[..self.n].iter().map(|word| Event(*word))
    }

    pub const fn is_empty(&self) -> bool {
        self.n == 0
    }

    pub fn push(&mut self, event: Event) {
        if self.n == KEPT {
            self.list.copy_within(1.., 0);
            self.n -= 1;
        }
        self.list[self.n] = event.0;
        self.n += 1;
    }

    /// The end of the run before, put in front of what this one has so far, if there is room.
    pub fn carry(&mut self, before: &Events) {
        let take = before.n.min(CARRIED).min(KEPT - self.n);
        self.list.copy_within(..self.n, take);
        self.list[..take].copy_from_slice(&before.list[before.n - take..before.n]);
        self.n += take;
    }

    fn sum(&self) -> u32 {
        self.list[..self.n].iter().fold(0x1D0C_4B1Du32 ^ self.n as u32, |sum, word| sum.rotate_left(5).wrapping_add(*word))
    }

    pub fn to_words(&self) -> [u32; WORDS] {
        let mut words = [0; WORDS];
        words[0] = MAGIC | self.n as u32;
        words[1] = self.sum();
        words[2..].copy_from_slice(&self.list);
        words
    }

    /// `None` for anything that is not a whole list: that memory comes up with noise.
    pub fn from_words(words: &[u32; WORDS]) -> Option<Self> {
        let n = (words[0] & 0xFF) as usize;
        if (words[0] & !0xFF != MAGIC && words[0] & !0xFF != MAGIC_PRIMA) || n > KEPT {
            return None;
        }
        let mut events = Self::new();
        events.n = n;
        events.list[..n].copy_from_slice(&words[2..2 + n]);
        let intera = events.sum() == words[1];
        if words[0] & !0xFF == MAGIC_PRIMA {
            events.list[..n].iter_mut().for_each(|word| *word = di_prima(*word));
        }
        intera.then_some(events)
    }

    /// The newest, for the storage chip, which has a checksum of its own.
    pub fn to_value(&self) -> [u8; VALUE_BYTES] {
        let mut value = [0; VALUE_BYTES];
        let n = self.n.min(ON_CHIP);
        (value[0], value[1]) = (VERSION, n as u8);
        for (out, word) in value[4..].chunks_exact_mut(4).zip(&self.list[self.n - n..self.n]) {
            out.copy_from_slice(&word.to_le_bytes());
        }
        value
    }

    pub fn from_value(value: &[u8]) -> Option<Self> {
        if value.len() != VALUE_BYTES || !matches!(value[0], VERSION | VERSION_PRIMA) || value[1] as usize > ON_CHIP {
            return None;
        }
        let mut events = Self::new();
        for word in value[4..].chunks_exact(4).take(value[1] as usize) {
            let word = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
            events.push(Event(if value[0] == VERSION_PRIMA { di_prima(word) } else { word }));
        }
        Some(events)
    }

    /// As lines of the log, three events to a line.
    pub fn say(&self, mut line: impl FnMut(&str)) {
        for three in self.list[..self.n].chunks(3) {
            let mut text: heapless::String<192> = heapless::String::new();
            let _ = text.push_str("[LAST]");
            for (i, word) in three.iter().enumerate() {
                let _ = write!(text, "{}{}", if i == 0 { " " } else { "; " }, Event(*word));
            }
            line(&text);
        }
    }
}

/// How often the storage chip may be written for this: never in the first [`FIRST_S`] of a run,
/// once a minute at most whatever happens (so once a minute for each kind too), and out of
/// a store of [`MOST`] writes that gains one every two hours: 24 on the worst day. A page
/// is written each time, and a block of 63 pages is erased for every 63rd.
#[derive(Debug, Clone, Copy)]
pub struct ChipPace {
    owed: bool,
    last_s: Option<u32>,
    left: u8,
    gained_s: u32,
}

pub const FIRST_S: u32 = 80;
const EVERY_S: u32 = 60;
pub const MOST: u8 = 12;
const GAIN_S: u32 = 2 * 3_600;
/// Prima di così dopo un'altra scrittura non si scrive neanche quello che ha fretta.
const SUBITO_S: u32 = 5;

impl ChipPace {
    /// `left`: what the run before had left, if that is known.
    pub const fn new(left: u8) -> Self {
        Self { owed: false, last_s: None, left: if left > MOST { MOST } else { left }, gained_s: 0 }
    }

    pub fn noted(&mut self, event: Event) {
        self.owed |= event.what().is_some_and(|what| what.worth_saving(event.0 as u8));
    }

    pub const fn left(&self) -> u8 {
        self.left
    }

    /// Un guasto da scrivere adesso, senza aspettare il minuto: dopo, chi porta gli occhiali li spegne tenendo premuta la
    /// corona e la memoria si perde. Esce dallo stesso conto delle altre scritture, quindi il chip non si consuma di più;
    /// l'ultima si lascia a chi non ha fretta. Prima di [`FIRST_S`] il chip non si tocca.
    pub fn subito(&mut self, now_s: u32) -> bool {
        if self.left < 2 || now_s < FIRST_S || self.last_s.is_some_and(|last| now_s - last < SUBITO_S) {
            return false;
        }
        self.owed = false;
        self.last_s = Some(now_s);
        self.left -= 1;
        true
    }

    /// Whether to write now. Saying yes counts it.
    pub fn due(&mut self, now_s: u32) -> bool {
        while now_s.wrapping_sub(self.gained_s) >= GAIN_S {
            self.gained_s += GAIN_S;
            self.left = (self.left + 1).min(MOST);
        }
        if !self.owed || self.left == 0 || now_s < FIRST_S || self.last_s.is_some_and(|last| now_s - last < EVERY_S) {
            return false;
        }
        self.owed = false;
        self.last_s = Some(now_s);
        self.left -= 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::{String, ToString};
    use std::vec::Vec;

    fn filled(n: u32) -> Events {
        let mut events = Events::new();
        for i in 0..n {
            events.push(Event::new(i, What::LinkLost, i as u8));
        }
        events
    }

    #[test]
    fn the_list_keeps_the_newest_in_order() {
        let events = filled(100);
        let at: Vec<u32> = events.iter().map(|e| e.at_s()).collect();
        assert_eq!(at, (68..100).collect::<Vec<_>>());
    }

    #[test]
    fn it_comes_back_from_memory_whole_or_not_at_all() {
        for n in [0, 1, 31, 32, 50] {
            let events = filled(n);
            let words = events.to_words();
            assert_eq!(Events::from_words(&words), Some(events));
            if n > 0 {
                for at in 0..3 {
                    let mut bad = words;
                    bad[at] ^= 0x10;
                    assert_eq!(Events::from_words(&bad), None, "{n} {at}");
                }
            }
        }
        assert_eq!(Events::from_words(&[0; WORDS]), None);
        assert_eq!(Events::from_words(&[0xFFFF_FFFF; WORDS]), None);
        assert_eq!(Events::from_words(&[0x5A5A_1234; WORDS]), None);
    }

    #[test]
    fn the_value_for_the_chip_fits_and_holds_the_newest() {
        assert!(VALUE_BYTES <= 64);
        let back = Events::from_value(&filled(40).to_value()).unwrap();
        assert_eq!(back.iter().map(|e| e.at_s()).collect::<Vec<_>>(), (25..40).collect::<Vec<_>>());
        assert_eq!(Events::from_value(&filled(2).to_value()), Some(filled(2)));
        assert_eq!(Events::from_value(&[]), None);
        assert_eq!(Events::from_value(&[0; VALUE_BYTES]), None);
        assert_eq!(Events::from_value(&[0xFF; VALUE_BYTES]), None);
    }

    #[test]
    fn the_end_of_the_run_before_goes_in_front() {
        let mut now = Events::new();
        now.push(Event::new(0, What::Started, 0xFF));
        now.carry(&filled(32));
        assert_eq!(now.n, 1 + CARRIED);
        assert_eq!(now.iter().next(), Some(Event::new(22, What::LinkLost, 22)));
        assert_eq!(now.iter().last(), Some(Event::new(0, What::Started, 0xFF)));
        let mut full = filled(32);
        full.carry(&filled(5));
        assert_eq!(full, filled(32));
    }

    #[test]
    fn it_reads_as_a_story() {
        let mut events = Events::new();
        events.push(Event::new(0, What::Started, 0));
        events.push(Event::new(612, What::SleepOn, 0));
        events.push(Event::new(640, What::LinkLost, 8));
        events.push(Event::new(99_999_999, What::RadioRestart, 1));
        let mut said: Vec<String> = Vec::new();
        events.say(|line| said.push(line.to_string()));
        assert_eq!(said, [
            "[LAST] 0s STARTED (after a plain restart); 612s radio sleep on; 640s link lost 0x08",
            "[LAST] 524287s RESTART for the radio, no. 1",
        ]);
    }

    #[test]
    fn every_kind_has_words_and_its_own_number() {
        for code in 1..=22u8 {
            let what = What::from_code(code).unwrap();
            assert_eq!(what as u8, code);
            let event = Event::new(5, what, if what == What::PictureError { 0x47 } else { 7 });
            assert_eq!(event.what(), Some(what));
            assert!(!event.to_string().contains('?'));
        }
        assert_eq!(Event(0).what(), None);
        assert_eq!(Event::new(9, What::Memory, 0x31).what(), Some(What::Memory));
        assert_eq!(Event::new(9, What::Memory, 0x31).to_string(), "9s extra memory step 3 BEGUN");
        assert_eq!(Event::new(99, What::Memory, 0x56).to_string(), "99s extra memory step 5 done, NOT KEPT");
        assert_eq!(Event::new(99, What::Memory, 0x42).to_string(), "99s extra memory step 4 done");
        // I guasti dell'immagine: cosa e mentre si disegnava cosa.
        let guasto = Event::new(120, What::PictureError, 4 << 4 | 0b0011);
        assert_eq!(guasto.to_string(), "120s IMAGE ERROR: gpu did not finish, right eye, hold ring");
        assert_eq!(Event::new(121, What::PictureRestart, 1).to_string(), "121s RESTART for the image, no. 1");
        // The longest line fits.
        let mut events = Events::new();
        for _ in 0..3 {
            events.push(Event::new(u32::MAX, What::Started, 0xFF));
        }
        events.say(|line| assert_eq!(line.matches("no power)").count(), 3));
    }

    #[test]
    fn quello_che_ha_scritto_la_versione_di_prima_si_legge_ancora() {
        // Dodici giorni e un link perso, come li scriveva: secondi in venti bit.
        let prima = [0xF_FFFFu32 << 12 | 3 << 8 | 0x13, 612 << 12 | 4 << 8];
        let mut value = [0u8; VALUE_BYTES];
        (value[0], value[1]) = (1, 2);
        value[4..8].copy_from_slice(&prima[0].to_le_bytes());
        value[8..12].copy_from_slice(&prima[1].to_le_bytes());
        let letti: Vec<String> = Events::from_value(&value).unwrap().iter().map(|e| e.to_string()).collect();
        assert_eq!(letti, ["524287s link lost 0x13", "612s radio sleep on"]);
        let mut events = Events::new();
        (events.n, events.list[0], events.list[1]) = (2, prima[0], prima[1]);
        let mut words = events.to_words();
        words[0] = 0x4242_5800 | 2;
        assert_eq!(Events::from_words(&words), Events::from_value(&value));
    }

    #[test]
    fn un_guasto_dell_immagine_va_sul_chip_subito_ma_dallo_stesso_conto() {
        let mut pace = ChipPace::new(MOST);
        assert!(!pace.subito(FIRST_S - 1));
        assert!(pace.subito(FIRST_S) && !pace.subito(FIRST_S + 4) && pace.subito(FIRST_S + 5));
        assert_eq!(pace.left(), MOST - 2);
        // Un guasto continuo non può consumare più di quello che c'è, e una resta.
        let quante = (100..7_000).filter(|now| pace.subito(*now)).count();
        assert_eq!((quante, pace.left()), (MOST as usize - 3, 1));
        pace.noted(Event::new(7_100, What::PictureRestart, 1));
        assert!(pace.due(7_100));
    }

    #[test]
    fn the_chip_is_written_seldom() {
        let bad = |s| Event::new(s, What::LinkLost, 8);
        let mut pace = ChipPace::new(MOST);
        assert!(!pace.due(1_000), "nothing to say");
        // Ordinary comings and goings are not worth a page.
        for what in [What::LinkUp, What::Resting, What::Awake, What::SleepOff] {
            pace.noted(Event::new(5, what, 0));
        }
        pace.noted(Event::new(5, What::LinkLost, 0x13));
        assert!(!pace.due(1_000));
        // Not in the first minute and more; then once a minute.
        let mut pace = ChipPace::new(MOST);
        pace.noted(bad(5));
        assert!(!pace.due(FIRST_S - 1));
        assert!(pace.due(FIRST_S));
        pace.noted(bad(FIRST_S));
        assert!(!pace.due(FIRST_S + 59));
        assert!(pace.due(FIRST_S + 60));
        assert!(!pace.due(FIRST_S + 200));
    }

    #[test]
    fn the_worst_day_is_twenty_four_pages() {
        let mut pace = ChipPace::new(200);
        let mut written = Vec::new();
        for now in 0..4 * 86_400u32 {
            pace.noted(Event::new(now, What::Silent, 3));
            if pace.due(now) {
                written.push(now);
            }
        }
        for from in &written {
            assert!(written.iter().filter(|at| (*from..from + 86_400).contains(*at)).count() <= 24);
        }
        // Nothing left from the run before: nothing for two hours.
        let mut pace = ChipPace::new(0);
        pace.noted(Event::new(0, What::Silent, 3));
        assert!(!pace.due(7_199));
        assert!(pace.due(7_200));
    }
}
