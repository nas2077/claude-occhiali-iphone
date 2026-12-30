//! Phone notifications: a client for the Apple Notification Center Service.
//!
//! Once the link is encrypted with a bond (see [`crate::smp`]) an iPhone offers a service that
//! announces every notification the phone shows and answers questions about each one. This
//! finds that service, subscribes to it, and for each new notification asks which app it is from
//! and what its title and message are.
//!
//! The glasses are the server for everything else on this link, so this is the only place that
//! makes ATT requests. It keeps to one request at a time and does no I/O: [`crate::ble`] passes
//! in what arrives and sends what [`Ancs::next_request`] returns.

use heapless::string::StringView;
use heapless::{Deque, String, Vec};

/// `7905F431-B5CE-4E99-A40F-4B1E122D00D0`, as it is on the air.
pub const SERVICE_UUID: [u8; 16] = le_uuid(0x7905F431_B5CE_4E99_A40F_4B1E122D00D0);
/// `9FBF120D-6301-42D9-8C58-25E699A21DBD`: announces notifications.
pub const NOTIFICATION_SOURCE_UUID: [u8; 16] = le_uuid(0x9FBF120D_6301_42D9_8C58_25E699A21DBD);
/// `69D1D8F3-45E1-49A8-9821-9BBDFDAAD9D9`: takes questions.
pub const CONTROL_POINT_UUID: [u8; 16] = le_uuid(0x69D1D8F3_45E1_49A8_9821_9BBDFDAAD9D9);
/// `22EAC6E9-24D6-4BB5-BE44-B36ACE7C7BFB`: carries the answers.
pub const DATA_SOURCE_UUID: [u8; 16] = le_uuid(0x22EAC6E9_24D6_4BB5_BE44_B36ACE7C7BFB);

const fn le_uuid(value: u128) -> [u8; 16] {
    value.to_le_bytes()
}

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
const ATT_CONFIRMATION: u8 = 0x1E;

const UUID_PRIMARY_SERVICE: u16 = 0x2800;
const UUID_CHARACTERISTIC: u16 = 0x2803;
const UUID_CLIENT_CONFIG: u16 = 0x2902;

const EVENT_ADDED: u8 = 0;
/// The notification was already on the phone when the glasses subscribed.
const FLAG_PRE_EXISTING: u8 = 0x04;

const COMMAND_GET_ATTRIBUTES: u8 = 0;
const ATTR_APP: u8 = 0;
const ATTR_TITLE: u8 = 1;
const ATTR_MESSAGE: u8 = 3;

/// How much of each text is asked for and kept, in bytes of UTF-8.
pub const APP_BYTES: usize = 64;
pub const TITLE_BYTES: usize = 60;
pub const MESSAGE_BYTES: usize = 180;

/// How many announcements may go by while one answer is awaited before it is given up on.
const PATIENCE: u8 = 4;

/// ANCS category of a notification.
pub const CATEGORY_INCOMING_CALL: u8 = 1;

/// One notification from the phone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PhoneNotification {
    /// The app's identifier, such as `com.apple.MobileSMS`.
    pub app: String<APP_BYTES>,
    pub title: String<TITLE_BYTES>,
    pub message: String<MESSAGE_BYTES>,
    pub category: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Not started, or the link is not encrypted.
    Idle,
    FindService,
    FindCharacteristics,
    FindDescriptors,
    SubscribeData,
    SubscribeSource,
    Ready,
    /// The phone has no such service for us, or refused: notifications are not being shared.
    Unavailable,
}

/// Whether an ATT PDU from the phone is for the client side of the link: an answer to something
/// the glasses asked, or something the phone sends of its own accord.
pub fn is_client_pdu(opcode: u8) -> bool {
    matches!(
        opcode,
        ATT_ERROR_RSP
            | ATT_FIND_INFO_RSP
            | ATT_FIND_BY_TYPE_VALUE_RSP
            | ATT_READ_BY_TYPE_RSP
            | ATT_WRITE_RSP
            | ATT_NOTIFICATION
            | ATT_INDICATION
    )
}

/// The notification client of the one link the glasses have.
pub struct Ancs {
    stage: Stage,
    /// The request that has gone out and not been answered.
    awaiting: Option<u8>,
    start: u16,
    end: u16,
    cursor: u16,
    source: u16,
    source_config: u16,
    data: u16,
    data_config: u16,
    control: u16,
    /// Announced and not yet asked about: identifier and category.
    queue: Deque<(u32, u8), 8>,
    /// Being asked about, how many announcements have gone by meanwhile, and the answer so far.
    current: Option<(u32, u8)>,
    waited: u8,
    answer: Vec<u8, 360>,
}

impl Ancs {
    pub const fn new() -> Self {
        Self {
            stage: Stage::Idle,
            awaiting: None,
            start: 0,
            end: 0,
            cursor: 0,
            source: 0,
            source_config: 0,
            data: 0,
            data_config: 0,
            control: 0,
            queue: Deque::new(),
            current: None,
            waited: 0,
            answer: Vec::new(),
        }
    }

    /// Forget everything: the link went away.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Let go of it all while the link stands. An answer still on its way is still waited for:
    /// the link has room for one request, and [`crate::ams`] asks on it too.
    pub fn stop(&mut self) {
        let awaiting = self.awaiting;
        self.reset();
        self.awaiting = awaiting;
    }

    /// Whether a request has gone out and its answer has not come.
    pub fn is_waiting(&self) -> bool {
        self.awaiting.is_some()
    }

    /// Look for the service, unless that is under way or done. Call once the link is encrypted,
    /// and again whenever notifications are asked for.
    pub fn start(&mut self) {
        if matches!(self.stage, Stage::Idle | Stage::Unavailable) {
            self.restart();
        }
    }

    fn restart(&mut self) {
        let awaiting = self.awaiting;
        *self = Self::new();
        // An answer still on its way must be let through before the next request.
        self.awaiting = awaiting;
        self.stage = Stage::FindService;
    }

    /// Whether notifications are arriving.
    pub fn is_ready(&self) -> bool {
        self.stage == Stage::Ready
    }

    /// Whether the phone turned the glasses away.
    pub fn is_unavailable(&self) -> bool {
        self.stage == Stage::Unavailable
    }

    /// The next request to send to the phone, if it is time for one. Returns its length.
    pub fn next_request(&mut self, out: &mut [u8]) -> usize {
        if self.awaiting.is_some() || out.len() < 23 {
            return 0;
        }
        let (opcode, len) = match self.stage {
            Stage::Idle | Stage::Unavailable => return 0,
            Stage::FindService => {
                out[0] = ATT_FIND_BY_TYPE_VALUE_REQ;
                out[1..3].copy_from_slice(&1u16.to_le_bytes());
                out[3..5].copy_from_slice(&0xFFFFu16.to_le_bytes());
                out[5..7].copy_from_slice(&UUID_PRIMARY_SERVICE.to_le_bytes());
                out[7..23].copy_from_slice(&SERVICE_UUID);
                (ATT_FIND_BY_TYPE_VALUE_REQ, 23)
            }
            Stage::FindCharacteristics => {
                out[0] = ATT_READ_BY_TYPE_REQ;
                out[1..3].copy_from_slice(&self.cursor.to_le_bytes());
                out[3..5].copy_from_slice(&self.end.to_le_bytes());
                out[5..7].copy_from_slice(&UUID_CHARACTERISTIC.to_le_bytes());
                (ATT_READ_BY_TYPE_REQ, 7)
            }
            Stage::FindDescriptors => {
                out[0] = ATT_FIND_INFO_REQ;
                out[1..3].copy_from_slice(&self.cursor.to_le_bytes());
                out[3..5].copy_from_slice(&self.end.to_le_bytes());
                (ATT_FIND_INFO_REQ, 5)
            }
            Stage::SubscribeData | Stage::SubscribeSource => {
                let handle = if self.stage == Stage::SubscribeData { self.data_config } else { self.source_config };
                out[0] = ATT_WRITE_REQ;
                out[1..3].copy_from_slice(&handle.to_le_bytes());
                out[3..5].copy_from_slice(&1u16.to_le_bytes());
                (ATT_WRITE_REQ, 5)
            }
            Stage::Ready => {
                if self.current.is_some() {
                    return 0;
                }
                let Some(next) = self.queue.pop_front() else {
                    return 0;
                };
                self.current = Some(next);
                self.waited = 0;
                self.answer.clear();
                out[0] = ATT_WRITE_REQ;
                out[1..3].copy_from_slice(&self.control.to_le_bytes());
                out[3] = COMMAND_GET_ATTRIBUTES;
                out[4..8].copy_from_slice(&next.0.to_le_bytes());
                out[8] = ATTR_APP;
                out[9] = ATTR_TITLE;
                out[10..12].copy_from_slice(&(TITLE_BYTES as u16).to_le_bytes());
                out[12] = ATTR_MESSAGE;
                out[13..15].copy_from_slice(&(MESSAGE_BYTES as u16).to_le_bytes());
                (ATT_WRITE_REQ, 15)
            }
        };
        self.awaiting = Some(opcode);
        len
    }

    /// Something from the phone for the client side (see [`is_client_pdu`]). Returns the length
    /// of a reply written to `reply` that must be sent at once, and a notification if this
    /// completed one.
    pub fn on_pdu(&mut self, pdu: &[u8], reply: &mut [u8]) -> (usize, Option<PhoneNotification>) {
        let Some(&opcode) = pdu.first() else {
            return (0, None);
        };
        match opcode {
            ATT_NOTIFICATION if pdu.len() >= 3 => {
                let handle = u16::from_le_bytes([pdu[1], pdu[2]]);
                (0, self.on_value(handle, &pdu[3..]))
            }
            ATT_INDICATION => {
                // The only thing a phone indicates is that its services changed: look again.
                if !reply.is_empty() {
                    reply[0] = ATT_CONFIRMATION;
                }
                if self.stage != Stage::Idle {
                    self.restart();
                }
                (usize::from(!reply.is_empty()), None)
            }
            ATT_ERROR_RSP if pdu.len() >= 5 => {
                if self.awaiting == Some(pdu[1]) {
                    self.awaiting = None;
                    self.on_error(pdu[4]);
                }
                (0, None)
            }
            _ => {
                // An answer: the request it answers has the opcode before it.
                if self.awaiting == Some(opcode - 1) {
                    self.awaiting = None;
                    self.on_answer(opcode, &pdu[1..]);
                }
                (0, None)
            }
        }
    }

    fn on_error(&mut self, code: u8) {
        const NOT_FOUND: u8 = 0x0A;
        match self.stage {
            Stage::FindCharacteristics if code == NOT_FOUND => self.characteristics_done(),
            Stage::FindDescriptors if code == NOT_FOUND => self.descriptors_done(),
            // The phone no longer has that notification, or would not say: move on.
            Stage::Ready => self.current = None,
            Stage::Idle => {}
            _ => self.stage = Stage::Unavailable,
        }
    }

    fn on_answer(&mut self, opcode: u8, body: &[u8]) {
        match (self.stage, opcode) {
            (Stage::FindService, ATT_FIND_BY_TYPE_VALUE_RSP) if body.len() >= 4 => {
                self.start = u16::from_le_bytes([body[0], body[1]]);
                self.end = u16::from_le_bytes([body[2], body[3]]);
                self.cursor = self.start;
                self.stage = Stage::FindCharacteristics;
            }
            (Stage::FindCharacteristics, ATT_READ_BY_TYPE_RSP) if !body.is_empty() => {
                let each = body[0] as usize;
                let mut last = self.cursor;
                if each >= 5 {
                    for entry in body[1..].chunks_exact(each) {
                        last = u16::from_le_bytes([entry[0], entry[1]]);
                        let value = u16::from_le_bytes([entry[3], entry[4]]);
                        match &entry[5..] {
                            uuid if uuid == NOTIFICATION_SOURCE_UUID => self.source = value,
                            uuid if uuid == CONTROL_POINT_UUID => self.control = value,
                            uuid if uuid == DATA_SOURCE_UUID => self.data = value,
                            _ => {}
                        }
                    }
                }
                if each < 5 || last >= self.end || last < self.cursor {
                    self.characteristics_done();
                } else {
                    self.cursor = last + 1;
                }
            }
            (Stage::FindDescriptors, ATT_FIND_INFO_RSP) if !body.is_empty() => {
                let each = if body[0] == 1 { 4 } else { 18 };
                let mut last = self.cursor;
                for entry in body[1..].chunks_exact(each) {
                    last = u16::from_le_bytes([entry[0], entry[1]]);
                    if each == 4 && u16::from_le_bytes([entry[2], entry[3]]) == UUID_CLIENT_CONFIG {
                        // It belongs to the characteristic whose value comes last before it.
                        let owner = [self.source, self.data, self.control].into_iter().filter(|value| *value < last).max();
                        if owner == Some(self.source) {
                            self.source_config = last;
                        } else if owner == Some(self.data) {
                            self.data_config = last;
                        }
                    }
                }
                if last >= self.end || last < self.cursor {
                    self.descriptors_done();
                } else {
                    self.cursor = last + 1;
                }
            }
            (Stage::SubscribeData, ATT_WRITE_RSP) => self.stage = Stage::SubscribeSource,
            (Stage::SubscribeSource, ATT_WRITE_RSP) => self.stage = Stage::Ready,
            // The phone took the question; its answer comes on the data source.
            (Stage::Ready, ATT_WRITE_RSP) => {}
            // Let go of meanwhile.
            (Stage::Idle, _) => {}
            _ => self.stage = Stage::Unavailable,
        }
    }

    fn characteristics_done(&mut self) {
        if self.source == 0 || self.data == 0 || self.control == 0 {
            self.stage = Stage::Unavailable;
        } else {
            self.cursor = self.start;
            self.stage = Stage::FindDescriptors;
        }
    }

    fn descriptors_done(&mut self) {
        if self.source_config == 0 || self.data_config == 0 {
            self.stage = Stage::Unavailable;
        } else {
            // Answers first, so none is missed once announcements start.
            self.stage = Stage::SubscribeData;
        }
    }

    fn on_value(&mut self, handle: u16, value: &[u8]) -> Option<PhoneNotification> {
        if self.stage != Stage::Ready && self.stage != Stage::SubscribeSource {
            return None;
        }
        if handle == self.source && value.len() >= 8 {
            if self.current.is_some() {
                self.waited += 1;
                if self.waited >= PATIENCE {
                    self.current = None;
                }
            }
            if value[0] == EVENT_ADDED && value[1] & FLAG_PRE_EXISTING == 0 {
                let id = u32::from_le_bytes([value[4], value[5], value[6], value[7]]);
                if self.queue.is_full() {
                    let _ = self.queue.pop_front();
                }
                let _ = self.queue.push_back((id, value[2]));
            }
            return None;
        }
        if handle != self.data {
            return None;
        }
        let (id, category) = self.current?;
        if self.answer.extend_from_slice(value).is_err() {
            self.current = None;
            return None;
        }
        match parse_answer(&self.answer, id) {
            Parsed::More => None,
            Parsed::Wrong => {
                self.current = None;
                None
            }
            Parsed::Done(mut notification) => {
                notification.category = category;
                self.current = None;
                Some(notification)
            }
        }
    }
}

impl Default for Ancs {
    fn default() -> Self {
        Self::new()
    }
}

enum Parsed {
    More,
    Wrong,
    Done(PhoneNotification),
}

/// The answer to "app, title and message of `id`", which may still be arriving.
fn parse_answer(bytes: &[u8], id: u32) -> Parsed {
    if bytes.len() < 5 {
        return Parsed::More;
    }
    if bytes[0] != COMMAND_GET_ATTRIBUTES || bytes[1..5] != id.to_le_bytes() {
        return Parsed::Wrong;
    }
    let mut out = PhoneNotification::default();
    let mut at = 5;
    for wanted in [ATTR_APP, ATTR_TITLE, ATTR_MESSAGE] {
        if bytes.len() < at + 3 {
            return Parsed::More;
        }
        if bytes[at] != wanted {
            return Parsed::Wrong;
        }
        let len = u16::from_le_bytes([bytes[at + 1], bytes[at + 2]]) as usize;
        at += 3;
        if bytes.len() < at + len {
            return Parsed::More;
        }
        let text = &bytes[at..at + len];
        at += len;
        match wanted {
            ATTR_APP => put(&mut out.app, text),
            ATTR_TITLE => put(&mut out.title, text),
            _ => put(&mut out.message, text),
        }
    }
    Parsed::Done(out)
}

/// As much of `text` as is valid UTF-8 and fits, cut between characters, on one line.
pub(crate) fn put(out: &mut StringView, text: &[u8]) {
    let text = match core::str::from_utf8(text) {
        Ok(text) => text,
        Err(error) => core::str::from_utf8(&text[..error.valid_up_to()]).unwrap_or(""),
    };
    // The glasses' font has the plain keyboard characters only. Curly quotes, long dashes and
    // the like become their plain forms and accented letters lose the accent; emoji and other
    // alphabets are left out, since a box or a gap in their place says nothing.
    'text: for ch in text.chars() {
        let mut one = [0u8; 4];
        let plain: &str = match ch {
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{2032}' | '\u{00B4}' | '\u{02BC}' => "'",
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{2033}' | '\u{00AB}' | '\u{00BB}' => "\"",
            '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{00B7}' | '\u{2022}' => "-",
            '\u{2026}' => "...",
            '\u{00A0}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{3000}' => " ",
            '\u{00D7}' => "x",
            ch if ch.is_control() => " ",
            ch if ch.is_ascii() => ch.encode_utf8(&mut one),
            ch => match unaccented(ch) {
                Some(letter) => letter,
                None => continue,
            },
        };
        for c in plain.chars() {
            // One space at a time, and none at the start.
            if c == ' ' && (out.is_empty() || out.ends_with(' ')) {
                continue;
            }
            if out.push(c).is_err() {
                break 'text;
            }
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
}

fn unaccented(ch: char) -> Option<&'static str> {
    Some(match ch {
        '\u{C0}'..='\u{C5}' => "A",
        '\u{C7}' => "C",
        '\u{C8}'..='\u{CB}' => "E",
        '\u{CC}'..='\u{CF}' => "I",
        '\u{D1}' => "N",
        '\u{D2}'..='\u{D6}' | '\u{D8}' => "O",
        '\u{D9}'..='\u{DC}' => "U",
        '\u{DF}' => "ss",
        '\u{E0}'..='\u{E5}' => "a",
        '\u{E7}' => "c",
        '\u{E8}'..='\u{EB}' => "e",
        '\u{EC}'..='\u{EF}' => "i",
        '\u{F1}' => "n",
        '\u{F2}'..='\u{F6}' | '\u{F8}' => "o",
        '\u{F9}'..='\u{FC}' => "u",
        '\u{FD}' | '\u{FF}' => "y",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;
    use std::vec::Vec as List;

    /// An iPhone's side: the attributes it serves and what it does with what it is sent.
    struct Phone {
        /// Handle and type of every attribute, as Find Information lists them.
        subscribed_source: bool,
        subscribed_data: bool,
        shares: bool,
        /// Largest value it sends in one notification.
        chunk: usize,
        asked: List<u32>,
    }

    const SERVICE: (u16, u16) = (0x0020, 0x0029);
    const SOURCE: u16 = 0x0022;
    const SOURCE_CONFIG: u16 = 0x0023;
    const CONTROL: u16 = 0x0025;
    const DATA: u16 = 0x0028;
    const DATA_CONFIG: u16 = 0x0029;

    impl Phone {
        fn new() -> Self {
            Self { subscribed_source: false, subscribed_data: false, shares: true, chunk: 20, asked: List::new() }
        }

        fn error(request: &[u8], code: u8) -> List<u8> {
            vec![ATT_ERROR_RSP, request[0], request[1], request[2], code]
        }

        /// Answers a request; a question on the control point also yields data notifications.
        fn answer(&mut self, request: &[u8], texts: &[(&str, &str, &str)]) -> List<List<u8>> {
            let start = u16::from_le_bytes([request[1], request[2]]);
            match request[0] {
                ATT_FIND_BY_TYPE_VALUE_REQ => {
                    assert_eq!(&request[5..7], &[0x00, 0x28]);
                    assert_eq!(&request[7..], &SERVICE_UUID);
                    if !self.shares {
                        return vec![Self::error(request, 0x0A)];
                    }
                    let mut out = vec![ATT_FIND_BY_TYPE_VALUE_RSP];
                    out.extend(SERVICE.0.to_le_bytes());
                    out.extend(SERVICE.1.to_le_bytes());
                    vec![out]
                }
                ATT_READ_BY_TYPE_REQ => {
                    let all = [(0x0021u16, SOURCE, NOTIFICATION_SOURCE_UUID), (0x0024, CONTROL, CONTROL_POINT_UUID), (0x0027, DATA, DATA_SOURCE_UUID)];
                    // One characteristic an answer, as a phone with a small MTU gives them.
                    match all.iter().find(|(decl, _, _)| *decl >= start) {
                        None => vec![Self::error(request, 0x0A)],
                        Some((decl, value, uuid)) => {
                            let mut out = vec![ATT_READ_BY_TYPE_RSP, 21];
                            out.extend(decl.to_le_bytes());
                            out.push(0x10);
                            out.extend(value.to_le_bytes());
                            out.extend(uuid);
                            vec![out]
                        }
                    }
                }
                ATT_FIND_INFO_REQ => {
                    let short = [(0x0020u16, 0x2800u16), (0x0021, 0x2803), (SOURCE_CONFIG, 0x2902), (0x0024, 0x2803), (0x0027, 0x2803), (DATA_CONFIG, 0x2902)];
                    let long = [SOURCE, CONTROL, DATA];
                    if start > SERVICE.1 {
                        return vec![Self::error(request, 0x0A)];
                    }
                    // Like a real server: entries from `start` on, all of one kind.
                    if long.contains(&start) {
                        let mut out = vec![ATT_FIND_INFO_RSP, 2];
                        out.extend(start.to_le_bytes());
                        out.extend([0u8; 16]);
                        return vec![out];
                    }
                    let mut out = vec![ATT_FIND_INFO_RSP, 1];
                    for handle in start..=SERVICE.1 {
                        match short.iter().find(|(h, _)| *h == handle) {
                            Some((h, uuid)) => {
                                out.extend(h.to_le_bytes());
                                out.extend(uuid.to_le_bytes());
                            }
                            None => break,
                        }
                    }
                    vec![out]
                }
                ATT_WRITE_REQ => match start {
                    SOURCE_CONFIG => {
                        self.subscribed_source = request[3..] == [1, 0];
                        vec![vec![ATT_WRITE_RSP]]
                    }
                    DATA_CONFIG => {
                        self.subscribed_data = request[3..] == [1, 0];
                        vec![vec![ATT_WRITE_RSP]]
                    }
                    CONTROL => {
                        assert_eq!(request[3], COMMAND_GET_ATTRIBUTES);
                        let id = u32::from_le_bytes(request[4..8].try_into().unwrap());
                        assert_eq!(request[8..], [ATTR_APP, ATTR_TITLE, 60, 0, ATTR_MESSAGE, 180, 0]);
                        self.asked.push(id);
                        let Some((app, title, message)) = texts.get(id as usize) else {
                            return vec![Self::error(request, 0xA2)];
                        };
                        let mut body = vec![COMMAND_GET_ATTRIBUTES];
                        body.extend(id.to_le_bytes());
                        for (attr, text) in [(ATTR_APP, app), (ATTR_TITLE, title), (ATTR_MESSAGE, message)] {
                            body.push(attr);
                            body.extend((text.len() as u16).to_le_bytes());
                            body.extend(text.as_bytes());
                        }
                        let mut out = vec![vec![ATT_WRITE_RSP]];
                        for part in body.chunks(self.chunk) {
                            let mut pdu = vec![ATT_NOTIFICATION];
                            pdu.extend(DATA.to_le_bytes());
                            pdu.extend(part);
                            out.push(pdu);
                        }
                        out
                    }
                    _ => vec![Self::error(request, 0x01)],
                },
                other => panic!("the glasses sent request {other:#x}"),
            }
        }

        fn announce(event: u8, flags: u8, category: u8, id: u32) -> List<u8> {
            let mut pdu = vec![ATT_NOTIFICATION];
            pdu.extend(SOURCE.to_le_bytes());
            pdu.extend([event, flags, category, 1]);
            pdu.extend(id.to_le_bytes());
            pdu
        }
    }

    /// Lets the glasses and the phone talk until neither has anything to say.
    fn run(ancs: &mut Ancs, phone: &mut Phone, texts: &[(&str, &str, &str)]) -> List<PhoneNotification> {
        let mut seen = List::new();
        let mut request = [0u8; 32];
        for _ in 0..200 {
            let len = ancs.next_request(&mut request);
            if len == 0 {
                return seen;
            }
            for pdu in phone.answer(&request[..len], texts) {
                assert!(is_client_pdu(pdu[0]));
                let (reply, notification) = ancs.on_pdu(&pdu, &mut [0u8; 4]);
                assert_eq!(reply, 0);
                seen.extend(notification);
            }
        }
        panic!("the glasses never stopped asking");
    }

    fn ready() -> (Ancs, Phone) {
        let mut ancs = Ancs::new();
        let mut phone = Phone::new();
        ancs.start();
        assert!(run(&mut ancs, &mut phone, &[]).is_empty());
        assert!(ancs.is_ready());
        (ancs, phone)
    }

    #[test]
    fn nothing_is_asked_until_started_and_one_thing_at_a_time_after() {
        let mut ancs = Ancs::new();
        let mut request = [0u8; 32];
        assert_eq!(ancs.next_request(&mut request), 0);
        ancs.start();
        assert_eq!(ancs.next_request(&mut request), 23);
        assert_eq!(ancs.next_request(&mut request), 0, "the first is not answered yet");
    }

    #[test]
    fn the_service_is_found_and_subscribed_to_answers_first() {
        let (_, phone) = ready();
        assert!(phone.subscribed_data && phone.subscribed_source);
    }

    #[test]
    fn a_phone_that_does_not_share_notifications_is_left_alone_until_asked_again() {
        let mut ancs = Ancs::new();
        let mut phone = Phone::new();
        phone.shares = false;
        ancs.start();
        run(&mut ancs, &mut phone, &[]);
        assert!(ancs.is_unavailable());
        assert_eq!(ancs.next_request(&mut [0u8; 32]), 0);
        phone.shares = true;
        ancs.start();
        run(&mut ancs, &mut phone, &[]);
        assert!(ancs.is_ready());
    }

    #[test]
    fn a_new_notification_is_fetched_whole_however_the_answer_is_cut_up() {
        let texts = [("com.apple.MobileSMS", "Dana Whitfield", "Running ten minutes late, save me a seat. \u{1F64F}")];
        for chunk in [1, 7, 20, 182, 400] {
            let (mut ancs, mut phone) = ready();
            phone.chunk = chunk;
            assert_eq!(ancs.on_pdu(&Phone::announce(EVENT_ADDED, 0, 4, 0), &mut [0u8; 4]), (0, None));
            let seen = run(&mut ancs, &mut phone, &texts);
            assert_eq!(seen.len(), 1, "in pieces of {chunk}");
            assert_eq!(seen[0].app, "com.apple.MobileSMS");
            assert_eq!(seen[0].title, "Dana Whitfield");
            assert_eq!(seen[0].message, "Running ten minutes late, save me a seat.", "without the emoji the font has not got");
            assert_eq!(seen[0].category, 4);
        }
    }

    #[test]
    fn old_changed_and_removed_notifications_are_not_shown() {
        let (mut ancs, mut phone) = ready();
        let texts = [("a", "b", "c")];
        ancs.on_pdu(&Phone::announce(EVENT_ADDED, FLAG_PRE_EXISTING, 4, 0), &mut [0u8; 4]);
        ancs.on_pdu(&Phone::announce(1, 0, 4, 0), &mut [0u8; 4]);
        ancs.on_pdu(&Phone::announce(2, 0, 4, 0), &mut [0u8; 4]);
        assert!(run(&mut ancs, &mut phone, &texts).is_empty());
        assert!(phone.asked.is_empty());
    }

    #[test]
    fn several_at_once_are_fetched_in_turn_and_a_vanished_one_is_skipped() {
        let (mut ancs, mut phone) = ready();
        let texts = [("com.microsoft.skype.teams", "Priya", "Standup moved to 10"), ("com.microsoft.Office.Outlook", "Luis Ortega", "Q3 numbers attached")];
        for id in [0, 7, 1] {
            ancs.on_pdu(&Phone::announce(EVENT_ADDED, 0, 6, id), &mut [0u8; 4]);
        }
        let seen = run(&mut ancs, &mut phone, &texts);
        assert_eq!(phone.asked, [0, 7, 1]);
        let titles: List<&str> = seen.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, ["Priya", "Luis Ortega"]);
    }

    #[test]
    fn long_and_odd_text_is_cut_between_characters_and_kept_on_one_line() {
        let (mut ancs, mut phone) = ready();
        let long = "é".repeat(200);
        let texts = [("com.example.app", "Line one\nline two", long.as_str())];
        ancs.on_pdu(&Phone::announce(EVENT_ADDED, 0, 0, 0), &mut [0u8; 4]);
        // The phone would cut the message itself; this one does not, and the answer is too long
        // to keep, so it is dropped without stopping the next.
        assert!(run(&mut ancs, &mut phone, &texts).is_empty());
        let texts = [("com.example.app", "Line one\nline two", &long[..180])];
        ancs.on_pdu(&Phone::announce(EVENT_ADDED, 0, 0, 0), &mut [0u8; 4]);
        let seen = run(&mut ancs, &mut phone, &texts);
        assert_eq!(seen[0].title, "Line one line two");
        // 90 letters of two bytes each, shown without their accents.
        assert_eq!(seen[0].message.len(), 90);
        assert!(seen[0].message.chars().all(|ch| ch == 'e'));
    }

    #[test]
    fn an_answer_that_never_finishes_is_given_up_on() {
        let (mut ancs, _) = ready();
        let mut request = [0u8; 32];
        ancs.on_pdu(&Phone::announce(EVENT_ADDED, 0, 0, 5), &mut [0u8; 4]);
        assert_eq!(ancs.next_request(&mut request), 15);
        ancs.on_pdu(&[ATT_WRITE_RSP], &mut [0u8; 4]);
        // The answer never comes; other notifications keep being announced.
        for id in 6..10 {
            assert_eq!(ancs.next_request(&mut request), 0, "still waiting");
            ancs.on_pdu(&Phone::announce(EVENT_ADDED, 0, 0, id), &mut [0u8; 4]);
        }
        assert_eq!(ancs.next_request(&mut request), 15);
        assert_eq!(request[4..8], 6u32.to_le_bytes());
    }

    #[test]
    fn when_the_phones_services_change_the_glasses_look_again() {
        let (mut ancs, mut phone) = ready();
        let mut reply = [0u8; 4];
        let (len, _) = ancs.on_pdu(&[ATT_INDICATION, 0x03, 0x00, 0x01, 0x00, 0xFF, 0xFF], &mut reply);
        assert_eq!((len, reply[0]), (1, ATT_CONFIRMATION));
        assert!(!ancs.is_ready());
        phone.subscribed_data = false;
        run(&mut ancs, &mut phone, &[]);
        assert!(ancs.is_ready() && phone.subscribed_data);
    }

    #[test]
    fn answers_nobody_asked_for_and_rubbish_change_nothing() {
        let (mut ancs, _) = ready();
        for pdu in [&[][..], &[ATT_WRITE_RSP], &[ATT_ERROR_RSP, 0x12, 0, 0, 0x0A], &[ATT_NOTIFICATION, 0x22], &[ATT_READ_BY_TYPE_RSP, 0], &[ATT_NOTIFICATION, 0x28, 0x00, 1, 2, 3]] {
            assert_eq!(ancs.on_pdu(pdu, &mut [0u8; 4]), (0, None));
        }
        assert!(ancs.is_ready());
        assert!(!is_client_pdu(0x12) && !is_client_pdu(0x02) && !is_client_pdu(0x52));
    }

    #[test]
    fn text_the_font_cannot_draw_is_made_plain_or_left_out() {
        let mut out = String::<64>::new();
        put(&mut out, "Don\u{2019}t  be \u{201C}late\u{201D} \u{2014} caf\u{e9} at 5\u{2026} \u{1F600}\u{4F60}\u{597D} ok\n".as_bytes());
        assert_eq!(out.as_str(), "Don't be \"late\" - cafe at 5... ok");
        let mut out = String::<8>::new();
        put(&mut out, "\u{1F600} a\u{2026}\u{2026}\u{2026}".as_bytes());
        assert_eq!(out.as_str(), "a.......", "cut where it is full");
    }
}
