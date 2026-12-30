use super::*;
use crate::audio_log::AudioLog;
use crate::saved_log::tests::{Chip, sound};
use std::string::String;
use std::vec::Vec;

const ALL: Reserve = Reserve { usable: [true; BLOCKS], held: [false; BLOCKS] };

/// A chip on which only the four blocks may be changed: anything else fails the test.
fn chip() -> Chip {
    Chip { may_erase: (996..=999).collect(), may_program: (996..=999).collect(), ..Chip::default() }
}

fn mounted(chip: &mut Chip) -> DashLog {
    let mut log = DashLog::new();
    log.mount(chip, ALL);
    log
}

fn bytes(seed: usize, len: usize) -> Vec<u8> {
    (0..len).map(|at| (seed * 37 + at * 11) as u8).collect()
}

fn put(log: &mut DashLog, chip: &mut Chip, reserve: Reserve, slot: u8, what: Option<(&str, &[u8])>) -> Result<Put, SaveError> {
    let mut scratch = [0u8; PAGE];
    for _ in 0..200 {
        let (erased, programmed) = (chip.erased.len(), chip.programmed.len());
        let done = log.put(chip, reserve, &mut scratch, slot, what)?;
        assert!(chip.erased.len() - erased + chip.programmed.len() - programmed <= 1, "more than one step");
        if done != Put::More {
            return Ok(done);
        }
    }
    panic!("a put never finished");
}

fn all(log: &DashLog, chip: &mut Chip) -> Vec<Option<(String, Vec<u8>)>> {
    let mut out = [0u8; MAX_BYTES];
    (0..SLOTS as u8)
        .map(|slot| {
            let len = log.read(chip, slot, &mut out)?;
            let name = log.info(slot).unwrap().name;
            let end = name.iter().position(|&byte| byte == 0).unwrap_or(NAME);
            Some((String::from_utf8(name[..end].to_vec()).unwrap(), out[..len].to_vec()))
        })
        .collect()
}

#[test]
fn dashboards_come_back_after_a_restart_and_looking_changes_nothing() {
    let mut chip = chip();
    let mut log = mounted(&mut chip);
    assert_eq!(all(&log, &mut chip), std::vec![None; 8]);
    assert!(chip.erased.is_empty() && chip.programmed.is_empty());
    let (long, short) = (bytes(1, MAX_BYTES), bytes(2, 40));
    assert_eq!(put(&mut log, &mut chip, ALL, 7, Some(("Twenty bytes long it", &long))), Ok(Put::Written));
    assert_eq!(put(&mut log, &mut chip, ALL, 0, Some(("Focus", &short))), Ok(Put::Written));
    assert_eq!(put(&mut log, &mut chip, ALL, 0, Some(("Focus", &short))), Ok(Put::Same));
    assert_eq!(put(&mut log, &mut chip, ALL, 3, None), Ok(Put::Same), "emptying an empty slot writes nothing");
    assert_eq!(put(&mut log, &mut chip, ALL, 8, Some(("x", &short))), Err(SaveError::Refused));
    assert_eq!(put(&mut log, &mut chip, ALL, 1, Some(("x", &bytes(0, MAX_BYTES + 1)))), Err(SaveError::Refused));
    let wrote = (chip.erased.len(), chip.programmed.len());
    let again = mounted(&mut chip);
    let have = all(&again, &mut chip);
    assert_eq!(have[7], Some(("Twenty bytes long it".into(), long)));
    assert_eq!(have[0], Some(("Focus".into(), short)));
    assert_eq!(have.iter().flatten().count(), 2);
    assert_eq!((chip.erased.len(), chip.programmed.len()), wrote);
    let mut again = again;
    put(&mut again, &mut chip, ALL, 7, None).unwrap();
    assert_eq!(all(&mounted(&mut chip), &mut chip)[7], None);
}

#[test]
fn the_four_blocks_take_turns_and_a_block_is_erased_once_for_many_saves() {
    let mut chip = chip();
    let mut log = mounted(&mut chip);
    let mut want: Vec<Option<(String, Vec<u8>)>> = std::vec![None; 8];
    for round in 0..1000usize {
        let slot = round * 5 % 8;
        let what = (round % 11 != 0).then(|| (std::format!("Round {round}"), bytes(round, 200 + round % 1700)));
        put(&mut log, &mut chip, ALL, slot as u8, what.as_ref().map(|(name, bytes)| (name.as_str(), bytes.as_slice()))).unwrap();
        want[slot] = what;
        if round % 97 == 0 {
            assert_eq!(all(&mounted(&mut chip), &mut chip), want);
        }
    }
    assert_eq!(all(&log, &mut chip), want);
    let of = |block: u16| chip.erased.iter().filter(|&&one| one == block).count();
    assert!((996..=999).all(|block| (4..=6).contains(&of(block))), "{:?}", chip.erased);
}

#[test]
fn power_lost_at_any_moment_leaves_the_old_or_the_new() {
    // Just before the block is full, so the saves go through a copy into the next one too.
    let mut start = chip();
    let mut log = mounted(&mut start);
    let mut have: Vec<Option<(String, Vec<u8>)>> = std::vec![None; 8];
    for round in 0..60usize {
        let one = (std::format!("Old {round}"), bytes(round, 900));
        put(&mut log, &mut start, ALL, (round % 6) as u8, Some((&one.0, &one.1))).unwrap();
        have[round % 6] = Some(one);
    }
    for steps in 0..40 {
        let mut chip = start.clone();
        let mut log = mounted(&mut chip);
        chip.power = Some(steps);
        let mut before = have.clone();
        for round in 0..6usize {
            let one = (std::format!("New {round}"), bytes(round + 100, 1200));
            let done = put(&mut log, &mut chip, ALL, (round % 6) as u8, Some((&one.0, &one.1)));
            if chip.dead {
                chip.power_back();
                let now = all(&mounted(&mut chip), &mut chip);
                let mut after = before.clone();
                after[round % 6] = Some(one.clone());
                assert!(now == before || now == after, "after {steps} steps");
                // And it goes on from there.
                let mut log = mounted(&mut chip);
                put(&mut log, &mut chip, ALL, (round % 6) as u8, Some((&one.0, &one.1))).unwrap();
                assert_eq!(all(&mounted(&mut chip), &mut chip), after);
                break;
            }
            done.unwrap();
            before[round % 6] = Some(one);
        }
    }
}

#[test]
fn damage_loses_one_dashboard_at_most_and_a_failing_block_is_left() {
    let mut chip = chip();
    let mut log = mounted(&mut chip);
    for slot in 0..4u8 {
        put(&mut log, &mut chip, ALL, slot, Some(("One", &bytes(slot as usize, 700)))).unwrap();
    }
    let page = *chip.programmed.last().unwrap();
    chip.pages.get_mut(&page).unwrap()[600] ^= 4;
    let now = all(&mounted(&mut chip), &mut chip);
    assert!(now[3].is_none() && now[..3].iter().all(Option::is_some));
    // Two programs running fail: what is stored moves to the next block.
    chip.bad_program.extend([page + 1, page + 2]);
    let mut log = mounted(&mut chip);
    assert_eq!(put(&mut log, &mut chip, ALL, 5, Some(("Two", &bytes(9, 700)))), Ok(Put::Written));
    assert_eq!(all(&mounted(&mut chip), &mut chip).iter().flatten().count(), 4);
    // One good block is not a store.
    let few = Reserve { usable: [true, false, false, false], held: [false; 4] };
    let mut log = DashLog::new();
    log.mount(&mut chip, few);
    assert_eq!(put(&mut log, &mut chip, few, 5, Some(("Two", &bytes(9, 700)))), Err(SaveError::TooFewBlocks));
}

/// The end of the firmware's ring as it was in each earlier firmware, and as it is now.
const TAIL: [u16; 12] = [992, 993, 994, 995, 996, 997, 998, 999, 1000, 1001, 1002, 1003];

#[test]
fn sound_an_older_firmware_left_in_the_four_blocks_is_unloaded_before_they_are_taken() {
    for old_limit in [0u16, 1000] {
        let ring: Vec<u16> = TAIL.iter().copied().filter(|&block| old_limit == 0 || block < old_limit).collect();
        let mut chip = Chip { may_erase: TAIL.iter().copied().collect(), may_program: TAIL.iter().copied().collect(), ..Chip::default() };
        let mut old = AudioLog::new(&TAIL);
        if old_limit != 0 {
            old.retire_from(old_limit);
        }
        old.scan(&mut chip);
        let mut cursors = Vec::new();
        for number in 0..(ring.len() as u32 - 1) * 63 {
            cursors.push(old.append(&mut chip, &sound(number)).unwrap());
        }
        while !old.acknowledge(&mut chip, cursors[2 * 63]) {}
        let before = chip.programmed.len();

        // This firmware: nothing of the ring from 996 up is written, and all the sound is there.
        let mut audio = AudioLog::new(&TAIL);
        audio.retire_from(DASH_FIRST);
        audio.scan(&mut chip);
        assert_eq!(audio.oldest(), Some(cursors[2 * 63]));
        let held = |audio: &AudioLog| Reserve { usable: [true; 4], held: core::array::from_fn(|at| audio.holds(DASH_FIRST + at as u16)) };
        let mut log = DashLog::new();
        log.mount(&mut chip, held(&audio));
        assert_eq!(put(&mut log, &mut chip, held(&audio), 0, Some(("One", &bytes(1, 300)))), Err(SaveError::OldSound));
        // Told nothing by the audio log, it sees the header for itself.
        let mut blind = mounted(&mut chip);
        assert_eq!(put(&mut blind, &mut chip, ALL, 0, Some(("One", &bytes(1, 300)))), Err(SaveError::OldSound));
        for number in 0..40 {
            audio.append(&mut chip, &sound(5000 + number)).unwrap();
        }
        assert!(chip.programmed[before..].iter().all(|&page| page / PAGES < DASH_FIRST as u32));
        let mut out = [0u8; PAGE];
        for (number, &cursor) in cursors.iter().enumerate().skip(2 * 63) {
            audio.read(&mut chip, cursor, &mut out).unwrap();
            assert_eq!(out, sound(number as u32));
        }
        assert_eq!(audio.lost(), 0);
        // The phone takes it all; the audio log erases the blocks, and only then are they used.
        while !audio.acknowledge(&mut chip, audio.end()) {}
        assert_eq!(held(&audio).held, [false; 4]);
        log.mount(&mut chip, held(&audio));
        for round in 0..300usize {
            put(&mut log, &mut chip, held(&audio), (round % 8) as u8, Some(("One", &bytes(round, 300)))).unwrap();
        }
        let want = all(&log, &mut chip);
        // The audio log goes round its ring and is emptied: it touches none of the four, and at
        // the next start takes none of what is in them for sound.
        chip.erased.clear();
        chip.programmed.clear();
        let mut audio = AudioLog::new(&TAIL);
        audio.retire_from(DASH_FIRST);
        audio.scan(&mut chip);
        assert_eq!((audio.counts().blocks, held(&audio).held), (4, [false; 4]));
        for number in 0..900 {
            audio.append(&mut chip, &sound(number)).unwrap();
        }
        while !audio.acknowledge(&mut chip, audio.end()) {}
        while !audio.unmark(&mut chip) {}
        assert!(chip.erased.iter().all(|&block| block < DASH_FIRST) && chip.programmed.iter().all(|&page| page / PAGES < DASH_FIRST as u32));
        assert_eq!(all(&mounted(&mut chip), &mut chip), want);
    }
}

#[test]
fn whatever_is_on_the_chip_it_neither_panics_nor_writes_elsewhere() {
    let mut seed = 0x9E37_79B9u32;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize
    };
    for _ in 0..60 {
        let mut chip = chip();
        let mut log = mounted(&mut chip);
        for round in 0..next() % 90 {
            let _ = put(&mut log, &mut chip, ALL, (next() % 8) as u8, Some(("Name", &bytes(round, 1 + next() % 300))));
        }
        for _ in 0..next() % 400 {
            let page = 996 * 64 + (next() % 256) as u32;
            let (at, bit) = (next() % if next() % 2 == 0 { PAGE } else { 48 }, next() % 8);
            if let Some(bytes) = chip.pages.get_mut(&page) {
                bytes[at] ^= 1 << bit;
            }
        }
        let mut log = mounted(&mut chip);
        all(&log, &mut chip);
        // And it can still take a dashboard.
        assert_eq!(put(&mut log, &mut chip, ALL, 1, Some(("New", &bytes(3, 80)))), Ok(Put::Written));
    }
}
