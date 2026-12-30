//! The messages that carry dashboards between Lens and the glasses, and the desk that takes
//! them: what is being sent, what is looked at while it is made, what is stored, and which one
//! is home.
//!
//! The desk touches neither the display nor the storage chip. Every call says in a [`Turn`] what
//! is to be done now, and [`Desk::work`] is given the chip when there is something to store or
//! fetch. So the firmware and the desktop simulator run the same rules.
//!
//! A message is `[1, 5, op, ..]` in the payload of the link's application channel; numbers are
//! little-endian. To the glasses, `op`:
//!
//! ```text
//! 1 List      part                      the state, and slots 1..4 (part 0) or 5..8 (part 1)
//! 2 Part      id index count total:2 bytes..   one piece of a dashboard, 440 bytes but the last
//! 3 Preview   id crc:4 page             show what was sent now; it is not stored
//! 4 Going     -                         the preview is still wanted
//! 5 Over      -                         it is not
//! 6 Store     id crc:4 slot             keep what was sent in slot 1..8
//! 7 Delete    slot
//! 8 Rename    slot length name..
//! 9 Use       slot                      make it home; 0 is the built-in one
//! ```
//!
//! From the glasses: `0x81` the state ([`Desk::state`]), `0x82` the answer to a message
//! ([`Answer`]). Parts that arrive are not answered.

use crate::{Layout, MAX_BYTES, NAME, Refused, Why, check, crc32, good_name, rename};

/// First two bytes of a payload: the version of the application channel, and whose it is.
pub const HEAD: [u8; 2] = [1, 5];
/// Which messages these are; goes up when the phone must know the difference.
pub const REVISION: u8 = 1;
pub const SLOTS: usize = 8;
pub const PART_BYTES: usize = 440;
/// The longest message from the glasses.
pub const MAX_REPLY: usize = 10 + 4 * 26;

pub const LIST: u8 = 1;
pub const PART: u8 = 2;
pub const PREVIEW: u8 = 3;
pub const GOING: u8 = 4;
pub const OVER: u8 = 5;
pub const STORE: u8 = 6;
pub const DELETE: u8 = 7;
pub const RENAME: u8 = 8;
pub const USE: u8 = 9;
pub const STATE: u8 = 0x81;
pub const ANSWER: u8 = 0x82;

/// A preview ends when the phone has said nothing for this long.
pub const PREVIEW_MS: u32 = 60_000;
/// A dashboard newly made home is no longer on trial once it has been drawn for this long.
pub const TRIAL_MS: u32 = 30_000;
/// Putting one eye's picture together may take this long, and this many times running longer,
/// before a dashboard is switched off. The built-in home takes 8 to 20 ms.
pub const SLOW_MS: u32 = 60;
pub const SLOW_TIMES: u8 = 5;

/// What became of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Result {
    Done = 0,
    /// The dashboard does not pass the check: see `why`.
    Refused = 1,
    /// Something is still being stored: ask again soon.
    Busy = 2,
    /// A part is missing or was damaged on the way: send it all again.
    Again = 3,
    /// There is nothing in that slot, or no such slot, or that is not a name.
    NoSuch = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    pub op: u8,
    /// Of the dashboard the message was about; 0 if about none.
    pub id: u8,
    pub result: Result,
    pub why: Option<Refused>,
}

impl Answer {
    pub fn encode(&self) -> [u8; 8] {
        let (why, widget) = self.why.map_or((0, u8::MAX), |refused| (refused.why as u8, refused.widget.unwrap_or(u8::MAX)));
        [HEAD[0], HEAD[1], ANSWER, self.op, self.id, self.result as u8, why, widget]
    }
}

/// How the choice of a stored dashboard stands; saved as this number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Trust {
    Fine = 0,
    /// New here: a start that finds this does not draw it again.
    Trying = 1,
    /// Switched off because of trouble. The built-in home is shown.
    Off = 2,
}

/// What the wearer is told, once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Say {
    StoppedTheGlasses,
    TooSlow,
    Unreadable,
    CrownHeld,
}

impl Say {
    pub const fn words(self) -> &'static str {
        match self {
            Self::StoppedTheGlasses => "Your dashboard stopped the glasses last time. The built-in one is back.",
            Self::TooSlow => "Your dashboard took too long to draw. The built-in one is back.",
            Self::Unreadable => "Your dashboard could not be read. The built-in one is back.",
            Self::CrownHeld => "The built-in dashboard is on until the next start.",
        }
    }
}

/// What the display is to show from now on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Show {
    #[default]
    AsItIs,
    /// [`Desk::held`], this page of it, while it is made.
    Preview(u8),
    PreviewOver,
    /// [`Desk::held`] as home.
    Chosen,
    BuiltIn,
}

/// What is to be done after a call, in this order: `save`, `show`, `say`, `tell`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Turn {
    /// The choice, to be saved now, before what it is about is drawn.
    pub save: Option<[u8; 2]>,
    pub show: Show,
    pub say: Option<Say>,
    /// The phone is told how things stand, if it is there.
    pub tell: bool,
}

/// What is known of a stored dashboard. No bytes: the slot is empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Info {
    pub len: u16,
    pub crc: u32,
    pub name: [u8; NAME],
}

impl Info {
    pub const EMPTY: Self = Self { len: 0, crc: 0, name: [0; NAME] };

    pub fn name(&self) -> &str {
        let end = self.name.iter().position(|&byte| byte == 0).unwrap_or(NAME);
        core::str::from_utf8(&self.name[..end]).unwrap_or("")
    }
}

/// Why something was not stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotKept {
    /// Not now, but soon: just started, an update, the chip in use.
    Later,
    /// Its place still holds sound the phone has not taken.
    OldSound,
    /// The chip does not take it, or may not be written.
    Never,
}

/// The place on the storage chip. Slots are counted from 0 here.
pub trait Keep {
    fn info(&mut self, slot: u8) -> Info;
    fn read(&mut self, slot: u8, out: &mut [u8; MAX_BYTES]) -> Option<usize>;
    /// Stores a dashboard, or empties the slot. Does a short step: `Ok(false)` is call again.
    fn put(&mut self, slot: u8, what: Option<(&str, &[u8])>) -> core::result::Result<bool, NotKept>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Job {
    Load,
    Save,
    Delete,
    Rename { fetched: bool },
}

pub struct Desk {
    held: [u8; MAX_BYTES],
    /// Of what is held: its length, and while it is being sent its id, parts, and those here.
    total: u16,
    id: u8,
    count: u8,
    got: u8,
    /// What is stored, as last looked at.
    infos: [Info; SLOTS],
    job: Option<(Job, u8)>,
    new_name: [u8; NAME],
    /// The last thing to be stored was not, and why.
    failed: Option<NotKept>,
    /// The dashboard that is home: 0 the built-in one, else a slot counted from 1.
    active: u8,
    trust: Trust,
    /// The built-in one is shown whatever is chosen, until something is chosen again.
    for_now: bool,
    drawn_since: Option<u32>,
    slow: u8,
    /// When the phone last said that the preview is wanted.
    preview: Option<u32>,
}

impl Default for Desk {
    fn default() -> Self {
        Self::new()
    }
}

fn number(bytes: &[u8]) -> u32 {
    bytes.iter().rev().fold(0, |sum, &byte| sum << 8 | byte as u32)
}

impl Desk {
    pub const fn new() -> Self {
        Self {
            held: [0; MAX_BYTES],
            total: 0,
            id: 0,
            count: 0,
            got: 0,
            infos: [Info::EMPTY; SLOTS],
            job: None,
            new_name: [0; NAME],
            failed: None,
            active: 0,
            trust: Trust::Fine,
            for_now: false,
            drawn_since: None,
            slow: 0,
            preview: None,
        }
    }

    /// What [`Show::Preview`] and [`Show::Chosen`] are about.
    pub fn held(&self) -> &[u8] {
        &self.held[..self.total as usize]
    }

    /// Whether [`Self::work`] has something to do.
    pub fn waits(&self) -> bool {
        self.job.is_some()
    }

    /// The dashboard that is home: 0 the built-in one.
    pub fn home(&self) -> u8 {
        if self.for_now || self.trust == Trust::Off { 0 } else { self.active }
    }

    pub fn info(&self, slot: u8) -> Option<&Info> {
        self.infos.get(slot.checked_sub(1)? as usize).filter(|info| info.len > 0)
    }

    /// The one after the one that is home, for a row in the settings that goes round them all.
    pub fn next(&self) -> u8 {
        (self.home() + 1..=SLOTS as u8).find(|&slot| self.info(slot).is_some()).unwrap_or(0)
    }

    fn saved(&self) -> Option<[u8; 2]> {
        Some([self.active, self.trust as u8])
    }

    /// At the start, with what was saved: the slots are looked at, and the chosen dashboard is
    /// fetched at the next [`Self::work`]. `hung`: the last run ended while one was drawn.
    pub fn start(&mut self, keep: &mut impl Keep, saved: [u8; 2], hung: bool) -> Turn {
        self.look(keep);
        self.active = if saved[0] as usize <= SLOTS { saved[0] } else { 0 };
        self.trust = match saved[1] {
            1 => Trust::Trying,
            2 => Trust::Off,
            _ => Trust::Fine,
        };
        if self.active == 0 || self.trust == Trust::Off {
            return Turn::default();
        }
        if hung || self.trust == Trust::Trying {
            self.trust = Trust::Off;
            return Turn { save: self.saved(), say: Some(Say::StoppedTheGlasses), ..Turn::default() };
        }
        self.job = Some((Job::Load, self.active - 1));
        Turn::default()
    }

    fn look(&mut self, keep: &mut impl Keep) {
        for slot in 0..SLOTS as u8 {
            self.infos[slot as usize] = keep.info(slot);
        }
    }

    /// Makes a stored dashboard home, or with 0 the built-in one.
    pub fn choose(&mut self, slot: u8) -> core::result::Result<Turn, Result> {
        if slot != 0 && self.info(slot).is_none() {
            return Err(Result::NoSuch);
        }
        if slot != 0 && self.job.is_some() {
            return Err(Result::Busy);
        }
        self.for_now = false;
        (self.slow, self.drawn_since) = (0, None);
        if slot == 0 {
            if matches!(self.job, Some((Job::Load, _))) {
                self.job = None;
            }
            (self.active, self.trust) = (0, Trust::Fine);
            return Ok(Turn { save: self.saved(), show: Show::BuiltIn, tell: true, ..Turn::default() });
        }
        self.forget();
        (self.active, self.trust) = (slot, Trust::Trying);
        self.job = Some((Job::Load, slot - 1));
        Ok(Turn::default())
    }

    /// The crown was held while the temples opened: the built-in home until the next start, or
    /// until one is chosen. Nothing is said if that is what is shown.
    pub fn built_in_for_now(&mut self) -> Turn {
        if self.home() == 0 && self.preview.is_none() {
            return Turn::default();
        }
        self.for_now = true;
        self.preview = None;
        Turn { show: Show::BuiltIn, say: Some(Say::CrownHeld), tell: true, ..Turn::default() }
    }

    /// Lets go of what was being sent: its room is needed.
    fn forget(&mut self) {
        (self.total, self.count, self.got) = (0, 0, 0);
    }

    /// Whether all of dashboard `id` is here, undamaged, and passes the check.
    fn whole(&self, id: u8, crc: u32) -> core::result::Result<(), (Result, Option<Refused>)> {
        if self.count == 0 || self.id != id || self.got != ((1u16 << self.count) - 1) as u8 || crc32(self.held()) != crc {
            return Err((Result::Again, None));
        }
        check(self.held()).map(|_| ()).map_err(|refused| (Result::Refused, Some(refused)))
    }

    /// Takes a payload of the application channel that starts with [`HEAD`]. The answer, if it
    /// gets one (a [`LIST`] is answered with [`Self::state`] by the caller), and what to do.
    pub fn take(&mut self, payload: &[u8], now_ms: u32) -> (Option<Answer>, Turn) {
        let Some((&op, rest)) = payload.strip_prefix(&HEAD).and_then(|rest| rest.split_first()) else { return (None, Turn::default()) };
        let mut turn = Turn::default();
        let mut id = 0;
        let mut why = None;
        let result = match (op, rest) {
            (PART, [part_id, index, count, low, high, bytes @ ..]) => {
                self.part([*part_id, *index, *count], number(&[*low, *high]) as usize, bytes);
                return (None, turn);
            }
            (GOING, _) => {
                self.preview = self.preview.map(|_| now_ms);
                return (None, turn);
            }
            (OVER, _) => {
                turn = self.preview_over();
                Result::Done
            }
            (PREVIEW, [sent, c0, c1, c2, c3, page]) => {
                id = *sent;
                if self.job.is_some() {
                    Result::Busy
                } else {
                    match self.whole(id, number(&[*c0, *c1, *c2, *c3])) {
                        Ok(()) => {
                            self.preview = Some(now_ms);
                            self.slow = 0;
                            turn.show = Show::Preview(*page);
                            Result::Done
                        }
                        Err((result, refused)) => {
                            why = refused;
                            result
                        }
                    }
                }
            }
            (STORE, [sent, c0, c1, c2, c3, slot]) => {
                id = *sent;
                if self.job.is_some() {
                    Result::Busy
                } else if !(1..=SLOTS as u8).contains(slot) {
                    Result::NoSuch
                } else {
                    match self.whole(id, number(&[*c0, *c1, *c2, *c3])) {
                        Ok(()) => {
                            self.failed = None;
                            self.job = Some((Job::Save, slot - 1));
                            Result::Done
                        }
                        Err((result, refused)) => {
                            why = refused;
                            result
                        }
                    }
                }
            }
            (DELETE | RENAME, [slot, more @ ..]) => {
                let name = match more {
                    [len, name @ ..] if name.len() == *len as usize => core::str::from_utf8(name).ok().filter(|name| good_name(name)),
                    _ => None,
                };
                if self.info(*slot).is_none() || (op == RENAME && name.is_none()) {
                    Result::NoSuch
                } else if self.job.is_some() {
                    Result::Busy
                } else {
                    self.failed = None;
                    self.job = Some((if op == DELETE { Job::Delete } else { Job::Rename { fetched: false } }, slot - 1));
                    if let Some(name) = name.filter(|_| op == RENAME) {
                        self.new_name = [0; NAME];
                        self.new_name[..name.len()].copy_from_slice(name.as_bytes());
                    }
                    Result::Done
                }
            }
            (USE, [slot]) => match self.choose(*slot) {
                Ok(now) => {
                    turn = now;
                    Result::Done
                }
                Err(result) => result,
            },
            _ => return (None, turn),
        };
        (Some(Answer { op, id, result, why }), turn)
    }

    fn part(&mut self, [id, index, count]: [u8; 3], total: usize, bytes: &[u8]) {
        // While something is stored or fetched the room is taken; what then asks for this
        // dashboard is told to wait, or to send it again.
        let from = index as usize * PART_BYTES;
        let good = self.job.is_none()
            && (1..=MAX_BYTES).contains(&total)
            && count as usize == total.div_ceil(PART_BYTES)
            && index < count
            && bytes.len() == (total - from).min(PART_BYTES);
        if !good {
            return;
        }
        if (self.id, self.count, self.total as usize) != (id, count, total) {
            (self.id, self.count, self.total, self.got) = (id, count, total as u16, 0);
        }
        self.held[from..from + bytes.len()].copy_from_slice(bytes);
        self.got |= 1 << index;
    }

    fn preview_over(&mut self) -> Turn {
        let show = if self.preview.take().is_some() { Show::PreviewOver } else { Show::AsItIs };
        Turn { show, ..Turn::default() }
    }

    /// The link is gone, and with it whoever was making a dashboard.
    pub fn link_lost(&mut self) -> Turn {
        self.forget();
        self.preview_over()
    }

    /// Milliseconds until [`Self::tick`] has something to do, if nothing else happens.
    pub fn look_in_ms(&self, now_ms: u32) -> Option<u32> {
        let left = |since: u32, all: u32| (all + 1).saturating_sub(now_ms.wrapping_sub(since));
        let preview = self.preview.map(|at| left(at, PREVIEW_MS));
        let trial = self.drawn_since.filter(|_| self.trust == Trust::Trying).map(|at| left(at, TRIAL_MS));
        [preview, trial].into_iter().flatten().min()
    }

    pub fn tick(&mut self, now_ms: u32) -> Turn {
        if self.preview.is_some_and(|at| now_ms.wrapping_sub(at) > PREVIEW_MS) {
            return Turn { tell: true, ..self.preview_over() };
        }
        if self.trust == Trust::Trying && self.drawn_since.is_some_and(|at| now_ms.wrapping_sub(at) > TRIAL_MS) {
            self.trust = Trust::Fine;
            return Turn { save: self.saved(), tell: true, ..Turn::default() };
        }
        Turn::default()
    }

    /// A made dashboard was drawn; putting one eye's picture together took `build_ms`.
    pub fn drew(&mut self, build_ms: u32, now_ms: u32) -> Turn {
        self.slow = if build_ms > SLOW_MS { self.slow + 1 } else { 0 };
        if self.slow >= SLOW_TIMES {
            self.slow = 0;
            if self.preview.is_some() {
                return Turn { tell: true, say: Some(Say::TooSlow), ..self.preview_over() };
            }
            self.trust = Trust::Off;
            return Turn { save: self.saved(), show: Show::BuiltIn, say: Some(Say::TooSlow), tell: true };
        }
        if self.preview.is_none() {
            self.drawn_since.get_or_insert(now_ms);
        }
        Turn::default()
    }

    /// Whether what [`Self::work`] does next may change the chip.
    pub fn writes(&self) -> bool {
        matches!(self.job, Some((Job::Save | Job::Delete | Job::Rename { fetched: true }, _)))
    }

    /// The chip cannot be reached, and will not be soon: what was to be done is given up.
    pub fn cannot(&mut self) -> Turn {
        let mut turn = Turn { tell: true, ..Turn::default() };
        if let Some((job, _)) = self.job.take() {
            self.failed = Some(NotKept::Never);
            if job == Job::Load {
                self.trust = Trust::Off;
                (turn.save, turn.show, turn.say) = (self.saved(), Show::BuiltIn, Some(Say::Unreadable));
            }
        }
        turn
    }

    /// Goes on with what is to be stored or fetched: a short step. `Err`: not now, try again
    /// in a while. While [`Self::waits`] it is to be called again.
    pub fn work(&mut self, keep: &mut impl Keep) -> core::result::Result<Turn, ()> {
        let Some((job, slot)) = self.job else { return Ok(Turn::default()) };
        let mut turn = Turn { tell: true, ..Turn::default() };
        let is_home = self.home() == slot + 1;
        let put = match job {
            Job::Load => {
                self.job = None;
                self.forget();
                if self.for_now {
                    return Ok(Turn::default());
                }
                let good = self.fetch(keep, slot);
                turn.show = if good { Show::Chosen } else { Show::BuiltIn };
                if !good {
                    (self.trust, turn.say) = (Trust::Off, Some(Say::Unreadable));
                }
                // One that was home before and is again needs no word on the chip.
                turn.save = self.saved().filter(|_| self.trust != Trust::Fine);
                return Ok(turn);
            }
            Job::Rename { fetched: false } => {
                self.forget();
                if !self.fetch(keep, slot) || !rename(&mut self.held[..self.total as usize], Info { name: self.new_name, ..Info::EMPTY }.name()) {
                    self.job = None;
                    self.failed = Some(NotKept::Never);
                    return Ok(turn);
                }
                self.job = Some((Job::Rename { fetched: true }, slot));
                return Ok(Turn::default());
            }
            Job::Save | Job::Rename { fetched: true } => {
                let bytes = &self.held[..self.total as usize];
                keep.put(slot, Some((Layout::checked(bytes).name(), bytes)))
            }
            Job::Delete => keep.put(slot, None),
        };
        match put {
            Ok(false) => return Ok(Turn::default()),
            Err(NotKept::Later) => return Err(()),
            Err(why) => self.failed = Some(why),
            Ok(true) => {
                self.look(keep);
                if job == Job::Delete && self.active == slot + 1 {
                    (self.active, self.trust) = (0, Trust::Fine);
                    (turn.save, turn.show) = (self.saved(), Show::BuiltIn);
                } else if job != Job::Delete && is_home {
                    // The one that is home was changed: the new one is shown, and is new here.
                    turn.show = Show::Chosen;
                    if job == Job::Save {
                        self.trust = Trust::Trying;
                        (self.slow, self.drawn_since) = (0, None);
                        turn.save = self.saved();
                    }
                }
            }
        }
        self.job = None;
        Ok(turn)
    }

    /// Reads a slot into what is held.
    fn fetch(&mut self, keep: &mut impl Keep, slot: u8) -> bool {
        self.total = keep.read(slot, &mut self.held).filter(|&len| check(&self.held[..len.min(MAX_BYTES)]).is_ok()).unwrap_or(0) as u16;
        self.total > 0
    }

    /// How things stand, for the phone: `[1, 5, 0x81, part, revision, slots, home, flags,
    /// slot being stored, which slots are full]`, then for each of four slots its length (2),
    /// checksum (4) and name (20). `flags`: 1 a preview is on, 2 the one that is home is on
    /// trial, 4 the chosen one (then in `home`) is switched off because of trouble, 8 it is off
    /// until the next start, 16 the last thing sent could not be stored, 32 because of sound the
    /// phone has not taken.
    pub fn state(&self, part: u8) -> [u8; MAX_REPLY] {
        let mut out = [0u8; MAX_REPLY];
        let part = part.min(1);
        out[..3].copy_from_slice(&[HEAD[0], HEAD[1], STATE]);
        (out[3], out[4], out[5], out[6]) = (part, REVISION, SLOTS as u8, self.active);
        for (bit, on) in [
            self.preview.is_some(),
            self.trust == Trust::Trying,
            self.trust == Trust::Off,
            self.for_now,
            self.failed.is_some(),
            self.failed == Some(NotKept::OldSound),
        ]
        .into_iter()
        .enumerate()
        {
            out[7] |= (on as u8) << bit;
        }
        out[8] = self.job.filter(|job| job.0 != Job::Load).map_or(0, |job| job.1 + 1);
        for (at, info) in self.infos.iter().enumerate() {
            out[9] |= ((info.len > 0) as u8) << at;
        }
        for (info, place) in self.infos[part as usize * 4..].iter().zip(out[10..].chunks_exact_mut(26)) {
            place[..2].copy_from_slice(&info.len.to_le_bytes());
            place[2..6].copy_from_slice(&info.crc.to_le_bytes());
            place[6..].copy_from_slice(&info.name);
        }
        out
    }
}

impl Why {
    /// The reason behind a number in an [`Answer`].
    pub fn from_number(number: u8) -> Option<Self> {
        const ALL: [Why; 17] = [
            Why::TooLarge, Why::NotALayout, Why::Version, Why::Damaged, Why::Name, Why::TooMany, Why::String, Why::Condition, Why::Page,
            Why::NoHome, Why::Kind, Why::Style, Why::Property, Why::Field, Why::Value, Why::Place, Why::Corner,
        ];
        ALL.into_iter().find(|why| *why as u8 == number)
    }
}

#[cfg(test)]
mod tests;
