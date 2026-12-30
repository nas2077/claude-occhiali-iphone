//! Canonical touch-event provenance and semantic remapping.
//! Device-specific adapters normalize R1 and Neural Band gestures before
//! this router; global and per-controller rules stay on the user's host.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControllerSource {
    Crown,
    NeuralBand,
    R1Ring,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TouchEvent {
    pub source: ControllerSource,
    pub controller_id: Option<String>,
    pub gesture: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticAction {
    CrownPress,
    CrownRotate(i32),
    AppNavigate(u8),
    TranslationToggle,
    NeuralGesture(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemapRule {
    pub source: Option<ControllerSource>,
    pub controller_id: Option<String>,
    pub gesture: String,
    pub action: SemanticAction,
}

#[derive(Debug, Default)]
pub struct InputRouter {
    rules: Vec<RemapRule>,
}

impl InputRouter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Later rules take precedence, so add per-controller rules after global ones.
    pub fn add_rule(&mut self, rule: RemapRule) {
        self.rules.push(rule);
    }

    pub fn route(&self, event: &TouchEvent) -> Option<SemanticAction> {
        self.rules
            .iter()
            .rev()
            .find(|rule| {
                rule.gesture == event.gesture
                    && rule
                        .controller_id
                        .as_ref()
                        .map_or(true, |id| event.controller_id.as_ref() == Some(id))
                    && rule
                        .source
                        .map_or(true, |source| source == event.source)
            })
            .map(|rule| rule.action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(source: ControllerSource, controller: &str, gesture: &str) -> TouchEvent {
        TouchEvent {
            source,
            controller_id: Some(controller.to_owned()),
            gesture: gesture.to_owned(),
        }
    }

    #[test]
    fn global_and_per_controller_rules_share_one_router() {
        let mut router = InputRouter::new();
        router.add_rule(RemapRule {
            source: None,
            controller_id: None,
            gesture: "single_tap".to_owned(),
            action: SemanticAction::CrownPress,
        });
        router.add_rule(RemapRule {
            source: Some(ControllerSource::R1Ring),
            controller_id: Some("r1-1".to_owned()),
            gesture: "swipe_down".to_owned(),
            action: SemanticAction::CrownRotate(1),
        });
        assert_eq!(
            router.route(&event(ControllerSource::NeuralBand, "band-1", "single_tap")),
            Some(SemanticAction::CrownPress)
        );
        assert_eq!(
            router.route(&event(ControllerSource::R1Ring, "r1-1", "swipe_down")),
            Some(SemanticAction::CrownRotate(1))
        );
        assert_eq!(
            router.route(&event(ControllerSource::R1Ring, "r1-2", "swipe_down")),
            None
        );
    }

    #[test]
    fn source_rules_do_not_leak_to_other_controllers() {
        let mut router = InputRouter::new();
        router.add_rule(RemapRule {
            source: Some(ControllerSource::NeuralBand),
            controller_id: None,
            gesture: "dial_up".to_owned(),
            action: SemanticAction::CrownRotate(-1),
        });
        assert_eq!(
            router.route(&event(ControllerSource::NeuralBand, "band-1", "dial_up")),
            Some(SemanticAction::CrownRotate(-1))
        );
        assert_eq!(
            router.route(&event(ControllerSource::R1Ring, "r1-1", "dial_up")),
            None
        );
        assert_eq!(
            router.route(&event(ControllerSource::Crown, "crown", "unknown")),
            None
        );
    }
}
