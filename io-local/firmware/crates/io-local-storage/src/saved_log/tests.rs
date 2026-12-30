use super::*;
use crate::audio_log::{AudioLog, ChipFault};
use std::collections::{HashMap, HashSet};

/// A NAND chip: programming only clears bits, erasing sets them, and it can be made to fail,
/// to flip bits, or to lose power in the middle of anything. It will not have a block erased
/// or programmed that it was not told may be.
#[derive(Default, Clone)]
pub(crate) struct Chip {
    pub pages: HashMap<u32, Vec<u8>>,
    pub may_erase: HashSet<u16>,
    pub may_program: HashSet<u16>,
    pub bad_erase: HashSet<u16>,
    pub bad_program: HashSet<u32>,
    pub corrected: HashSet<u32>,
    pub uncorrectable: HashSet<u32>,
    /// Erases and programs left before the power goes; `None`: it stays on.
    pub power: Option<usize>,
    pub dead: bool,
    /// Its block lock is on: it reads, and refuses to erase or program.
    pub locked: bool,
    pub erased: Vec<u16>,
    pub programmed: Vec<u32>,
}

impl Chip {
    /// A chip on which only the four blocks may be changed.
    fn new() -> Self {
        let four: HashSet<u16> = (RESERVE_FIRST..=RESERVE_LAST).collect();
        Self { may_erase: four.clone(), may_program: four, ..Self::default() }
    }

    fn spend(&mut self) -> Option<bool> {
        if self.dead {
            return None;
        }
        if let Some(left) = self.power.as_mut() {
            if *left == 0 {
                self.dead = true;
                return Some(false);
            }
            *left -= 1;
        }
        Some(true)
    }

    pub fn power_back(&mut self) {
        self.dead = false;
        self.power = None;
    }

    fn page(&self, block: u16, page: u32) -> u32 {
        block as u32 * PAGES + page
    }
}

impl AudioChip for Chip {
    fn erase(&mut self, block: u16) -> Result<(), ChipFault> {
        assert!(self.may_erase.contains(&block), "erase of block {block}, which is not allowed");
        if self.locked {
            return Err(ChipFault::Failed);
        }
        let Some(alive) = self.spend() else { return Err(ChipFault::Failed) };
        if !alive {
            // Power lost during an erase: some pages gone, some not.
            for page in (0..PAGES).step_by(2) {
                self.pages.remove(&(block as u32 * PAGES + page));
            }
            return Err(ChipFault::Failed);
        }
        if self.bad_erase.contains(&block) {
            return Err(ChipFault::Failed);
        }
        self.erased.push(block);
        for page in 0..PAGES {
            self.pages.remove(&(block as u32 * PAGES + page));
        }
        Ok(())
    }

    fn program(&mut self, page: u32, data: &[u8; PAGE]) -> Result<(), ChipFault> {
        assert!(self.may_program.contains(&((page / PAGES) as u16)), "program of page {page}, which is not allowed");
        if self.locked {
            return Err(ChipFault::Failed);
        }
        let Some(alive) = self.spend() else { return Err(ChipFault::Failed) };
        let cell = self.pages.entry(page).or_insert_with(|| vec![0xFF; PAGE]);
        assert!(cell.iter().all(|&byte| byte == 0xFF), "page {page} programmed without an erase");
        // Power lost during a program: the first part of the page is written, the rest is not.
        let upto = if alive { PAGE } else { 12 + (page as usize * 7) % 60 };
        for (old, new) in cell[..upto].iter_mut().zip(data) {
            *old &= *new;
        }
        self.programmed.push(page);
        if !alive || self.bad_program.contains(&page) {
            if alive {
                cell[20] ^= 0x10;
            }
            return Err(ChipFault::Failed);
        }
        Ok(())
    }

    fn read(&mut self, page: u32, col: u16, out: &mut [u8]) -> Result<bool, ChipFault> {
        if self.dead || self.uncorrectable.contains(&page) {
            return Err(ChipFault::Uncorrectable);
        }
        let col = col as usize;
        match self.pages.get(&page) {
            Some(bytes) => out.copy_from_slice(&bytes[col..col + out.len()]),
            None => out.fill(0xFF),
        }
        Ok(self.corrected.contains(&page))
    }
}

const ALL: Reserve = Reserve { usable: [true; RESERVE_BLOCKS], held: [false; RESERVE_BLOCKS] };

/// Stores a value the way the firmware does: a step at a time until it is written.
fn put(log: &mut SavedLog, chip: &mut Chip, reserve: Reserve, key: u16, value: &[u8]) -> Result<Put, SaveError> {
    let mut scratch = [0u8; PAGE];
    for _ in 0..400 {
        match log.put(chip, reserve, &mut scratch, key, value)? {
            Put::More => {}
            done => return Ok(done),
        }
    }
    panic!("a put never finished");
}

fn get(log: &mut SavedLog, chip: &mut Chip, key: u16) -> Option<Vec<u8>> {
    let mut out = [0u8; MAX_VALUE];
    log.get(chip, key, &mut out).map(|len| out[..len].to_vec())
}

fn mounted(chip: &mut Chip) -> SavedLog {
    let mut log = SavedLog::new();
    log.mount(chip, ALL);
    log
}

#[test]
fn the_four_blocks_are_the_end_of_the_region_and_nothing_else_is_reachable() {
    assert_eq!((RESERVE_FIRST, RESERVE_LAST, AUDIO_WRITE_LAST), (1000, 1003, 995));
    assert_eq!(RESERVE_LAST as u32, nand::AUDIO_LAST_BLOCK);
    for block in 0..=u16::MAX {
        assert_eq!(in_reserve(block), (1000..=1003).contains(&block), "block {block}");
        assert_eq!(reserve_page(block, 0).is_some(), (1000..=1003).contains(&block));
    }
    assert_eq!(reserve_page(1000, 0), Some(64_000));
    assert_eq!(reserve_page(1003, 63), Some(1003 * 64 + 63));
    assert_eq!(reserve_page(1003, 64), None);
}

#[test]
fn a_value_comes_back_after_a_restart_and_a_missing_one_does_not() {
    let mut chip = Chip::new();
    let mut log = mounted(&mut chip);
    assert_eq!(log.status(), Status { unavailable: None, block: None, records: 0, used_pct: 0 });
    assert_eq!(get(&mut log, &mut chip, key::LOOK_AROUND), None);
    assert!(chip.erased.is_empty() && chip.programmed.is_empty(), "looking changed the chip");

    assert!(matches!(put(&mut log, &mut chip, ALL, key::LOOK_AROUND, &[1]), Ok(Put::Written { block: 1000, page: 2 })));
    let fit: Vec<u8> = (0..16).collect();
    assert!(matches!(put(&mut log, &mut chip, ALL, key::COMPASS_FIT, &fit), Ok(Put::Written { .. })));
    let longest = [0xA5u8; MAX_VALUE];
    assert!(matches!(put(&mut log, &mut chip, ALL, 9, &longest), Ok(Put::Written { .. })));
    assert!(matches!(put(&mut log, &mut chip, ALL, 10, &[]), Ok(Put::Written { .. })));

    let mut again = mounted(&mut chip);
    assert_eq!(again.status(), Status { unavailable: None, block: Some(1000), records: 4, used_pct: 9 });
    assert_eq!(get(&mut again, &mut chip, key::LOOK_AROUND), Some(vec![1]));
    assert_eq!(get(&mut again, &mut chip, key::COMPASS_FIT), Some(fit));
    assert_eq!(get(&mut again, &mut chip, 9), Some(longest.to_vec()));
    assert_eq!(get(&mut again, &mut chip, 10), Some(vec![]));
    assert_eq!(get(&mut again, &mut chip, key::HOLD_TO_OPEN), None);
    // Too short a place to put it is the same as not there.
    assert_eq!(again.get(&mut chip, 9, &mut [0u8; 8]), None);
}

#[test]
fn the_newest_value_wins_and_the_same_value_is_not_written_again() {
    let mut chip = Chip::new();
    let mut log = mounted(&mut chip);
    for value in [1u8, 0, 1, 0, 7] {
        assert!(matches!(put(&mut log, &mut chip, ALL, key::LOOK_AROUND, &[value]), Ok(Put::Written { .. })));
    }
    let programs = chip.programmed.len();
    assert_eq!(put(&mut log, &mut chip, ALL, key::LOOK_AROUND, &[7]), Ok(Put::Same));
    assert_eq!(chip.programmed.len(), programs);
    assert_eq!(get(&mut mounted(&mut chip), &mut chip, key::LOOK_AROUND), Some(vec![7]));
    // And after a restart it is still known to be the same.
    assert_eq!(put(&mut mounted(&mut chip), &mut chip, ALL, key::LOOK_AROUND, &[7]), Ok(Put::Same));
    assert_eq!(chip.programmed.len(), programs);
}

#[test]
fn what_is_not_a_setting_is_refused() {
    let mut chip = Chip::new();
    let mut log = mounted(&mut chip);
    assert_eq!(put(&mut log, &mut chip, ALL, 0, &[1]), Err(SaveError::Refused));
    assert_eq!(put(&mut log, &mut chip, ALL, 0xFFFF, &[1]), Err(SaveError::Refused));
    assert_eq!(put(&mut log, &mut chip, ALL, 5, &[0; MAX_VALUE + 1]), Err(SaveError::Refused));
    for key in 1..=MAX_KEYS as u16 {
        assert!(put(&mut log, &mut chip, ALL, key, &[key as u8]).is_ok());
    }
    assert_eq!(put(&mut log, &mut chip, ALL, 100, &[1]), Err(SaveError::Refused));
    assert!(chip.programmed.len() <= 2 + MAX_KEYS);
}

#[test]
fn a_full_block_is_copied_to_the_next_and_the_old_one_is_not_written_again() {
    let mut chip = Chip::new();
    let mut log = mounted(&mut chip);
    put(&mut log, &mut chip, ALL, key::HOLD_TO_OPEN, &[1]).unwrap();
    put(&mut log, &mut chip, ALL, key::COMPASS_MAP, &[9; 13]).unwrap();
    let mut wrote = 0u32;
    let mut blocks = Vec::new();
    for round in 0..600u32 {
        let value = [(round % 251) as u8, (round >> 8) as u8];
        match put(&mut log, &mut chip, ALL, key::LOOK_AROUND, &value).unwrap() {
            Put::Written { block, page } => {
                assert!((1..64).contains(&page));
                if blocks.last() != Some(&block) {
                    blocks.push(block);
                }
                wrote += 1;
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(get(&mut log, &mut chip, key::LOOK_AROUND), Some(value.to_vec()));
        if round % 37 == 0 {
            // A restart at any time finds the same.
            let mut again = mounted(&mut chip);
            assert_eq!(get(&mut again, &mut chip, key::LOOK_AROUND), Some(value.to_vec()));
            assert_eq!(get(&mut again, &mut chip, key::HOLD_TO_OPEN), Some(vec![1]));
            assert_eq!(get(&mut again, &mut chip, key::COMPASS_MAP), Some(vec![9; 13]));
            assert_eq!(again.status(), log.status());
        }
    }
    assert_eq!(wrote, 600);
    // The four are used in turn, so they wear alike,
    assert_eq!(&blocks[..6], &[1000, 1001, 1002, 1003, 1000, 1001]);
    let erases = |block: u16| chip.erased.iter().filter(|&&erased| erased == block).count();
    let (least, most) = ((1000..=1003).map(erases).min().unwrap(), (1000..=1003).map(erases).max().unwrap());
    assert!(most - least <= 1, "{least} to {most}");
    // and a block gives close to its 63 pages to new values: 3 go to the copy of three keys
    // less one, and the page that says the copy is whole.
    assert!(chip.erased.len() <= 600 / 59 + 2, "{} erases for 600 writes", chip.erased.len());
    // No page was ever programmed twice (the chip would have refused) and none outside the four.
    assert!(chip.programmed.iter().all(|&page| in_reserve((page / PAGES) as u16)));
}

/// What a power cut may leave: for every key, the last value that was written whole, or the
/// one that was being written.
fn check_after_cut(chip: &mut Chip, settled: &HashMap<u16, Vec<u8>>, flying: Option<(u16, Vec<u8>)>, cut: usize) {
    chip.power_back();
    let mut log = mounted(chip);
    assert!(log.status().unavailable.is_none(), "cut {cut}: no store");
    for key in 1..=5u16 {
        let found = get(&mut log, chip, key);
        let was = settled.get(&key).cloned();
        let ok = found == was || flying.as_ref().is_some_and(|(flying_key, value)| *flying_key == key && found.as_ref() == Some(value));
        assert!(ok, "cut {cut}: key {key} reads {found:?}, was {was:?}, being written {flying:?}");
    }
    // And the store goes on working: a value written now is kept, and nothing else is lost.
    let before: Vec<_> = (1..=5u16).map(|key| get(&mut log, chip, key)).collect();
    assert!(matches!(put(&mut log, chip, ALL, 5, &[0xEE, cut as u8]), Ok(Put::Written { .. }) | Ok(Put::Same)), "cut {cut}");
    let mut again = mounted(chip);
    for key in 1..=4u16 {
        assert_eq!(get(&mut again, chip, key), before[key as usize - 1], "cut {cut}: key {key} after writing again");
    }
    assert_eq!(get(&mut again, chip, 5), Some(vec![0xEE, cut as u8]), "cut {cut}");
}

#[test]
fn a_power_cut_at_any_erase_or_program_leaves_the_old_value_or_the_new_one() {
    // 150 writes over four keys: two blocks filled and copied, so every kind of step is cut.
    let writes: Vec<(u16, Vec<u8>)> = (0..150u32).map(|at| ((at % 4 + 1) as u16, vec![at as u8; (at % 9 + 1) as usize])).collect();
    let mut whole = Chip::new();
    let mut log = mounted(&mut whole);
    for (key, value) in &writes {
        put(&mut log, &mut whole, ALL, *key, value).unwrap();
    }
    let steps = whole.erased.len() + whole.programmed.len();
    assert!(whole.erased.len() >= 3 && steps > 150);

    for cut in 0..steps {
        let mut chip = Chip::new();
        chip.power = Some(cut);
        let mut log = mounted(&mut chip);
        let mut settled: HashMap<u16, Vec<u8>> = HashMap::new();
        let mut flying = None;
        let mut scratch = [0u8; PAGE];
        'writes: for (key, value) in &writes {
            loop {
                let result = log.put(&mut chip, ALL, &mut scratch, *key, value);
                if chip.dead {
                    flying = Some((*key, value.clone()));
                    break 'writes;
                }
                match result {
                    Ok(Put::More) => {}
                    Ok(_) => {
                        settled.insert(*key, value.clone());
                        break;
                    }
                    Err(error) => panic!("cut {cut}: {error:?}"),
                }
            }
        }
        assert!(chip.dead, "cut {cut} never came");
        check_after_cut(&mut chip, &settled, flying, cut);
    }
}

#[test]
fn a_second_power_cut_while_recovering_from_the_first_loses_nothing_either() {
    let mut chip = Chip::new();
    let mut log = mounted(&mut chip);
    for round in 0..61u8 {
        put(&mut log, &mut chip, ALL, 1 + (round % 3) as u16, &[round]).unwrap();
    }
    // The block is nearly full: the next writes copy it. Cut that copy at every step, twice.
    let settled: HashMap<u16, Vec<u8>> = (1..=3u16).map(|key| (key, get(&mut log, &mut chip, key).unwrap())).collect();
    for first in 0..8 {
        for second in 0..8 {
            let mut chip = chip.clone();
            let mut log = mounted(&mut chip);
            let mut scratch = [0u8; PAGE];
            for cut in [first, second] {
                chip.power = Some(cut);
                while !chip.dead {
                    // A value that is new each time, so there is always something to write.
                    let fresh = [first as u8, second as u8, chip.programmed.len() as u8];
                    let _ = log.put(&mut chip, ALL, &mut scratch, 4, &fresh);
                }
                chip.power_back();
                log = mounted(&mut chip);
                for (key, value) in &settled {
                    assert_eq!(get(&mut log, &mut chip, *key).as_ref(), Some(value), "cuts {first},{second}: key {key}");
                }
            }
        }
    }
}

#[test]
fn a_record_that_no_longer_checks_gives_way_to_the_one_before_it() {
    let mut chip = Chip::new();
    let mut log = mounted(&mut chip);
    put(&mut log, &mut chip, ALL, key::LOOK_AROUND, &[1]).unwrap();
    put(&mut log, &mut chip, ALL, key::HOLD_TO_OPEN, &[1]).unwrap();
    let Ok(Put::Written { block, page }) = put(&mut log, &mut chip, ALL, key::LOOK_AROUND, &[0]) else { panic!() };
    let at = chip.page(block, page as u32);

    // A bit of the value flips and the chip does not notice: the checksum does.
    let mut flipped = chip.clone();
    flipped.pages.get_mut(&at).unwrap()[RECORD_HEAD] ^= 0x01;
    let mut again = mounted(&mut flipped);
    assert_eq!(get(&mut again, &mut flipped, key::LOOK_AROUND), Some(vec![1]));
    assert_eq!(get(&mut again, &mut flipped, key::HOLD_TO_OPEN), Some(vec![1]));

    // Every byte of the record, one at a time: never a wrong value, only the newer or the older.
    for byte in 0..RECORD_HEAD + 1 + 4 {
        let mut flipped = chip.clone();
        flipped.pages.get_mut(&at).unwrap()[byte] ^= 0x40;
        let mut again = mounted(&mut flipped);
        assert_eq!(get(&mut again, &mut flipped, key::LOOK_AROUND), Some(vec![1]), "byte {byte}");
    }

    // The chip says the page cannot be corrected: the same.
    let mut failed = chip.clone();
    failed.uncorrectable.insert(at);
    let mut again = mounted(&mut failed);
    assert_eq!(get(&mut again, &mut failed, key::LOOK_AROUND), Some(vec![1]));

    // It goes bad after the store was found: the value is not given (the default stands),
    // and the next start finds the older one.
    let mut later = chip.clone();
    let mut found = mounted(&mut later);
    later.uncorrectable.insert(at);
    assert_eq!(get(&mut found, &mut later, key::LOOK_AROUND), None);

    // The chip corrected it: the value is right, and it is counted.
    let mut corrected = chip.clone();
    corrected.corrected.insert(at);
    let mut again = mounted(&mut corrected);
    assert_eq!(get(&mut again, &mut corrected, key::LOOK_AROUND), Some(vec![0]));
    assert!(again.corrected >= 1);

    // The only record of a key spoiled: that key is gone, the others are not.
    let mut flipped = chip.clone();
    let first = chip.page(1000, 3);
    flipped.pages.get_mut(&first).unwrap()[RECORD_HEAD] ^= 0x80;
    let mut again = mounted(&mut flipped);
    assert_eq!(get(&mut again, &mut flipped, key::HOLD_TO_OPEN), None);
    assert_eq!(get(&mut again, &mut flipped, key::LOOK_AROUND), Some(vec![0]));
}

#[test]
fn a_spoiled_header_falls_back_to_the_block_before_and_never_to_garbage() {
    let mut chip = Chip::new();
    let mut log = mounted(&mut chip);
    for round in 0..70u8 {
        put(&mut log, &mut chip, ALL, 1, &[round]).unwrap();
    }
    assert_eq!(log.status().block, Some(1001));
    chip.pages.get_mut(&chip.page(1001, 0)).unwrap()[9] ^= 0x04;
    let mut again = mounted(&mut chip);
    assert_eq!(again.status().block, Some(1000));
    // The last value the older block had.
    assert_eq!(get(&mut again, &mut chip, 1), Some(vec![61]));
    // Writing goes on: the spoiled block is free, and is erased before it is used.
    for round in 0..70u8 {
        put(&mut again, &mut chip, ALL, 1, &[100 + round]).unwrap();
    }
    assert_eq!(get(&mut mounted(&mut chip), &mut chip, 1), Some(vec![169]));
}

#[test]
fn a_block_the_map_has_replaced_is_never_touched() {
    let mut chip = Chip::new();
    chip.may_erase.remove(&1001);
    chip.may_program.remove(&1001);
    let reserve = Reserve { usable: [true, false, true, true], held: [false; 4] };
    let mut log = SavedLog::new();
    assert!(log.mount(&mut chip, reserve).unavailable.is_none());
    for round in 0..300u32 {
        put(&mut log, &mut chip, reserve, 1, &round.to_le_bytes()).unwrap();
    }
    let mut again = SavedLog::new();
    again.mount(&mut chip, reserve);
    assert_eq!(get(&mut again, &mut chip, 1), Some(299u32.to_le_bytes().to_vec()));
}

#[test]
fn a_block_that_fails_is_left_and_the_others_carry_on() {
    // One that will not erase, and one that will not take a page.
    let mut chip = Chip::new();
    chip.bad_erase.insert(1001);
    for page in 0..PAGES {
        chip.bad_program.insert(chip.page(1002, page));
    }
    let mut log = mounted(&mut chip);
    for round in 0..300u32 {
        put(&mut log, &mut chip, ALL, 1 + (round % 2) as u16, &round.to_le_bytes()).unwrap();
        assert!(matches!(log.status().block, Some(1000 | 1003)));
    }
    assert_eq!(chip.erased.iter().filter(|&&block| block == 1001).count(), 0);
    let mut again = mounted(&mut chip);
    assert_eq!(get(&mut again, &mut chip, 1), Some(298u32.to_le_bytes().to_vec()));
    assert_eq!(get(&mut again, &mut chip, 2), Some(299u32.to_le_bytes().to_vec()));
}

#[test]
fn a_page_that_fails_in_the_block_in_use_is_passed_over_and_two_give_the_block_up() {
    let mut chip = Chip::new();
    let mut log = mounted(&mut chip);
    put(&mut log, &mut chip, ALL, 1, &[1]).unwrap();
    put(&mut log, &mut chip, ALL, 2, &[2]).unwrap();
    // One bad page: the value lands in the next.
    chip.bad_program.insert(chip.page(1000, 4));
    assert_eq!(put(&mut log, &mut chip, ALL, 1, &[3]), Ok(Put::Written { block: 1000, page: 5 }));
    // Two running: everything moves to the next block, and this one is left alone.
    chip.bad_program.insert(chip.page(1000, 6));
    chip.bad_program.insert(chip.page(1000, 7));
    assert!(matches!(put(&mut log, &mut chip, ALL, 1, &[4]), Ok(Put::Written { block: 1001, .. })));
    assert_eq!(get(&mut log, &mut chip, 2), Some(vec![2]));
    let before = chip.programmed.iter().filter(|&&page| page / PAGES == 1000).count();
    for round in 0..200u8 {
        put(&mut log, &mut chip, ALL, 1, &[round, 9]).unwrap();
    }
    assert_eq!(chip.programmed.iter().filter(|&&page| page / PAGES == 1000).count(), before);
    assert_eq!(chip.erased.iter().filter(|&&block| block == 1000).count(), 1);
    let mut again = mounted(&mut chip);
    assert_eq!(get(&mut again, &mut chip, 1), Some(vec![199, 9]));
    assert_eq!(get(&mut again, &mut chip, 2), Some(vec![2]));
}

#[test]
fn with_fewer_than_two_good_blocks_there_is_no_store_and_nothing_is_written() {
    // All four replaced by the map.
    let mut chip = Chip::new();
    chip.may_erase.clear();
    chip.may_program.clear();
    let none = Reserve { usable: [false; 4], held: [false; 4] };
    let mut log = SavedLog::new();
    assert_eq!(log.mount(&mut chip, none).unavailable, Some(Why::TooFewBlocks { good: 0 }));
    assert_eq!(put(&mut log, &mut chip, none, 1, &[1]), Err(SaveError::Unavailable));
    assert_eq!(get(&mut log, &mut chip, 1), None);

    // One left: a copy could never be made safely, so none is started.
    let one = Reserve { usable: [false, false, true, false], held: [false; 4] };
    assert_eq!(log.mount(&mut chip, one).unavailable, Some(Why::TooFewBlocks { good: 1 }));
    assert_eq!(put(&mut log, &mut chip, one, 1, &[1]), Err(SaveError::Unavailable));

    // All four fail when tried: found out one erase at a time, then no store, and no panic.
    let mut chip = Chip::new();
    chip.bad_erase.extend(1000..=1003);
    let mut log = mounted(&mut chip);
    assert_eq!(put(&mut log, &mut chip, ALL, 1, &[1]), Err(SaveError::Unavailable));
    assert_eq!(log.status().unavailable, Some(Why::TooFewBlocks { good: 1 }));
    assert_eq!(get(&mut log, &mut chip, 1), None);
    assert!(chip.programmed.is_empty());

    // A store that was written and then loses its blocks: unavailable, values not given.
    let mut chip = Chip::new();
    let mut log = mounted(&mut chip);
    put(&mut log, &mut chip, ALL, 1, &[1]).unwrap();
    let mut log = SavedLog::new();
    log.mount(&mut chip, Reserve { usable: [true, false, false, false], held: [false; 4] });
    assert_eq!(get(&mut log, &mut chip, 1), None);
}

/// A chip that panics at any erase or program outside the four, driven through everything.
#[test]
fn nothing_outside_the_four_blocks_is_ever_erased_or_programmed() {
    let mut chip = Chip::new();
    // Other blocks hold things that look like ours and like the audio log's.
    let mut ours = [0u8; PAGE];
    block_header(&mut ours, 999_999);
    for block in [0u16, 464, 465, 998, 999, 1004, 1005] {
        chip.pages.insert(chip.page(block, 0), ours.to_vec());
    }
    let outside = chip.pages.clone();
    let mut log = mounted(&mut chip);
    for round in 0..500u32 {
        let reserve = Reserve { usable: [true, round % 7 != 0, true, round % 5 != 0], held: [false, false, round % 11 == 0, false] };
        if round % 97 == 0 {
            log.mount(&mut chip, reserve);
        }
        if round % 13 == 0 {
            chip.bad_program.insert(chip.page(1000 + (round % 4) as u16, round % 64));
        }
        let _ = put(&mut log, &mut chip, reserve, 1 + (round % 6) as u16, &round.to_le_bytes());
    }
    assert!(!chip.programmed.is_empty() && !chip.erased.is_empty());
    assert!(chip.erased.iter().all(|&block| (1000..=1003).contains(&block)));
    assert!(chip.programmed.iter().all(|&page| (64_000..64_256).contains(&page)));
    for (page, bytes) in &outside {
        assert_eq!(chip.pages.get(page), Some(bytes));
    }
}

// ---------------------------------------------------------------------------------------
// The audio log and the four blocks.
// ---------------------------------------------------------------------------------------

pub(crate) fn sound(number: u32) -> [u8; PAGE] {
    let mut out = [0u8; PAGE];
    for (at, byte) in out.iter_mut().enumerate() {
        *byte = (number as usize * 31 + at * 7) as u8;
    }
    out[0..4].copy_from_slice(&number.to_le_bytes());
    out
}

/// The end of the data partition: four blocks the audio log keeps and the four set aside.
const TAIL: [u16; 8] = [996, 997, 998, 999, 1000, 1001, 1002, 1003];

fn new_audio(chip: &mut Chip) -> AudioLog {
    let mut log = AudioLog::new(&TAIL);
    log.retire_from(RESERVE_FIRST);
    log.scan(chip);
    log
}

#[test]
fn the_audio_log_no_longer_writes_the_four_blocks() {
    let mut chip = Chip::new();
    chip.may_erase = TAIL.iter().copied().collect();
    // Programming there fails the test, whoever does it.
    chip.may_program = (996..=999).collect();
    let mut audio = new_audio(&mut chip);
    assert_eq!(audio.counts().blocks, 4);
    // Three times round its ring.
    for number in 0..3 * 4 * 63 {
        audio.append(&mut chip, &sound(number)).unwrap();
    }
    assert!(chip.erased.iter().all(|&block| block < RESERVE_FIRST), "{:?}", chip.erased);
    assert!(chip.programmed.iter().all(|&page| page / PAGES < RESERVE_FIRST as u32));
    // Nor when it is emptied, forgotten, or its mark taken away and put back.
    while !audio.acknowledge(&mut chip, audio.end()) {}
    while !audio.forget(&mut chip).unwrap() {}
    while !audio.unmark(&mut chip) {}
    audio.mark(&mut chip).unwrap();
    assert!(chip.erased.iter().all(|&block| block < RESERVE_FIRST));
    // The firmware's own ring, by the same rule: 465 and 466 are stock's root, 996 on are not the log's.
    let all: Vec<u16> = (467..=1003).collect();
    let mut whole = AudioLog::new(&all);
    whole.retire_from(DASH_FIRST);
    assert_eq!(whole.counts().blocks, 529);
}

#[test]
fn settings_in_the_four_blocks_are_not_the_audio_logs_to_erase() {
    let mut chip = Chip::new();
    chip.may_erase = TAIL.iter().copied().collect();
    chip.may_program = TAIL.iter().copied().collect();
    let mut saved = mounted(&mut chip);
    for round in 0..70u8 {
        put(&mut saved, &mut chip, ALL, key::LOOK_AROUND, &[round]).unwrap();
    }
    chip.erased.clear();
    let mut audio = new_audio(&mut chip);
    assert!(!audio.kept(), "the settings were taken for sound");
    for block in 1000..=1003 {
        assert!(!audio.holds(block));
    }
    for number in 0..600 {
        audio.append(&mut chip, &sound(number)).unwrap();
    }
    while !audio.acknowledge(&mut chip, audio.end()) {}
    while !audio.unmark(&mut chip) {}
    assert!(chip.erased.iter().all(|&block| block < RESERVE_FIRST), "{:?}", chip.erased);
    assert_eq!(get(&mut mounted(&mut chip), &mut chip, key::LOOK_AROUND), Some(vec![69]));
}

#[test]
fn sound_an_older_firmware_left_in_the_four_blocks_is_unloaded_before_they_are_taken() {
    let mut chip = Chip::new();
    chip.may_erase = TAIL.iter().copied().collect();
    chip.may_program = TAIL.iter().copied().collect();
    // The older firmware: the ring is all eight blocks. Seven were filled, and the phone has
    // had the first two (996 and 997): sound is in 998 to 1002.
    let mut old = AudioLog::new(&TAIL);
    old.scan(&mut chip);
    let mut cursors = Vec::new();
    for number in 0..7 * 63 {
        cursors.push(old.append(&mut chip, &sound(number)).unwrap());
    }
    while !old.acknowledge(&mut chip, cursors[2 * 63]) {}
    assert_eq!(chip.erased.iter().filter(|&&block| block == 996 || block == 997).count(), 4);
    let programmed_before = chip.programmed.len();

    // The new firmware starts. The sound is all still there, in order,
    let mut audio = new_audio(&mut chip);
    assert!(audio.kept());
    assert_eq!(audio.oldest(), Some(cursors[2 * 63]));
    assert_eq!([audio.holds(1000), audio.holds(1001), audio.holds(1002), audio.holds(1003)], [true, true, true, false]);
    let held = |audio: &AudioLog| Reserve { usable: [true; 4], held: [audio.holds(1000), audio.holds(1001), audio.holds(1002), audio.holds(1003)] };
    // and there is no store yet: three of the four are the sound's.
    let mut saved = SavedLog::new();
    assert_eq!(saved.mount(&mut chip, held(&audio)).unavailable, Some(Why::OldSound { held: 3 }));
    assert_eq!(put(&mut saved, &mut chip, held(&audio), key::LOOK_AROUND, &[1]), Err(SaveError::Unavailable));
    // Even told nothing by the audio log, it sees the sound's header for itself.
    let mut blind = SavedLog::new();
    assert_eq!(blind.mount(&mut chip, ALL).unavailable, Some(Why::OldSound { held: 3 }));
    assert_eq!(chip.programmed.len(), programmed_before);
    let erased_before = chip.erased.len();

    // New sound goes below the four, while the old is read out.
    for number in 0..40 {
        audio.append(&mut chip, &sound(1000 + number)).unwrap();
    }
    assert!(chip.programmed[programmed_before..].iter().all(|&page| page / PAGES < 1000));
    let mut out = [0u8; PAGE];
    for (number, &cursor) in cursors.iter().enumerate().skip(2 * 63) {
        // There was room below the four, so nothing was given up for the new sound.
        audio.read(&mut chip, cursor, &mut out).unwrap();
        assert_eq!(out, sound(number as u32), "page {number}");
    }
    assert_eq!(audio.lost(), 0);

    // The phone takes all but the last block's worth: 1000 and 1001 are erased by the audio
    // log, and the store may then be made in them. 1002 still holds sound.
    let upto = cursors[6 * 63];
    while !audio.acknowledge(&mut chip, upto) {}
    assert_eq!(held(&audio).held, [false, false, true, false]);
    assert!(saved.mount(&mut chip, held(&audio)).unavailable.is_none());
    for round in 0..200u8 {
        put(&mut saved, &mut chip, held(&audio), key::LOOK_AROUND, &[round]).unwrap();
        assert_ne!(saved.status().block, Some(1002));
    }
    assert!(chip.erased[erased_before..].iter().filter(|&&block| block == 1002).count() == 0);
    // What is left of the old sound still reads.
    for (number, &cursor) in cursors.iter().enumerate().skip(6 * 63) {
        audio.read(&mut chip, cursor, &mut out).unwrap();
        assert_eq!(out, sound(number as u32));
    }
    // The phone takes the rest; the audio log erases 1002; the store may use it from then on.
    while !audio.acknowledge(&mut chip, audio.end()) {}
    assert!(!audio.holds(1002));
    let mut took = false;
    for round in 0..200u8 {
        put(&mut saved, &mut chip, held(&audio), key::HOLD_TO_OPEN, &[round]).unwrap();
        took |= saved.status().block == Some(1002);
    }
    assert!(took);
    assert_eq!(get(&mut mounted(&mut chip), &mut chip, key::LOOK_AROUND), Some(vec![199]));

    // And after another restart the audio log sees none of the four as its own.
    let audio = new_audio(&mut chip);
    assert_eq!(held(&audio).held, [false; 4]);
}

#[test]
fn the_store_writes_once_the_area_was_taken_whether_or_not_sound_is_still_kept() {
    // Never taken (a new pair, stock's filesystem still there): nothing may be written.
    assert!(!may_write(false, false));
    // Sound kept now; or kept once, the store begun then, and sound-keeping switched off since.
    assert!(may_write(true, false) && may_write(true, true) && may_write(false, true));
}

#[test]
fn a_block_of_the_stores_is_known_by_its_header_and_nothing_else_is() {
    let mut page = [0xEEu8; PAGE];
    block_header(&mut page, 7);
    assert!(is_block_header(&page) && is_block_header(&page[..BLOCK_HEAD]));
    // Too short to tell, blank, a record page, a header with one bit wrong: not the store's.
    assert!(!is_block_header(&page[..BLOCK_HEAD - 1]));
    assert!(!is_block_header(&[0xFF; 64]) && !is_block_header(&[0; 64]));
    let mut one = [0u8; PAGE];
    record(&mut one, key::LOOK_AROUND, 1, &[1]);
    assert!(!is_block_header(&one));
    page[9] ^= 1;
    assert!(!is_block_header(&page));
}

#[test]
fn saved_settings_load_from_a_locked_chip_and_nothing_on_it_changes() {
    let mut chip = Chip::new();
    let mut log = mounted(&mut chip);
    let values: [(u16, &[u8]); 5] =
        [(key::LOOK_AROUND, &[0]), (key::COMPASS_FIT, &[7; 16]), (key::COMPASS_MAP, &[9; 13]), (5, &[0]), (key::COMPASS_NORTH, &[1, 2, 3, 4])];
    for (key, value) in values {
        put(&mut log, &mut chip, ALL, key, value).unwrap();
    }
    // A full power reset: the lock is back on, and could not be taken off.
    chip.locked = true;
    let (erased, programmed) = (chip.erased.len(), chip.programmed.len());
    let mut log = mounted(&mut chip);
    assert!(log.available());
    for (key, value) in values {
        assert_eq!(get(&mut log, &mut chip, key).as_deref(), Some(value), "key {key}");
    }
    assert_eq!((chip.erased.len(), chip.programmed.len()), (erased, programmed));
}

#[test]
fn sound_kept_before_a_power_reset_is_found_locked_and_goes_on_by_itself_unlocked() {
    let blocks: Vec<u16> = (467..=RESERVE_LAST).collect();
    let mut chip = Chip::new();
    chip.may_erase = blocks.iter().copied().filter(|&block| block < DASH_FIRST).collect();
    chip.may_program = chip.may_erase.clone();
    let start = |chip: &mut Chip| {
        let mut log = AudioLog::new(&blocks);
        log.retire_from(DASH_FIRST);
        log.scan(chip);
        log
    };
    let mut log = start(&mut chip);
    assert!(!log.kept());
    log.mark(&mut chip).unwrap();
    let at = log.append(&mut chip, &[0x5A; PAGE]).unwrap();
    // Locked: the mark and the sound are read.
    chip.locked = true;
    let mut log = start(&mut chip);
    assert!(log.kept());
    let mut page = [0; PAGE];
    log.read(&mut chip, at, &mut page).unwrap();
    assert_eq!(page, [0x5A; PAGE]);
    // Unlocked at the start: sound is kept with no test, no mark and no word from the phone.
    chip.locked = false;
    let mut log = start(&mut chip);
    assert!(log.kept());
    log.append(&mut chip, &[0xA5; PAGE]).unwrap();
}
