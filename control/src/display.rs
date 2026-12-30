//! Head-up display power behavior. The default look-up angle is 20 degrees,
//! matching the requested stock-like behavior; exact sensor thresholds are
//! verified on hardware later.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadPosition {
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayCommand {
    Show,
    Hide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadUpController {
    angle_degrees: u8,
    screen_on: bool,
}

impl Default for HeadUpController {
    fn default() -> Self {
        Self::new(20)
    }
}

impl HeadUpController {
    pub fn new(angle_degrees: u8) -> Self {
        Self {
            angle_degrees: angle_degrees.min(60),
            screen_on: false,
        }
    }

    pub fn angle_degrees(&self) -> u8 {
        self.angle_degrees
    }

    pub fn set_angle(&mut self, angle_degrees: u8) {
        self.angle_degrees = angle_degrees.min(60);
    }

    pub fn head_event(&mut self, position: HeadPosition) -> DisplayCommand {
        match position {
            HeadPosition::Up => {
                self.screen_on = true;
                DisplayCommand::Show
            }
            HeadPosition::Down => {
                self.screen_on = false;
                DisplayCommand::Hide
            }
        }
    }

    pub fn screen_on(&self) -> bool {
        self.screen_on
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_angle_is_twenty_and_head_up_turns_screen_on() {
        let mut controller = HeadUpController::default();
        assert_eq!(controller.angle_degrees(), 20);
        assert!(!controller.screen_on());
        assert_eq!(controller.head_event(HeadPosition::Up), DisplayCommand::Show);
        assert!(controller.screen_on());
        assert_eq!(controller.head_event(HeadPosition::Down), DisplayCommand::Hide);
        assert!(!controller.screen_on());
    }

    #[test]
    fn angle_is_clamped_to_supported_range() {
        let mut controller = HeadUpController::new(80);
        assert_eq!(controller.angle_degrees(), 60);
        controller.set_angle(20);
        assert_eq!(controller.angle_degrees(), 20);
    }
}
