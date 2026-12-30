//! Persistent clean-room glasses settings and firmware-control state.
//! The desktop relay owns transport; this module owns validation and OTA guards.

use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const CHECK_FRESH_MS: u64 = 300_000;
const APP_PROTOCOL_VERSION: u64 = 1;
const DASHBOARD_APP_ID: &str = "com.nelssec.rayneo_dashboard";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlError {
    pub status: u16,
    pub message: String,
}

impl ControlError {
    pub(crate) fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(400, message)
    }

    fn conflict(message: impl Into<String>) -> Self {
        Self::new(409, message)
    }

    fn internal(message: impl Into<String>) -> Self {
        Self::new(500, message)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GlassesSettings {
    captions_enabled: bool,
    translation_enabled: bool,
    head_up_angle: u8,
}

impl Default for GlassesSettings {
    fn default() -> Self {
        Self {
            captions_enabled: true,
            translation_enabled: true,
            head_up_angle: 20,
        }
    }
}

impl GlassesSettings {
    fn to_json(&self) -> Value {
        json!({
            "captionsEnabled": self.captions_enabled,
            "translationEnabled": self.translation_enabled,
            "headUpAngle": self.head_up_angle,
        })
    }

    fn apply_patch(&mut self, patch: &Value) -> Result<bool, ControlError> {
        let object = patch
            .as_object()
            .ok_or_else(|| ControlError::bad_request("Settings must be a JSON object."))?;
        if object.is_empty() {
            return Err(ControlError::bad_request(
                "Change at least one glasses setting.",
            ));
        }
        for key in object.keys() {
            if !["captionsEnabled", "translationEnabled", "headUpAngle"].contains(&key.as_str()) {
                return Err(ControlError::bad_request(format!(
                    "Unknown glasses setting: {key}"
                )));
            }
        }

        let mut next = self.clone();
        if let Some(value) = object.get("captionsEnabled") {
            next.captions_enabled = value.as_bool().ok_or_else(|| {
                ControlError::bad_request("captionsEnabled must be true or false.")
            })?;
        }
        if let Some(value) = object.get("translationEnabled") {
            next.translation_enabled = value.as_bool().ok_or_else(|| {
                ControlError::bad_request("translationEnabled must be true or false.")
            })?;
        }
        if let Some(value) = object.get("headUpAngle") {
            let angle = value.as_u64().ok_or_else(|| {
                ControlError::bad_request("headUpAngle must be a whole number from 0 to 60.")
            })?;
            let angle = u8::try_from(angle)
                .map_err(|_| ControlError::bad_request("headUpAngle must be from 0 to 60."))?;
            let mut controller = crate::display::HeadUpController::default();
            controller.set_angle(angle);
            if controller.angle_degrees() != angle {
                return Err(ControlError::bad_request(
                    "headUpAngle must be from 0 to 60.",
                ));
            }
            next.head_up_angle = angle;
        }
        let changed = next != *self;
        *self = next;
        Ok(changed)
    }
}

#[derive(Debug, Clone, Default)]
struct FirmwareState {
    connected: bool,
    current_version: Option<String>,
    battery_level: Option<u8>,
    idle: bool,
    validation_confirmed: bool,
    space_available: bool,
    checked_at: Option<u64>,
    install_state: String,
    last_error: Option<String>,
}

impl FirmwareState {
    fn from_json(value: Option<&Value>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        Self {
            connected: value
                .get("connected")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            current_version: value
                .get("currentVersion")
                .and_then(Value::as_str)
                .map(str::to_owned),
            battery_level: value
                .get("batteryLevel")
                .and_then(Value::as_u64)
                .and_then(|level| u8::try_from(level).ok()),
            idle: value.get("idle").and_then(Value::as_bool).unwrap_or(false),
            validation_confirmed: value
                .get("validationConfirmed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            space_available: value
                .get("spaceAvailable")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            checked_at: value.get("checkedAt").and_then(Value::as_u64),
            install_state: value
                .get("installState")
                .and_then(Value::as_str)
                .unwrap_or("idle")
                .to_owned(),
            last_error: value
                .get("lastError")
                .and_then(Value::as_str)
                .map(str::to_owned),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "connected": self.connected,
            "currentVersion": self.current_version,
            "batteryLevel": self.battery_level,
            "idle": self.idle,
            "validationConfirmed": self.validation_confirmed,
            "spaceAvailable": self.space_available,
            "checkedAt": self.checked_at,
            "installState": if self.install_state.is_empty() { "idle" } else { &self.install_state },
            "lastError": self.last_error,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AppCandidate {
    version: String,
    sha256: String,
    size: u64,
}

impl AppCandidate {
    fn from_json(value: Option<&Value>) -> Result<Option<Self>, ControlError> {
        let Some(value) = value else {
            return Ok(None);
        };
        if value.is_null() {
            return Ok(None);
        }
        let version = value
            .get("version")
            .and_then(Value::as_str)
            .ok_or_else(|| ControlError::bad_request("App candidate version is required."))?;
        if !valid_version(version) {
            return Err(ControlError::bad_request(
                "App candidate version must be numeric major.minor.patch.",
            ));
        }
        let sha256 = value
            .get("sha256")
            .and_then(Value::as_str)
            .filter(|sha| valid_sha256(sha))
            .ok_or_else(|| ControlError::bad_request("App candidate SHA-256 is invalid."))?;
        let size = value
            .get("size")
            .and_then(Value::as_u64)
            .filter(|size| *size > 0)
            .ok_or_else(|| ControlError::bad_request("App candidate size is invalid."))?;
        Ok(Some(Self {
            version: version.to_owned(),
            sha256: sha256.to_owned(),
            size,
        }))
    }

    fn matches(&self, version: Option<&str>, sha256: Option<&str>) -> bool {
        version == Some(self.version.as_str()) && sha256 == Some(self.sha256.as_str())
    }
}

#[derive(Debug, Clone, Default)]
struct AppState {
    current_version: Option<String>,
    current_sha256: Option<String>,
    connected: bool,
    runtime_supported: bool,
    checked_at: Option<u64>,
    install_state: String,
    pending_version: Option<String>,
    pending_sha256: Option<String>,
    last_error: Option<String>,
}

impl AppState {
    fn from_json(value: Option<&Value>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        Self {
            current_version: value
                .get("currentVersion")
                .and_then(Value::as_str)
                .map(str::to_owned),
            current_sha256: value
                .get("currentSha256")
                .and_then(Value::as_str)
                .map(str::to_owned),
            runtime_supported: value
                .get("runtimeSupported")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            connected: value
                .get("connected")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            checked_at: value.get("checkedAt").and_then(Value::as_u64),
            install_state: value
                .get("installState")
                .and_then(Value::as_str)
                .unwrap_or("idle")
                .to_owned(),
            pending_version: value
                .get("pendingVersion")
                .and_then(Value::as_str)
                .map(str::to_owned),
            pending_sha256: value
                .get("pendingSha256")
                .and_then(Value::as_str)
                .map(str::to_owned),
            last_error: value
                .get("lastError")
                .and_then(Value::as_str)
                .map(str::to_owned),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "currentVersion": self.current_version,
            "currentSha256": self.current_sha256,
            "connected": self.connected,
            "runtimeSupported": self.runtime_supported,
            "checkedAt": self.checked_at,
            "installState": if self.install_state.is_empty() { "idle" } else { &self.install_state },
            "pendingVersion": self.pending_version,
            "pendingSha256": self.pending_sha256,
            "lastError": self.last_error,
        })
    }

    fn clear_pending(&mut self) {
        self.pending_version = None;
        self.pending_sha256 = None;
    }
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_version(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.len() <= 10
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && part.parse::<u64>().is_ok()
        })
}

fn version_newer(candidate: &str, current: Option<&str>) -> bool {
    let Some(current) = current else {
        return true;
    };
    if !valid_version(current) {
        return false;
    }
    let mut target = candidate.split('.').map(|part| part.parse::<u64>().unwrap_or(0));
    let mut installed = current.split('.').map(|part| part.parse::<u64>().unwrap_or(0));
    for _ in 0..3 {
        let target_part = target.next().unwrap_or(0);
        let installed_part = installed.next().unwrap_or(0);
        if target_part != installed_part {
            return target_part > installed_part;
        }
    }
    false
}

fn validate_app_id(request: &Value) -> Result<(), ControlError> {
    if request.get("package").and_then(Value::as_str) != Some(DASHBOARD_APP_ID) {
        return Err(ControlError::bad_request(
            "A supported dashboard app package is required.",
        ));
    }
    Ok(())
}

fn fresh(checked_at: Option<u64>, now: u64) -> bool {
    checked_at
        .map(|checked| now.saturating_sub(checked) <= CHECK_FRESH_MS)
        .unwrap_or(false)
}

#[derive(Debug, Clone, Default)]
struct ControlState {
    settings: GlassesSettings,
    settings_synced: bool,
    revision: u64,
    firmware: FirmwareState,
    app: AppState,
}

impl ControlState {
    fn load(path: &Path) -> Result<Self, ControlError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(path).map_err(|error| {
            ControlError::internal(format!("Could not read glasses control state: {error}"))
        })?;
        let value: Value = serde_json::from_str(&text).map_err(|_| {
            ControlError::internal("Saved glasses control state is not valid JSON.")
        })?;
        let mut settings = GlassesSettings::default();
        if let Some(saved) = value.get("settings") {
            settings
                .apply_patch(saved)
                .map_err(|_| ControlError::internal("Saved glasses settings are invalid."))?;
        }
        Ok(Self {
            settings,
            settings_synced: value
                .get("settingsSynced")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            revision: value.get("revision").and_then(Value::as_u64).unwrap_or(0),
            firmware: FirmwareState::from_json(value.get("firmware")),
            app: AppState::from_json(value.get("app")),
        })
    }

    fn save(&self, path: &Path) -> Result<(), ControlError> {
        let parent = path
            .parent()
            .ok_or_else(|| ControlError::internal("Glasses control state path has no parent."))?;
        fs::create_dir_all(parent).map_err(|error| {
            ControlError::internal(format!("Could not create control state folder: {error}"))
        })?;
        let temporary = temporary_path(path);
        let value = json!({
            "settings": self.settings.to_json(),
            "settingsSynced": self.settings_synced,
            "revision": self.revision,
            "firmware": self.firmware.to_json(),
            "app": self.app.to_json(),
        });
        let result = (|| {
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&temporary)
                .map_err(|error| {
                    ControlError::internal(format!("Could not save glasses control state: {error}"))
                })?;
            file.write_all(value.to_string().as_bytes())
                .and_then(|_| file.sync_all())
                .map_err(|error| {
                    ControlError::internal(format!("Could not save glasses control state: {error}"))
                })?;
            fs::rename(&temporary, path).map_err(|error| {
                ControlError::internal(format!("Could not replace glasses control state: {error}"))
            })?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }

    fn settings_json(&self) -> Value {
        let (sync_state, detail) = if self.settings_synced {
            ("synced", "Settings were written to the glasses and verified by readback over RNLink/BLE.")
        } else if self.revision == 0 {
            ("default", "Settings are stored locally and will apply when the clean-room RNLink/BLE control channel is available.")
        } else {
            ("pending", "Settings are stored locally; glasses write/readback is still pending.")
        };
        json!({
            "settings": self.settings.to_json(),
            "revision": self.revision,
            "sync": {
                "state": sync_state,
                "detail": detail
            }
        })
    }

    fn firmware_json(&self, now: u64) -> Value {
        let fresh = self
            .firmware
            .checked_at
            .map(|checked| now.saturating_sub(checked) <= CHECK_FRESH_MS)
            .unwrap_or(false);
        let update_available = false; // No audited clean-room OTA candidate exists yet.
        let can_install = fresh
            && self.firmware.connected
            && self.firmware.idle
            && self.firmware.validation_confirmed
            && self.firmware.space_available
            && self.firmware.battery_level.unwrap_or(0) >= 20
            && self.firmware.install_state == "idle"
            && update_available;
        let detail = if !self.firmware.connected {
            self.firmware.last_error.clone().unwrap_or_else(|| {
                "Check for the glasses while they are nearby and awake.".to_owned()
            })
        } else {
            "The glasses answered read-only firmware prechecks. No audited clean-room OTA package is ready to install.".to_owned()
        };
        let mut value = self.firmware.to_json();
        if let Some(object) = value.as_object_mut() {
            object.insert("updateAvailable".to_owned(), Value::Bool(update_available));
            object.insert("targetVersion".to_owned(), Value::Null);
            object.insert("canInstall".to_owned(), Value::Bool(can_install));
            object.insert("detail".to_owned(), Value::String(detail));
        }
        value
    }

    fn app_json(&self, now: u64, candidate: Option<&AppCandidate>) -> Value {
        let update_available = candidate
            .map(|candidate| {
                version_newer(&candidate.version, self.app.current_version.as_deref())
            })
            .unwrap_or(false);
        let can_install = fresh(self.app.checked_at, now)
            && self.app.runtime_supported
            && self.app.install_state == "idle"
            && update_available;
        let detail = if self.app.install_state == "failed" {
            self.app.last_error.clone().unwrap_or_else(|| {
                "The dashboard update failed. Check the app again before another install.".to_owned()
            })
        } else if !self.app.runtime_supported {
            self.app.last_error.clone().unwrap_or_else(|| {
                "Check the dashboard app after the clean-room app runtime is running.".to_owned()
            })
        } else if candidate.is_none() {
            "No packaged dashboard update is available on the desktop.".to_owned()
        } else if !update_available {
            "The dashboard app is up to date.".to_owned()
        } else if can_install {
            "A verified dashboard update is ready for explicit installation.".to_owned()
        } else {
            "Check the dashboard app immediately before installing the update.".to_owned()
        };
        let mut value = self.app.to_json();
        if let Some(object) = value.as_object_mut() {
            object.insert("package".to_owned(), Value::String(DASHBOARD_APP_ID.to_owned()));
            object.insert("protocolVersion".to_owned(), json!(APP_PROTOCOL_VERSION));
            object.insert("updateAvailable".to_owned(), Value::Bool(update_available));
            object.insert("canInstall".to_owned(), Value::Bool(can_install));
            object.insert("detail".to_owned(), Value::String(detail));
            object.insert(
                "candidateVersion".to_owned(),
                candidate.map(|candidate| json!(candidate.version)).unwrap_or(Value::Null),
            );
            object.insert(
                "candidateSha256".to_owned(),
                candidate.map(|candidate| json!(candidate.sha256)).unwrap_or(Value::Null),
            );
            object.insert(
                "candidateSize".to_owned(),
                candidate.map(|candidate| json!(candidate.size)).unwrap_or(Value::Null),
            );
        }
        value
    }

    fn apply_app_report(&mut self, report: &Value, now: u64) -> Result<(), ControlError> {
        let connected = report
            .get("connected")
            .and_then(Value::as_bool)
            .ok_or_else(|| ControlError::bad_request("App report connected must be true or false."))?;
        self.app.checked_at = Some(now);
        self.app.connected = connected;
        if !connected {
            self.app.runtime_supported = false;
            self.app.install_state = "idle".to_owned();
            self.app.clear_pending();
            self.app.last_error = Some(
                report
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("The dashboard app runtime could not be reached over RNLink/BLE.")
                    .chars()
                    .take(240)
                    .collect(),
            );
            return Ok(());
        }
        let supported = report
            .get("runtimeSupported")
            .and_then(Value::as_bool)
            .ok_or_else(|| ControlError::bad_request("App report runtimeSupported is required."))?;
        if report.get("protocolVersion").and_then(Value::as_u64) != Some(APP_PROTOCOL_VERSION) {
            return Err(ControlError::bad_request(
                "The glasses app-update protocol version is unsupported.",
            ));
        }
        if !supported {
            self.app.runtime_supported = false;
            self.app.install_state = "idle".to_owned();
            self.app.clear_pending();
            self.app.last_error = Some(
                "The running payload does not include the clean-room dashboard app installer."
                    .to_owned(),
            );
            return Ok(());
        }
        let current_version = match report.get("currentVersion") {
            None | Some(Value::Null) => None,
            Some(Value::String(version)) if valid_version(version) => Some(version.to_owned()),
            _ => {
                return Err(ControlError::bad_request(
                    "App report currentVersion is invalid.",
                ))
            }
        };
        let current_sha256 = match report.get("currentSha256") {
            None | Some(Value::Null) => None,
            Some(Value::String(sha)) if valid_sha256(sha) => Some(sha.to_ascii_lowercase()),
            _ => {
                return Err(ControlError::bad_request(
                    "App report currentSha256 is invalid.",
                ))
            }
        };
        if current_version.is_some() != current_sha256.is_some() {
            return Err(ControlError::bad_request(
                "App report must include both installed version and SHA-256.",
            ));
        }
        self.app.current_version = current_version;
        self.app.current_sha256 = current_sha256;
        self.app.runtime_supported = true;
        self.app.install_state = "idle".to_owned();
        self.app.clear_pending();
        self.app.last_error = None;
        Ok(())
    }
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".tmp-{}", std::process::id()));
    PathBuf::from(name)
}

pub fn execute(path: &Path, request: Value, now: u64) -> Result<Value, ControlError> {
    let operation = request
        .get("operation")
        .and_then(Value::as_str)
        .ok_or_else(|| ControlError::bad_request("A control operation is required."))?;
    let mut state = ControlState::load(path)?;
    match operation {
        "settings_get" => Ok(state.settings_json()),
        "settings_update" => {
            let patch = request
                .get("settings")
                .ok_or_else(|| ControlError::bad_request("Settings are required."))?;
            if state.settings.apply_patch(patch)? {
                state.settings_synced = false;
                state.revision = state
                    .revision
                    .checked_add(1)
                    .ok_or_else(|| ControlError::internal("Settings revision overflow."))?;
                state.save(path)?;
            }
            Ok(state.settings_json())
        }
        "settings_synced" => {
            let revision = request
                .get("revision")
                .and_then(Value::as_u64)
                .ok_or_else(|| ControlError::bad_request("A settings revision is required."))?;
            let settings = request
                .get("settings")
                .ok_or_else(|| ControlError::bad_request("Read-back settings are required."))?;
            if revision != state.revision || settings != &state.settings.to_json() {
                return Err(ControlError::conflict(
                    "Glasses settings changed before readback completed.",
                ));
            }
            state.settings_synced = true;
            state.save(path)?;
            Ok(state.settings_json())
        }
        "app_status" => {
            validate_app_id(&request)?;
            let candidate = AppCandidate::from_json(request.get("candidate"))?;
            Ok(state.app_json(now, candidate.as_ref()))
        }
        "app_check" => {
            validate_app_id(&request)?;
            let candidate = AppCandidate::from_json(request.get("candidate"))?;
            let report = request
                .get("report")
                .ok_or_else(|| ControlError::bad_request("An app check report is required."))?;
            state.apply_app_report(report, now)?;
            state.save(path)?;
            Ok(state.app_json(now, candidate.as_ref()))
        }
        "app_install" => {
            validate_app_id(&request)?;
            let candidate = AppCandidate::from_json(request.get("candidate"))?
                .ok_or_else(|| ControlError::bad_request("A packaged app candidate is required."))?;
            if request.get("confirm").and_then(Value::as_bool) != Some(true) {
                return Err(ControlError::bad_request(
                    "Confirm the dashboard app install explicitly.",
                ));
            }
            if !state.app_json(now, Some(&candidate))["canInstall"]
                .as_bool()
                .unwrap_or(false)
            {
                return Err(ControlError::conflict(
                    "Check the dashboard app and verify that this newer package is installable.",
                ));
            }
            state.app.install_state = "installing".to_owned();
            state.app.pending_version = Some(candidate.version.clone());
            state.app.pending_sha256 = Some(candidate.sha256.clone());
            state.app.last_error = None;
            state.save(path)?;
            Ok(state.app_json(now, Some(&candidate)))
        }
        "app_install_complete" => {
            validate_app_id(&request)?;
            let candidate = AppCandidate::from_json(request.get("candidate"))?
                .ok_or_else(|| ControlError::bad_request("A packaged app candidate is required."))?;
            if state.app.install_state != "installing"
                || state.app.pending_version.as_deref() != Some(candidate.version.as_str())
                || state.app.pending_sha256.as_deref() != Some(candidate.sha256.as_str())
            {
                return Err(ControlError::conflict(
                    "The completed app install does not match the locked candidate.",
                ));
            }
            let report = request
                .get("report")
                .ok_or_else(|| ControlError::bad_request("App install readback is required."))?;
            let readback_version = report.get("currentVersion").and_then(Value::as_str);
            let readback_sha256 = report.get("currentSha256").and_then(Value::as_str);
            if report.get("connected").and_then(Value::as_bool) != Some(true)
                || report.get("runtimeSupported").and_then(Value::as_bool) != Some(true)
                || report.get("protocolVersion").and_then(Value::as_u64)
                    != Some(APP_PROTOCOL_VERSION)
                || !candidate.matches(readback_version, readback_sha256)
            {
                return Err(ControlError::conflict(
                    "Dashboard app readback did not match the installed candidate.",
                ));
            }
            state.app.current_version = Some(candidate.version.clone());
            state.app.current_sha256 = Some(candidate.sha256.clone());
            state.app.runtime_supported = true;
            state.app.checked_at = Some(now);
            state.app.install_state = "idle".to_owned();
            state.app.clear_pending();
            state.app.last_error = None;
            state.save(path)?;
            Ok(state.app_json(now, Some(&candidate)))
        }
        "app_install_failed" => {
            validate_app_id(&request)?;
            if state.app.install_state != "installing" {
                return Ok(state.app_json(now, None));
            }
            state.app.install_state = "failed".to_owned();
            state.app.clear_pending();
            state.app.last_error = Some(
                request
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Dashboard app installation failed.")
                    .chars()
                    .take(240)
                    .collect(),
            );
            state.save(path)?;
            let candidate = AppCandidate::from_json(request.get("candidate"))?;
            Ok(state.app_json(now, candidate.as_ref()))
        }
        "firmware_status" => Ok(state.firmware_json(now)),
        "firmware_check" => {
            let report = request
                .get("report")
                .ok_or_else(|| ControlError::bad_request("A firmware check report is required."))?;
            let connected = report
                .get("connected")
                .and_then(Value::as_bool)
                .ok_or_else(|| {
                    ControlError::bad_request("Firmware report connected must be true or false.")
                })?;
            state.firmware.checked_at = Some(now);
            state.firmware.connected = connected;
            if !connected {
                state.firmware.last_error = Some(
                    report
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("The glasses could not be reached over RNLink/BLE.")
                        .chars()
                        .take(240)
                        .collect(),
                );
                state.firmware.idle = false;
                state.firmware.validation_confirmed = false;
                state.firmware.space_available = false;
                state.save(path)?;
                return Ok(state.firmware_json(now));
            }

            let version = report
                .get("currentVersion")
                .and_then(Value::as_str)
                .filter(|version| !version.is_empty() && version.len() <= 100)
                .ok_or_else(|| {
                    ControlError::bad_request("Firmware report has no valid currentVersion.")
                })?;
            let battery = report
                .get("batteryLevel")
                .and_then(Value::as_u64)
                .filter(|level| *level <= 100)
                .ok_or_else(|| {
                    ControlError::bad_request("Firmware report has no valid batteryLevel.")
                })?;
            let read_flag = |name: &str| {
                report.get(name).and_then(Value::as_bool).ok_or_else(|| {
                    ControlError::bad_request(format!("Firmware report is missing {name}."))
                })
            };
            state.firmware.current_version = Some(version.to_owned());
            state.firmware.battery_level = u8::try_from(battery).ok();
            state.firmware.idle = read_flag("idle")?;
            state.firmware.validation_confirmed = read_flag("validationConfirmed")?;
            state.firmware.space_available = read_flag("spaceAvailable")?;
            state.firmware.last_error = None;
            state.save(path)?;
            Ok(state.firmware_json(now))
        }
        "firmware_install" => {
            if request.get("confirm").and_then(Value::as_bool) != Some(true) {
                return Err(ControlError::bad_request(
                    "Confirm the clean-room firmware install explicitly.",
                ));
            }
            let status = state.firmware_json(now);
            if !status["connected"].as_bool().unwrap_or(false)
                || status["checkedAt"].as_u64().is_none()
                || now.saturating_sub(status["checkedAt"].as_u64().unwrap_or(0)) > CHECK_FRESH_MS
            {
                return Err(ControlError::conflict(
                    "Check the glasses firmware immediately before installing.",
                ));
            }
            if !status["canInstall"].as_bool().unwrap_or(false) {
                return Err(ControlError::conflict(
                    "No audited clean-room firmware update is ready to install.",
                ));
            }
            Err(ControlError::new(
                503,
                "The clean-room OTA transport is not connected; no firmware was flashed.",
            ))
        }
        _ => Err(ControlError::bad_request(
            "Unknown glasses control operation.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn state_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("rayneo-control-{name}-{}.json", std::process::id()))
    }

    #[test]
    fn settings_defaults_partial_updates_and_persistence() {
        let path = state_path("settings");
        let _ = fs::remove_file(&path);
        let initial = execute(&path, json!({"operation": "settings_get"}), 1_000).unwrap();
        assert_eq!(initial["settings"]["headUpAngle"], 20);
        assert_eq!(initial["settings"]["captionsEnabled"], true);
        assert_eq!(initial["revision"], 0);

        let updated = execute(
            &path,
            json!({"operation": "settings_update", "settings": {
                "headUpAngle": 35,
                "captionsEnabled": false
            }}),
            2_000,
        )
        .unwrap();
        assert_eq!(updated["settings"]["headUpAngle"], 35);
        assert_eq!(updated["settings"]["captionsEnabled"], false);
        assert_eq!(updated["settings"]["translationEnabled"], true);
        assert_eq!(updated["revision"], 1);
        assert_eq!(updated["sync"]["state"], "pending");

        let synced = execute(
            &path,
            json!({
                "operation": "settings_synced",
                "revision": 1,
                "settings": updated["settings"]
            }),
            2_500,
        )
        .unwrap();
        assert_eq!(synced["sync"]["state"], "synced");

        let reloaded = execute(&path, json!({"operation": "settings_get"}), 3_000).unwrap();
        assert_eq!(reloaded["settings"], updated["settings"]);
        assert_eq!(reloaded["revision"], 1);
        assert_eq!(reloaded["sync"]["state"], "synced");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn settings_reject_invalid_unknown_and_empty_updates() {
        let path = state_path("invalid-settings");
        let _ = fs::remove_file(&path);
        for patch in [
            json!({"headUpAngle": 61}),
            json!({"headUpAngle": -1}),
            json!({"captionsEnabled": "yes"}),
            json!({"unknown": true}),
            json!({}),
        ] {
            let error = execute(
                &path,
                json!({"operation": "settings_update", "settings": patch}),
                1_000,
            )
            .unwrap_err();
            assert_eq!(error.status, 400);
        }
        let current = execute(&path, json!({"operation": "settings_get"}), 2_000).unwrap();
        assert_eq!(current["revision"], 0);
        let _ = fs::remove_file(path);
    }

    fn app_request(operation: &str) -> Value {
        json!({
            "operation": operation,
            "package": DASHBOARD_APP_ID,
            "candidate": {
                "version": "1.1.0",
                "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "size": 1234
            }
        })
    }

    fn app_report(version: Option<&str>) -> Value {
        json!({
            "connected": true,
            "runtimeSupported": true,
            "protocolVersion": APP_PROTOCOL_VERSION,
            "currentVersion": version,
            "currentSha256": version.map(|_| "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        })
    }

    #[test]
    fn app_check_unlocks_only_newer_candidate_and_install_requires_readback() {
        let path = state_path("app-install");
        let _ = fs::remove_file(&path);
        let initial = execute(&path, app_request("app_status"), 1_000).unwrap();
        assert_eq!(initial["runtimeSupported"], false);
        assert_eq!(initial["canInstall"], false);
        assert_eq!(initial["candidateVersion"], "1.1.0");

        let mut check = app_request("app_check");
        check["report"] = app_report(Some("1.0.0"));
        let checked = execute(&path, check.clone(), 2_000).unwrap();
        assert_eq!(checked["runtimeSupported"], true);
        assert_eq!(checked["updateAvailable"], true);
        assert_eq!(checked["canInstall"], true);

        let mut unconfirmed = app_request("app_install");
        unconfirmed["confirm"] = json!(false);
        assert_eq!(execute(&path, unconfirmed, 2_100).unwrap_err().status, 400);

        let mut install = app_request("app_install");
        install["confirm"] = json!(true);
        let installing = execute(&path, install.clone(), 2_200).unwrap();
        assert_eq!(installing["installState"], "installing");
        assert_eq!(installing["canInstall"], false);

        let mut complete = app_request("app_install_complete");
        complete["report"] = json!({
            "connected": true,
            "runtimeSupported": true,
            "protocolVersion": APP_PROTOCOL_VERSION,
            "currentVersion": "1.1.0",
            "currentSha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        });
        let installed = execute(&path, complete, 2_300).unwrap();
        assert_eq!(installed["currentVersion"], "1.1.0");
        assert_eq!(installed["updateAvailable"], false);
        assert_eq!(installed["installState"], "idle");

        let persisted = execute(&path, app_request("app_status"), 2_400).unwrap();
        assert_eq!(persisted["currentVersion"], "1.1.0");
        assert_eq!(persisted["updateAvailable"], false);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn app_install_failure_is_terminal_until_an_explicit_new_check() {
        let path = state_path("app-failure");
        let _ = fs::remove_file(&path);
        let mut check = app_request("app_check");
        check["report"] = app_report(None);
        execute(&path, check, 1_000).unwrap();
        let mut install = app_request("app_install");
        install["confirm"] = json!(true);
        execute(&path, install.clone(), 1_100).unwrap();
        let failed = execute(
            &path,
            json!({
                "operation": "app_install_failed",
                "package": DASHBOARD_APP_ID,
                "candidate": install["candidate"],
                "error": "readback mismatch"
            }),
            1_200,
        )
        .unwrap();
        assert_eq!(failed["installState"], "failed");
        assert_eq!(failed["canInstall"], false);
        assert_eq!(execute(&path, install, 1_300).unwrap_err().status, 409);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn app_checks_reject_wrong_protocol_and_stale_install_is_locked() {
        let path = state_path("app-protocol");
        let _ = fs::remove_file(&path);
        let mut check = app_request("app_check");
        check["report"] = json!({
            "connected": true,
            "runtimeSupported": true,
            "protocolVersion": 2,
            "currentVersion": null,
            "currentSha256": null
        });
        assert_eq!(execute(&path, check, 1_000).unwrap_err().status, 400);

        let mut check = app_request("app_check");
        check["report"] = app_report(None);
        execute(&path, check, 2_000).unwrap();
        let mut install = app_request("app_install");
        install["confirm"] = json!(true);
        assert_eq!(
            execute(&path, install, 2_000 + CHECK_FRESH_MS + 1)
                .unwrap_err()
                .status,
            409
        );
        let _ = fs::remove_file(path);
    }

    #[test]
    fn firmware_check_is_read_only_and_no_cleanroom_package_is_installable() {
        let path = state_path("firmware");
        let _ = fs::remove_file(&path);
        let initial = execute(&path, json!({"operation": "firmware_status"}), 1_000).unwrap();
        assert_eq!(initial["connected"], false);
        assert_eq!(initial["canInstall"], false);

        let checked = execute(
            &path,
            json!({"operation": "firmware_check", "report": {
                "connected": true,
                "currentVersion": "Strix OS 1.0.8.22",
                "batteryLevel": 88,
                "idle": true,
                "validationConfirmed": true,
                "spaceAvailable": true
            }}),
            10_000,
        )
        .unwrap();
        assert_eq!(checked["connected"], true);
        assert_eq!(checked["currentVersion"], "Strix OS 1.0.8.22");
        assert_eq!(checked["batteryLevel"], 88);
        assert_eq!(checked["updateAvailable"], false);
        assert_eq!(checked["canInstall"], false);

        let error = execute(
            &path,
            json!({"operation": "firmware_install", "confirm": true}),
            11_000,
        )
        .unwrap_err();
        assert_eq!(error.status, 409);
        let status = execute(&path, json!({"operation": "firmware_status"}), 12_000).unwrap();
        assert_eq!(status["installState"], "idle");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn firmware_install_requires_confirmation_and_a_recent_check() {
        let path = state_path("install-guards");
        let _ = fs::remove_file(&path);
        let missing_confirmation =
            execute(&path, json!({"operation": "firmware_install"}), 1_000).unwrap_err();
        assert_eq!(missing_confirmation.status, 400);
        let unchecked = execute(
            &path,
            json!({"operation": "firmware_install", "confirm": true}),
            1_000,
        )
        .unwrap_err();
        assert_eq!(unchecked.status, 409);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn failed_firmware_check_is_reported_without_changing_settings() {
        let path = state_path("failed-check");
        let _ = fs::remove_file(&path);
        let failed = execute(
            &path,
            json!({"operation": "firmware_check", "report": {
                "connected": false,
                "error": "BLE unavailable"
            }}),
            5_000,
        )
        .unwrap();
        assert_eq!(failed["connected"], false);
        assert_eq!(failed["detail"], "BLE unavailable");
        assert_eq!(failed["canInstall"], false);
        let _ = fs::remove_file(path);
    }
}
