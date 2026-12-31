use super::*;
use std::collections::{HashMap, HashSet};

/// A NAND chip as the log sees one: programming only clears bits, erasing sets them, and it can
/// be made to fail, to flip bits, or to lose power in the middle of anything.
#[derive(Default)]
struct Chip {
    pages: HashMap<u32, Vec<u8>>,
    allowed: HashSet<u16>,
    bad_erase: HashSet<u16>,
    bad_program: HashSet<u32>,
    corrected: HashSet<u32>,
    uncorrectable: HashSet<u32>,
    /// Operations left before the power goes; `None`: it stays on.
    power: Option<usize>,
    dead: bool,
    erases: HashMap<u16, u32>,
    reads: u32,
}

impl Chip {
    fn new(blocks: &[u16]) -> Self {
        Self { allowed: blocks.iter().copied().collect(), ..Self::default() }
    }

    /// Counts an erase or program. `Some(true)`: it happens. `Some(false)`: the power goes
    /// during it. `None`: the power is already off and nothing happens at all.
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

    fn restore_power(&mut self) {
        self.dead = false;
        self.power = None;
    }
}

impl AudioChip for Chip {
    fn erase(&mut self, block: u16) -> Result<(), ChipFault> {
        assert!(self.allowed.contains(&block), "erase of block {block}, which is not the log's");
        let Some(alive) = self.spend() else { return Err(ChipFault::Failed) };
        if !alive {
            // Power lost during an erase: some pages gone, some not.
            for page in 0..PAGES / 2 {
                self.pages.remove(&(block as u32 * PAGES + page));
            }
            return Err(ChipFault::Failed);
        }
        if self.bad_erase.contains(&block) {
            return Err(ChipFault::Failed);
        }
        *self.erases.entry(block).or_default() += 1;
        for page in 0..PAGES {
            self.pages.remove(&(block as u32 * PAGES + page));
        }
        Ok(())
    }

    fn program(&mut self, page: u32, data: &[u8; PAGE]) -> Result<(), ChipFault> {
        assert!(self.allowed.contains(&((page / PAGES) as u16)), "program of page {page}, which is not the log's");
        let Some(alive) = self.spend() else { return Err(ChipFault::Failed) };
        let cell = self.pages.entry(page).or_insert_with(|| vec![0xFF; PAGE]);
        assert!(cell.iter().all(|&byte| byte == 0xFF), "page {page} programmed without an erase");
        // Power lost during a program: the first part of the page is written, the rest is not.
        let upto = if alive { PAGE } else { 700 };
        for (old, new) in cell[..upto].iter_mut().zip(data) {
            *old &= *new;
        }
        if !alive || self.bad_program.contains(&page) {
            if alive {
                cell[100] ^= 0x10;
            }
            return Err(ChipFault::Failed);
        }
        Ok(())
    }

    fn read(&mut self, page: u32, col: u16, out: &mut [u8]) -> Result<bool, ChipFault> {
        if self.dead || self.uncorrectable.contains(&page) {
            return Err(ChipFault::Uncorrectable);
        }
        self.reads += 1;
        let col = col as usize;
        match self.pages.get(&page) {
            Some(bytes) => out.copy_from_slice(&bytes[col..col + out.len()]),
            None => out.fill(0xFF),
        }
        Ok(self.corrected.contains(&page))
    }
}

/// A microphone block: any bytes that say which one they are and check themselves.
fn block(number: u32) -> [u8; PAGE] {
    let mut out = [0u8; PAGE];
    for (at, byte) in out.iter_mut().enumerate() {
        *byte = (number as usize * 31 + at * 7) as u8;
    }
    out[0..4].copy_from_slice(&number.to_le_bytes());
    let sum = crc32(&out[..PAGE - 4]);
    out[PAGE - 4..].copy_from_slice(&sum.to_le_bytes());
    out
}

fn number_of(page: &[u8; PAGE]) -> Option<u32> {
    let sum = u32::from_le_bytes(page[PAGE - 4..].try_into().unwrap());
    (sum == crc32(&page[..PAGE - 4])).then(|| u32::from_le_bytes(page[0..4].try_into().unwrap()))
}

/// Every block the log holds, in order, by walking it as the phone would.
fn stored(log: &mut AudioLog, chip: &mut Chip) -> Vec<u32> {
    let mut found = Vec::new();
    let mut at = log.oldest();
    while let Some(here) = at {
        let mut page = [0u8; PAGE];
        if log.read(chip, here, &mut page).is_ok() {
            if let Some(number) = number_of(&page) {
                found.push(number);
            }
        }
        at = log.next(here);
    }
    found
}

const RING: [u16; 6] = [470, 471, 472, 500, 501, 502];

#[test]
fn blocks_are_stored_in_order_and_read_back_by_cursor() {
    let mut chip = Chip::new(&RING);
    let mut log = AudioLog::new(&RING);
    assert!(!log.scan(&mut chip), "a chip never used has no log");
    assert_eq!(log.oldest(), None);
    let cursors: Vec<u32> = (0..150).map(|n| log.append(&mut chip, &block(n)).unwrap()).collect();
    assert!(cursors.windows(2).all(|pair| pair[1] > pair[0]), "cursors only grow");
    assert_eq!(cursors[0], cursor(1, 1));
    assert_eq!(cursors[63], cursor(2, 1), "63 to a block: page 0 is the log's own");
    let mut page = [0u8; PAGE];
    log.read(&mut chip, cursors[77], &mut page).unwrap();
    assert_eq!(number_of(&page), Some(77));
    assert_eq!(stored(&mut log, &mut chip), (0..150).collect::<Vec<_>>());
    assert_eq!(log.read(&mut chip, cursor(1, 0), &mut page), Err(LogError::Missing), "the header is not a page of sound");
    assert_eq!(log.read(&mut chip, log.end(), &mut page), Err(LogError::Missing));
    assert_eq!(log.counts().used, 3);
    assert_eq!(log.counts().erases, 3, "each block erased once, before it was written");
}

#[test]
fn after_a_restart_what_was_stored_is_found_and_writing_goes_on_in_a_fresh_block() {
    let mut chip = Chip::new(&RING);
    let mut log = AudioLog::new(&RING);
    log.scan(&mut chip);
    for n in 0..70 {
        log.append(&mut chip, &block(n)).unwrap();
    }
    let end = log.end();
    let mut log = AudioLog::new(&RING);
    assert!(log.scan(&mut chip), "the headers say the storage was taken for this");
    assert_eq!(stored(&mut log, &mut chip), (0..70).collect::<Vec<_>>());
    let next = log.append(&mut chip, &block(70)).unwrap();
    assert!(next > end && next & 63 == 1, "a new block, never the half-written one");
    assert_eq!(stored(&mut log, &mut chip), (0..71).collect::<Vec<_>>());
}

#[test]
fn a_full_ring_gives_up_its_oldest_block_and_counts_what_was_not_taken() {
    let mut chip = Chip::new(&RING);
    let mut log = AudioLog::new(&RING);
    log.scan(&mut chip);
    for n in 0..6 * 63 {
        log.append(&mut chip, &block(n)).unwrap();
    }
    assert_eq!(log.lost(), 0);
    log.append(&mut chip, &block(378)).unwrap();
    assert_eq!(log.lost(), 63);
    assert_eq!(stored(&mut log, &mut chip), (63..379).collect::<Vec<_>>());
    // What the phone has taken is not lost when its block goes.
    let taken = log.oldest().unwrap() + 40;
    log.acknowledge(&mut chip, taken);
    for n in 379..379 + 63 {
        log.append(&mut chip, &block(n)).unwrap();
    }
    assert_eq!(log.lost(), 63 + 23);
    // Wear is even: after many laps no block has been erased much more than another.
    for n in 0..6 * 63 * 20 {
        log.append(&mut chip, &block(10_000 + n)).unwrap();
    }
    let (least, most) = (chip.erases.values().min().unwrap(), chip.erases.values().max().unwrap());
    assert!(most - least <= 1, "erases {least}..{most}");
}

#[test]
fn acknowledged_blocks_are_erased_one_a_call_and_stay_gone_after_a_restart() {
    let mut chip = Chip::new(&RING);
    let mut log = AudioLog::new(&RING);
    log.scan(&mut chip);
    let cursors: Vec<u32> = (0..200).map(|n| log.append(&mut chip, &block(n)).unwrap()).collect();
    assert!(!log.acknowledge(&mut chip, cursors[130]), "two blocks to erase, one done");
    assert!(log.acknowledge(&mut chip, cursors[130]));
    assert_eq!(log.oldest(), Some(cursors[130]));
    assert_eq!(stored(&mut log, &mut chip), (130..200).collect::<Vec<_>>());
    let mut log = AudioLog::new(&RING);
    log.scan(&mut chip);
    // The part-taken block is offered again from its start: the phone drops what it has.
    assert_eq!(stored(&mut log, &mut chip), (126..200).collect::<Vec<_>>());
    // Everything taken: nothing left to offer, and the open block is kept to write on in.
    let mut log2 = AudioLog::new(&RING);
    log2.scan(&mut chip);
    while !log2.acknowledge(&mut chip, u32::MAX) {}
    assert_eq!(log2.oldest(), None);
}

#[test]
fn a_block_that_fails_is_passed_over_and_nothing_is_lost_or_written_twice() {
    let mut chip = Chip::new(&RING);
    chip.bad_erase.insert(471);
    chip.bad_program.insert(500 * PAGES + 5);
    chip.bad_program.insert(501 * PAGES); // a header that will not program
    chip.corrected.insert(470 * PAGES + 9);
    let mut log = AudioLog::new(&RING);
    log.scan(&mut chip);
    for n in 0..200 {
        log.append(&mut chip, &block(n)).unwrap();
    }
    assert_eq!(stored(&mut log, &mut chip), (0..200).collect::<Vec<_>>());
    let counts = log.counts();
    assert_eq!((counts.bad, counts.rewrites), (2, 1));
    assert!(counts.corrected >= 1);
    // A page the chip cannot read is said to be damaged; the rest goes on.
    chip.uncorrectable.insert(470 * PAGES + 3);
    let mut page = [0u8; PAGE];
    assert_eq!(log.read(&mut chip, cursor(1, 3), &mut page), Err(LogError::Damaged));
    assert_eq!(stored(&mut log, &mut chip).len(), 199);
    // With every block failing, it says so and does not spin.
    let mut chip = Chip::new(&RING);
    chip.bad_erase.extend(RING);
    let mut log = AudioLog::new(&RING);
    assert_eq!(log.append(&mut chip, &block(0)), Err(LogError::NoRoom));
}

#[test]
fn power_lost_at_any_moment_keeps_everything_already_stored() {
    // A workload that fills the ring, wraps, acknowledges and forgets; the power is cut after
    // every possible number of chip operations, and each time the log is found again whole.
    let work = |log: &mut AudioLog, chip: &mut Chip, kept: &mut Vec<u32>| {
        for n in 0..450u32 {
            if log.append(chip, &block(n)).is_ok() {
                kept.push(n);
            } else if chip.dead {
                return;
            }
            if n == 200 {
                let upto = log.oldest().unwrap_or(0) + 70;
                log.acknowledge(chip, upto);
            }
        }
    };
    let mut total = Chip::new(&RING);
    total.power = Some(usize::MAX);
    let mut log = AudioLog::new(&RING);
    work(&mut log, &mut total, &mut Vec::new());
    let operations = usize::MAX - total.power.unwrap();
    assert!(operations > 450);
    for cut in 0..operations {
        let mut chip = Chip::new(&RING);
        chip.power = Some(cut);
        let mut log = AudioLog::new(&RING);
        log.scan(&mut chip);
        let mut kept = Vec::new();
        work(&mut log, &mut chip, &mut kept);
        chip.restore_power();
        let mut log = AudioLog::new(&RING);
        log.scan(&mut chip);
        let found = stored(&mut log, &mut chip);
        // In order, nothing twice, and the newest stored before the cut are all there (older
        // ones may have been overwritten or acknowledged, as they would have been anyway).
        assert!(found.windows(2).all(|pair| pair[1] > pair[0]), "cut {cut}: out of order {found:?}");
        if let (Some(&first), Some(&last)) = (found.first(), kept.last()) {
            let expected: Vec<u32> = kept.iter().copied().filter(|&n| n >= first).collect();
            let present: Vec<u32> = found.iter().copied().filter(|&n| n <= last).collect();
            assert_eq!(present, expected, "cut {cut}");
        }
        assert!(kept.len() < 126 || found.len() >= 63, "cut {cut}: only {} left of {}", found.len(), kept.len());
        // And it goes on working.
        let at = log.append(&mut chip, &block(9000)).unwrap();
        let mut page = [0u8; PAGE];
        log.read(&mut chip, at, &mut page).unwrap();
        assert_eq!(number_of(&page), Some(9000), "cut {cut}");
    }
}

#[test]
fn blocks_stock_has_since_erased_or_written_are_simply_gone() {
    let mut chip = Chip::new(&RING);
    let mut log = AudioLog::new(&RING);
    log.scan(&mut chip);
    for n in 0..300 {
        log.append(&mut chip, &block(n)).unwrap();
    }
    // Stock ran: its filesystem erased one of the log's blocks and wrote its own data in another.
    for page in 0..PAGES {
        chip.pages.remove(&(471 * PAGES + page));
        chip.pages.insert(500 * PAGES + page, vec![0x5A; PAGE]);
    }
    let mut log = AudioLog::new(&RING);
    assert!(log.scan(&mut chip));
    let found = stored(&mut log, &mut chip);
    let expected: Vec<u32> = (0..300).filter(|n| !(63..126).contains(n) && !(189..252).contains(n)).collect();
    assert_eq!(found, expected);
    // The log takes those blocks back as it comes round, erasing first.
    for n in 300..700 {
        log.append(&mut chip, &block(n)).unwrap();
    }
    assert_eq!(stored(&mut log, &mut chip).last(), Some(&699));
}

#[test]
fn forgetting_erases_everything_and_leaves_the_mark_that_the_storage_is_the_logs() {
    let mut chip = Chip::new(&RING);
    let mut log = AudioLog::new(&RING);
    log.scan(&mut chip);
    for n in 0..260 {
        log.append(&mut chip, &block(n)).unwrap();
    }
    let mut calls = 0;
    while !log.forget(&mut chip).unwrap() {
        calls += 1;
        assert!(calls < 20);
    }
    assert_eq!(log.oldest(), None);
    assert_eq!(stored(&mut log, &mut chip), Vec::<u32>::new());
    let sound = chip.pages.iter().filter(|(page, bytes)| *page % PAGES != 0 && bytes.iter().any(|&b| b != 0xFF)).count();
    assert_eq!(sound, 0, "no page of sound is left on the chip");
    let mut log = AudioLog::new(&RING);
    assert!(log.scan(&mut chip), "still marked as taken");
    assert_eq!(log.oldest(), None);
    let at = log.append(&mut chip, &block(1)).unwrap();
    assert_eq!(stored(&mut log, &mut chip), vec![1]);
    assert!(at > cursor(5, 0));
}

#[test]
fn the_one_block_test_touches_only_a_blank_block_and_leaves_it_blank() {
    let ring: Vec<u16> = (467..=1003).filter(|&block| block != 937).collect();
    let mut chip = Chip::new(&ring);
    // Stock's files sit in the last two blocks, one of them with only its last page written.
    chip.pages.insert(1003 * PAGES + 2, vec![0x11; PAGE]);
    chip.pages.insert(1002 * PAGES + 63, vec![0x22; PAGE]);
    let before = chip.pages.clone();
    let mut test = BlockTest::new(&ring);
    let mut clock = 0u64;
    let mut steps = 0;
    while !test.finished() {
        test.step(&mut chip, &mut || {
            clock += 300;
            clock
        });
        steps += 1;
        assert!(steps < 400);
    }
    assert_eq!(test.phase(), TestPhase::Passed);
    assert_eq!(test.block(), 1001, "the first block with nothing in it, from the end");
    assert_eq!(chip.erases.get(&1001), Some(&2));
    assert_eq!(chip.erases.len(), 1, "no other block was erased");
    assert_eq!(chip.pages, before, "stock's pages are as they were and the test block is blank again");
    assert!(test.erase_us > 0 && test.program_us > 0);

    // A chip that does not keep what is written is caught, by page, and the block is erased again.
    let mut chip = Chip::new(&ring);
    chip.bad_program.insert(1003 * PAGES + 40);
    let mut test = BlockTest::new(&ring);
    while !test.finished() {
        test.step(&mut chip, &mut || 0);
    }
    assert_eq!(test.phase(), TestPhase::Failed("program", 40));
    assert!(chip.pages.values().all(|bytes| bytes.iter().all(|&b| b == 0xFF)) || chip.pages.is_empty());
    // A chip with no blank block among those looked at is left alone.
    let mut chip = Chip::new(&ring);
    for block in 900..=1003u32 {
        chip.pages.insert(block * PAGES, vec![0; PAGE]);
    }
    let mut test = BlockTest::new(&ring);
    while !test.finished() {
        test.step(&mut chip, &mut || 0);
    }
    assert_eq!(test.phase(), TestPhase::Failed("no blank block", 0));
    assert!(chip.erases.is_empty());
}

#[test]
fn headers_carry_the_start_number_and_the_phones_clock_and_an_earlier_start_is_placed_by_them() {
    let ring: Vec<u16> = (467..475).collect();
    let mut chip = Chip::new(&ring);
    // First start: 70 pages before the phone says the time, then more.
    let mut log = AudioLog::new(&ring);
    assert!(!log.scan(&mut chip));
    assert_eq!(log.boot(), 1);
    log.set_uptime(5_000);
    let mut cursors = Vec::new();
    for number in 0..70 {
        cursors.push(log.append(&mut chip, &block(number)).unwrap());
    }
    assert_eq!(log.when(cursors[0]), Some(When { boot: 1, wall0_s: 0, wall0_ms: 0, sure: false }));
    // The phone's clock reads 1,800,000,100.250 s when the glasses have been on 100 s.
    log.set_wall(100_000, 1_800_000_100, 250);
    assert_eq!(log.when(cursors[0]), Some(When { boot: 1, wall0_s: 1_800_000_000, wall0_ms: 250, sure: true }));
    for number in 70..140 {
        cursors.push(log.append(&mut chip, &block(number)).unwrap());
    }
    // Second start, the phone never seen: its own sound is placed no earlier than the first start knew.
    let mut log = AudioLog::new(&ring);
    assert!(log.scan(&mut chip));
    assert_eq!(log.boot(), 2);
    // The first two blocks were begun before the clock was set; the third knows it, so all do.
    for &cursor in &[cursors[0], cursors[69], cursors[139]] {
        assert_eq!(log.when(cursor), Some(When { boot: 1, wall0_s: 1_800_000_000, wall0_ms: 250, sure: true }));
    }
    log.set_uptime(30_000);
    let later = log.append(&mut chip, &block(500)).unwrap();
    let when = log.when(later).unwrap();
    assert_eq!((when.boot, when.sure), (2, false));
    // The third block's header was written at 100 s of the first start: that much is known to have passed.
    assert_eq!(when.wall0_s, 1_800_000_100);
    // Third start: still found, still unsure, and counted on.
    let mut log = AudioLog::new(&ring);
    log.scan(&mut chip);
    assert_eq!(log.boot(), 3);
    assert_eq!(log.when(later), Some(when));
    // A clock from before 2020, or behind the uptime, is not believed.
    log.set_wall(10_000, 5, 0);
    log.set_uptime(1_000);
    let now = log.append(&mut chip, &block(600)).unwrap();
    assert!(!log.when(now).unwrap().sure);
}

#[test]
fn the_mark_is_put_down_once_and_taken_away_a_block_a_call() {
    let ring: Vec<u16> = (467..475).collect();
    let mut chip = Chip::new(&ring);
    let mut log = AudioLog::new(&ring);
    log.scan(&mut chip);
    assert!(!log.kept());
    log.mark(&mut chip).unwrap();
    let erases: u32 = chip.erases.values().sum();
    log.mark(&mut chip).unwrap();
    assert_eq!(chip.erases.values().sum::<u32>(), erases, "a second mark does nothing");
    assert!(log.kept() && log.oldest().is_none());
    for number in 0..150 {
        log.append(&mut chip, &block(number)).unwrap();
    }
    let mut again = AudioLog::new(&ring);
    assert!(again.scan(&mut chip) && again.kept());
    let mut calls = 0;
    while !again.unmark(&mut chip) {
        calls += 1;
        assert!(calls < 10);
    }
    assert_eq!(calls, 2, "three blocks, one a call");
    let mut after = AudioLog::new(&ring);
    assert!(!after.scan(&mut chip) && !after.kept());
}

#[test]
fn the_phone_reads_stored_pages_in_pieces_and_missing_ones_are_passed_over() {
    let ring: Vec<u16> = (467..475).collect();
    let mut chip = Chip::new(&ring);
    let mut log = AudioLog::new(&ring);
    log.scan(&mut chip);
    let mut cache = PageCache::new();
    let mut data = [0u8; READ_PIECE];
    let mut json = String::new();
    assert_eq!(answer_read(&mut log, &mut chip, &mut cache, 0, 0, &mut json, &mut data), 0);
    assert_eq!(json, format!("{{\"ok\":1,\"c\":0,\"off\":0,\"size\":0,\"next\":0,\"end\":{}}}", log.end()));
    log.set_wall(2_000, 1_800_000_002, 0);
    let cursors: Vec<u32> = (0..130).map(|number| log.append(&mut chip, &block(number)).unwrap()).collect();
    // Stock, or a power cut, took the second page away.
    let lost = 467 * PAGES + 2;
    chip.pages.remove(&lost);
    let number = |json: &str, key: &str| -> u32 {
        let at = json.find(&format!("\"{key}\":")).unwrap() + key.len() + 3;
        json[at..].chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap()
    };
    let (mut at, mut got) = (0u32, Vec::new());
    loop {
        let (mut page, mut off) = (Vec::new(), 0u32);
        let reads = chip.reads;
        let next = loop {
            json.clear();
            let size = answer_read(&mut log, &mut chip, &mut cache, at, off, &mut json, &mut data);
            assert!(json.len() <= 192 && json.len() + size + 24 <= 640, "{} + {}", json.len(), size);
            if number(&json, "c") != at {
                // Passed over to another page: from its start.
                at = number(&json, "c");
                page.clear();
            }
            assert_eq!((number(&json, "off") as usize, number(&json, "size") as usize), (page.len(), size));
            assert_eq!((number(&json, "n"), number(&json, "w"), number(&json, "sure")), (1, 1_800_000_000, 1));
            page.extend_from_slice(&data[..size]);
            off = page.len() as u32;
            if page.len() == PAGE {
                break number(&json, "next");
            }
        };
        assert!(chip.reads - reads <= 2 * (PAGE / 64) as u32, "one read of the page serves all its pieces");
        got.push(number_of(&page.try_into().unwrap()).unwrap());
        if next == 0 {
            break;
        }
        at = next;
    }
    let mut expected: Vec<u32> = (0..130).collect();
    expected.remove(1);
    assert_eq!(got, expected);
    assert_eq!(cursors.len(), 130);
}

#[test]
fn when_the_phone_has_everything_nothing_is_offered_again_after_a_restart_and_the_mark_stays() {
    let ring: Vec<u16> = (467..475).collect();
    let mut chip = Chip::new(&ring);
    let mut log = AudioLog::new(&ring);
    log.scan(&mut chip);
    log.mark(&mut chip).unwrap();
    for number in 0..70 {
        log.append(&mut chip, &block(number)).unwrap();
    }
    let end = log.end();
    let mut calls = 0;
    while !log.acknowledge(&mut chip, end) {
        calls += 1;
        assert!(calls < 10);
    }
    assert!(log.kept() && log.oldest().is_none());
    // Nothing more is erased for being told again.
    let erases: u32 = chip.erases.values().sum();
    assert!(log.acknowledge(&mut chip, log.end()));
    assert_eq!(chip.erases.values().sum::<u32>(), erases);
    let mut again = AudioLog::new(&ring);
    assert!(again.scan(&mut chip), "the mark is gone");
    assert!(again.oldest().is_none() && stored(&mut again, &mut chip).is_empty());
    // And writing goes on.
    let at = again.append(&mut chip, &block(99)).unwrap();
    assert_eq!(stored(&mut again, &mut chip), vec![99]);
    assert!(at >= end);
}

/// Fra una chiamata e l'altra si disegna: ognuna fa una cosa sola al chip, e in mezzo può capitare di tutto.
#[test]
fn storing_in_steps_does_one_thing_at_a_time_and_loses_nothing_whatever_comes_between() {
    for seed in 1..60u32 {
        let mut state = seed.wrapping_mul(0x9E37_79B9);
        let mut n = move |below: u32| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state >> 3) % below
        };
        let mut chip = Chip::new(&RING);
        chip.bad_program.extend((0..n(4)).map(|_| RING[n(6) as usize] as u32 * PAGES + n(PAGES)));
        if n(3) == 0 {
            chip.bad_erase.insert(RING[n(6) as usize]);
        }
        let mut log = AudioLog::new(&RING);
        let (mut next, mut kept, mut wrong) = (0u32, Vec::new(), 0);
        let mut lost = 0;
        while next < 230 {
            let (erases, reads, pages) = (chip.erases.values().sum::<u32>(), chip.reads, chip.pages.len());
            match log.append_numbered(&mut chip, next, &block(next)) {
                Ok(Some(_)) => {
                    kept.push(next);
                    next += 1;
                }
                Ok(None) => {}
                Err(_) => wrong += 1,
            }
            let erased = chip.erases.values().sum::<u32>() - erases;
            let read = chip.reads - reads;
            let programmed = (erased == 0) as usize * chip.pages.len().saturating_sub(pages);
            assert!(erased + programmed as u32 + read.div_ceil(PAGE as u32 / 64) <= 1, "one thing: {erased} erases, {programmed} programs, {read} reads");
            assert!(wrong < 3, "seed {seed}");
            match n(120) {
                // The phone takes what there is up to somewhere.
                0 => {
                    let have = stored(&mut log, &mut chip);
                    let mut at = log.oldest();
                    for _ in 0..n(60) {
                        at = at.and_then(|here| log.next(here));
                    }
                    if let Some(below) = at {
                        let left = stored(&mut log, &mut chip);
                        assert_eq!(have, left);
                        while !log.acknowledge(&mut chip, below) {}
                        let left = stored(&mut log, &mut chip);
                        kept.retain(|number| left.contains(number));
                    }
                }
                // The block being stored was written over in memory: the next one is.
                1 => next += 1,
                // A restart.
                2 => {
                    lost += log.lost() as usize;
                    log = AudioLog::new(&RING);
                    assert!(log.scan(&mut chip) || kept.is_empty());
                }
                _ => {}
            }
        }
        let mut have = stored(&mut log, &mut chip);
        have.dedup();
        assert!(have.windows(2).all(|pair| pair[0] < pair[1]), "seed {seed}: in order {have:?}");
        // Il giro è di sei blocchi e si riempie: quello che manca è quello che dice di aver lasciato.
        lost += log.lost() as usize;
        let missing = kept.iter().filter(|number| !have.contains(number)).count();
        assert!(missing <= lost, "seed {seed}: {missing} missing, {lost} said lost");
    }
}

#[test]
fn a_chip_that_stops_answering_is_let_be_after_a_few_tries() {
    let blocks: Vec<u16> = (467..996).collect();
    let mut chip = Chip::new(&blocks);
    let mut log = AudioLog::new(&blocks);
    log.append(&mut chip, &block(1)).unwrap();
    chip.dead = true;
    for call in 1..=3u16 {
        assert_eq!(log.append(&mut chip, &block(2)), Err(LogError::NoRoom));
        // Two places in the block it was in, and then four blocks at most: not all five hundred.
        assert!(log.counts().bad <= call * MOST_REFUSED as u16, "{:?}", log.counts());
    }
    // It answers again: so does the log.
    chip.restore_power();
    log.append(&mut chip, &block(3)).unwrap();
    assert_eq!(stored(&mut log, &mut chip), [1, 3]);
}
