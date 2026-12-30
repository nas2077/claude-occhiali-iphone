//! R1 ring controller boundary. Ring gestures map into the same firmware
//! input events as the crown and Neural Band; exact R1 wire decoding is
//! pending public Glassly/controller reverse engineering.

use crate::hardware::InputEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingClaim {
    ClaimRequired,
    Claimed,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingGesture {
    Tap,
    SwipeUp,
    SwipeDown,
    SwipeLeft,
    SwipeRight,
    Pinch,
    Rotate,
}

#[derive(Debug)]
pub struct R1Ring {
    pub claim: RingClaim,
    pub controller_id: Option<String>,
}

impl Default for R1Ring {
    fn default() -> Self {
        Self::new()
    }
}

impl R1Ring {
    pub fn new() -> Self {
        Self {
            claim: RingClaim::ClaimRequired,
            controller_id: None,
        }
    }

    pub fn claim(&mut self, controller_id: &str) -> Result<(), String> {
        if controller_id.trim().is_empty() {
            return Err("controller id is required".to_owned());
        }
        self.controller_id = Some(controller_id.to_owned());
        self.claim = RingClaim::Claimed;
        Ok(())
    }

    pub fn gesture(&self, gesture: RingGesture) -> Result<InputEvent, String> {
        if self.claim != RingClaim::Claimed {
            return Err("ring must be claimed before gestures".to_owned());
        }
        Ok(match gesture {
            RingGesture::Tap => InputEvent::CrownPress,
            RingGesture::SwipeUp => InputEvent::CrownRotate(-1),
            RingGesture::SwipeDown => InputEvent::CrownRotate(1),
            RingGesture::SwipeLeft => InputEvent::AppNavigate(0),
            RingGesture::SwipeRight => InputEvent::AppNavigate(1),
            RingGesture::Pinch => InputEvent::TranslationToggle,
            RingGesture::Rotate => InputEvent::NeuralGesture(0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r1_requires_claim_and_maps_gestures() {
        let mut ring = R1Ring::new();
        assert!(ring.gesture(RingGesture::Tap).is_err());
        ring.claim("r1-1").unwrap();
        assert_eq!(ring.gesture(RingGesture::Tap).unwrap(), InputEvent::CrownPress);
        assert_eq!(ring.gesture(RingGesture::SwipeDown).unwrap(), InputEvent::CrownRotate(1));
        assert_eq!(ring.gesture(RingGesture::Pinch).unwrap(), InputEvent::TranslationToggle);
    }

    #[test]
    fn r1_rejects_empty_controller_id() {
        let mut ring = R1Ring::new();
        assert!(ring.claim("").is_err());
        assert_eq!(ring.claim, RingClaim::ClaimRequired);
    }
}
