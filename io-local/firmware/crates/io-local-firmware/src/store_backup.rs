//! The glasses' side of "Back up the glasses": read-only answers about the two storage chips,
//! for Lens to carry to the desktop. The requests themselves are in `io_local_storage::backup`;
//! this file only connects them to the real chips and to what was found when io-local started.
//!
//! Nothing here writes, erases or reconfigures either chip. The NOR is read through its memory
//! window, the same way the running code is fetched from it; the NAND is only sent page read
//! (`0x13`), get feature (`0x0F`) and read from cache (`0x0B`).

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use io_local_storage::backup::{self, Identity, RawStore};
use io_local_storage::{NandFlash, NorFlash, StorageError, StorageSummary};

/// AP PSRAM window the font is copied into (21 MiB).
const PSRAM_WINDOW_BYTES: u32 = io_local_pac::mem::PSRAM_AP_END - io_local_pac::mem::PSRAM_AP_BASE;

static NAND_READY: AtomicBool = AtomicBool::new(false);
static NOR_ID: AtomicU32 = AtomicU32::new(0);
/// The second NOR part's ID, with bit 31 set when there is one.
static NOR_SECOND_ID: AtomicU32 = AtomicU32::new(0);
static NAND_ID: AtomicU32 = AtomicU32::new(0);
static ADDRESS_HI: AtomicU32 = AtomicU32::new(0);
static ADDRESS_LO: AtomicU32 = AtomicU32::new(0);
static ADDRESS_FROM_FACTORY: AtomicBool = AtomicBool::new(false);
static FONT_BYTES: AtomicU32 = AtomicU32::new(0);
static FONT_IN_PSRAM: AtomicBool = AtomicBool::new(false);

fn pack(id: [u8; 3]) -> u32 {
    u32::from_be_bytes([0, id[0], id[1], id[2]])
}

fn unpack(id: u32) -> [u8; 3] {
    let bytes = id.to_be_bytes();
    [bytes[1], bytes[2], bytes[3]]
}

/// Keep what the start-up check found. Called once, before any task runs.
pub fn remember(found: &StorageSummary) {
    NAND_READY.store(found.nand_ok(), Ordering::Relaxed);
    NOR_ID.store(pack(found.nor_jedec_id), Ordering::Relaxed);
    NAND_ID.store(pack(found.nand_jedec_id), Ordering::Relaxed);
    if found.nor_dual_chip {
        // The same ID read the start-up check has just done, this time keeping the second part's answer.
        if let (_, Some(second)) = NorFlash::new().probe_jedec_id_dies() {
            NOR_SECOND_ID.store(pack(second) | 1 << 31, Ordering::Relaxed);
        }
    }
    if let Some(factory) = found.factory.as_ref() {
        // Kept least significant byte first; shown most significant first.
        let m = factory.bt_mac;
        ADDRESS_HI.store(u32::from_be_bytes([0, 0, m[5], m[4]]), Ordering::Relaxed);
        ADDRESS_LO.store(u32::from_be_bytes([m[3], m[2], m[1], m[0]]), Ordering::Relaxed);
        ADDRESS_FROM_FACTORY.store(true, Ordering::Relaxed);
    }
}

/// How big the loaded font is, and whether it was copied into PSRAM (if not, it is read from
/// the NAND chip as it is used, or there is none and the size is zero).
pub fn font() -> (u32, bool) {
    (FONT_BYTES.load(Ordering::Relaxed), FONT_IN_PSRAM.load(Ordering::Relaxed))
}

/// Keep how big the font is and whether it was copied into PSRAM.
pub fn font_loaded(bytes: u32, in_psram: bool) {
    FONT_BYTES.store(bytes, Ordering::Relaxed);
    FONT_IN_PSRAM.store(in_psram, Ordering::Relaxed);
}

struct Chips;

static NAND: NandFlash = NandFlash::new();

impl RawStore for Chips {
    fn nor_read(&self, offset: u32, out: &mut [u8]) -> Result<(), StorageError> {
        NorFlash::new().read_uncached(offset, out)
    }

    fn nand_read(&self, page: u32, col: u16, out: &mut [u8]) -> Result<u8, StorageError> {
        if !NAND_READY.load(Ordering::Relaxed) {
            // The chip did not identify itself at start; it is left alone.
            return Err(StorageError::Timeout);
        }
        NAND.read_page_slice_status(page, col, out)
    }

    fn nand_feature(&self, addr: u8) -> Result<u8, StorageError> {
        if !NAND_READY.load(Ordering::Relaxed) {
            return Err(StorageError::Timeout);
        }
        NAND.get_feature(addr)
    }
}

/// Whether the NAND chip identified itself when io-local started.
pub fn nand_ready() -> bool {
    NAND_READY.load(Ordering::Relaxed)
}

/// Answer one storage request (`0xF3` kinds 20..=23; 24..=26 belong to the audio store).
pub fn answer(
    firmware: &str,
    kind: u32,
    meta: &[u8],
    json: &mut heapless::String<192>,
    data: &mut [u8; backup::CHUNK],
) -> usize {
    if kind >= crate::audio_store::KIND_TEST {
        return crate::audio_store::answer(kind, meta, json, data);
    }
    if kind == backup::KIND_REPORT && backup::json_u32(meta, "s") == Some(3) {
        // The Bluetooth-side flash is not read: a bus that never answers would hang the read
        // until the watchdog, and the glasses would start stock. The look Lens once had a row
        // for (`"sure":1`) was done and is gone; it gets the same empty answer as a backup.
        let _ = json.push_str("{\"ok\":1,\"s\":3,\"bth\":[],\"asked\":0}");
        return 0;
    }
    if !ADDRESS_FROM_FACTORY.load(Ordering::Relaxed) {
        // The start-up check reads only one form of the factory record. The radio's reader
        // knows both, and is what the glasses' Bluetooth address really comes from.
        if let Some(found) = io_local_bt::radio::read_factory_bt_addresses() {
            let m = found.le_display();
            ADDRESS_HI.store(u32::from_be_bytes([0, 0, m[0], m[1]]), Ordering::Relaxed);
            ADDRESS_LO.store(u32::from_be_bytes([m[2], m[3], m[4], m[5]]), Ordering::Relaxed);
            ADDRESS_FROM_FACTORY.store(true, Ordering::Relaxed);
        }
    }
    let hi = ADDRESS_HI.load(Ordering::Relaxed).to_be_bytes();
    let lo = ADDRESS_LO.load(Ordering::Relaxed).to_be_bytes();
    let second = NOR_SECOND_ID.load(Ordering::Relaxed);
    let font_bytes = FONT_BYTES.load(Ordering::Relaxed);
    let in_psram = FONT_IN_PSRAM.load(Ordering::Relaxed);
    let identity = Identity {
        firmware,
        nor_id: unpack(NOR_ID.load(Ordering::Relaxed)),
        nor_second_id: (second >> 31 == 1).then(|| unpack(second)),
        nor_layout: io_local_storage::detect_nor_layout().as_str(),
        nand_id: unpack(NAND_ID.load(Ordering::Relaxed)),
        address: [hi[2], hi[3], lo[0], lo[1], lo[2], lo[3]],
        address_from_factory: ADDRESS_FROM_FACTORY.load(Ordering::Relaxed),
        psram_free: PSRAM_WINDOW_BYTES.saturating_sub(if in_psram { font_bytes } else { 0 }),
        font_bytes,
        uptime_ms: io_local_hal::time::now_ms() as u32,
        battery_pct: crate::events::snapshot_diag().min_battery_pct().unwrap_or(0),
    };
    backup::handle(&Chips, &identity, kind, meta, json, data)
}
