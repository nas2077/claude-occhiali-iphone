//! Tailscale HTTPS client for the desktop relay. The API key stays on the relay.

use serde_json::{json, Value};

pub struct Relay {
    base: String,
}

impl Relay {
    pub fn new(base: impl Into<String>) -> Self {
        Self { base: base.into().trim_end_matches('/').to_owned() }
    }

    pub fn health(&self) -> Result<Value, String> {
        let response = ureq::get(&format!("{}/api/health", self.base))
            .call()
            .map_err(|error| error.to_string())?;
        response.into_json().map_err(|error| error.to_string())
    }

    pub fn ask(&self, question: &str) -> Result<String, String> {
        let response = ureq::post(&format!("{}/api/ask", self.base))
            .set("content-type", "application/json")
            .send_json(json!({ "question": question }))
            .map_err(|error| error.to_string())?;
        let value: Value = response.into_json().map_err(|error| error.to_string())?;
        value
            .get("answer")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| "relay response did not contain an answer".to_owned())
    }
}
