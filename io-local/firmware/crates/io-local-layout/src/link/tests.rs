use super::*;
use crate::tests::golden;
use std::vec;
use std::vec::Vec;

/// A chip that takes two steps for everything, or refuses.
#[derive(Default)]
struct Shelf {
    slots: [Option<Vec<u8>>; SLOTS],
    half: bool,
    no: Option<NotKept>,
    puts: usize,
}

impl Keep for Shelf {
    fn info(&mut self, slot: u8) -> Info {
        self.slots[slot as usize].as_ref().map_or(Info::EMPTY, |bytes| {
            let mut name = [0; NAME];
            name.copy_from_slice(&bytes[12..12 + NAME]);
            Info { len: bytes.len() as u16, crc: crc32(bytes), name }
        })
    }

    fn read(&mut self, slot: u8, out: &mut [u8; MAX_BYTES]) -> Option<usize> {
        let bytes = self.slots[slot as usize].as_ref()?;
        out[..bytes.len()].copy_from_slice(bytes);
        Some(bytes.len())
    }

    fn put(&mut self, slot: u8, what: Option<(&str, &[u8])>) -> core::result::Result<bool, NotKept> {
        if let Some(no) = self.no {
            return Err(no);
        }
        self.half = !self.half;
        if self.half {
            return Ok(false);
        }
        self.puts += 1;
        self.slots[slot as usize] = what.map(|(name, bytes)| {
            assert_eq!(name, Layout::checked(bytes).name());
            bytes.to_vec()
        });
        Ok(true)
    }
}

fn message(op: u8, rest: &[u8]) -> Vec<u8> {
    [&HEAD[..], &[op], rest].concat()
}

fn send(desk: &mut Desk, id: u8, bytes: &[u8]) {
    let count = bytes.len().div_ceil(PART_BYTES) as u8;
    for (index, part) in bytes.chunks(PART_BYTES).enumerate() {
        let head = [id, index as u8, count, bytes.len() as u8, (bytes.len() >> 8) as u8];
        assert_eq!(desk.take(&message(PART, &[&head[..], part].concat()), 0), (None, Turn::default()));
    }
}

fn about(id: u8, bytes: &[u8], last: u8) -> Vec<u8> {
    [&[id][..], &crc32(bytes).to_le_bytes(), &[last]].concat()
}

fn ask(desk: &mut Desk, now: u32, op: u8, rest: &[u8]) -> (Result, Turn) {
    let (answer, turn) = desk.take(&message(op, rest), now);
    let answer = answer.expect("an answer");
    assert_eq!(answer.op, op);
    (answer.result, turn)
}

/// Works until there is nothing to do; everything it asked for on the way.
fn work(desk: &mut Desk, shelf: &mut Shelf) -> Vec<Turn> {
    let mut out = Vec::new();
    for _ in 0..20 {
        if !desk.waits() {
            return out;
        }
        let turn = desk.work(shelf).expect("allowed");
        if turn != Turn::default() {
            out.push(turn);
        }
    }
    panic!("it never finished");
}

fn two() -> (Vec<u8>, Vec<u8>) {
    let all = golden();
    // Twenty lines of text, as the creator packs them: three parts.
    let hex = include_str!("long.hex");
    let long: Vec<u8> = (0..hex.len()).step_by(2).map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap()).collect();
    let short = all.iter().min_by_key(|one| one.2.len()).unwrap().2.clone();
    assert!(long.len() > PART_BYTES);
    (long, short)
}

#[test]
fn a_preview_is_shown_kept_alive_and_ends_by_itself() {
    let (long, _) = two();
    let mut desk = Desk::new();
    assert_eq!(ask(&mut desk, 0, PREVIEW, &about(7, &long, 0)).0, Result::Again, "nothing has come");
    send(&mut desk, 7, &long);
    let (result, turn) = ask(&mut desk, 1_000, PREVIEW, &about(7, &long, 1));
    assert_eq!((result, turn.show, turn.save), (Result::Done, Show::Preview(1), None));
    assert_eq!(desk.held(), long);
    assert_eq!(desk.state(0)[7], 1);
    // Another page of the same needs no sending again.
    assert_eq!(ask(&mut desk, 2_000, PREVIEW, &about(7, &long, 2)).1.show, Show::Preview(2));
    desk.take(&message(GOING, &[]), 50_000);
    assert_eq!(desk.tick(110_000), Turn::default());
    assert!(desk.look_in_ms(109_000).unwrap() <= 1_001);
    assert_eq!(desk.tick(110_001).show, Show::PreviewOver);
    assert_eq!(desk.tick(200_000), Turn::default(), "once");
    desk.take(&message(GOING, &[]), 200_000);
    assert_eq!(desk.look_in_ms(200_000), None, "a preview that is over is not brought back");
    // Ended by the phone, and by losing the link.
    ask(&mut desk, 0, PREVIEW, &about(7, &long, 0));
    assert_eq!(ask(&mut desk, 5, OVER, &[]).1.show, Show::PreviewOver);
    ask(&mut desk, 0, PREVIEW, &about(7, &long, 0));
    assert_eq!(desk.link_lost().show, Show::PreviewOver);
    assert_eq!(ask(&mut desk, 9, PREVIEW, &about(7, &long, 0)).0, Result::Again);
}

#[test]
fn what_is_missing_damaged_or_not_a_layout_is_said_to_be_so() {
    let (long, short) = two();
    let mut desk = Desk::new();
    send(&mut desk, 1, &long[..]);
    assert_eq!(ask(&mut desk, 0, PREVIEW, &about(2, &long, 0)).0, Result::Again, "another one's number");
    assert_eq!(ask(&mut desk, 0, PREVIEW, &about(1, &short, 0)).0, Result::Again, "another checksum");
    let mut hostile = short.clone();
    hostile[4] = 200;
    send(&mut desk, 3, &hostile);
    let (answer, turn) = desk.take(&message(STORE, &about(3, &hostile, 1)), 0);
    let answer = answer.unwrap();
    assert_eq!((answer.result, turn, desk.waits()), (Result::Refused, Turn::default(), false));
    let encoded = answer.encode();
    assert_eq!(Why::from_number(encoded[6]), Some(answer.why.unwrap().why));
    for slot in [0, 9, 255] {
        send(&mut desk, 4, &short);
        assert_eq!(ask(&mut desk, 0, STORE, &about(4, &short, slot)).0, Result::NoSuch);
        assert_eq!(ask(&mut desk, 0, DELETE, &[slot]).0, Result::NoSuch);
        assert_eq!(ask(&mut desk, 0, RENAME, &[slot, 1, b'x']).0, Result::NoSuch);
    }
    assert_eq!(ask(&mut desk, 0, USE, &[3]).0, Result::NoSuch, "an empty slot");
}

#[test]
fn stored_chosen_renamed_replaced_and_deleted() {
    let (long, short) = two();
    let (mut desk, mut shelf) = (Desk::new(), Shelf::default());
    assert_eq!(desk.start(&mut shelf, [0, 0], false), Turn::default());
    send(&mut desk, 1, &long);
    assert_eq!(ask(&mut desk, 0, STORE, &about(1, &long, 3)).0, Result::Done);
    assert_eq!(desk.state(0)[8], 3, "it says which is being stored");
    // Meanwhile the room is taken.
    send(&mut desk, 2, &short);
    assert_eq!(ask(&mut desk, 0, PREVIEW, &about(2, &short, 0)).0, Result::Busy);
    shelf.no = Some(NotKept::Later);
    assert_eq!(desk.work(&mut shelf), Err(()));
    shelf.no = None;
    let turns = work(&mut desk, &mut shelf);
    assert_eq!(turns, [Turn { tell: true, ..Turn::default() }]);
    assert_eq!(shelf.slots[2].as_deref(), Some(&long[..]));
    let state = desk.state(0);
    assert_eq!((state[6], state[8], state[9]), (0, 0, 0b100));
    assert_eq!(state[10 + 52..][..2], (long.len() as u16).to_le_bytes());

    // Made home: fetched, and the choice saved as on trial before it is shown.
    assert_eq!(ask(&mut desk, 0, USE, &[3]).0, Result::Done);
    let turns = work(&mut desk, &mut shelf);
    assert_eq!(turns, [Turn { save: Some([3, 1]), show: Show::Chosen, say: None, tell: true }]);
    assert_eq!((desk.held(), desk.home()), (&long[..], 3));
    assert_eq!(desk.drew(12, 10_000), Turn::default());
    assert_eq!(desk.tick(40_000), Turn::default());
    assert_eq!(desk.tick(40_001).save, Some([3, 0]), "it has been fine");

    // Its name changed: shown at once, still trusted.
    assert_eq!(ask(&mut desk, 0, RENAME, &[3, 3, b'N', b'e', b'w']).0, Result::Done);
    let turns = work(&mut desk, &mut shelf);
    assert_eq!((turns[0].show, turns[0].save), (Show::Chosen, None));
    assert_eq!(desk.info(3).unwrap().name(), "New");
    assert_eq!(ask(&mut desk, 0, RENAME, &[3, 2, b'N', b'\n']).0, Result::NoSuch, "not a name");

    // Replaced: the new one is shown, on trial.
    send(&mut desk, 5, &short);
    ask(&mut desk, 0, STORE, &about(5, &short, 3));
    let turns = work(&mut desk, &mut shelf);
    assert_eq!((turns[0].show, turns[0].save), (Show::Chosen, Some([3, 1])));
    assert_eq!(desk.held(), short);

    // The row in the settings goes round: the built-in one, then what there is.
    send(&mut desk, 6, &long);
    ask(&mut desk, 0, STORE, &about(6, &long, 8));
    work(&mut desk, &mut shelf);
    assert_eq!(desk.next(), 8);
    desk.choose(8).unwrap();
    work(&mut desk, &mut shelf);
    assert_eq!(desk.next(), 0);
    assert_eq!(desk.choose(0).unwrap(), Turn { save: Some([0, 0]), show: Show::BuiltIn, say: None, tell: true });
    assert_eq!(desk.next(), 3);

    // The one that is home is deleted: the built-in one.
    desk.choose(8).unwrap();
    work(&mut desk, &mut shelf);
    assert_eq!(ask(&mut desk, 0, DELETE, &[8]).0, Result::Done);
    let turns = work(&mut desk, &mut shelf);
    assert_eq!((turns[0].show, turns[0].save, desk.home()), (Show::BuiltIn, Some([0, 0]), 0));
    assert_eq!(shelf.slots[7], None);
}

#[test]
fn one_that_stops_the_glasses_is_slow_or_does_not_read_is_switched_off() {
    let (long, _) = two();
    let mut shelf = Shelf::default();
    shelf.slots[1] = Some(long.clone());
    // It was fine: fetched at the start, with nothing written.
    let mut desk = Desk::new();
    assert_eq!(desk.start(&mut shelf, [2, 0], false), Turn::default());
    assert_eq!(work(&mut desk, &mut shelf), [Turn { show: Show::Chosen, tell: true, ..Turn::default() }]);
    // The last run ended on trial, or in the middle of drawing it.
    for (saved, hung) in [([2, 1], false), ([2, 0], true)] {
        let mut desk = Desk::new();
        let turn = desk.start(&mut shelf, saved, hung);
        assert_eq!((turn.save, turn.say, desk.waits(), desk.home()), (Some([2, 2]), Some(Say::StoppedTheGlasses), false, 0));
        assert_eq!(desk.state(0)[6..8], [2, 4]);
    }
    // And stays off, without being told of again, until it is chosen again.
    let mut desk = Desk::new();
    assert_eq!(desk.start(&mut shelf, [2, 2], false), Turn::default());
    assert!(!desk.waits());
    desk.choose(2).unwrap();
    work(&mut desk, &mut shelf);
    assert_eq!(desk.home(), 2);

    // Slow now and then is nothing; five times running is.
    for _ in 0..10 {
        for _ in 0..4 {
            assert_eq!(desk.drew(61, 0), Turn::default());
        }
        desk.drew(60, 0);
    }
    for _ in 0..4 {
        desk.drew(200, 0);
    }
    assert_eq!(desk.drew(200, 0), Turn { save: Some([2, 2]), show: Show::BuiltIn, say: Some(Say::TooSlow), tell: true });

    // What is stored is damaged, or gone.
    shelf.slots[1].as_mut().unwrap()[4] = 99;
    let mut desk = Desk::new();
    desk.start(&mut shelf, [2, 0], false);
    let turns = work(&mut desk, &mut shelf);
    assert_eq!((turns[0].show, turns[0].say, turns[0].save), (Show::BuiltIn, Some(Say::Unreadable), Some([2, 2])));
}

#[test]
fn the_crown_held_brings_the_built_in_home_for_this_run_only() {
    let (long, _) = two();
    let mut shelf = Shelf::default();
    shelf.slots[1] = Some(long);
    let mut desk = Desk::new();
    assert_eq!(desk.built_in_for_now(), Turn::default(), "it is there already");
    desk.start(&mut shelf, [2, 0], false);
    // Even before the chosen one has been fetched.
    let turn = desk.built_in_for_now();
    assert_eq!((turn.show, turn.save, turn.say), (Show::BuiltIn, None, Some(Say::CrownHeld)));
    assert!(work(&mut desk, &mut shelf).is_empty());
    assert_eq!(desk.home(), 0);
    assert_eq!(desk.state(0)[6..8], [2, 8]);
    desk.choose(2).unwrap();
    work(&mut desk, &mut shelf);
    assert_eq!(desk.home(), 2);
}

#[test]
fn what_cannot_be_stored_is_said_and_the_desk_goes_on() {
    let (long, _) = two();
    for (no, flags) in [(NotKept::Never, 16), (NotKept::OldSound, 48)] {
        let (mut desk, mut shelf) = (Desk::new(), Shelf { no: Some(no), ..Shelf::default() });
        send(&mut desk, 1, &long);
        ask(&mut desk, 0, STORE, &about(1, &long, 1));
        assert!(work(&mut desk, &mut shelf)[0].tell);
        assert_eq!(desk.state(0)[7], flags);
        shelf.no = None;
        ask(&mut desk, 0, STORE, &about(1, &long, 1));
        work(&mut desk, &mut shelf);
        assert_eq!((desk.state(0)[7], shelf.puts), (0, 1));
    }
}

#[test]
fn no_message_whatever_is_in_it_does_harm() {
    let (long, short) = two();
    let mut seed = 0xACE1_u32;
    let mut next = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % below
    };
    let (mut desk, mut shelf) = (Desk::new(), Shelf::default());
    for round in 0..200_000u32 {
        let mut bytes: Vec<u8> = match next(4) {
            0 => (0..next(480)).map(|_| next(256) as u8).collect(),
            1 => about(next(3) as u8, [&long, &short][next(2)], next(10) as u8),
            2 => vec![next(10) as u8, next(22) as u8, b'a', b'b'],
            _ => {
                let from = [&long, &short][next(2)];
                let (index, count) = (next(6), from.len().div_ceil(PART_BYTES));
                let part = from.chunks(PART_BYTES).nth(index).unwrap_or(&[]);
                [&[next(3) as u8, index as u8, count as u8, from.len() as u8, (from.len() >> 8) as u8], part].concat()
            }
        };
        if next(8) == 0 && !bytes.is_empty() {
            let at = next(bytes.len());
            bytes[at] = next(256) as u8;
        }
        desk.take(&message(1 + next(10) as u8, &bytes), round * 10);
        if next(3) == 0 {
            let _ = desk.work(&mut shelf);
        }
        desk.tick(round * 10);
        desk.state(next(256) as u8);
        assert!(shelf.slots.iter().flatten().all(|bytes| check(bytes).is_ok()));
    }
    assert!(shelf.puts > 100);
    for len in 0..12 {
        desk.take(&[1, 5, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0][..len], 0);
    }
}
