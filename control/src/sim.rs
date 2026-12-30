//! Host simulator for clean-room feature testing.
//! Uses fake hardware, input, storage, and Claude boundaries; no device flashing.

use crate::cloud::{Claude, Storage};
use crate::hardware::{Audio, ControlInput, Display, InputEvent};

#[derive(Default)]
pub struct FakeDisplay {
    pub scenes: Vec<String>,
}

impl Display for FakeDisplay {
    fn show(&mut self, text: &str) {
        self.scenes.push(text.to_owned());
    }
}

#[derive(Default)]
pub struct FakeAudio {
    pub segments: Vec<String>,
}

impl Audio for FakeAudio {
    fn capture(&mut self) -> Vec<u8> {
        self.segments.pop().unwrap_or_default().into_bytes()
    }
}

#[derive(Default)]
pub struct FakeInput {
    pub events: Vec<InputEvent>,
    }

impl ControlInput for FakeInput {
    fn poll(&mut self) -> Option<InputEvent> {
        if self.events.is_empty() {
            None
        } else {
            Some(self.events.remove(0))
        }
    }
}

#[derive(Default)]
pub struct FakeStorage {
    pub entries: std::cell::RefCell<Vec<String>>,
}

impl Storage for FakeStorage {
    fn save_log(&self, entry: &str) -> Result<(), String> {
        self.entries.borrow_mut().push(entry.to_owned());
        Ok(())
    }
}

pub struct FakeClaude;

impl Claude for FakeClaude {
    fn ask(&self, question: &str) -> Result<String, String> {
        if let Some(text) = question.strip_prefix("translate:") {
            Ok(format!("ES: {text}"))
        } else if question.starts_with("summarize:") {
            Ok("Tasks: buy milk; call Dana; review product roadmap.".to_owned())
        } else {
            Ok("ok".to_owned())
        }
    }
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub text: String,
    pub timestamp_secs: u64,
}

#[derive(Debug)]
pub struct SimResult {
    pub captions: Vec<String>,
    pub translations: Vec<String>,
    pub logs: Vec<LogEntry>,
    pub task_summary: String,
    pub rewind: Vec<LogEntry>,
    pub search_matches: Vec<String>,
    pub neural_actions: Vec<String>,
    pub display_scenes: Vec<String>,
}

/// Return entries inside a rolling rewind window, e.g. 900 seconds for 15 minutes.
pub fn rewind_recent(entries: &[LogEntry], now: u64, window_secs: u64) -> Vec<LogEntry> {
    entries
        .iter()
        .filter(|entry| now.saturating_sub(entry.timestamp_secs) <= window_secs)
        .cloned()
        .collect()
}

pub fn run_simulation() -> SimResult {
    let script = [
        (5_000, "Buy milk"),
        (9_500, "Call Dana"),
        (9_900, "Review product roadmap"),
    ];
    let now = 10_000;

    let mut display = FakeDisplay::default();
    let mut audio = FakeAudio {
        segments: script.iter().rev().map(|(_, text)| (*text).to_owned()).collect(),
    };
    let mut input = FakeInput {
        events: vec![InputEvent::NeuralGesture(1), InputEvent::TranslationToggle],
    };
    let storage = FakeStorage::default();
    let claude = FakeClaude;

    let mut captions = Vec::new();
    let mut translations = Vec::new();
    let mut logs = Vec::new();
    let mut script_index = 0usize;

    loop {
        let bytes = audio.capture();
        if bytes.is_empty() {
            break;
        }
        let text = String::from_utf8(bytes).expect("script audio is UTF-8");
        let (timestamp, expected) = script[script_index];
        assert_eq!(text, expected);
        script_index += 1;

        captions.push(text.clone());
        display.show(&format!("CAPTION: {text}"));

        let translated = claude
            .ask(&format!("translate:{text}"))
            .expect("fake translation succeeds");
        translations.push(translated.clone());
        display.show(&format!("TRANSLATION: {translated}"));

        let entry = LogEntry {
            text: format!("{text} | {translated}"),
            timestamp_secs: timestamp,
        };
        storage
            .save_log(&entry.text)
            .expect("fake storage succeeds");
        logs.push(entry);
    }

    let task_summary = claude
        .ask(&format!("summarize:{}", logs.iter().map(|e| e.text.as_str()).collect::<Vec<_>>().join(";")))
        .expect("fake summary succeeds");
    display.show(&format!("TASKS: {task_summary}"));

    let rewind = rewind_recent(&logs, now, 900);
    let search_matches: Vec<String> = logs
        .iter()
        .filter(|entry| entry.text.contains("milk"))
        .map(|entry| entry.text.clone())
        .collect();

    let mut neural_actions = Vec::new();
    while let Some(event) = input.poll() {
        match event {
            InputEvent::NeuralGesture(1) => {
                neural_actions.push("captions toggled".to_owned());
                display.show("NEURAL: captions toggled");
            }
            InputEvent::TranslationToggle => {
                neural_actions.push("translation toggled".to_owned());
                display.show("NEURAL: translation toggled");
            }
            _ => {}
        }
    }

    SimResult {
        captions,
        translations,
        logs,
        task_summary,
        rewind,
        search_matches,
        neural_actions,
        display_scenes: display.scenes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulation_covers_core_features() {
        let result = run_simulation();
        assert_eq!(result.captions.len(), 3);
        assert_eq!(result.translations.len(), 3);
        assert_eq!(result.logs.len(), 3);
        assert!(result.task_summary.contains("Tasks:"));
        assert!(result.search_matches.iter().any(|m| m.contains("milk")));
        assert_eq!(result.rewind.len(), 2);
        assert!(result.rewind.iter().all(|entry| !entry.text.contains("milk")));
        assert!(result
            .neural_actions
            .contains(&"captions toggled".to_owned()));
        assert!(result
            .neural_actions
            .contains(&"translation toggled".to_owned()));
    }

    #[test]
    fn rewind_window_excludes_old_entries() {
        let entries = vec![
            LogEntry { text: "old".to_owned(), timestamp_secs: 1_000 },
            LogEntry { text: "recent".to_owned(), timestamp_secs: 9_900 },
        ];
        let rewind = rewind_recent(&entries, 10_000, 900);
        assert_eq!(rewind.len(), 1);
        assert_eq!(rewind[0].text, "recent");
    }
}
