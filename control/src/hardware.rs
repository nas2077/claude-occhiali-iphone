//! Hardware boundaries for the clean-room firmware.

pub trait Display {
    fn show(&mut self, text: &str);
}

pub trait Audio {
    fn capture(&mut self) -> Vec<u8>;
}

pub trait RnLink {
    fn send(&mut self, frame: &[u8]) -> Result<(), ()>;
}

/// Input events from crown, touch, BLE remote, or neural-band bridge.
/// Exact neural-gesture mapping is pending Glassly reverse engineering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    CrownPress,
    CrownRotate(i32),
    NeuralGesture(u8),
    AppNavigate(u8),
    TranslationToggle,
}

pub trait ControlInput {
    fn poll(&mut self) -> Option<InputEvent>;
}
