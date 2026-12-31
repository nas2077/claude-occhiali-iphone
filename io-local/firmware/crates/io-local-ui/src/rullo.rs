//! Dove sta il rullo di un elenco: la molla che lo porta sulla voce scelta. La stessa per il menu, le impostazioni, le app
//! e il pannello rapido.
//!
//! Il tempo che passa prima del gesto non conta: gli occhiali fermi dormono anche mezzo secondo, e se quel mezzo secondo
//! finisse nella molla il rullo sarebbe già arrivato al primo fotogramma (è successo: i primi scatti saltavano).

use io_local_anim::{SpringPreset, after, passo};

use crate::motion::MotionPolicy;

/// Più vicino di così, e più lento di così al secondo, è arrivato: un sesto di punto.
const ARRIVATO: f32 = 0.002;
const FERMO: f32 = 0.03;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rullo {
    dove: f32,
    veloce: f32,
    verso: f32,
    /// Ha già fatto almeno un fotogramma di questo viaggio.
    corre: bool,
}

impl Rullo {
    pub const fn at(voce: f32) -> Self {
        Self { dove: voce, veloce: 0.0, verso: voce, corre: false }
    }

    /// Sta su `voce` subito.
    pub fn metti(&mut self, voce: f32) {
        *self = Self::at(voce);
    }

    /// Va verso `voce`, da dove si trova e con la spinta che ha.
    pub fn vai(&mut self, voce: f32) {
        self.verso = voce;
    }

    /// Oltre la fine non c'è altro: cede di `quanto` voci e torna, così si vede che lo scatto è arrivato.
    pub fn tira(&mut self, avanti: bool, quanto: f32) {
        let spinta = quanto * core::f32::consts::E * libm::sqrtf(SpringPreset::Sheet.params().0);
        self.veloce = if avanti { spinta } else { -spinta };
    }

    /// Passano `dt_s` secondi. Con le animazioni tolte arriva subito.
    pub fn passa(&mut self, dt_s: f32, policy: MotionPolicy) {
        if policy == MotionPolicy::Reduced {
            return self.metti(self.verso);
        }
        if !self.muove() {
            self.corre = false;
            return;
        }
        let dt = passo(dt_s, !self.corre);
        self.corre = true;
        let (k, c) = SpringPreset::Sheet.params();
        let (manca, veloce) = after(self.dove - self.verso, self.veloce, k, c, dt);
        (self.dove, self.veloce) = (self.verso + manca, veloce);
        if libm::fabsf(manca) <= ARRIVATO && libm::fabsf(veloce) <= FERMO {
            self.metti(self.verso);
        }
    }

    pub const fn dove(&self) -> f32 {
        self.dove
    }

    pub const fn verso(&self) -> f32 {
        self.verso
    }

    pub fn muove(&self) -> bool {
        self.dove != self.verso || self.veloce != 0.0
    }
}

/// Quanto la voce `quale` è lontana da `dove` in un elenco di `quante` che gira in tondo: per la via più corta.
pub fn in_tondo(quale: f32, dove: f32, quante: usize) -> f32 {
    let n = quante.max(1) as f32;
    let d = quale - dove;
    d - n * libm::floorf(d / n + 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn viaggio(passi: &[f32]) -> Vec<f32> {
        let mut rullo = Rullo::at(0.0);
        rullo.vai(1.0);
        passi.iter().map(|dt| { rullo.passa(*dt, MotionPolicy::Full); rullo.dove() }).collect()
    }

    /// Il difetto visto sugli occhiali: fermi da un po', il primo scatto arrivava senza muoversi.
    #[test]
    fn il_primo_scatto_si_vede_anche_dopo_una_lunga_attesa() {
        for attesa in [0.016, 0.04, 0.12, 0.3, 5.0] {
            let visto = viaggio(&[attesa, 0.016, 0.016]);
            assert!(visto[0] > 0.0 && visto[0] < 0.1 && visto[2] < 0.4, "{attesa}: {visto:?}");
        }
    }

    #[test]
    fn coi_fotogrammi_lenti_non_salta_e_arriva_lo_stesso() {
        for dt in [0.016f32, 0.04, 0.12, 0.3] {
            let visto = viaggio(&std::vec![dt; 60]);
            let mut prima = 0.0;
            for x in &visto {
                assert!(*x >= prima - 1e-4 && *x - prima < 0.4, "{dt}: {visto:?}");
                prima = *x;
            }
            assert_eq!(visto[59], 1.0, "{dt}");
        }
    }

    #[test]
    fn una_raffica_non_lo_ferma_mai() {
        let mut rullo = Rullo::at(0.0);
        let mut prima = 0.0;
        for n in 0..120 {
            if n % 5 == 0 && n < 50 {
                rullo.vai(rullo.verso() + 1.0);
            }
            rullo.passa(if n % 7 == 0 { 0.12 } else { 0.016 }, MotionPolicy::Full);
            let x = rullo.dove();
            assert!(n == 0 || x > prima || x == 10.0, "{n}: {x}");
            assert!(x - prima < 1.2, "{n}: {prima} {x}");
            prima = x;
        }
        assert!(rullo.dove() == 10.0 && !rullo.muove());
    }

    #[test]
    fn alla_fine_cede_un_poco_e_torna_da_solo() {
        for avanti in [true, false] {
            let mut rullo = Rullo::at(3.0);
            rullo.tira(avanti, 0.12);
            let mut lontano = 0.0f32;
            for _ in 0..60 {
                rullo.passa(0.016, MotionPolicy::Full);
                lontano = lontano.max(if avanti { rullo.dove() - 3.0 } else { 3.0 - rullo.dove() });
            }
            assert!((0.08..=0.13).contains(&lontano), "{lontano}");
            assert!(rullo.dove() == 3.0 && !rullo.muove());
        }
        let mut fermo = Rullo::at(3.0);
        fermo.tira(true, 0.12);
        fermo.passa(0.016, MotionPolicy::Reduced);
        assert!(fermo.dove() == 3.0 && !fermo.muove());
    }

    #[test]
    fn in_tondo_si_va_per_la_via_corta() {
        assert_eq!(in_tondo(7.0, 0.0, 8), -1.0);
        assert_eq!(in_tondo(0.0, 7.0, 8), 1.0);
        assert_eq!(in_tondo(3.0, 1.0, 8), 2.0);
        assert_eq!(in_tondo(0.0, 8.25, 8), -0.25);
    }

    #[test]
    fn con_le_animazioni_tolte_e_subito_li() {
        let mut rullo = Rullo::at(0.0);
        rullo.vai(3.0);
        rullo.passa(0.016, MotionPolicy::Reduced);
        assert!(rullo.dove() == 3.0 && !rullo.muove());
    }
}
