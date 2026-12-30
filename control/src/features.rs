//! Reusable clean-room feature core: logs, rewind, search, task summaries, input.

use crate::hardware::InputEvent;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub text: String,
    pub timestamp_secs: u64,
}

#[derive(Default)]
pub struct FeatureCore {
    logs: Vec<LogEntry>,
}

impl FeatureCore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&mut self, text: impl Into<String>, timestamp_secs: u64) {
        self.logs.push(LogEntry {
            text: text.into(),
            timestamp_secs,
        });
    }

    pub fn logs(&self) -> &[LogEntry] {
        &self.logs
    }

    /// Entries inside a rolling rewind window, e.g. 900 seconds for 15 minutes.
    pub fn rewind(&self, now: u64, window_secs: u64) -> Vec<LogEntry> {
        self.logs
            .iter()
            .filter(|entry| now.saturating_sub(entry.timestamp_secs) <= window_secs)
            .cloned()
            .collect()
    }

    /// Case-insensitive transcript/conversation search across all logs.
    pub fn search(&self, query: &str) -> Vec<LogEntry> {
        let query = query.to_lowercase();
        self.logs
            .iter()
            .filter(|entry| entry.text.to_lowercase().contains(&query))
            .cloned()
            .collect()
    }

    /// Deterministic task summary from the most recent log entries.
    pub fn task_summary(&self) -> String {
        if self.logs.is_empty() {
            return "No tasks yet.".to_owned();
        }
        let tasks = self
            .logs
            .iter()
            .rev()
            .take(3)
            .map(|entry| entry.text.clone())
            .collect::<Vec<_>>()
            .join("; ");
        format!("Tasks: {tasks}")
    }

    /// Map crown, touch, BLE-remote, and neural-band events to firmware actions.
    pub fn handle_input(&self, event: InputEvent) -> Option<String> {
        match event {
            InputEvent::CrownPress => Some("select".to_owned()),
            InputEvent::CrownRotate(delta) => Some(format!("scroll:{delta}")),
            InputEvent::NeuralGesture(1) => Some("captions toggled".to_owned()),
            InputEvent::NeuralGesture(2) => Some("translation toggled".to_owned()),
            InputEvent::NeuralGesture(_) => Some("neural gesture".to_owned()),
            InputEvent::AppNavigate(target) => Some(format!("navigate:{target}")),
            InputEvent::TranslationToggle => Some("translation toggled".to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_rewind_search_and_summary() {
        let mut core = FeatureCore::new();
        core.record("Buy milk", 5_000);
        core.record("Call Dana", 9_500);
        core.record("Review product roadmap", 9_900);

        let rewind = core.rewind(10_000, 900);
        assert_eq!(rewind.len(), 2);
        assert!(rewind.iter().all(|entry| !entry.text.contains("milk")));

        let matches = core.search("MILK");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].text, "Buy milk");

        let summary = core.task_summary();
        assert!(summary.starts_with("Tasks:"));
        assert!(summary.contains("Review product roadmap"));
    }

    #[test]
    fn input_mapping_includes_neural_band() {
        let core = FeatureCore::new();
        assert_eq!(
            core.handle_input(InputEvent::NeuralGesture(1)).as_deref(),
            Some("captions toggled")
        );
        assert_eq!(
            core.handle_input(InputEvent::TranslationToggle).as_deref(),
            Some("translation toggled")
        );
        assert_eq!(
            core.handle_input(InputEvent::CrownRotate(-1)).as_deref(),
            Some("scroll:-1")
        );
    }
}
