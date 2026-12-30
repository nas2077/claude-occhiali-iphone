//! Protocol-agnostic Neural Band claim and firmware-OTA state machine.
//! The exact band OTA wire format is pending Glassly expert review; no
//! Meta session or band bytes leave the user's Tailscale-only host here.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandClaim {
    ClaimRequired,
    Claimed,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandOtaPhase {
    Idle,
    UpdateAvailable,
    Installing,
    Complete,
    Failed,
}

#[derive(Debug)]
pub struct NeuralBand {
    pub claim: BandClaim,
    pub ota_phase: BandOtaPhase,
    pub controller_id: Option<String>,
}

impl Default for NeuralBand {
    fn default() -> Self {
        Self::new()
    }
}

impl NeuralBand {
    pub fn new() -> Self {
        Self {
            claim: BandClaim::ClaimRequired,
            ota_phase: BandOtaPhase::Idle,
            controller_id: None,
        }
    }

    pub fn claim(&mut self, controller_id: &str) -> Result<(), String> {
        if controller_id.trim().is_empty() {
            return Err("controller id is required".to_owned());
        }
        self.controller_id = Some(controller_id.to_owned());
        self.claim = BandClaim::Claimed;
        Ok(())
    }

    pub fn check_for_updates(&mut self) -> Result<bool, String> {
        if self.claim != BandClaim::Claimed {
            return Err("band must be claimed before OTA".to_owned());
        }
        self.ota_phase = BandOtaPhase::UpdateAvailable;
        Ok(true)
    }

    pub fn start_install(&mut self) -> Result<(), String> {
        if self.claim != BandClaim::Claimed {
            return Err("band must be claimed before install".to_owned());
        }
        if self.ota_phase != BandOtaPhase::UpdateAvailable {
            return Err("no update is ready to install".to_owned());
        }
        self.ota_phase = BandOtaPhase::Installing;
        Ok(())
    }

    pub fn finish_install(&mut self) -> Result<(), String> {
        if self.ota_phase != BandOtaPhase::Installing {
            return Err("install is not active".to_owned());
        }
        self.ota_phase = BandOtaPhase::Complete;
        Ok(())
    }

    pub fn fail(&mut self) {
        self.ota_phase = BandOtaPhase::Failed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ota_requires_claim_and_single_install() {
        let mut band = NeuralBand::new();
        assert!(band.check_for_updates().is_err());
        band.claim("band-1").unwrap();
        assert!(band.check_for_updates().unwrap());
        band.start_install().unwrap();
        assert!(band.start_install().is_err());
        band.finish_install().unwrap();
        assert_eq!(band.ota_phase, BandOtaPhase::Complete);
    }

    #[test]
    fn failure_is_terminal_for_install() {
        let mut band = NeuralBand::new();
        band.claim("band-1").unwrap();
        band.check_for_updates().unwrap();
        band.start_install().unwrap();
        band.fail();
        assert!(band.finish_install().is_err());
        assert_eq!(band.ota_phase, BandOtaPhase::Failed);
    }
}
