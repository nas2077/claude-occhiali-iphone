//! Read-only requests for copying both storage chips out over the phone link.
//!
//! Four requests, carried on the diagnostics channel (`0xF3`) as kinds 20 to 23. Every one of
//! them names what it wants in full, so any of them can be sent again, in any order, after the
//! link has dropped: nothing is remembered between requests.
//!
//! | kind | asks | answer |
//! |---|---|---|
//! | 20 | `{"s":0}` who the glasses are; `{"s":1}` which bad-block record is in force | JSON |
//! | 21 | `{"d":0,"o":byte,"n":len}` NOR bytes; `{"d":1,"p":page,"q":0..3}` a quarter of a NAND page, spare area included | bytes, their CRC-32, and for NAND the chip's status after loading the page |
//! | 22 | `{"d":1,"p":page,"n":pages,"f":0|1}` one flag byte a NAND page; `{"d":0,"o":byte,"n":units}` which 4 KiB pieces of NOR are blank | flag bytes |
//! | 23 | `{"d":0|1,"o":byte,"n":len,"c":crc}` carry a CRC-32 on over that many bytes | the new CRC-32 |
//!
//! Nothing here can change either chip. The only commands that reach the NAND are page read
//! (`0x13`), get feature (`0x0F`) and read from cache (`0x0B`); the NOR is read through its
//! memory window, as the code running from it is.
//!
//! Each request is small enough to answer in a few milliseconds, because it is answered inside
//! the Bluetooth task and nothing else runs meanwhile: see the `MAX_*` limits.

use core::fmt::Write;

use crate::factory::Crc32;
pub use crate::guard::StorageError;
/// The audio store's logic, for the desktop stand-in to run on its pretend chip.
pub use crate::audio_log as audio;
use crate::nand::{EccClass, PAGE_SIZE, RAW_PAGE_SIZE, SPARE_SIZE, TOTAL_PAGES};

/// Who the glasses are.
pub const KIND_REPORT: u32 = 20;
/// Bytes of either chip.
pub const KIND_READ: u32 = 21;
/// What is in a run of NAND pages, or which parts of the NOR are blank, without sending them.
pub const KIND_SCAN: u32 = 22;
/// A checksum over a range, without sending it.
pub const KIND_CRC: u32 = 23;
/// The last kind handed to the storage provider: 24..=26 are the audio store's test, status
/// and forget, answered by the firmware (`audio_store`), not here.
pub const KIND_STORE_LAST: u32 = 28;

/// Most bytes in one answer. A NAND page with its spare area is exactly four of these.
pub const CHUNK: usize = RAW_PAGE_SIZE / 4;
/// NOR size in bytes (two 8 MiB parts read as one).
pub const NOR_BYTES: u32 = 0x0100_0000;
/// The piece of NOR one blank-map flag stands for.
pub const NOR_UNIT: u32 = 4096;

/// Most NAND pages looked at in one request when only the ends of each are read (about 0.7 ms a page).
pub const MAX_SCAN_PAGES: u32 = 32;
/// Most NAND pages in one request when every byte is compared (about 6 ms a page).
pub const MAX_FULL_SCAN_PAGES: u32 = 4;
/// Most 4 KiB pieces of NOR compared in one request.
pub const MAX_NOR_UNITS: u32 = 16;
/// Most NOR bytes summed in one request.
pub const MAX_NOR_CRC: u32 = 16 * 1024;
/// Most NAND bytes summed in one request (two pages).
pub const MAX_NAND_CRC: u32 = 2 * PAGE_SIZE as u32;

/// Page flag: every byte looked at was `0xFF`.
pub const FLAG_BLANK: u8 = 1 << 0;
/// Page flag, two bits: what error correction found, as [`EccClass`].
pub const FLAG_ECC_SHIFT: u8 = 1;
/// Page flag: the first spare byte is not `0xFF` (on the first page of a block, the factory's bad mark).
pub const FLAG_MARKED: u8 = 1 << 3;
/// Page flag: the page could not be read at all.
pub const FLAG_UNREAD: u8 = 1 << 4;
/// Page flag: every byte was compared, not only the ends.
pub const FLAG_WHOLE: u8 = 1 << 5;

/// The two chips, as far as copying them out needs.
pub trait RawStore {
    /// Read NOR bytes starting at `offset`.
    fn nor_read(&self, offset: u32, out: &mut [u8]) -> Result<(), StorageError>;
    /// Read `out.len()` bytes of NAND page `page` from column `col` (0..2176, the spare area
    /// starts at 2048). Returns the chip's status register from when the page was loaded.
    fn nand_read(&self, page: u32, col: u16, out: &mut [u8]) -> Result<u8, StorageError>;
    /// Read one NAND feature register (`0xA0` protection, `0xB0` configuration, `0xC0` status).
    fn nand_feature(&self, addr: u8) -> Result<u8, StorageError>;
}

/// What the firmware knows about itself and found at start, for the report.
#[derive(Debug, Clone, Copy)]
pub struct Identity<'a> {
    pub firmware: &'a str,
    pub nor_id: [u8; 3],
    pub nor_second_id: Option<[u8; 3]>,
    pub nor_layout: &'a str,
    pub nand_id: [u8; 3],
    /// The Bluetooth address from the factory record, most significant byte first.
    pub address: [u8; 6],
    /// Whether that address came from the factory record (not a made-up fallback).
    pub address_from_factory: bool,
    /// Bytes of the PSRAM window the font does not occupy.
    pub psram_free: u32,
    pub font_bytes: u32,
    pub uptime_ms: u32,
    pub battery_pct: u8,
}

/// Find `"key":<digits>` in a small JSON object.
pub fn json_u32(json: &[u8], key: &str) -> Option<u32> {
    let key = key.as_bytes();
    let mut i = 0usize;
    while i + key.len() + 3 <= json.len() {
        if json[i] == b'"' && &json[i + 1..i + 1 + key.len()] == key && json[i + 1 + key.len()] == b'"' {
            let mut j = i + 2 + key.len();
            while j < json.len() && (json[j] == b' ' || json[j] == b':') {
                j += 1;
            }
            let start = j;
            let mut value = 0u32;
            while j < json.len() && json[j].is_ascii_digit() {
                value = value.checked_mul(10)?.checked_add((json[j] - b'0') as u32)?;
                j += 1;
            }
            if j > start {
                return Some(value);
            }
        }
        i += 1;
    }
    None
}

/// IEEE CRC-32 of `data`, carried on from `crc` (`0` to start), as `zlib.crc32` does.
#[inline]
pub fn crc32_more(crc: u32, data: &[u8]) -> u32 {
    let mut sum = Crc32::resume(crc);
    sum.update(data);
    sum.finalize()
}

fn refuse<W: Write>(json: &mut W, why: &str) -> usize {
    let _ = write!(json, "{{\"ok\":0,\"err\":\"{}\"}}", why);
    0
}

fn fault_name(error: StorageError) -> &'static str {
    match error {
        StorageError::OutOfBounds => "range",
        StorageError::Timeout => "timeout",
        _ => "storage",
    }
}

/// Answer one request. The JSON part of the answer goes to `json`; the return value is how many
/// bytes of `data` belong to it.
pub fn handle<S: RawStore, W: Write>(
    store: &S,
    identity: &Identity<'_>,
    kind: u32,
    meta: &[u8],
    json: &mut W,
    data: &mut [u8; CHUNK],
) -> usize {
    let get = |key| json_u32(meta, key);
    match kind {
        KIND_REPORT => report(store, identity, get("s").unwrap_or(0), json),
        KIND_READ => match (get("d"), get("o"), get("n"), get("p"), get("q")) {
            (Some(0), Some(offset), Some(len), _, _) => read_nor(store, offset, len, json, data),
            (Some(1), _, _, Some(page), Some(quarter)) => read_nand(store, page, quarter, json, data),
            _ => refuse(json, "params"),
        },
        KIND_SCAN => match (get("d"), get("o"), get("p"), get("n")) {
            (Some(0), Some(offset), _, Some(units)) => scan_nor(store, offset, units, json, data),
            (Some(1), _, Some(page), Some(pages)) => {
                scan_nand(store, page, pages, get("f") == Some(1), json, data)
            }
            _ => refuse(json, "params"),
        },
        KIND_CRC => match (get("d"), get("o"), get("n")) {
            (Some(device @ (0 | 1)), Some(offset), Some(len)) => {
                crc(store, device, offset, len, get("c").unwrap_or(0), json)
            }
            _ => refuse(json, "params"),
        },
        _ => refuse(json, "unsupported"),
    }
}

fn hex3<W: Write>(json: &mut W, id: [u8; 3]) {
    let _ = write!(json, "{:02x}{:02x}{:02x}", id[0], id[1], id[2]);
}

fn report<S: RawStore, W: Write>(store: &S, identity: &Identity<'_>, section: u32, json: &mut W) -> usize {
    match section {
        0 => {
            // Who they are. The answer has 192 bytes, so the two names are cut to leave room: 183 at most.
            let firmware = identity.firmware.get(..identity.firmware.len().min(40)).unwrap_or("");
            let layout = identity.nor_layout.get(..identity.nor_layout.len().min(20)).unwrap_or("");
            let _ = write!(json, "{{\"ok\":1,\"s\":0,\"v\":1,\"fw\":\"{}\",\"nor\":\"", firmware);
            hex3(json, identity.nor_id);
            let _ = json.write_str("\",\"nor2\":\"");
            if let Some(second) = identity.nor_second_id {
                hex3(json, second);
            }
            let _ = write!(json, "\",\"layout\":\"{}\",\"nand\":\"", layout);
            hex3(json, identity.nand_id);
            let a = identity.address;
            let _ = write!(
                json,
                "\",\"mac\":\"{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}\",\"macFactory\":{}}}",
                a[0], a[1], a[2], a[3], a[4], a[5],
                identity.address_from_factory as u8,
            );
            0
        }
        2 => {
            // How they are: the NAND's protection, configuration and status registers, and the rest.
            let _ = write!(json, "{{\"ok\":1,\"s\":2,\"norSize\":{}", NOR_BYTES);
            // A register that cannot be read is left out, not guessed.
            for (name, addr) in [("a0", 0xA0u8), ("b0", 0xB0), ("c0", 0xC0)] {
                if let Ok(value) = store.nand_feature(addr) {
                    let _ = write!(json, ",\"{}\":{}", name, value);
                }
            }
            let _ = write!(
                json,
                ",\"psFree\":{},\"font\":{},\"up\":{},\"bat\":{}}}",
                identity.psram_free, identity.font_bytes, identity.uptime_ms, identity.battery_pct
            );
            0
        }
        1 => {
            // The bad-block record in force: of the 32 in block 0, the valid one numbered highest.
            // Only the twelve bytes that say so are read from each; the copy of block 0 has the rest.
            let mut best: Option<(u32, u32)> = None;
            let mut valid = 0u32;
            for slot in 0..crate::bbt::BBT_SLOT_COUNT {
                let mut head = [0u8; 12];
                if store.nand_read(slot * crate::bbt::BBT_PAGES_PER_SLOT, 0, &mut head).is_err() {
                    return refuse(json, "timeout");
                }
                let word = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
                if word(0) == crate::bbt::BBT_MAGIC && word(4) == crate::bbt::BBT_VERSION && word(8) != u32::MAX {
                    valid += 1;
                    if best.is_none_or(|(_, seq)| word(8) > seq) {
                        best = Some((slot, word(8)));
                    }
                }
            }
            let _ = match best {
                Some((slot, seq)) => write!(json, "{{\"ok\":1,\"s\":1,\"map\":1,\"slot\":{},\"seq\":{},\"records\":{}}}", slot, seq, valid),
                None => write!(json, "{{\"ok\":1,\"s\":1,\"map\":0,\"records\":0}}"),
            };
            0
        }
        _ => refuse(json, "params"),
    }
}

fn read_nor<S: RawStore, W: Write>(store: &S, offset: u32, len: u32, json: &mut W, data: &mut [u8; CHUNK]) -> usize {
    let len = len as usize;
    if len == 0 || len > CHUNK || offset >= NOR_BYTES || len as u32 > NOR_BYTES - offset {
        return refuse(json, "range");
    }
    if let Err(error) = store.nor_read(offset, &mut data[..len]) {
        return refuse(json, fault_name(error));
    }
    let _ = write!(json, "{{\"ok\":1,\"d\":0,\"o\":{},\"n\":{},\"c\":{}}}", offset, len, crc32_more(0, &data[..len]));
    len
}

fn read_nand<S: RawStore, W: Write>(store: &S, page: u32, quarter: u32, json: &mut W, data: &mut [u8; CHUNK]) -> usize {
    if page >= TOTAL_PAGES || quarter >= 4 {
        return refuse(json, "range");
    }
    match store.nand_read(page, (quarter as usize * CHUNK) as u16, &mut data[..]) {
        Ok(status) => {
            let _ = write!(
                json,
                "{{\"ok\":1,\"d\":1,\"p\":{},\"q\":{},\"n\":{},\"c\":{},\"s\":{}}}",
                page, quarter, CHUNK, crc32_more(0, &data[..]), status
            );
            CHUNK
        }
        Err(error) => {
            let _ = write!(json, "{{\"ok\":0,\"d\":1,\"p\":{},\"q\":{},\"err\":\"{}\"}}", page, quarter, fault_name(error));
            0
        }
    }
}

/// One flag byte for a NAND page. With `whole` every byte is compared with `0xFF`; without, only
/// the first 32 bytes, the last 32 and the 128 spare bytes are, which is nine times quicker and
/// enough to tell a page that was never written from one that was (a written page starts or
/// ends with data, or carries the chip's check bytes in its spare area) but is not proof.
pub fn page_flags<S: RawStore>(store: &S, page: u32, whole: bool) -> u8 {
    let mut blank = true;
    let mut marked = false;
    let mut status = 0u8;
    let mut piece = [0u8; 160];
    let mut look = |col: usize, len: usize, piece: &mut [u8; 160]| -> Result<(), StorageError> {
        status = store.nand_read(page, col as u16, &mut piece[..len])?;
        if piece[..len].iter().any(|byte| *byte != 0xFF) {
            blank = false;
        }
        if col <= PAGE_SIZE && col + len > PAGE_SIZE && piece[PAGE_SIZE - col] != 0xFF {
            marked = true;
        }
        Ok(())
    };
    let read = if whole {
        (0..RAW_PAGE_SIZE).step_by(136).try_for_each(|col| look(col, 136, &mut piece))
    } else {
        look(0, 32, &mut piece).and_then(|()| look(PAGE_SIZE - 32, 32 + SPARE_SIZE, &mut piece))
    };
    if read.is_err() {
        return FLAG_UNREAD;
    }
    (if blank { FLAG_BLANK } else { 0 })
        | ((EccClass::from_status(status) as u8) << FLAG_ECC_SHIFT)
        | (if marked { FLAG_MARKED } else { 0 })
        | (if whole { FLAG_WHOLE } else { 0 })
}

fn scan_nand<S: RawStore, W: Write>(store: &S, page: u32, pages: u32, whole: bool, json: &mut W, data: &mut [u8; CHUNK]) -> usize {
    let most = if whole { MAX_FULL_SCAN_PAGES } else { MAX_SCAN_PAGES };
    if pages == 0 || page >= TOTAL_PAGES {
        return refuse(json, "range");
    }
    // A request for more than may be done at once is answered for as many as may; the answer says how many.
    let pages = pages.min(most).min(TOTAL_PAGES - page) as usize;
    for (index, flag) in data[..pages].iter_mut().enumerate() {
        *flag = page_flags(store, page + index as u32, whole);
    }
    let _ = write!(
        json,
        "{{\"ok\":1,\"d\":1,\"p\":{},\"n\":{},\"f\":{},\"c\":{}}}",
        page, pages, whole as u8, crc32_more(0, &data[..pages])
    );
    pages
}

fn scan_nor<S: RawStore, W: Write>(store: &S, offset: u32, units: u32, json: &mut W, data: &mut [u8; CHUNK]) -> usize {
    if units == 0 || offset >= NOR_BYTES || !offset.is_multiple_of(NOR_UNIT) {
        return refuse(json, "range");
    }
    let units = units.min(MAX_NOR_UNITS).min((NOR_BYTES - offset) / NOR_UNIT) as usize;
    let mut piece = [0u8; 256];
    for (index, flag) in data[..units].iter_mut().enumerate() {
        let start = offset + index as u32 * NOR_UNIT;
        let mut blank = true;
        for at in (0..NOR_UNIT).step_by(piece.len()) {
            if let Err(error) = store.nor_read(start + at, &mut piece) {
                return refuse(json, fault_name(error));
            }
            if piece.iter().any(|byte| *byte != 0xFF) {
                blank = false;
                break;
            }
        }
        *flag = blank as u8;
    }
    let _ = write!(
        json,
        "{{\"ok\":1,\"d\":0,\"o\":{},\"n\":{},\"c\":{}}}",
        offset, units, crc32_more(0, &data[..units])
    );
    units
}

fn crc<S: RawStore, W: Write>(store: &S, device: u32, offset: u32, len: u32, start: u32, json: &mut W) -> usize {
    let (size, most) = if device == 0 {
        (NOR_BYTES as u64, MAX_NOR_CRC)
    } else {
        (TOTAL_PAGES as u64 * PAGE_SIZE as u64, MAX_NAND_CRC)
    };
    if len == 0 || len > most || offset as u64 + len as u64 > size {
        return refuse(json, "range");
    }
    let mut sum = Crc32::resume(start);
    let mut worst = EccClass::Clean;
    let mut piece = [0u8; 256];
    let mut at = offset;
    let end = offset + len;
    while at < end {
        let mut take = ((end - at) as usize).min(piece.len());
        let read = if device == 0 {
            store.nor_read(at, &mut piece[..take])
        } else {
            // NAND is summed over the data bytes of its pages only, in order; never the spare area.
            let col = at as usize % PAGE_SIZE;
            take = take.min(PAGE_SIZE - col);
            store
                .nand_read(at / PAGE_SIZE as u32, col as u16, &mut piece[..take])
                .map(|status| worst = worst.worse(EccClass::from_status(status)))
        };
        if let Err(error) = read {
            return refuse(json, fault_name(error));
        }
        sum.update(&piece[..take]);
        at += take as u32;
    }
    let _ = write!(
        json,
        "{{\"ok\":1,\"d\":{},\"o\":{},\"n\":{},\"c\":{},\"e\":{}}}",
        device, offset, len, sum.finalize(), worst as u8
    );
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    use std::collections::HashMap;

    /// A pretend pair of chips. NAND pages not written read as blank; any page can be given a
    /// status to report or made unreadable. Every command that reaches the NAND is written down.
    struct Chips {
        nor: Vec<u8>,
        pages: HashMap<u32, Vec<u8>>,
        status: HashMap<u32, u8>,
        dead: Vec<u32>,
        commands: RefCell<Vec<(u32, u16, usize)>>,
    }

    impl Chips {
        fn new() -> Self {
            let mut nor = vec![0xFFu8; NOR_BYTES as usize];
            for (at, byte) in nor[0x1000..0x3000].iter_mut().enumerate() {
                *byte = (at * 7 + 3) as u8;
            }
            nor[0xFF_F123] = 0x5A;
            Self { nor, pages: HashMap::new(), status: HashMap::new(), dead: Vec::new(), commands: RefCell::new(Vec::new()) }
        }

        fn write_page(&mut self, page: u32, fill: impl Fn(usize) -> u8) {
            self.pages.insert(page, (0..RAW_PAGE_SIZE).map(fill).collect());
        }
    }

    impl RawStore for Chips {
        fn nor_read(&self, offset: u32, out: &mut [u8]) -> Result<(), StorageError> {
            let start = offset as usize;
            out.copy_from_slice(self.nor.get(start..start + out.len()).ok_or(StorageError::OutOfBounds)?);
            Ok(())
        }

        fn nand_read(&self, page: u32, col: u16, out: &mut [u8]) -> Result<u8, StorageError> {
            self.commands.borrow_mut().push((page, col, out.len()));
            if self.dead.contains(&page) {
                return Err(StorageError::Timeout);
            }
            let col = col as usize;
            assert!(col + out.len() <= RAW_PAGE_SIZE, "read past the end of a page");
            match self.pages.get(&page) {
                Some(bytes) => out.copy_from_slice(&bytes[col..col + out.len()]),
                None => out.fill(0xFF),
            }
            Ok(self.status.get(&page).copied().unwrap_or(0))
        }

        fn nand_feature(&self, addr: u8) -> Result<u8, StorageError> {
            match addr {
                0xA0 => Ok(0x38),
                0xB0 => Ok(0x10),
                0xC0 => Ok(0x00),
                _ => Err(StorageError::OutOfBounds),
            }
        }
    }

    const WHO: Identity<'static> = Identity {
        firmware: "io-local test",
        nor_id: [0xC8, 0x63, 0x17],
        nor_second_id: Some([0xC8, 0x63, 0x17]),
        nor_layout: "venus-ota6-1.0.8.13",
        nand_id: [0xC8, 0x81, 0xC8],
        address: [0x02, 0x00, 0x00, 0x00, 0x00, 0x01],
        address_from_factory: true,
        psram_free: 3 << 20,
        font_bytes: 18 << 20,
        uptime_ms: 90_000,
        battery_pct: 77,
    };

    fn ask(chips: &Chips, kind: u32, meta: &str) -> (String, Vec<u8>) {
        let mut json = String::new();
        let mut data = [0u8; CHUNK];
        let len = handle(chips, &WHO, kind, meta.as_bytes(), &mut json, &mut data);
        // What one frame of the link carries: 640 bytes, less 10 of framing and 12 of envelope.
        assert!(json.len() + len <= 618, "answer too long for one frame: {} + {}", json.len(), len);
        // What the link gives the words of an answer (`DiagProvider::store_request`).
        assert!(json.len() <= 192, "answer's words too long: {}", json.len());
        (json, data[..len].to_vec())
    }

    fn field(json: &str, key: &str) -> u32 {
        json_u32(json.as_bytes(), key).unwrap_or_else(|| panic!("no {key} in {json}"))
    }

    fn zlib_crc(data: &[u8]) -> u32 {
        crate::factory::crc32(data)
    }

    #[test]
    fn the_report_names_both_chips_and_what_the_nand_says_of_itself() {
        let chips = Chips::new();
        let (json, data) = ask(&chips, KIND_REPORT, "{\"s\":0}");
        assert!(data.is_empty());
        assert!(json.contains("\"nor\":\"c86317\"") && json.contains("\"nor2\":\"c86317\""), "{json}");
        assert!(json.contains("\"nand\":\"c881c8\"") && json.contains("\"mac\":\"020000000001\",\"macFactory\":1}"), "{json}");
        assert!(json.contains("\"fw\":\"io-local test\"") && json.contains("\"layout\":\"venus-ota6-1.0.8.13\""), "{json}");
        let (json, data) = ask(&chips, KIND_REPORT, "{\"s\":2}");
        assert!(data.is_empty());
        assert_eq!(field(&json, "a0"), 0x38);
        assert_eq!(field(&json, "b0"), 0x10);
        assert_eq!(field(&json, "c0"), 0);
        assert_eq!(field(&json, "norSize"), 16 << 20);
        assert_eq!(field(&json, "psFree"), 3 << 20);
        assert_eq!(field(&json, "bat"), 77);
        assert!(json.ends_with('}'), "{json}");
        // Names of any length still leave a whole answer: they are cut, the answer is not.
        let long = Identity { firmware: "io-local OS 9.99.999 (candidate build 2026-12-25 with a very long name indeed)", nor_layout: "a-layout-name-far-longer-than-any-in-use", ..WHO };
        let mut json = String::new();
        handle(&chips, &long, KIND_REPORT, b"{\"s\":0}", &mut json, &mut [0u8; CHUNK]);
        assert!(json.len() <= 192 && json.ends_with("\"macFactory\":1}"), "{} bytes: {json}", json.len());
        // Only registers were read: no page was loaded for it.
        assert!(chips.commands.borrow().is_empty());
    }

    #[test]
    fn the_bad_block_record_in_force_is_the_valid_one_numbered_highest() {
        let mut chips = Chips::new();
        let (json, _) = ask(&chips, KIND_REPORT, "{\"s\":1}");
        assert_eq!(field(&json, "map"), 0, "a blank block 0 has no record");
        let record = |seq: u32, version: u32| {
            move |at: usize| match at {
                0..4 => 0x4E41_4E44u32.to_le_bytes()[at],
                4..8 => version.to_le_bytes()[at - 4],
                8..12 => seq.to_le_bytes()[at - 8],
                _ => 0,
            }
        };
        chips.write_page(0, record(5, 2));
        chips.write_page(14, record(900, 1)); // slot 7, a version not understood
        chips.write_page(24, record(42, 2)); // slot 12
        chips.write_page(62, record(17, 2)); // slot 31
        let (json, _) = ask(&chips, KIND_REPORT, "{\"s\":1}");
        assert_eq!((field(&json, "map"), field(&json, "slot"), field(&json, "seq"), field(&json, "records")), (1, 12, 42, 3));
        // Twelve bytes from the first page of each of the 32 records, and nothing else.
        let commands = chips.commands.borrow();
        assert_eq!(commands.len(), 64);
        assert!(commands.iter().all(|(page, col, len)| page % 2 == 0 && *page < 64 && *col == 0 && *len == 12));
    }

    #[test]
    fn nor_is_read_in_pieces_from_any_offset_and_every_piece_carries_its_checksum() {
        let chips = Chips::new();
        // Whole pieces, an odd-sized one, and the very last bytes of the chip.
        for (offset, len) in [(0x1000u32, 544u32), (0x2FF0, 37), (NOR_BYTES - 544, 544), (NOR_BYTES - 1, 1)] {
            let (json, data) = ask(&chips, KIND_READ, &format!("{{\"d\":0,\"o\":{offset},\"n\":{len}}}"));
            assert_eq!(field(&json, "ok"), 1, "{json}");
            assert_eq!((field(&json, "o"), field(&json, "n")), (offset, len));
            assert_eq!(data, chips.nor[offset as usize..(offset + len) as usize]);
            assert_eq!(field(&json, "c"), zlib_crc(&data));
        }
        // Past the end, nothing, or more than one answer holds: refused, with no bytes.
        for meta in ["{\"d\":0,\"o\":16777216,\"n\":1}", "{\"d\":0,\"o\":16777000,\"n\":544}", "{\"d\":0,\"o\":0,\"n\":0}", "{\"d\":0,\"o\":0,\"n\":545}", "{\"d\":0,\"o\":4294967295,\"n\":16}"] {
            let (json, data) = ask(&chips, KIND_READ, meta);
            assert_eq!(field(&json, "ok"), 0, "{meta}");
            assert!(data.is_empty());
        }
        // Putting the pieces back together in a different order gives the chip.
        let mut copy = vec![0u8; 0x2000];
        let mut offsets: Vec<u32> = (0..0x2000).step_by(CHUNK).collect();
        offsets.reverse();
        for offset in offsets {
            let len = CHUNK.min(0x2000 - offset as usize);
            let (_, data) = ask(&chips, KIND_READ, &format!("{{\"d\":0,\"o\":{},\"n\":{len}}}", 0x1000 + offset));
            copy[offset as usize..offset as usize + len].copy_from_slice(&data);
        }
        assert_eq!(copy, chips.nor[0x1000..0x3000]);
    }

    #[test]
    fn a_nand_page_comes_in_four_quarters_with_its_spare_area_and_its_status() {
        let mut chips = Chips::new();
        chips.write_page(4097, |at| (at % 251) as u8);
        chips.status.insert(4097, 0x10);
        let mut page = Vec::new();
        for quarter in [0u32, 1, 2, 3] {
            let (json, data) = ask(&chips, KIND_READ, &format!("{{\"d\":1,\"p\":4097,\"q\":{quarter}}}"));
            assert_eq!((field(&json, "ok"), field(&json, "p"), field(&json, "q"), field(&json, "n")), (1, 4097, quarter, 544));
            assert_eq!(field(&json, "c"), zlib_crc(&data));
            assert_eq!(EccClass::from_status(field(&json, "s") as u8), EccClass::Corrected);
            page.extend(data);
        }
        assert_eq!(page.len(), RAW_PAGE_SIZE);
        assert_eq!(page, chips.pages[&4097]);
        // The last quarter ends with the 128 spare bytes.
        assert_eq!(page[PAGE_SIZE..], chips.pages[&4097][PAGE_SIZE..]);
        // The last page of the chip can be read; the one after it and a fifth quarter cannot.
        assert_eq!(field(&ask(&chips, KIND_READ, "{\"d\":1,\"p\":65535,\"q\":3}").0, "ok"), 1);
        assert_eq!(field(&ask(&chips, KIND_READ, "{\"d\":1,\"p\":65536,\"q\":0}").0, "ok"), 0);
        assert_eq!(field(&ask(&chips, KIND_READ, "{\"d\":1,\"p\":0,\"q\":4}").0, "ok"), 0);
        // A page the chip will not give up is said to be so, naming the page, and carries no bytes.
        chips.dead.push(77);
        let (json, data) = ask(&chips, KIND_READ, "{\"d\":1,\"p\":77,\"q\":1}");
        assert!(json.contains("\"ok\":0") && json.contains("\"err\":\"timeout\""), "{json}");
        assert_eq!((field(&json, "p"), field(&json, "q")), (77, 1));
        assert!(data.is_empty());
    }

    #[test]
    fn a_scan_tells_blank_written_corrected_failed_marked_and_unreadable_pages_apart() {
        let mut chips = Chips::new();
        chips.write_page(641, |at| if at < 100 { 0x11 } else { 0xFF }); // written at the start
        chips.write_page(642, |at| if at == PAGE_SIZE - 1 { 0x00 } else { 0xFF }); // at the very end
        chips.write_page(643, |at| if at == PAGE_SIZE + 64 { 0x7E } else { 0xFF }); // check bytes only
        chips.write_page(644, |at| if at == 1000 { 0x00 } else { 0xFF }); // one byte in the middle
        chips.write_page(645, |at| if at == PAGE_SIZE { 0x00 } else { 0xFF }); // bad mark
        chips.write_page(646, |at| if at == PAGE_SIZE { 0xFF } else { 0x33 });
        chips.status.insert(646, 0x30);
        chips.write_page(647, |at| if at == PAGE_SIZE { 0xFF } else { 0x33 });
        chips.status.insert(647, 0x20);
        chips.dead.push(648);
        let (json, flags) = ask(&chips, KIND_SCAN, "{\"d\":1,\"p\":640,\"n\":9}");
        assert_eq!((field(&json, "ok"), field(&json, "p"), field(&json, "n"), field(&json, "f")), (1, 640, 9, 0));
        assert_eq!(field(&json, "c"), zlib_crc(&flags));
        let ecc = |class: EccClass| (class as u8) << FLAG_ECC_SHIFT;
        assert_eq!(flags, [
            FLAG_BLANK,
            0,
            0,
            0,
            FLAG_BLANK, // a lone byte in the middle is not seen by looking at the ends
            FLAG_MARKED,
            ecc(EccClass::CorrectedAtLimit),
            ecc(EccClass::Failed),
            FLAG_UNREAD,
        ]);
        // Comparing every byte finds it, and still calls a blank page blank.
        let (json, flags) = ask(&chips, KIND_SCAN, "{\"d\":1,\"p\":644,\"n\":1,\"f\":1}");
        assert_eq!(field(&json, "f"), 1);
        assert_eq!(flags, [FLAG_WHOLE]);
        assert_eq!(ask(&chips, KIND_SCAN, "{\"d\":1,\"p\":640,\"n\":1,\"f\":1}").1, [FLAG_WHOLE | FLAG_BLANK]);
        assert_eq!(ask(&chips, KIND_SCAN, "{\"d\":1,\"p\":645,\"n\":1,\"f\":1}").1, [FLAG_WHOLE | FLAG_MARKED]);
    }

    #[test]
    fn a_scan_does_no_more_at_once_than_the_glasses_can_spare_and_says_how_much_it_did() {
        let chips = Chips::new();
        let (json, flags) = ask(&chips, KIND_SCAN, "{\"d\":1,\"p\":100,\"n\":500}");
        assert_eq!((field(&json, "n"), flags.len()), (MAX_SCAN_PAGES, MAX_SCAN_PAGES as usize));
        let (json, flags) = ask(&chips, KIND_SCAN, "{\"d\":1,\"p\":100,\"n\":500,\"f\":1}");
        assert_eq!((field(&json, "n"), flags.len()), (MAX_FULL_SCAN_PAGES, MAX_FULL_SCAN_PAGES as usize));
        // The end of the chip is the end.
        let (json, flags) = ask(&chips, KIND_SCAN, "{\"d\":1,\"p\":65530,\"n\":32}");
        assert_eq!((field(&json, "n"), flags.len()), (6, 6));
        assert_eq!(field(&ask(&chips, KIND_SCAN, "{\"d\":1,\"p\":65536,\"n\":1}").0, "ok"), 0);
        // No read is longer than a quarter page: none holds the processor for more than a moment.
        assert!(chips.commands.borrow().iter().all(|(_, _, len)| *len <= CHUNK));
    }

    #[test]
    fn blank_parts_of_the_nor_are_found_exactly() {
        let chips = Chips::new();
        // 0x1000..0x3000 is written; one byte is at 0xFFF123; all else is blank.
        let (json, flags) = ask(&chips, KIND_SCAN, "{\"d\":0,\"o\":0,\"n\":5}");
        assert_eq!((field(&json, "ok"), field(&json, "o"), field(&json, "n")), (1, 0, 5));
        assert_eq!(flags, [1, 0, 0, 1, 1]);
        let (json, flags) = ask(&chips, KIND_SCAN, "{\"d\":0,\"o\":16711680,\"n\":64}");
        assert_eq!(field(&json, "n"), 16, "sixteen at a time, to the end of the chip");
        let mut expected = [1u8; 16];
        expected[15] = 0;
        assert_eq!(flags, expected);
        assert_eq!(field(&ask(&chips, KIND_SCAN, "{\"d\":0,\"o\":100,\"n\":1}").0, "ok"), 0, "not on a 4 KiB boundary");
    }

    #[test]
    fn a_checksum_carried_over_many_requests_is_the_checksum_of_the_whole() {
        let mut chips = Chips::new();
        // NOR, in uneven steps.
        let mut sum = 0u32;
        let mut at = 0x0F00u32;
        for len in [100u32, 16384, 1, 5000] {
            let (json, _) = ask(&chips, KIND_CRC, &format!("{{\"d\":0,\"o\":{at},\"n\":{len},\"c\":{sum}}}"));
            assert_eq!(field(&json, "ok"), 1, "{json}");
            sum = field(&json, "c");
            at += len;
        }
        assert_eq!(sum, zlib_crc(&chips.nor[0x0F00..at as usize]));
        // NAND: the data bytes of pages 300..303, never the spare bytes between them.
        let mut wanted = Vec::new();
        for page in 300..303u32 {
            chips.write_page(page, move |at| (at as u32 * 31 + page) as u8);
            wanted.extend_from_slice(&chips.pages[&page][..PAGE_SIZE]);
        }
        chips.status.insert(301, 0x10);
        let start = 300 * PAGE_SIZE as u32 + 700;
        let mut sum = 0u32;
        let mut at = start;
        let mut worst = 0;
        for len in [4096u32, 648, 700] {
            let (json, _) = ask(&chips, KIND_CRC, &format!("{{\"d\":1,\"o\":{at},\"n\":{len},\"c\":{sum}}}"));
            assert_eq!(field(&json, "ok"), 1, "{json}");
            sum = field(&json, "c");
            worst = worst.max(field(&json, "e"));
            at += len;
        }
        assert_eq!(sum, zlib_crc(&wanted[700..700 + 5444]));
        assert_eq!(worst, EccClass::Corrected as u32, "a corrected page on the way is reported");
        assert!(chips.commands.borrow().iter().all(|(_, col, len)| *col as usize + len <= PAGE_SIZE));
        // Too much at once, or past the end.
        assert_eq!(field(&ask(&chips, KIND_CRC, "{\"d\":0,\"o\":0,\"n\":16385}").0, "ok"), 0);
        assert_eq!(field(&ask(&chips, KIND_CRC, "{\"d\":1,\"o\":0,\"n\":4097}").0, "ok"), 0);
        assert_eq!(field(&ask(&chips, KIND_CRC, "{\"d\":1,\"o\":134217000,\"n\":4096}").0, "ok"), 0);
        assert_eq!(field(&ask(&chips, KIND_CRC, "{\"d\":0,\"o\":16777215,\"n\":2}").0, "ok"), 0);
    }

    #[test]
    fn what_is_not_understood_is_refused() {
        let chips = Chips::new();
        for (kind, meta) in [(KIND_READ, "{}"), (KIND_READ, "{\"d\":2,\"o\":0,\"n\":4}"), (KIND_SCAN, "{\"d\":1}"), (KIND_CRC, "{\"d\":7,\"o\":0,\"n\":1}"), (99, "{}"), (KIND_REPORT, "{\"s\":9}")] {
            let (json, data) = ask(&chips, kind, meta);
            assert_eq!(field(&json, "ok"), 0, "{kind} {meta}");
            assert!(data.is_empty());
        }
        assert!(chips.commands.borrow().is_empty());
    }
}
