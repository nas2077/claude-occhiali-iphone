//! Persistent, power-loss-safe dashboard package storage.

use crate::link_service::Sha256;
use io_local_storage::{NorFlash, unlock_rescue_writes};

/// Reserved after the dual-payload image (`0xBFE000`) inside the expanded 1.0.8.22 AP
/// partition (`0xD50000`). Neither stock OTA nor io-local Fast OTA touches this region.
pub const APP_STORE_NOR_BASE: u32 = 0x00C0_0000;
pub const APP_STORE_SIZE: usize = 1024 * 1024;
pub const APP_SLOT_SIZE: usize = 512 * 1024;
const APP_SLOT_COUNT: u8 = 2;
// The store is the one place in NOR the write guard lets this firmware write.
const _: () = assert!(io_local_storage::guard::check_nor_write_range(APP_STORE_NOR_BASE, APP_STORE_SIZE as u32).is_ok());
const APP_METADATA_SIZE: usize = 8 * 1024;
const APP_PAYLOAD_SIZE: usize = APP_SLOT_SIZE - APP_METADATA_SIZE;
const RECORD_SIZE: usize = 88;
const RECORD_MAGIC: u32 = u32::from_le_bytes(*b"GLSA");
const RECORD_FORMAT: u32 = 1;
const RECORD_COMMIT: u32 = u32::from_le_bytes(*b"GCOM");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageError {
    InvalidVersion,
    InvalidSize,
    NoUpload,
    OffsetMismatch,
    HashMismatch,
    Storage,
}

pub trait PackageFlash {
    fn read(&self, offset: u32, out: &mut [u8]) -> Result<(), PackageError>;
    fn erase_slot(&mut self, slot: u8) -> Result<(), PackageError>;
    fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), PackageError>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NorPackageFlash;

impl PackageFlash for NorPackageFlash {
    fn read(&self, offset: u32, out: &mut [u8]) -> Result<(), PackageError> {
        let absolute = APP_STORE_NOR_BASE
            .checked_add(offset)
            .ok_or(PackageError::Storage)?;
        NorFlash::new()
            .read_uncached(absolute, out)
            .map_err(|_| PackageError::Storage)
    }

    fn erase_slot(&mut self, slot: u8) -> Result<(), PackageError> {
        if slot >= APP_SLOT_COUNT {
            return Err(PackageError::Storage);
        }
        // App packages are data, not a firmware/bootloader OTA. The writable capability is
        // scoped to this operation and the hardwired NOR guards still protect every boot region.
        let mut flash = NorFlash::new_rescue(unsafe { unlock_rescue_writes() });
        let sector_size = flash.sector_size();
        let mut offset = APP_STORE_NOR_BASE + slot as u32 * APP_SLOT_SIZE as u32;
        let end = offset + APP_SLOT_SIZE as u32;
        while offset < end {
            flash
                .erase_sector(offset)
                .map_err(|_| PackageError::Storage)?;
            offset += sector_size;
        }
        Ok(())
    }

    fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), PackageError> {
        let mut flash = NorFlash::new_rescue(unsafe { unlock_rescue_writes() });
        let page_size = flash.page_size();
        let mut absolute = APP_STORE_NOR_BASE
            .checked_add(offset)
            .ok_or(PackageError::Storage)?;
        let mut remaining = data;
        while !remaining.is_empty() {
            let count = ((page_size - absolute % page_size) as usize).min(remaining.len());
            flash
                .program_page(absolute, &remaining[..count])
                .map_err(|_| PackageError::Storage)?;
            absolute += count as u32;
            remaining = &remaining[count..];
        }
        Ok(())
    }
}

pub trait DashboardApp {
    fn installed_app(&self) -> Option<InstalledApp>;
    fn begin_app(&mut self, version: &str, size: u32, sha256: [u8; 32])
    -> Result<(), PackageError>;
    fn write_app(&mut self, offset: u32, data: &[u8]) -> Result<(), PackageError>;
    fn commit_app(&mut self, version: &str, sha256: &[u8; 32]) -> Result<(), PackageError>;
    fn abort_app(&mut self);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstalledApp {
    slot: u8,
    generation: u32,
    size: u32,
    sha256: [u8; 32],
    version: [u8; 32],
    version_len: usize,
}

impl InstalledApp {
    pub fn version(&self) -> Option<&str> {
        core::str::from_utf8(&self.version[..self.version_len]).ok()
    }

    pub fn sha256(&self) -> &[u8; 32] {
        &self.sha256
    }
}

struct Upload {
    slot: u8,
    generation: u32,
    size: u32,
    sha256: [u8; 32],
    version: [u8; 32],
    version_len: usize,
    received: u32,
}

pub struct DashboardAppRuntime<F: PackageFlash> {
    flash: F,
    installed: Option<InstalledApp>,
    upload: Option<Upload>,
}

/// Check the persistent package marker without keeping a second copy of installation state.
pub fn dashboard_package_installed() -> bool {
    #[cfg(not(target_arch = "arm"))]
    {
        true
    }
    #[cfg(target_arch = "arm")]
    {
        DashboardAppRuntime::new(NorPackageFlash)
            .installed()
            .is_some()
    }
}

impl<F: PackageFlash> DashboardAppRuntime<F> {
    pub fn new(flash: F) -> Self {
        let mut runtime = Self {
            flash,
            installed: None,
            upload: None,
        };
        runtime.installed = runtime.read_installed();
        runtime
    }

    pub fn installed(&self) -> Option<InstalledApp> {
        self.installed
    }

    pub fn into_flash(self) -> F {
        self.flash
    }

    pub fn abort(&mut self) {
        self.upload = None;
    }

    pub fn begin(
        &mut self,
        version: &str,
        size: u32,
        sha256: [u8; 32],
    ) -> Result<(), PackageError> {
        if !valid_version(version) {
            return Err(PackageError::InvalidVersion);
        }
        if size == 0 || size as usize > APP_PAYLOAD_SIZE {
            return Err(PackageError::InvalidSize);
        }
        let slot = match self.installed {
            Some(installed) if installed.slot == 0 => 1,
            _ => 0,
        };
        self.flash.erase_slot(slot)?;
        let mut stored_version = [0u8; 32];
        stored_version[..version.len()].copy_from_slice(version.as_bytes());
        let generation = self
            .installed
            .map_or(1, |app| app.generation.wrapping_add(1));
        self.upload = Some(Upload {
            slot,
            generation,
            size,
            sha256,
            version: stored_version,
            version_len: version.len(),
            received: 0,
        });
        Ok(())
    }

    pub fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), PackageError> {
        let upload = self.upload.as_mut().ok_or(PackageError::NoUpload)?;
        if offset != upload.received || data.is_empty() {
            return Err(PackageError::OffsetMismatch);
        }
        let end = offset
            .checked_add(data.len() as u32)
            .ok_or(PackageError::InvalidSize)?;
        if end > upload.size {
            return Err(PackageError::InvalidSize);
        }
        let absolute =
            upload.slot as u32 * APP_SLOT_SIZE as u32 + APP_METADATA_SIZE as u32 + offset;
        self.flash.write(absolute, data)?;
        upload.received = end;
        Ok(())
    }

    pub fn commit(&mut self) -> Result<(), PackageError> {
        let upload = self.upload.take().ok_or(PackageError::NoUpload)?;
        if upload.received != upload.size {
            return Err(PackageError::InvalidSize);
        }
        let payload_start = upload.slot as u32 * APP_SLOT_SIZE as u32 + APP_METADATA_SIZE as u32;
        let mut hasher = Sha256::new();
        let mut offset = 0u32;
        let mut buffer = [0u8; 256];
        while offset < upload.size {
            let count = ((upload.size - offset) as usize).min(buffer.len());
            self.flash
                .read(payload_start + offset, &mut buffer[..count])?;
            hasher.update(&buffer[..count]);
            offset += count as u32;
        }
        if hasher.finalize() != upload.sha256 {
            return Err(PackageError::HashMismatch);
        }

        let slot_start = upload.slot as u32 * APP_SLOT_SIZE as u32;
        let mut record = [0xFFu8; RECORD_SIZE];
        record[0..4].copy_from_slice(&RECORD_MAGIC.to_le_bytes());
        record[4..8].copy_from_slice(&RECORD_FORMAT.to_le_bytes());
        record[8..12].copy_from_slice(&upload.generation.to_le_bytes());
        record[12..16].copy_from_slice(&upload.size.to_le_bytes());
        record[16..20].copy_from_slice(&(upload.version_len as u32).to_le_bytes());
        record[20..52].copy_from_slice(&upload.sha256);
        record[52..84].copy_from_slice(&upload.version);
        // Commit marker is programmed separately and last. A reset before this write leaves the
        // previous slot as the only valid installation.
        self.flash.write(slot_start, &record[..84])?;
        self.flash
            .write(slot_start + 84, &RECORD_COMMIT.to_le_bytes())?;
        self.installed = self.read_installed();
        if !self.installed.is_some_and(|app| {
            app.slot == upload.slot
                && app.generation == upload.generation
                && app.sha256 == upload.sha256
        }) {
            return Err(PackageError::Storage);
        }
        Ok(())
    }

    fn read_installed(&self) -> Option<InstalledApp> {
        let mut best = None;
        for slot in 0..APP_SLOT_COUNT {
            if let Some(app) = self.read_slot(slot) {
                if best.map_or(true, |current: InstalledApp| {
                    app.generation > current.generation
                }) {
                    best = Some(app);
                }
            }
        }
        best
    }

    fn read_slot(&self, slot: u8) -> Option<InstalledApp> {
        let mut record = [0u8; RECORD_SIZE];
        self.flash
            .read(slot as u32 * APP_SLOT_SIZE as u32, &mut record)
            .ok()?;
        if u32::from_le_bytes(record[0..4].try_into().ok()?) != RECORD_MAGIC
            || u32::from_le_bytes(record[4..8].try_into().ok()?) != RECORD_FORMAT
            || u32::from_le_bytes(record[84..88].try_into().ok()?) != RECORD_COMMIT
        {
            return None;
        }
        let generation = u32::from_le_bytes(record[8..12].try_into().ok()?);
        let size = u32::from_le_bytes(record[12..16].try_into().ok()?);
        let version_len = u32::from_le_bytes(record[16..20].try_into().ok()?) as usize;
        if size == 0 || size as usize > APP_PAYLOAD_SIZE || version_len == 0 || version_len > 32 {
            return None;
        }
        let mut sha256 = [0u8; 32];
        sha256.copy_from_slice(&record[20..52]);
        let mut version = [0u8; 32];
        version.copy_from_slice(&record[52..84]);
        core::str::from_utf8(&version[..version_len])
            .ok()
            .and_then(|v| valid_version(v).then_some(()))?;
        Some(InstalledApp {
            slot,
            generation,
            size,
            sha256,
            version,
            version_len,
        })
    }
}

fn valid_version(version: &str) -> bool {
    version.len() <= 32
        && version.split('.').count() == 3
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

impl<F: PackageFlash> DashboardApp for DashboardAppRuntime<F> {
    fn installed_app(&self) -> Option<InstalledApp> {
        self.installed()
    }

    fn begin_app(
        &mut self,
        version: &str,
        size: u32,
        sha256: [u8; 32],
    ) -> Result<(), PackageError> {
        self.begin(version, size, sha256)
    }

    fn write_app(&mut self, offset: u32, data: &[u8]) -> Result<(), PackageError> {
        self.write(offset, data)
    }

    fn commit_app(&mut self, version: &str, sha256: &[u8; 32]) -> Result<(), PackageError> {
        let upload = self.upload.as_ref().ok_or(PackageError::NoUpload)?;
        if upload
            .version
            .get(..upload.version_len)
            .and_then(|v| core::str::from_utf8(v).ok())
            != Some(version)
            || &upload.sha256 != sha256
        {
            return Err(PackageError::HashMismatch);
        }
        self.commit()
    }

    fn abort_app(&mut self) {
        self.abort();
    }
}

#[cfg(test)]
pub(crate) struct MemoryFlash {
    bytes: std::vec::Vec<u8>,
}

#[cfg(test)]
impl MemoryFlash {
    pub(crate) fn new() -> Self {
        Self {
            bytes: std::vec![0xFF; APP_STORE_SIZE],
        }
    }
}

#[cfg(test)]
impl PackageFlash for MemoryFlash {
    fn read(&self, offset: u32, out: &mut [u8]) -> Result<(), PackageError> {
        let start = offset as usize;
        let end = start.checked_add(out.len()).ok_or(PackageError::Storage)?;
        let source = self.bytes.get(start..end).ok_or(PackageError::Storage)?;
        out.copy_from_slice(source);
        Ok(())
    }

    fn erase_slot(&mut self, slot: u8) -> Result<(), PackageError> {
        let start = slot as usize * APP_SLOT_SIZE;
        let end = start + APP_SLOT_SIZE;
        self.bytes
            .get_mut(start..end)
            .ok_or(PackageError::Storage)?
            .fill(0xFF);
        Ok(())
    }

    fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), PackageError> {
        let start = offset as usize;
        let end = start.checked_add(data.len()).ok_or(PackageError::Storage)?;
        let target = self
            .bytes
            .get_mut(start..end)
            .ok_or(PackageError::Storage)?;
        for (old, new) in target.iter_mut().zip(data) {
            assert_eq!(*old & *new, *new, "NOR write attempted a 0-to-1 transition");
            *old &= *new;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_region_does_not_overlap_firmware_or_stock_recovery() {
        assert_eq!(APP_STORE_NOR_BASE, 0x00C0_0000);
        assert!(APP_STORE_NOR_BASE >= 0x00BF_E000);
        assert_eq!(APP_STORE_NOR_BASE as usize + APP_STORE_SIZE, 0x00D0_0000);
        assert!(APP_STORE_NOR_BASE as usize + APP_STORE_SIZE <= 0x00D5_0000);
    }

    #[test]
    fn interrupted_second_install_preserves_previous_package() {
        let first = b"PK\x03\x04first dashboard";
        let second = b"PK\x03\x04second dashboard with more bytes";
        let mut runtime = DashboardAppRuntime::new(MemoryFlash::new());
        runtime
            .begin(
                "1.0.0",
                first.len() as u32,
                crate::link_service::sha256(first),
            )
            .unwrap();
        runtime.write(0, first).unwrap();
        runtime.commit().unwrap();

        runtime
            .begin(
                "1.1.0",
                second.len() as u32,
                crate::link_service::sha256(second),
            )
            .unwrap();
        runtime.write(0, &second[..8]).unwrap();
        let rebooted = DashboardAppRuntime::new(runtime.into_flash());
        let installed = rebooted.installed().unwrap();
        assert_eq!(installed.version(), Some("1.0.0"));
        assert_eq!(installed.sha256(), &crate::link_service::sha256(first));
    }

    #[test]
    fn committed_package_survives_reboot_with_version_and_hash() {
        let payload = b"PK\x03\x04persistent dashboard bundle";
        let hash = crate::link_service::sha256(payload);
        let mut runtime = DashboardAppRuntime::new(MemoryFlash::new());
        assert_eq!(runtime.installed(), None);

        runtime.begin("1.0.0", payload.len() as u32, hash).unwrap();
        runtime.write(0, payload).unwrap();
        runtime.commit().unwrap();
        let installed = runtime.installed().unwrap();
        assert_eq!(installed.version(), Some("1.0.0"));
        assert_eq!(installed.sha256(), &hash);

        let flash = runtime.into_flash();
        let rebooted = DashboardAppRuntime::new(flash);
        let installed = rebooted.installed().unwrap();
        assert_eq!(installed.version(), Some("1.0.0"));
        assert_eq!(installed.sha256(), &hash);
    }
}
