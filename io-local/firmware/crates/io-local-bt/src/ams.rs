//! What the phone is playing: a client for the Apple Media Service.
//!
//! An iPhone does not let an app read what another app plays, but it tells an accessory it has a
//! bond with (see [`crate::smp`]). This finds that service, subscribes once, and is then told of
//! the title, the artist, the album, the length, the player and whether it plays, each only when
//! it changes. The place in the track is worked out from the clock ([`NowPlaying::position_ms`]):
//! the phone is never asked for it. The service also takes commands (play, next, louder), and
//! says which of them the player of the moment knows; no other is sent.
//!
//! As with [`crate::ancs`], one request at a time and no I/O. A link has room for one request
//! altogether, so [`crate::ble`] lets one of the two ask only while the other awaits nothing.

use heapless::string::StringView;
use heapless::{Deque, String};

use crate::ancs::put;

/// `89D3502B-0F36-433A-8EF4-C502AD55F8DC`, as it is on the air.
pub const SERVICE_UUID: [u8; 16] = 0x89D3502B_0F36_433A_8EF4_C502AD55F8DCu128.to_le_bytes();
/// `9B3C81D8-57B1-4A8A-B8DF-0E56F7CA51C2`: takes commands, and says which are known now.
pub const REMOTE_COMMAND_UUID: [u8; 16] = 0x9B3C81D8_57B1_4A8A_B8DF_0E56F7CA51C2u128.to_le_bytes();
/// `2F7CABCE-808D-411F-9A0C-BB92BA96C102`: is told what to report, and reports it.
pub const ENTITY_UPDATE_UUID: [u8; 16] = 0x2F7CABCE_808D_411F_9A0C_BB92BA96C102u128.to_le_bytes();
/// `C6B2F38C-23AB-46D8-A6AB-A3A870BBD5D7`: a whole value, when a report was cut short. Not used:
/// what a report holds is longer than what is kept of it.
pub const ENTITY_ATTRIBUTE_UUID: [u8; 16] = 0xC6B2F38C_23AB_46D8_A6AB_A3A870BBD5D7u128.to_le_bytes();

const ATT_ERROR_RSP: u8 = 0x01;
const ATT_FIND_INFO_REQ: u8 = 0x04;
const ATT_FIND_INFO_RSP: u8 = 0x05;
const ATT_FIND_BY_TYPE_VALUE_REQ: u8 = 0x06;
const ATT_FIND_BY_TYPE_VALUE_RSP: u8 = 0x07;
const ATT_READ_BY_TYPE_REQ: u8 = 0x08;
const ATT_READ_BY_TYPE_RSP: u8 = 0x09;
const ATT_WRITE_REQ: u8 = 0x12;
const ATT_WRITE_RSP: u8 = 0x13;
const ATT_NOTIFICATION: u8 = 0x1B;
const ATT_INDICATION: u8 = 0x1D;

const UUID_PRIMARY_SERVICE: u16 = 0x2800;
const UUID_CHARACTERISTIC: u16 = 0x2803;
const UUID_CLIENT_CONFIG: u16 = 0x2902;
/// The phone's own service about its services, and the value in it that says they changed.
const UUID_GATT_SERVICE: u16 = 0x1801;
const UUID_SERVICE_CHANGED: u16 = 0x2A05;

const ENTITY_PLAYER: u8 = 0;
const ENTITY_TRACK: u8 = 2;
const PLAYER_NAME: u8 = 0;
const PLAYER_PLAYBACK: u8 = 1;
const TRACK_ARTIST: u8 = 0;
const TRACK_ALBUM: u8 = 1;
const TRACK_TITLE: u8 = 2;
const TRACK_DURATION: u8 = 3;
/// The report holds only the beginning of the value.
const FLAG_TRUNCATED: u8 = 1;

/// How much of each text is kept.
pub const TITLE_BYTES: usize = 64;
pub const NAME_BYTES: usize = 48;
pub const PLAYER_BYTES: usize = 24;

/// A place in the track that is out by less than this is the clock's doing, not a jump.
const JUMP_MS: u32 = 1_500;

/// The title of what has none that can be shown.
const NO_NAME: &str = "Unknown title";

/// A command for the player, by its number on the air.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Command {
    PlayPause = 2,
    Next = 3,
    Previous = 4,
    Louder = 5,
    Quieter = 6,
}

/// What the phone is playing, or has paused.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NowPlaying {
    pub title: String<TITLE_BYTES>,
    pub artist: String<NAME_BYTES>,
    pub album: String<NAME_BYTES>,
    /// The name of the app that plays, as the phone shows it.
    pub player: String<PLAYER_BYTES>,
    pub playing: bool,
    /// 0 when the phone does not say, as for a radio station.
    pub duration_ms: u32,
    /// The place in the track at `at_ms`, and how fast it moves, in thousandths.
    elapsed_ms: u32,
    rate: u32,
    at_ms: u32,
    /// The commands the player knows now, a bit each.
    known: u16,
}

impl NowPlaying {
    pub const fn new() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            player: String::new(),
            playing: false,
            duration_ms: 0,
            elapsed_ms: 0,
            rate: 0,
            at_ms: 0,
            known: 0,
        }
    }

    /// Whether there is something to show. A player that is only open has a name and no more.
    pub fn is_something(&self) -> bool {
        !self.title.is_empty() || self.playing
    }

    /// What to call it: the title, or the player when it plays something without one.
    pub fn name(&self) -> &str {
        if !self.title.is_empty() || !self.playing {
            &self.title
        } else if !self.player.is_empty() {
            &self.player
        } else {
            NO_NAME
        }
    }

    /// The place in the track at `now_ms`, by the clock `at_ms` was given in.
    pub fn position_ms(&self, now_ms: u32) -> u32 {
        let ran = if self.playing { now_ms.wrapping_sub(self.at_ms) as u64 * self.rate as u64 / 1000 } else { 0 };
        let at = (self.elapsed_ms as u64 + ran).min(u32::MAX as u64) as u32;
        if self.duration_ms > 0 { at.min(self.duration_ms) } else { at }
    }

    /// How fast the place moves, in thousandths of the usual. 0 while it stands still.
    pub fn rate(&self) -> u32 {
        if self.playing { self.rate } else { 0 }
    }

    /// Whether the player knows a command now.
    pub fn knows(&self, command: Command) -> bool {
        self.known & 1 << command as u8 != 0
    }

    /// One put together from reports as a phone sends them, for the simulator and for tests:
    /// entity, attribute and value, and the commands known.
    pub fn from_reports(reports: &[(u8, u8, &str)], commands: &[u8], now_ms: u32) -> Self {
        let mut out = Self::new();
        for (entity, attribute, value) in reports {
            out.take(*entity, *attribute, false, value.as_bytes(), now_ms);
        }
        out.known = mask(commands);
        out
    }

    /// Take one report. Returns whether anything a wearer could see is different.
    fn take(&mut self, entity: u8, attribute: u8, cut: bool, value: &[u8], now_ms: u32) -> bool {
        match (entity, attribute) {
            (ENTITY_PLAYER, PLAYER_NAME) => keep(&mut self.player, value, cut),
            (ENTITY_TRACK, TRACK_ARTIST) => keep(&mut self.artist, value, cut),
            (ENTITY_TRACK, TRACK_ALBUM) => keep(&mut self.album, value, cut),
            (ENTITY_TRACK, TRACK_TITLE) => {
                let new = keep(&mut self.title, value, cut);
                // A title in letters the glasses do not have is still a title.
                if self.title.is_empty() && !value.is_empty() {
                    let _ = self.title.push_str(NO_NAME);
                }
                new
            }
            (ENTITY_TRACK, TRACK_DURATION) => {
                let duration = thousandths(value);
                core::mem::replace(&mut self.duration_ms, duration) != duration
            }
            (ENTITY_PLAYER, PLAYER_PLAYBACK) => {
                let mut parts = value.split(|byte| *byte == b',');
                // 0 is paused; playing, winding back and winding on are all something going on.
                let playing = parts.next().is_some_and(|state| thousandths(state) > 0);
                let rate = parts.next().map_or(0, thousandths);
                let elapsed = parts.next().map_or(0, thousandths);
                let jumped = elapsed.abs_diff(self.position_ms(now_ms)) > JUMP_MS;
                let new = playing != self.playing || rate != self.rate || jumped;
                (self.playing, self.rate, self.elapsed_ms, self.at_ms) = (playing, rate, elapsed, now_ms);
                new
            }
            _ => false,
        }
    }
}

/// Keep what fits of a text, with dots where it goes on. Returns whether it is another one.
fn keep(into: &mut StringView, value: &[u8], cut: bool) -> bool {
    let room = into.capacity();
    let mut whole = String::<{ TITLE_BYTES + 8 }>::new();
    put(&mut whole, value);
    if whole.len() > room || (cut && !whole.is_empty()) {
        whole.truncate(room - 3);
        let _ = whole.push_str("...");
    }
    if into.as_str() == whole.as_str() {
        return false;
    }
    into.clear();
    let _ = into.push_str(&whole);
    true
}

/// A list of commands, a byte each, as a bit each. Numbers not used yet are left out.
fn mask(commands: &[u8]) -> u16 {
    commands.iter().filter(|id| **id < 16).fold(0, |known, id| known | 1 << *id)
}

/// A number written out, such as `12.345`, in thousandths. 0 for what is not one.
fn thousandths(text: &[u8]) -> u32 {
    let (mut value, mut decimals) = (0u32, None);
    for byte in text {
        match (byte, decimals) {
            (b'0'..=b'9', None | Some(0..3)) => {
                value = value.saturating_mul(10).saturating_add((byte - b'0') as u32);
                decimals = decimals.map(|count| count + 1);
            }
            (b'0'..=b'9', _) => {}
            (b'.', None) => decimals = Some(0),
            _ => break,
        }
    }
    for _ in decimals.unwrap_or(0)..3 {
        value = value.saturating_mul(10);
    }
    value
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Not started, or the link is not encrypted.
    Idle,
    FindService,
    FindCharacteristics,
    FindDescriptors,
    /// All is found and nothing is subscribed to.
    Found,
    SubscribeCommands,
    SubscribeUpdates,
    AskPlayer,
    AskTrack,
    Ready,
    StopUpdates,
    StopCommands,
    /// There is no such service now. What tells when there is one is found and subscribed to.
    FindChanges,
    FindChangesConfig,
    SubscribeChanges,
    /// Nothing more to do unless the phone says its services changed.
    Unavailable,
}

/// The media client of the one link the glasses have.
pub struct Ams {
    stage: Stage,
    wanted: bool,
    /// The request that has gone out and not been answered.
    awaiting: Option<u8>,
    /// That request is from before the search began again: its answer says nothing now.
    stale: bool,
    start: u16,
    end: u16,
    cursor: u16,
    commands: u16,
    commands_config: u16,
    updates: u16,
    updates_config: u16,
    whole: u16,
    queue: Deque<Command, 4>,
    playing: NowPlaying,
    changed: bool,
}

impl Ams {
    pub const fn new() -> Self {
        Self {
            stage: Stage::Idle,
            wanted: false,
            awaiting: None,
            stale: false,
            start: 0,
            end: 0,
            cursor: 0,
            commands: 0,
            commands_config: 0,
            updates: 0,
            updates_config: 0,
            whole: 0,
            queue: Deque::new(),
            playing: NowPlaying::new(),
            changed: false,
        }
    }

    /// The link went away: nothing is known any more. What is wanted stays.
    pub fn reset(&mut self) {
        let (wanted, was) = (self.wanted, self.changed || self.playing.is_something());
        *self = Self::new();
        (self.wanted, self.changed) = (wanted, was);
    }

    /// Whether to be told what plays. While it is not wanted the phone is asked for nothing, and
    /// one that was subscribed to is told to stop.
    pub fn want(&mut self, wanted: bool) {
        self.wanted = wanted;
        if !wanted {
            self.forget();
        }
        self.settle();
    }

    pub fn is_wanted(&self) -> bool {
        self.wanted
    }

    fn forget(&mut self) {
        self.changed |= self.playing.is_something();
        self.playing = NowPlaying::new();
        self.queue.clear();
    }

    /// The link is encrypted: the service can be looked for, if it is wanted.
    pub fn start(&mut self) {
        if self.wanted && matches!(self.stage, Stage::Idle | Stage::Unavailable) {
            self.look();
        }
    }

    /// Look for the service from the beginning.
    fn look(&mut self) {
        let awaiting = self.awaiting;
        self.reset();
        // An answer still on its way must be let through before the next request.
        (self.awaiting, self.stale) = (awaiting, awaiting.is_some());
        self.stage = Stage::FindService;
    }

    /// From a stage at rest, on to what is wanted now.
    fn settle(&mut self) {
        self.stage = match self.stage {
            Stage::Found if self.wanted && self.commands_config != 0 => Stage::SubscribeCommands,
            Stage::Found if self.wanted => Stage::SubscribeUpdates,
            Stage::Ready if !self.wanted => Stage::StopUpdates,
            stage => stage,
        };
    }

    /// Whether a request has gone out and its answer has not come.
    pub fn is_waiting(&self) -> bool {
        self.awaiting.is_some()
    }

    /// Whether what plays is being reported.
    pub fn is_ready(&self) -> bool {
        self.stage == Stage::Ready
    }

    /// What plays, if that has changed since this was last asked.
    pub fn take_changed(&mut self) -> Option<&NowPlaying> {
        core::mem::take(&mut self.changed).then_some(&self.playing)
    }

    /// Send a command to the player. One it does not know is not sent; nor is one too many.
    pub fn command(&mut self, command: Command) -> bool {
        self.stage == Stage::Ready && self.playing.knows(command) && self.queue.push_back(command).is_ok()
    }

    /// The next request to send to the phone, if it is time for one. Returns its length.
    pub fn next_request(&mut self, out: &mut [u8]) -> usize {
        if self.awaiting.is_some() || out.len() < 23 {
            return 0;
        }
        let one;
        let (handle, value): (u16, &[u8]) = match self.stage {
            Stage::Idle | Stage::Found | Stage::Unavailable => return 0,
            Stage::FindService | Stage::FindChanges => {
                out[0] = ATT_FIND_BY_TYPE_VALUE_REQ;
                out[1..3].copy_from_slice(&1u16.to_le_bytes());
                out[3..5].copy_from_slice(&0xFFFFu16.to_le_bytes());
                out[5..7].copy_from_slice(&UUID_PRIMARY_SERVICE.to_le_bytes());
                self.awaiting = Some(ATT_FIND_BY_TYPE_VALUE_REQ);
                if self.stage == Stage::FindChanges {
                    out[7..9].copy_from_slice(&UUID_GATT_SERVICE.to_le_bytes());
                    return 9;
                }
                out[7..23].copy_from_slice(&SERVICE_UUID);
                return 23;
            }
            Stage::FindCharacteristics | Stage::FindDescriptors | Stage::FindChangesConfig => {
                out[1..3].copy_from_slice(&self.cursor.to_le_bytes());
                out[3..5].copy_from_slice(&self.end.to_le_bytes());
                out[5..7].copy_from_slice(&UUID_CHARACTERISTIC.to_le_bytes());
                let (opcode, len) = if self.stage == Stage::FindCharacteristics { (ATT_READ_BY_TYPE_REQ, 7) } else { (ATT_FIND_INFO_REQ, 5) };
                out[0] = opcode;
                self.awaiting = Some(opcode);
                return len;
            }
            Stage::SubscribeCommands => (self.commands_config, &[1, 0]),
            Stage::SubscribeUpdates => (self.updates_config, &[1, 0]),
            // To be told by an indication, which is the only way this one is told.
            Stage::SubscribeChanges => (self.updates_config, &[2, 0]),
            Stage::StopCommands => (self.commands_config, &[0, 0]),
            Stage::StopUpdates => (self.updates_config, &[0, 0]),
            Stage::AskPlayer => (self.updates, &[ENTITY_PLAYER, PLAYER_NAME, PLAYER_PLAYBACK]),
            Stage::AskTrack => (self.updates, &[ENTITY_TRACK, TRACK_ARTIST, TRACK_ALBUM, TRACK_TITLE, TRACK_DURATION]),
            Stage::Ready => match self.queue.pop_front() {
                Some(command) => {
                    one = [command as u8];
                    (self.commands, &one)
                }
                None => return 0,
            },
        };
        out[0] = ATT_WRITE_REQ;
        out[1..3].copy_from_slice(&handle.to_le_bytes());
        out[3..3 + value.len()].copy_from_slice(value);
        self.awaiting = Some(ATT_WRITE_REQ);
        3 + value.len()
    }

    /// Something from the phone for the client side (see [`crate::ancs::is_client_pdu`]). An
    /// indication is answered by [`crate::ancs`], which is given all of them too.
    pub fn on_pdu(&mut self, pdu: &[u8], now_ms: u32) {
        match *pdu {
            [ATT_NOTIFICATION, low, high, ref value @ ..] => self.on_value(u16::from_le_bytes([low, high]), value, now_ms),
            // The only thing a phone indicates is that its services changed: look again.
            [ATT_INDICATION, ..] if self.stage != Stage::Idle => self.look(),
            [ATT_ERROR_RSP, request, _, _, code, ..] if self.awaiting == Some(request) => {
                self.awaiting = None;
                if !core::mem::take(&mut self.stale) {
                    self.on_error(code);
                }
            }
            // An answer: the request it answers has the opcode before it.
            [opcode, ref body @ ..] if opcode > 1 && self.awaiting == Some(opcode - 1) => {
                self.awaiting = None;
                if !core::mem::take(&mut self.stale) {
                    self.on_answer(opcode, body);
                }
            }
            _ => {}
        }
        self.settle();
    }

    fn on_error(&mut self, code: u8) {
        const NOT_FOUND: u8 = 0x0A;
        self.stage = match self.stage {
            Stage::FindCharacteristics if code == NOT_FOUND => self.after_characteristics(),
            Stage::FindDescriptors if code == NOT_FOUND => self.after_descriptors(),
            // It will not say what it can be told: the rest is still worth having.
            Stage::SubscribeCommands => Stage::SubscribeUpdates,
            Stage::AskPlayer => Stage::AskTrack,
            // A command the player no longer takes, or a service that went as it was let go of.
            Stage::Ready => Stage::Ready,
            Stage::Idle => Stage::Idle,
            Stage::FindChanges | Stage::FindChangesConfig | Stage::SubscribeChanges => Stage::Unavailable,
            _ => self.give_up(),
        };
    }

    fn on_answer(&mut self, opcode: u8, body: &[u8]) {
        self.stage = match (self.stage, opcode) {
            (Stage::FindService | Stage::FindChanges, ATT_FIND_BY_TYPE_VALUE_RSP) if body.len() >= 4 => {
                self.start = u16::from_le_bytes([body[0], body[1]]);
                self.end = u16::from_le_bytes([body[2], body[3]]);
                self.cursor = self.start;
                if self.stage == Stage::FindService { Stage::FindCharacteristics } else { Stage::FindChangesConfig }
            }
            (Stage::FindCharacteristics, ATT_READ_BY_TYPE_RSP) if !body.is_empty() => {
                let each = body[0] as usize;
                let mut last = self.cursor;
                if each >= 5 {
                    for entry in body[1..].chunks_exact(each) {
                        last = u16::from_le_bytes([entry[0], entry[1]]);
                        let value = u16::from_le_bytes([entry[3], entry[4]]);
                        match &entry[5..] {
                            uuid if uuid == REMOTE_COMMAND_UUID => self.commands = value,
                            uuid if uuid == ENTITY_UPDATE_UUID => self.updates = value,
                            uuid if uuid == ENTITY_ATTRIBUTE_UUID => self.whole = value,
                            _ => {}
                        }
                    }
                }
                if each < 5 || last >= self.end || last < self.cursor {
                    self.after_characteristics()
                } else {
                    self.cursor = last + 1;
                    self.stage
                }
            }
            (Stage::FindDescriptors | Stage::FindChangesConfig, ATT_FIND_INFO_RSP) if !body.is_empty() => {
                let each = if body[0] == 1 { 4 } else { 18 };
                let mut last = self.cursor;
                for entry in body[1..].chunks_exact(each) {
                    last = u16::from_le_bytes([entry[0], entry[1]]);
                    let kind = u16::from_le_bytes([entry[2], entry[3]]);
                    if each != 4 {
                        continue;
                    }
                    if self.stage == Stage::FindChangesConfig && kind == UUID_SERVICE_CHANGED {
                        self.updates = last;
                    }
                    if kind == UUID_CLIENT_CONFIG {
                        // It belongs to the characteristic whose value comes last before it.
                        match [self.commands, self.updates, self.whole].into_iter().filter(|value| *value != 0 && *value < last).max() {
                            Some(owner) if owner == self.updates => self.updates_config = last,
                            Some(owner) if owner == self.commands => self.commands_config = last,
                            _ => {}
                        }
                    }
                }
                if last < self.end && last >= self.cursor {
                    self.cursor = last + 1;
                    self.stage
                } else if self.stage == Stage::FindDescriptors {
                    self.after_descriptors()
                } else if self.updates_config != 0 {
                    Stage::SubscribeChanges
                } else {
                    Stage::Unavailable
                }
            }
            (Stage::SubscribeCommands, ATT_WRITE_RSP) => Stage::SubscribeUpdates,
            (Stage::SubscribeUpdates, ATT_WRITE_RSP) => Stage::AskPlayer,
            (Stage::AskPlayer, ATT_WRITE_RSP) => Stage::AskTrack,
            (Stage::AskTrack | Stage::Ready, ATT_WRITE_RSP) => Stage::Ready,
            (Stage::StopUpdates, ATT_WRITE_RSP) if self.commands_config != 0 => Stage::StopCommands,
            (Stage::StopUpdates | Stage::StopCommands, ATT_WRITE_RSP) => Stage::Found,
            (Stage::SubscribeChanges, ATT_WRITE_RSP) => Stage::Unavailable,
            // Not an answer to anything asked.
            (Stage::FindChanges | Stage::FindChangesConfig | Stage::SubscribeChanges, _) => Stage::Unavailable,
            _ => self.give_up(),
        };
    }

    fn after_characteristics(&mut self) -> Stage {
        if self.updates == 0 {
            return self.give_up();
        }
        self.cursor = self.start;
        Stage::FindDescriptors
    }

    fn after_descriptors(&mut self) -> Stage {
        if self.updates_config == 0 { self.give_up() } else { Stage::Found }
    }

    /// Not here, or not for the glasses. Next is to be told when that changes.
    fn give_up(&mut self) -> Stage {
        self.forget();
        (self.commands, self.updates, self.whole) = (0, 0, 0);
        (self.commands_config, self.updates_config) = (0, 0);
        Stage::FindChanges
    }

    fn on_value(&mut self, handle: u16, value: &[u8], now_ms: u32) {
        if !self.wanted || !matches!(self.stage, Stage::SubscribeCommands | Stage::SubscribeUpdates | Stage::AskPlayer | Stage::AskTrack | Stage::Ready) {
            return;
        }
        if handle == self.commands {
            // The whole list each time, a command a byte.
            let known = mask(value);
            self.changed |= core::mem::replace(&mut self.playing.known, known) != known && self.playing.is_something();
        } else if handle == self.updates
            && let [entity, attribute, flags, ref value @ ..] = *value
        {
            self.changed |= self.playing.take(entity, attribute, flags & FLAG_TRUNCATED != 0, value, now_ms);
        }
    }
}

impl Default for Ams {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "ams_tests.rs"]
mod tests;
