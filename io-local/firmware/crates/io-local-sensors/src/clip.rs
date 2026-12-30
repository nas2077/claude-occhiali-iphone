//! What the charging cable asks and what it is told.
//!
//! The cable (the stock firmware calls it the charging clip) takes its power away for a moment
//! and, over the same contacts, asks the glasses what to supply. Stock answers with a voltage, a
//! current and how long to wait before asking again; a cable that gets no answer asks again about
//! every 27 seconds and the batteries gain next to nothing. Read out of Strix OS 1.0.8.22
//! (`TypeCToChargingClip.c` and its charger-box service).
//!
//! A frame is `AA 55`, a command, then data: 33 bytes in all (53 for command 5), the last being
//! a check on the ones before it. The cable's frames end in a CRC-8 (polynomial 7); the answer
//! stock sends ends in a plain sum.
//!
//! The charging case speaks the same frames in the same way, with commands 1 (put in, and then
//! to keep charging), 2 (its button held) and 3 (its button pressed). Byte 3 is 0 in a question
//! and 1 in an answer, and both ends use the CRC-8. A case that gets no answer stops charging
//! after about a minute. Read out of the case's own firmware (1.1.42) and stock's answers.
//! The case's other commands (5 to 7, and 0xF0 up) have to do with updates: never answered.

/// Length of the frames used here.
pub const FRAME_LEN: usize = 33;
/// The cable's question, and the command of the answer.
pub const ASK: u8 = 0xA0;

const LONG_FRAME_LEN: usize = 53;
const LONG_COMMAND: u8 = 5;
/// The current stock always asks for, in milliamps.
const CURRENT_MA: u16 = 1000;

/// The sum that ends the answer.
pub fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |sum, b| sum.wrapping_add(*b))
}

/// The CRC-8 (polynomial 7, starting from 0) that ends the cable's frames.
pub fn crc8(bytes: &[u8]) -> u8 {
    let mut crc = 0u8;
    for byte in bytes {
        crc ^= *byte;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 { (crc << 1) ^ 0x07 } else { crc << 1 };
        }
    }
    crc
}

/// What the cable said about itself in its question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    pub command: u8,
    pub hw_id: u8,
    pub min_mv: u16,
    pub max_mv: u16,
    pub min_ma: u16,
    pub max_ma: u16,
    /// Whether the frame's last byte matched either check. The glasses answer either way: the
    /// answer only says what the batteries need.
    pub checked: bool,
    /// The frame's last byte.
    pub check: u8,
}

/// The first whole frame in what has been received, if there is one yet.
pub fn find_frame(received: &[u8]) -> Option<Asked> {
    let mut at = 0;
    while at + 3 <= received.len() {
        if received[at] != 0xAA || received[at + 1] != 0x55 {
            at += 1;
            continue;
        }
        let command = received[at + 2];
        let len = if command == LONG_COMMAND { LONG_FRAME_LEN } else { FRAME_LEN };
        let Some(frame) = received.get(at..at + len) else {
            return None;
        };
        let check = frame[len - 1];
        let checked = crc8(&frame[..len - 1]) == check || checksum(&frame[..len - 1]) == check;
        let word = |i: usize| u16::from_le_bytes([frame[i], frame[i + 1]]);
        return Some(Asked {
            command,
            hw_id: frame[4],
            min_mv: word(5),
            max_mv: word(7),
            min_ma: word(9),
            max_ma: word(11),
            checked,
            check,
        });
    }
    None
}

/// The voltage to ask for and the seconds until the cable should ask again, from the lower of
/// the two batteries' voltages (`None` when neither could be read). Stock's rule: 750 mV above
/// the battery, between 4100 and 5000; ask again in 60 seconds once at 5000, in 5 seconds for a
/// battery at or under 3799 mV, otherwise in 30.
pub fn answer_for(lowest_battery_mv: Option<u16>) -> (u16, u16) {
    let Some(low) = lowest_battery_mv else {
        return (4500, 5);
    };
    let mv = low.saturating_add(750).clamp(4100, 5000);
    let wait_s = if mv >= 5000 {
        60
    } else if low <= 3799 {
        5
    } else {
        30
    };
    (mv, wait_s)
}

/// The answer frame.
pub fn answer(mv: u16, wait_s: u16) -> [u8; FRAME_LEN] {
    let mut frame = [0u8; FRAME_LEN];
    frame[..4].copy_from_slice(&[0xAA, 0x55, ASK, 0x01]);
    frame[4..6].copy_from_slice(&mv.to_le_bytes());
    frame[6..8].copy_from_slice(&CURRENT_MA.to_le_bytes());
    frame[8..10].copy_from_slice(&wait_s.to_le_bytes());
    frame[10..12].copy_from_slice(&1u16.to_le_bytes());
    frame[12] = 0x01;
    frame[13] = 0x00;
    frame[14] = 0x10;
    frame[FRAME_LEN - 1] = checksum(&frame[..FRAME_LEN - 1]);
    frame
}

/// What the case asked: one of [`CASE_COMMANDS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaseAsked {
    pub command: u8,
    /// The case's own battery, in percent, and whether its adapter is plugged in.
    pub percent: u8,
    pub adapter: bool,
}

/// The case's questions that are answered.
pub const CASE_COMMANDS: core::ops::RangeInclusive<u8> = 1..=3;

/// What was heard on the contacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// The charging cable's question, answered whether or not its check matched.
    Cable(Asked),
    /// The charging case's question, whole and with its check right.
    Case(CaseAsked),
    /// Some other whole frame with its check right: not answered.
    Other(u8),
}

/// What has been received while listening: the last [`Window::SIZE`] bytes, so that noise
/// before a question, however long, does not push the question out.
pub struct Window {
    bytes: [u8; Self::SIZE],
    len: usize,
    /// Bytes received in all.
    pub total: usize,
    /// The first eight of them, for the log.
    pub first: [u8; 8],
}

impl Default for Window {
    fn default() -> Self {
        Self::new()
    }
}

impl Window {
    pub const SIZE: usize = 96;

    pub const fn new() -> Self {
        Self { bytes: [0; Self::SIZE], len: 0, total: 0, first: [0; 8] }
    }

    pub fn push(&mut self, byte: u8) {
        if self.len == Self::SIZE {
            self.bytes.copy_within(1.., 0);
            self.len -= 1;
        }
        self.bytes[self.len] = byte;
        self.len += 1;
        if let Some(slot) = self.first.get_mut(self.total) {
            *slot = byte;
        }
        self.total = self.total.saturating_add(1);
    }

    /// The first question in what has been received, if there is one yet. Every place a frame
    /// could begin is tried, so one spoilt by noise does not hide the one sent after it.
    pub fn heard(&self) -> Option<Heard> {
        let received = &self.bytes[..self.len];
        (0..received.len()).find_map(|at| {
            let rest = &received[at..];
            if rest.len() < 3 || rest[0] != 0xAA || rest[1] != 0x55 {
                return None;
            }
            let found = find_frame(rest)?;
            // `find_frame` looks further on if it finds nothing here; that place gets its own turn.
            if found.command != rest[2] {
                return None;
            }
            if found.command == ASK {
                return Some(Heard::Cable(found));
            }
            let len = if found.command == LONG_COMMAND { LONG_FRAME_LEN } else { FRAME_LEN };
            if crc8(&rest[..len - 1]) != rest[len - 1] {
                return None;
            }
            if !CASE_COMMANDS.contains(&found.command) {
                return Some(Heard::Other(found.command));
            }
            // 1 there is an answer: the glasses' own, heard back on the one wire.
            (rest[3] == 0).then_some(Heard::Case(CaseAsked {
                command: found.command,
                percent: rest[4],
                adapter: rest[5] != 0,
            }))
        })
    }
}

/// What the glasses tell the case about themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Told {
    /// The lower of the two batteries, in percent.
    pub percent: u8,
    /// They take a charge when given one.
    pub charging: bool,
    /// They are looking for a phone.
    pub advertising: bool,
    /// The lower battery's voltage in millivolts; 0 when not known, which the case takes as
    /// "supply 5000 mV".
    pub mv: u16,
}

/// The answer to the case's `command`, laid out as stock's; `None` for a command that is not
/// answered.
pub fn case_answer(command: u8, told: &Told) -> Option<[u8; FRAME_LEN]> {
    if !CASE_COMMANDS.contains(&command) {
        return None;
    }
    let mut frame = [0u8; FRAME_LEN];
    frame[..4].copy_from_slice(&[0xAA, 0x55, command, 0x01]);
    let percent = told.percent.min(100);
    frame[4] = percent;
    frame[5] = told.charging as u8;
    if command == 1 {
        frame[6] = told.advertising as u8;
        // "The case needs an update": 1 would put it in its update mode. Never anything but 0.
        frame[7] = 0;
        // 8 is "shutting down"; 13 is "asleep". The glasses are neither when they answer.
        frame[9..11].copy_from_slice(&told.mv.to_be_bytes());
        frame[11] = percent;
        // Stock's product generation.
        frame[12] = 0x10;
    }
    frame[FRAME_LEN - 1] = crc8(&frame[..FRAME_LEN - 1]);
    Some(frame)
}

/// Keeps a line that could come often out of the short log: said at once when what it says is
/// new, and otherwise once a minute at most.
#[derive(Debug, Default)]
pub struct Seldom {
    last: Option<(u8, u64)>,
    left_out: u32,
}

impl Seldom {
    const EVERY_MS: u64 = 60_000;

    pub const fn new() -> Self {
        Self { last: None, left_out: 0 }
    }

    /// Whether to say it now: how many were left out since the last.
    pub fn say(&mut self, what: u8, now_ms: u64) -> Option<u32> {
        if self.last.is_some_and(|(was, at)| was == what && now_ms.saturating_sub(at) < Self::EVERY_MS) {
            self.left_out = self.left_out.saturating_add(1);
            return None;
        }
        self.last = Some((what, now_ms));
        Some(core::mem::take(&mut self.left_out))
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::vec::Vec;

    fn question() -> Vec<u8> {
        let mut frame = std::vec![0u8; FRAME_LEN];
        frame[..3].copy_from_slice(&[0xAA, 0x55, ASK]);
        frame[4] = 7;
        frame[5..7].copy_from_slice(&3600u16.to_le_bytes());
        frame[7..9].copy_from_slice(&5200u16.to_le_bytes());
        frame[9..11].copy_from_slice(&100u16.to_le_bytes());
        frame[11..13].copy_from_slice(&1500u16.to_le_bytes());
        frame[FRAME_LEN - 1] = crc8(&frame[..FRAME_LEN - 1]);
        frame
    }

    #[test]
    fn the_crc_is_the_common_one() {
        // CRC-8 of "123456789" with polynomial 7 and no start value is 0xF4.
        assert_eq!(crc8(b"123456789"), 0xF4);
    }

    #[test]
    fn the_cables_question_is_found_after_noise_and_read() {
        let mut received = std::vec![0x00, 0xFF, 0xAA, 0x13];
        received.extend(question());
        let asked = find_frame(&received).unwrap();
        assert_eq!(
            asked,
            Asked { command: ASK, hw_id: 7, min_mv: 3600, max_mv: 5200, min_ma: 100, max_ma: 1500, checked: true, check: received[36] }
        );
    }

    #[test]
    fn a_frame_still_arriving_is_not_a_question_and_a_wrong_check_is_marked() {
        let whole = question();
        assert_eq!(find_frame(&whole[..FRAME_LEN - 1]), None);
        let mut wrong = whole.clone();
        wrong[10] ^= 1;
        assert_eq!(find_frame(&wrong).map(|f| f.checked), Some(false));
        assert_eq!(find_frame(&[]), None);
        assert_eq!(find_frame(&[0xAA, 0x55]), None);
    }

    #[test]
    fn the_voltage_follows_the_lower_battery_as_stock_does() {
        assert_eq!(answer_for(None), (4500, 5));
        assert_eq!(answer_for(Some(3000)), (4100, 5));
        assert_eq!(answer_for(Some(3799)), (4549, 5));
        assert_eq!(answer_for(Some(3800)), (4550, 30));
        assert_eq!(answer_for(Some(4249)), (4999, 30));
        assert_eq!(answer_for(Some(4250)), (5000, 60));
        assert_eq!(answer_for(Some(4400)), (5000, 60));
    }

    #[test]
    fn the_answer_is_laid_out_and_summed_as_stock_sends_it() {
        let frame = answer(5000, 60);
        assert_eq!(&frame[..15], &[0xAA, 0x55, 0xA0, 0x01, 0x88, 0x13, 0xE8, 0x03, 0x3C, 0x00, 0x01, 0x00, 0x01, 0x00, 0x10]);
        assert!(frame[15..32].iter().all(|b| *b == 0));
        assert_eq!(frame[32], checksum(&frame[..32]));
        // An answer is itself a well-formed frame.
        assert_eq!(find_frame(&frame).map(|f| f.command), Some(ASK));
    }

    // ----- the charging case -----

    fn case_question(command: u8) -> Vec<u8> {
        let mut frame = std::vec![0u8; FRAME_LEN];
        // Percent, adapter, version 1.1.42, vendor, lid closed.
        frame[..11].copy_from_slice(&[0xAA, 0x55, command, 0, 77, 1, 1, 1, 42, 3, 1]);
        frame[FRAME_LEN - 1] = crc8(&frame[..FRAME_LEN - 1]);
        frame
    }

    fn listen(bytes: &[u8]) -> Option<Heard> {
        let mut window = Window::new();
        for byte in bytes {
            window.push(*byte);
        }
        window.heard()
    }

    const TOLD: Told = Told { percent: 63, charging: true, advertising: true, mv: 3912 };

    #[test]
    fn the_cases_three_questions_are_heard() {
        for command in 1..=3 {
            assert_eq!(
                listen(&case_question(command)),
                Some(Heard::Case(CaseAsked { command, percent: 77, adapter: true }))
            );
        }
    }

    #[test]
    fn a_case_question_needs_every_bit_right() {
        let whole = case_question(1);
        for at in 0..FRAME_LEN * 8 {
            let mut wrong = whole.clone();
            wrong[at / 8] ^= 1 << (at % 8);
            assert!(!matches!(listen(&wrong), Some(Heard::Case(_))), "bit {at}");
        }
        // The cable's plain sum is not the case's check.
        let mut summed = whole.clone();
        summed[FRAME_LEN - 1] = checksum(&whole[..FRAME_LEN - 1]);
        assert_ne!(summed, whole);
        assert_eq!(listen(&summed), None);
        assert_eq!(listen(&whole[..FRAME_LEN - 1]), None, "not all there yet");
    }

    #[test]
    fn a_question_is_found_after_any_noise_and_after_a_spoilt_one() {
        // More noise than the window holds, a frame's beginning, and a spoilt question.
        let mut received: Vec<u8> = (0..500u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        received.extend([0xAA, 0x55, 0x01, 0x00]);
        let mut spoilt = case_question(1);
        spoilt[8] ^= 0x10;
        received.extend(spoilt);
        assert_eq!(listen(&received), None);
        received.extend(case_question(1));
        assert_eq!(listen(&received), Some(Heard::Case(CaseAsked { command: 1, percent: 77, adapter: true })));
    }

    #[test]
    fn noise_alone_is_never_answered() {
        let mut x = 0x1234_5678u32;
        let mut window = Window::new();
        for _ in 0..200_000 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            window.push((x >> 11) as u8);
            assert_eq!(window.heard(), None);
        }
        assert_eq!(window.total, 200_000);
        for byte in [0x00, 0xFF, 0xAA, 0x55] {
            assert_eq!(listen(&[byte; 300]), None);
        }
    }

    #[test]
    fn the_cable_is_heard_as_before() {
        let whole = question();
        assert!(matches!(listen(&whole), Some(Heard::Cable(asked)) if asked.checked && asked.hw_id == 7));
        // Its question is answered with the check wrong too, as it always was.
        let mut wrong = whole.clone();
        wrong[10] ^= 1;
        assert!(matches!(listen(&wrong), Some(Heard::Cable(asked)) if !asked.checked));
    }

    #[test]
    fn answers_and_other_commands_are_not_answered() {
        // The glasses' own answer heard back.
        for command in 1..=3 {
            assert_eq!(listen(&case_answer(command, &TOLD).unwrap()), None);
        }
        for command in (0..=255u8).filter(|c| !(1..=3).contains(c)) {
            assert_eq!(case_answer(command, &TOLD), None);
            if command != ASK && command != LONG_COMMAND {
                assert_eq!(listen(&case_question(command)), Some(Heard::Other(command)));
            }
        }
    }

    #[test]
    fn the_answers_are_laid_out_as_stocks() {
        let one = case_answer(1, &TOLD).unwrap();
        assert_eq!(&one[..14], &[0xAA, 0x55, 1, 1, 63, 1, 1, 0, 0, 0x0F, 0x48, 63, 0x10, 0]);
        let two = case_answer(2, &TOLD).unwrap();
        assert_eq!(&two[..14], &[0xAA, 0x55, 2, 1, 63, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
        let three = case_answer(3, &TOLD).unwrap();
        assert_eq!(&three[..14], &[0xAA, 0x55, 3, 1, 63, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
        for frame in [one, two, three] {
            assert!(frame[14..32].iter().all(|b| *b == 0));
            assert_eq!(frame[32], crc8(&frame[..32]));
        }
    }

    #[test]
    fn no_answer_ever_asks_for_a_case_update() {
        for percent in 0..=255 {
            for flags in 0..4 {
                for mv in [0, 1, 0x0101, 2850, 4530, u16::MAX] {
                    let told = Told { percent, charging: flags & 1 != 0, advertising: flags & 2 != 0, mv };
                    let frame = case_answer(1, &told).unwrap();
                    assert_eq!(frame[7], 0);
                    assert_eq!(frame[8], 0);
                    assert!(frame[4] <= 100);
                }
            }
        }
    }

    #[test]
    fn a_line_is_said_once_a_minute_or_when_it_is_new() {
        let mut seldom = Seldom::new();
        assert_eq!(seldom.say(1, 1_000), Some(0));
        assert_eq!(seldom.say(1, 6_000), None);
        assert_eq!(seldom.say(1, 60_999), None);
        assert_eq!(seldom.say(1, 61_000), Some(2));
        assert_eq!(seldom.say(3, 61_500), Some(0));
    }
}
