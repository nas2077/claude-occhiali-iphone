//! Clean-room OTA pull-server state machine for the glasses-driven 1.0.8.22 flow.
//! The package is an audited member database; no phone-side install command exists.

use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct OtaPackage {
    pub files: BTreeMap<String, Vec<u8>>,
    pub manifest_bytes: Vec<u8>,
    pub zip_size: usize,
    pub target_version: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OtaResponse {
    pub json: Option<Value>,
    pub data: Vec<u8>,
}

pub struct OtaPullServer {
    pub package: OtaPackage,
    pub prechecks: Vec<u8>,
    pub start_sent: bool,
    pub install_phase: bool,
    pub failed: bool,
    pub progress: Vec<String>,
}

impl OtaPullServer {
    pub fn new(package: OtaPackage) -> Self {
        Self {
            package,
            prechecks: Vec::new(),
            start_sent: false,
            install_phase: false,
            failed: false,
            progress: Vec::new(),
        }
    }

    pub fn precheck(&mut self, message_type: u8, request: Option<&Value>) -> Result<(), String> {
        if ![1, 2, 3, 11].contains(&message_type) {
            return Err(format!("not a read-only precheck type: {message_type}"));
        }
        if message_type == 3 {
            let size = request
                .and_then(|value| value.get("OtaSize"))
                .and_then(Value::as_u64);
            if size != Some(self.package.zip_size as u64) {
                return Err("OtaSize does not match selected ZIP".to_owned());
            }
        }
        self.prechecks.push(message_type);
        Ok(())
    }

    pub fn start(&mut self, mode: u8) -> Result<(), String> {
        if mode != 2 {
            return Err(format!("unsupported start mode: {mode}"));
        }
        if self.start_sent {
            return Err("start must be sent exactly once".to_owned());
        }
        self.start_sent = true;
        Ok(())
    }

    pub fn handle_glasses_request(
        &mut self,
        message_type: u8,
        request: Option<&Value>,
    ) -> Result<OtaResponse, String> {
        if !self.start_sent {
            return Err("glasses requested data before Mode:2 start".to_owned());
        }
        if self.install_phase || self.failed {
            return Err("transfer is no longer active".to_owned());
        }
        match message_type {
            5 => Ok(OtaResponse {
                json: Some(json!({"OtaVersion": self.package.target_version})),
                data: Vec::new(),
            }),
            6 => Ok(OtaResponse {
                json: None,
                data: self.package.manifest_bytes.clone(),
            }),
            7 => {
                let request = request.ok_or("missing slice request")?;
                let name = request
                    .get("Name")
                    .and_then(Value::as_str)
                    .ok_or("missing Name")?;
                let start = request
                    .get("Start")
                    .and_then(Value::as_u64)
                    .ok_or("missing Start")?;
                let size = request
                    .get("Size")
                    .and_then(Value::as_u64)
                    .ok_or("missing Size")?;
                let data = self
                    .package
                    .files
                    .get(name)
                    .ok_or_else(|| format!("unknown member: {name}"))?;
                let start = usize::try_from(start).map_err(|_| "Start out of range")?;
                let size = usize::try_from(size).map_err(|_| "Size out of range")?;
                let end = start
                    .checked_add(size)
                    .ok_or("slice range overflow")?;
                if end > data.len() {
                    return Err(format!("invalid range for {name}"));
                }
                Ok(OtaResponse {
                    json: Some(json!({"Name": name, "Start": start, "Size": size})),
                    data: data[start..end].to_vec(),
                })
            }
            _ => Err(format!("unexpected glasses request type: {message_type}")),
        }
    }

    pub fn handle_device_notification(
        &mut self,
        message_type: u8,
        payload: Option<String>,
    ) -> Result<(), String> {
        match message_type {
            8 => {
                self.progress.push(payload.unwrap_or_default());
                Ok(())
            }
            9 => {
                self.install_phase = true;
                Ok(())
            }
            10 => {
                self.failed = true;
                Ok(())
            }
            _ => Err(format!("unexpected device notification type: {message_type}")),
        }
    }

    // Deliberately no install()/flash() method: the glasses initiate installation.
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package() -> OtaPackage {
        let mut files = BTreeMap::new();
        files.insert("nuttx_ap.bin".to_owned(), vec![0, 1, 2, 3, 4, 5]);
        OtaPackage {
            files,
            manifest_bytes: br#"[{"Name":"nuttx_ap.bin","Size":6}]"#.to_vec(),
            zip_size: 123,
            target_version: "Strix OS 1.0.8.22".to_owned(),
        }
    }

    fn started_server() -> OtaPullServer {
        let mut server = OtaPullServer::new(package());
        server.precheck(1, None).unwrap();
        server.precheck(2, None).unwrap();
        server
            .precheck(3, Some(&json!({"OtaSize": 123})))
            .unwrap();
        server.precheck(11, None).unwrap();
        server.start(2).unwrap();
        server
    }

    #[test]
    fn prechecks_and_single_start() {
        let mut server = OtaPullServer::new(package());
        server.precheck(1, None).unwrap();
        server.precheck(2, None).unwrap();
        assert!(server.precheck(3, Some(&json!({"OtaSize": 1}))).is_err());
        server
            .precheck(3, Some(&json!({"OtaSize": 123})))
            .unwrap();
        server.precheck(11, None).unwrap();
        assert_eq!(server.prechecks, vec![1, 2, 3, 11]);
        server.start(2).unwrap();
        assert!(server.start(2).is_err());
    }

    #[test]
    fn version_and_manifest_pull() {
        let mut server = started_server();
        let version = server.handle_glasses_request(5, None).unwrap();
        assert_eq!(
            version.json,
            Some(json!({"OtaVersion": "Strix OS 1.0.8.22"}))
        );
        let manifest = server.handle_glasses_request(6, None).unwrap();
        assert_eq!(manifest.data, server.package.manifest_bytes);
    }

    #[test]
    fn slice_pull_is_member_relative_and_idempotent() {
        let mut server = started_server();
        let request = json!({"Name": "nuttx_ap.bin", "Start": 1, "Size": 3});
        let first = server
            .handle_glasses_request(7, Some(&request))
            .unwrap();
        let second = server
            .handle_glasses_request(7, Some(&request))
            .unwrap();
        assert_eq!(first, second);
        assert_eq!(first.data, vec![1, 2, 3]);
        assert_eq!(first.json, Some(request));
    }

    #[test]
    fn slice_range_validation() {
        let mut server = started_server();
        let invalid = [
            json!({"Name": "missing.bin", "Start": 0, "Size": 1}),
            json!({"Name": "nuttx_ap.bin", "Start": 5, "Size": 2}),
            json!({"Name": "nuttx_ap.bin", "Start": 0, "Size": 7}),
        ];
        for request in invalid {
            assert!(server.handle_glasses_request(7, Some(&request)).is_err());
        }
    }

    #[test]
    fn device_notifications_stop_transfer() {
        let mut server = started_server();
        server
            .handle_device_notification(8, Some("50%".to_owned()))
            .unwrap();
        assert_eq!(server.progress.len(), 1);
        server.handle_device_notification(9, None).unwrap();
        assert!(server.install_phase);
        let request = json!({"Name": "nuttx_ap.bin", "Start": 0, "Size": 1});
        assert!(server.handle_glasses_request(7, Some(&request)).is_err());
    }

    #[test]
    fn failure_aborts_transfer() {
        let mut server = started_server();
        server
            .handle_device_notification(10, Some("error".to_owned()))
            .unwrap();
        assert!(server.failed);
        assert!(server.handle_glasses_request(5, None).is_err());
    }
}
