//! Cloud AI and storage boundaries. Credentials stay on the desktop relay.

pub trait Claude {
    fn ask(&self, question: &str) -> Result<String, String>;
}

pub trait Storage {
    fn save_log(&self, entry: &str) -> Result<(), String>;
}
