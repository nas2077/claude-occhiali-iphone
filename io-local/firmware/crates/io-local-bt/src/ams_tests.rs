use super::*;
use std::vec;
use std::vec::Vec as List;

const SERVICE: (u16, u16) = (0x0040, 0x004A);
const COMMANDS: u16 = 0x0042;
const COMMANDS_CONFIG: u16 = 0x0043;
const UPDATES: u16 = 0x0045;
const UPDATES_CONFIG: u16 = 0x0046;
const WHOLE: u16 = 0x0048;
const GATT: (u16, u16) = (0x0006, 0x0009);
const CHANGED: u16 = 0x0008;
const CHANGED_CONFIG: u16 = 0x0009;

/// An iPhone's side: the attributes it serves and what it does with what it is sent.
struct Phone {
    has_media: bool,
    has_commands: bool,
    tells_commands: bool,
    tells_updates: bool,
    tells_changes: bool,
    asked: List<List<u8>>,
    commands: List<u8>,
    /// What each entity and attribute is now.
    now: List<(u8, u8, &'static str)>,
    known: List<u8>,
}

fn update(entity: u8, attribute: u8, flags: u8, value: &[u8]) -> List<u8> {
    let mut pdu = vec![ATT_NOTIFICATION, UPDATES as u8, 0, entity, attribute, flags];
    pdu.extend(value);
    pdu
}

fn known(commands: &[u8]) -> List<u8> {
    let mut pdu = vec![ATT_NOTIFICATION, COMMANDS as u8, 0];
    pdu.extend(commands);
    pdu
}

const SERVICES_CHANGED: [u8; 7] = [ATT_INDICATION, CHANGED as u8, 0, 0x01, 0x00, 0xFF, 0xFF];

impl Phone {
    fn new() -> Self {
        Self {
            has_media: true,
            has_commands: true,
            tells_commands: false,
            tells_updates: false,
            tells_changes: false,
            asked: List::new(),
            commands: List::new(),
            now: vec![(0, 0, "Tunes"), (0, 1, "1,1.0,12.5"), (2, 0, "The Paper Lanterns"), (2, 1, "Harbour"), (2, 2, "Slow Tide"), (2, 3, "215.4")],
            known: vec![0, 1, 2, 3, 4, 5, 6, 9, 10],
        }
    }

    fn error(request: &[u8], code: u8) -> List<List<u8>> {
        vec![vec![ATT_ERROR_RSP, request[0], request[1], request[2], code]]
    }

    fn answer(&mut self, request: &[u8]) -> List<List<u8>> {
        let start = u16::from_le_bytes([request[1], request[2]]);
        match request[0] {
            ATT_FIND_BY_TYPE_VALUE_REQ => {
                assert_eq!(request[5..7], [0x00, 0x28]);
                let found = match &request[7..] {
                    uuid if uuid == SERVICE_UUID && self.has_media => SERVICE,
                    [0x01, 0x18] => GATT,
                    _ => return Self::error(request, 0x0A),
                };
                vec![vec![ATT_FIND_BY_TYPE_VALUE_RSP, found.0 as u8, 0, found.1 as u8, 0]]
            }
            ATT_READ_BY_TYPE_REQ => {
                let mut all = vec![(0x0044u16, UPDATES, ENTITY_UPDATE_UUID), (0x0047, WHOLE, ENTITY_ATTRIBUTE_UUID)];
                if self.has_commands {
                    all.insert(0, (0x0041, COMMANDS, REMOTE_COMMAND_UUID));
                }
                let Some((declared, value, uuid)) = all.into_iter().find(|one| one.0 >= start) else { return Self::error(request, 0x0A) };
                let mut out = vec![ATT_READ_BY_TYPE_RSP, 21, declared as u8, 0, 0x10, value as u8, 0];
                out.extend(uuid);
                vec![out]
            }
            ATT_FIND_INFO_REQ => {
                let end = u16::from_le_bytes([request[3], request[4]]);
                if [COMMANDS, UPDATES, WHOLE].contains(&start) {
                    let mut out = vec![ATT_FIND_INFO_RSP, 2, start as u8, 0];
                    out.extend([0u8; 16]);
                    return vec![out];
                }
                let short = [
                    (0x0006u16, 0x2800u16), (0x0007, 0x2803), (CHANGED, 0x2A05), (CHANGED_CONFIG, 0x2902),
                    (0x0040, 0x2800), (0x0041, 0x2803), (COMMANDS_CONFIG, 0x2902), (0x0044, 0x2803), (UPDATES_CONFIG, 0x2902), (0x0047, 0x2803),
                ];
                let mut out = vec![ATT_FIND_INFO_RSP, 1];
                for handle in start..=end {
                    let Some((_, uuid)) = short.iter().find(|one| one.0 == handle) else { break };
                    out.extend(handle.to_le_bytes());
                    out.extend(uuid.to_le_bytes());
                }
                if out.len() == 2 { Self::error(request, 0x0A) } else { vec![out] }
            }
            ATT_WRITE_REQ => {
                let value = &request[3..];
                let mut out = vec![vec![ATT_WRITE_RSP]];
                match start {
                    COMMANDS_CONFIG => {
                        self.tells_commands = value == [1, 0];
                        if self.tells_commands {
                            out.push(known(&self.known));
                        }
                    }
                    UPDATES_CONFIG => self.tells_updates = value == [1, 0],
                    CHANGED_CONFIG => self.tells_changes = value == [2, 0],
                    // Asked for reports before subscribing to them: the wrong state.
                    UPDATES if !self.tells_updates => return Self::error(request, 0xA0),
                    UPDATES => {
                        self.asked.push(value.to_vec());
                        for attribute in &value[1..] {
                            let (_, _, text) = self.now.iter().find(|one| (one.0, one.1) == (value[0], *attribute)).copied().unwrap_or((0, 0, ""));
                            out.push(update(value[0], *attribute, 0, text.as_bytes()));
                        }
                    }
                    COMMANDS if self.known.contains(&value[0]) => self.commands.extend(value),
                    COMMANDS => return Self::error(request, 0xA1),
                    _ => return Self::error(request, 0x01),
                }
                out
            }
            other => panic!("the glasses sent request {other:#x}"),
        }
    }
}

/// Lets the glasses and the phone talk until neither has anything to say.
fn run(ams: &mut Ams, phone: &mut Phone) -> usize {
    let mut request = [0u8; 32];
    for round in 0..100 {
        let len = ams.next_request(&mut request);
        if len == 0 {
            return round;
        }
        for pdu in phone.answer(&request[..len]) {
            assert!(crate::ancs::is_client_pdu(pdu[0]));
            ams.on_pdu(&pdu, 1_000);
        }
    }
    panic!("the glasses never stopped asking");
}

fn ready() -> (Ams, Phone) {
    let (mut ams, mut phone) = (Ams::new(), Phone::new());
    ams.want(true);
    ams.start();
    run(&mut ams, &mut phone);
    assert!(ams.is_ready());
    (ams, phone)
}

#[test]
fn nothing_is_asked_until_it_is_wanted_and_the_link_is_ready() {
    let (mut ams, mut request) = (Ams::new(), [0u8; 32]);
    ams.start();
    assert_eq!(ams.next_request(&mut request), 0, "not wanted");
    ams.want(true);
    assert_eq!(ams.next_request(&mut request), 0, "not encrypted");
    ams.start();
    assert_eq!(ams.next_request(&mut request), 23);
    assert_eq!(ams.next_request(&mut request), 0, "the first is not answered yet");
}

#[test]
fn it_subscribes_once_and_asks_for_no_more_than_is_shown() {
    let (mut ams, mut phone) = ready();
    assert!(phone.tells_commands && phone.tells_updates && !phone.tells_changes);
    // Not the volume, nor the queue.
    assert_eq!(phone.asked, [vec![0, 0, 1], vec![2, 0, 1, 2, 3]]);
    let playing = ams.take_changed().unwrap().clone();
    assert_eq!((playing.title.as_str(), playing.artist.as_str(), playing.album.as_str(), playing.player.as_str()), ("Slow Tide", "The Paper Lanterns", "Harbour", "Tunes"));
    assert_eq!((playing.playing, playing.duration_ms, playing.position_ms(1_000), playing.position_ms(3_000)), (true, 215_400, 12_500, 14_500));
    assert!(ams.take_changed().is_none(), "told once");
    // However long it goes on, nothing more is asked.
    assert_eq!(run(&mut ams, &mut phone), 0);
    assert!(!ams.is_waiting());
}

#[test]
fn a_command_is_sent_only_if_the_player_knows_it() {
    let (mut ams, mut phone) = ready();
    assert!(ams.command(Command::Next) && ams.command(Command::PlayPause));
    run(&mut ams, &mut phone);
    assert_eq!(phone.commands, [3, 2]);
    // The player changes and with it what it knows: a radio station has no next.
    phone.known = vec![0, 1, 2];
    ams.on_pdu(&known(&[0, 1, 2]), 0);
    assert!(!ams.command(Command::Next) && !ams.command(Command::Louder) && ams.command(Command::PlayPause));
    run(&mut ams, &mut phone);
    assert_eq!(phone.commands, [3, 2, 2]);
    // One that the phone refuses after all changes nothing.
    phone.known.clear();
    assert!(ams.command(Command::PlayPause));
    run(&mut ams, &mut phone);
    assert!(ams.is_ready());
    // An empty list, and one with numbers that are not used yet.
    ams.on_pdu(&known(&[]), 0);
    assert!(!ams.command(Command::PlayPause));
    ams.on_pdu(&known(&[200, 255, 14, 4]), 0);
    assert!(ams.command(Command::Previous) && !ams.command(Command::PlayPause));
}

#[test]
fn a_phone_without_commands_still_says_what_plays() {
    let (mut ams, mut phone) = (Ams::new(), Phone::new());
    phone.has_commands = false;
    ams.want(true);
    ams.start();
    run(&mut ams, &mut phone);
    assert!(ams.is_ready() && ams.take_changed().is_some() && !ams.command(Command::PlayPause));
}

#[test]
fn without_the_service_the_phone_is_asked_to_say_when_it_comes_and_then_left_alone() {
    let (mut ams, mut phone) = (Ams::new(), Phone::new());
    phone.has_media = false;
    ams.want(true);
    ams.start();
    run(&mut ams, &mut phone);
    assert!(!ams.is_ready() && phone.tells_changes);
    assert_eq!(run(&mut ams, &mut phone), 0, "no asking again");
    assert!(ams.take_changed().is_none());
    phone.has_media = true;
    ams.on_pdu(&SERVICES_CHANGED, 0);
    run(&mut ams, &mut phone);
    assert!(ams.is_ready() && ams.take_changed().is_some());
    // And it goes again.
    phone.has_media = false;
    ams.on_pdu(&SERVICES_CHANGED, 0);
    assert!(!ams.take_changed().unwrap().is_something());
    run(&mut ams, &mut phone);
    assert!(!ams.is_ready());
}

#[test]
fn after_a_lost_link_it_begins_again_and_shows_nothing_meanwhile() {
    let (mut ams, _) = ready();
    ams.take_changed();
    ams.reset();
    assert!(!ams.take_changed().unwrap().is_something());
    assert_eq!(ams.next_request(&mut [0u8; 32]), 0, "until the link is encrypted");
    let mut phone = Phone::new();
    ams.start();
    run(&mut ams, &mut phone);
    assert!(phone.tells_updates && ams.take_changed().unwrap().is_something());
}

#[test]
fn no_longer_wanted_it_lets_go_and_has_it_back_without_a_search() {
    let (mut ams, mut phone) = ready();
    ams.take_changed();
    ams.want(false);
    assert!(!ams.take_changed().unwrap().is_something());
    run(&mut ams, &mut phone);
    assert!(!phone.tells_commands && !phone.tells_updates && !ams.command(Command::PlayPause));
    ams.want(true);
    assert_eq!(run(&mut ams, &mut phone), 4, "two subscriptions and two questions");
    assert!(ams.is_ready() && ams.take_changed().unwrap().is_something());
    // Dropped at any point of the search, it comes to rest and asks for no reports.
    for steps in 0..14 {
        let (mut ams, mut phone, mut request) = (Ams::new(), Phone::new(), [0u8; 32]);
        ams.want(true);
        ams.start();
        for _ in 0..steps {
            let len = ams.next_request(&mut request);
            for pdu in if len == 0 { vec![] } else { phone.answer(&request[..len]) } {
                ams.on_pdu(&pdu, 0);
            }
        }
        ams.want(false);
        run(&mut ams, &mut phone);
        assert!(!phone.tells_updates && !ams.is_ready(), "{steps}");
        ams.want(true);
        run(&mut ams, &mut phone);
        assert!(ams.is_ready(), "{steps}");
    }
}

#[test]
fn an_answer_from_before_the_services_changed_is_not_taken_for_a_new_one() {
    let (mut ams, mut phone, mut request) = (Ams::new(), Phone::new(), [0u8; 32]);
    phone.has_media = false;
    ams.want(true);
    ams.start();
    let len = ams.next_request(&mut request);
    ams.on_pdu(&phone.answer(&request[..len])[0], 0);
    // It now asks for the phone's own service; the answer comes after the change.
    let len = ams.next_request(&mut request);
    let late = phone.answer(&request[..len]).remove(0);
    ams.on_pdu(&SERVICES_CHANGED, 0);
    phone.has_media = true;
    assert_eq!(ams.next_request(&mut request), 0);
    ams.on_pdu(&late, 0);
    run(&mut ams, &mut phone);
    assert!(ams.is_ready());
}

#[test]
fn every_report_of_the_specification_is_read() {
    let (mut ams, _) = ready();
    ams.take_changed();
    let mut told = |pdu: List<u8>, now: u32| {
        ams.on_pdu(&pdu, now);
        ams.take_changed().cloned()
    };
    // The same again is no change.
    assert!(told(update(2, 2, 0, b"Slow Tide"), 1_000).is_none());
    // The place moves on as the clock does: no change. A jump is one.
    assert!(told(update(0, 1, 0, b"1,1.0,22.6"), 11_000).is_none());
    assert_eq!(told(update(0, 1, 0, b"1,1.0,100"), 12_000).unwrap().position_ms(12_000), 100_000);
    // Paused, it stands still; at another speed it moves at that.
    let paused = told(update(0, 1, 0, b"0,0.0,101.25"), 13_000).unwrap();
    assert!(!paused.playing && paused.is_something() && paused.position_ms(99_000) == 101_250);
    assert_eq!(told(update(0, 1, 0, b"1,1.5,100"), 20_000).unwrap().position_ms(22_000), 103_000);
    // Winding on and back are something going on.
    assert!(told(update(0, 1, 0, b"3,2.0,100"), 20_000).unwrap().playing);
    // Never past the end, unless there is none.
    assert_eq!(told(update(2, 3, 0, b"101.0"), 20_000).unwrap().position_ms(90_000), 101_000);
    assert_eq!(told(update(2, 3, 0, b""), 20_000).unwrap().duration_ms, 0);
    // Entities, attributes and flags that are not asked for or not known.
    for pdu in [update(1, 0, 0, b"3"), update(0, 2, 0, b"0.5"), update(2, 9, 0, b"x"), update(9, 0, 0, b"x"), update(2, 2, 0xFE, b"Slow Tide")] {
        assert!(told(pdu, 20_000).is_none());
    }
}

#[test]
fn nothing_playing_and_empty_fields() {
    let mut playing = NowPlaying::new();
    assert!(!playing.is_something() && playing.name().is_empty());
    // A player that is open and has played nothing.
    playing.take(0, 0, false, b"Tunes", 0);
    playing.take(0, 1, false, b"", 0);
    assert!(!playing.is_something());
    playing.take(0, 1, false, b"0,,", 0);
    assert!(!playing.is_something());
    // One that plays and gives no title.
    playing.take(0, 1, false, b"1,1.0,0.0", 0);
    assert_eq!(playing.name(), "Tunes");
    playing.take(0, 0, false, b"", 0);
    assert_eq!(playing.name(), "Unknown title");
    // The player is closed.
    playing.take(2, 2, false, b"Slow Tide", 0);
    assert!(playing.is_something());
    playing.take(2, 2, false, b"", 0);
    playing.take(0, 1, false, b",,", 0);
    assert!(!playing.is_something());
}

#[test]
fn long_and_cut_texts_end_between_characters() {
    let mut playing = NowPlaying::new();
    let exact = "a".repeat(TITLE_BYTES);
    playing.take(2, 2, false, exact.as_bytes(), 0);
    assert_eq!(playing.title, exact.as_str());
    playing.take(2, 2, false, "a".repeat(TITLE_BYTES + 1).as_bytes(), 0);
    assert_eq!((playing.title.len(), &playing.title[TITLE_BYTES - 4..]), (TITLE_BYTES, "a..."));
    playing.take(2, 2, false, "ab ".repeat(100).as_bytes(), 0);
    assert!(playing.title.len() <= TITLE_BYTES && playing.title.ends_with("..."));
    // Cut by the phone in the middle of a character of several bytes.
    let text = "Caf\u{e9} \u{1F3B5}".as_bytes();
    for end in 0..=text.len() {
        playing.take(2, 0, true, &text[..end], 0);
        assert!(playing.artist.is_empty() || playing.artist.ends_with("..."), "{:?}", playing.artist);
    }
    playing.take(2, 0, true, &text[..4], 0);
    assert_eq!(playing.artist, "Caf...");
    // Letters the glasses do not have.
    playing.take(2, 2, false, "\u{591C}\u{306B}\u{99C6}\u{3051}\u{308B}".as_bytes(), 0);
    assert_eq!(playing.title, NO_NAME);
    playing.take(2, 2, false, "Don\u{2019}t Stop".as_bytes(), 0);
    assert_eq!(playing.title, "Don't Stop");
}

#[test]
fn numbers_as_a_phone_writes_them() {
    for (text, value) in [
        ("", 0), ("0", 0), ("1", 1_000), ("1.0", 1_000), ("215.4", 215_400), ("0.0625", 62), ("12.", 12_000), (".5", 500),
        ("-3.0", 0), ("nan", 0), ("inf", 0), ("1.2.3", 1_200), ("99999999999999.9", u32::MAX), ("7e3", 7_000), ("215.400024", 215_400),
    ] {
        assert_eq!(thousandths(text.as_bytes()), value, "{text}");
    }
    let mut playing = NowPlaying::new();
    playing.take(0, 1, false, b"1,99999999,99999999", u32::MAX);
    assert_eq!(playing.position_ms(5), u32::MAX);
}

#[test]
fn tracks_that_change_fast_are_told_as_the_last_one() {
    let (mut ams, _) = ready();
    ams.take_changed();
    for at in 0..50u8 {
        ams.on_pdu(&update(2, 2, 0, &[b'A' + at % 26]), at as u32);
        ams.on_pdu(&update(2, 0, 0, &[b'a' + at % 26]), at as u32);
    }
    let playing = ams.take_changed().unwrap();
    assert_eq!((playing.title.as_str(), playing.artist.as_str()), ("X", "x"));
    assert!(ams.take_changed().is_none());
}

#[test]
fn no_bytes_at_all_do_harm() {
    let mut seed = 0x2545_F491u32;
    let mut next = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % below
    };
    let opcodes = [0x00, 0x01, 0x05, 0x07, 0x09, 0x0B, 0x13, 0x1B, 0x1B, 0x1B, 0x1D, 0xFF];
    let mut request = [0u8; 32];
    for round in 0..4_000 {
        let (mut ams, mut phone) = if round % 2 == 0 { ready() } else { (Ams::new(), Phone::new()) };
        ams.want(true);
        ams.start();
        for _ in 0..30 {
            let mut pdu: List<u8> = (0..next(260)).map(|_| next(256) as u8).collect();
            if pdu.len() >= 6 && next(4) > 0 {
                pdu[0] = opcodes[next(opcodes.len())];
                pdu[1..3].copy_from_slice(&[UPDATES, COMMANDS, 0][next(3)].to_le_bytes());
                (pdu[3], pdu[4]) = (next(4) as u8, next(5) as u8);
            }
            ams.on_pdu(&pdu, next(usize::MAX) as u32);
            let len = ams.next_request(&mut request);
            assert!(len <= 23);
            if len > 0 && next(2) == 0 {
                for pdu in phone.answer(&request[..len]) {
                    ams.on_pdu(&pdu, 7);
                }
            }
            if let Some(playing) = ams.take_changed() {
                playing.position_ms(next(usize::MAX) as u32);
                assert!(playing.title.is_ascii() && playing.artist.is_ascii());
            }
        }
        // Whatever was sent, a new connection is a new beginning.
        ams.reset();
        ams.start();
        run(&mut ams, &mut Phone::new());
        assert!(ams.is_ready());
    }
}

/// The rule of the link in [`crate::ble`]: one request altogether, notifications first.
#[test]
fn two_clients_on_one_link_never_ask_at_once() {
    use crate::ancs::Ancs;
    let (mut ancs, mut ams, mut phone, mut request) = (Ancs::new(), Ams::new(), Phone::new(), [0u8; 32]);
    ams.want(true);
    ancs.start();
    ams.start();
    let mut asked = 0;
    loop {
        assert!(!(ancs.is_waiting() || ams.is_waiting()));
        let mut len = ancs.next_request(&mut request);
        if len == 0 {
            len = ams.next_request(&mut request);
        }
        if len == 0 {
            break;
        }
        asked += 1;
        // This phone does not share its notifications.
        for pdu in phone.answer(&request[..len]) {
            ams.on_pdu(&pdu, 0);
            ancs.on_pdu(&pdu, &mut [0u8; 4]);
        }
    }
    assert!(asked > 8 && ancs.is_unavailable() && ams.is_ready());
    // Notifications turned off with a question under way: the answer is still waited for.
    ancs.start();
    ancs.next_request(&mut request);
    ancs.stop();
    assert!(ancs.is_waiting());
    ancs.on_pdu(&[ATT_ERROR_RSP, request[0], 1, 0, 0x0A], &mut [0u8; 4]);
    assert!(!ancs.is_waiting() && ams.is_ready());
}
