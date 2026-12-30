//! Offline speech-model management. Model bytes stay on the user's device;
//! transport and model storage are injected by the host later.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechKind {
    Stt,
    Tts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechModel {
    pub id: u64,
    pub kind: SpeechKind,
    pub language: String,
    pub version: String,
}

#[derive(Debug, Default)]
pub struct SpeechModels {
    models: Vec<SpeechModel>,
    active: Option<u64>,
    next_id: u64,
}

impl SpeechModels {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn download(
        &mut self,
        kind: SpeechKind,
        language: &str,
        version: &str,
    ) -> Result<u64, String> {
        if language.trim().is_empty() || version.trim().is_empty() {
            return Err("language and version are required".to_owned());
        }
        let id = self.next_id;
        self.next_id += 1;
        self.models.push(SpeechModel {
            id,
            kind,
            language: language.to_owned(),
            version: version.to_owned(),
        });
        Ok(id)
    }

    pub fn activate(&mut self, id: u64) -> Result<(), String> {
        if !self.models.iter().any(|model| model.id == id) {
            return Err(format!("unknown model: {id}"));
        }
        self.active = Some(id);
        Ok(())
    }

    pub fn delete(&mut self, id: u64) -> Result<(), String> {
        if !self.models.iter().any(|model| model.id == id) {
            return Err(format!("unknown model: {id}"));
        }
        if self.active == Some(id) {
            self.active = None;
        }
        self.models.retain(|model| model.id != id);
        Ok(())
    }

    pub fn status(&self) -> &[SpeechModel] {
        &self.models
    }

    pub fn active(&self) -> Option<u64> {
        self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_activate_and_delete() {
        let mut models = SpeechModels::new();
        let stt = models.download(SpeechKind::Stt, "de", "1").unwrap();
        let tts = models.download(SpeechKind::Tts, "hi", "1").unwrap();
        assert_eq!(models.status().len(), 2);
        models.activate(stt).unwrap();
        assert_eq!(models.active(), Some(stt));
        models.delete(stt).unwrap();
        assert_eq!(models.active(), None);
        assert_eq!(models.status().len(), 1);
        assert!(models.activate(tts).is_ok());
    }

    #[test]
    fn rejects_missing_metadata_and_unknown_ids() {
        let mut models = SpeechModels::new();
        assert!(models.download(SpeechKind::Stt, "", "1").is_err());
        assert!(models.activate(99).is_err());
        assert!(models.delete(99).is_err());
    }
}
