//! Cosa fare quando l'immagine si guasta: il chip grafico che si ferma, o i pannelli che non prendono più i fotogrammi.
//! Qui ci sono solo conti e tempi, provati sul PC; chi spegne e riaccende davvero è il firmware.
//!
//! Prima il sistema, dopo tre errori di fila, lasciava perdere il chip fino al riavvio: l'ultima immagine restava lì per
//! sempre. Adesso si scende un gradino per volta e si risale da soli:
//!
//! 1. al primo errore si riprova subito, con un disegno più semplice (niente lettere grandi fatte di contorni);
//! 2. al secondo ancora più semplice (niente contorni);
//! 3. poi si aspetta, si riaccende tutto da capo e si riprova, ogni volta un po' più tardi;
//! 4. se non torna, [`Ripresa::disperata`] dice che serve un riavvio degli occhiali.
//!
//! Tornata l'immagine, il disegno semplice dura ancora un poco: quello intero rifarebbe subito lo stesso guasto. Se poi lo
//! rifà, la volta dopo dura di più.

/// Quanto si aspetta prima di riaccendere tutto, dalla prima volta in poi. L'ultima vale per sempre.
const PAUSE_MS: [u32; 6] = [300, 1_500, 4_000, 8_000, 30_000, 60_000];
/// Dopo tante riaccensioni andate male un riavvio è meglio che aspettare: sono circa sette secondi.
const PRIMA_DEL_RIAVVIO: u8 = 3;
/// Quanto dura il disegno semplice dopo un guasto passato.
const SEMPLICE_MS: [u32; 4] = [4_000, 20_000, 120_000, 600_000];
/// Senza guasti per tanto, si ricomincia a contare da capo.
const TRANQUILLA_MS: u64 = 900_000;
/// Riavvii di fila per l'immagine, se nel frattempo non è mai stata bene per [`GUARITA_MS`].
pub const RIAVVII: u8 = 2;
pub const GUARITA_MS: u64 = 300_000;

/// Come sta l'immagine.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ripresa {
    /// Errori dall'ultimo fotogramma buono.
    di_fila: u8,
    /// Riaccensioni dall'ultimo fotogramma buono.
    riaccese: u8,
    /// Quando si riprova; 0: non si sta aspettando.
    riprova_ms: u64,
    livello: u8,
    semplice_fino_ms: u64,
    /// Quanti guasti sono passati di recente: allunga il disegno semplice.
    guasti: u8,
    ultimo_ms: u64,
}

impl Ripresa {
    pub const fn new() -> Self {
        Self { di_fila: 0, riaccese: 0, riprova_ms: 0, livello: 0, semplice_fino_ms: 0, guasti: 0, ultimo_ms: 0 }
    }

    /// Un fotogramma non è riuscito. Dà quanto si aspetta prima del prossimo, se si aspetta: allora va riacceso tutto.
    pub fn errore(&mut self, now_ms: u64) -> Option<u32> {
        if self.ultimo_ms != 0 && now_ms - self.ultimo_ms >= TRANQUILLA_MS {
            self.guasti = 0;
        }
        self.ultimo_ms = now_ms.max(1);
        self.di_fila = self.di_fila.saturating_add(1);
        self.livello = self.livello.max(self.di_fila.min(2));
        self.semplice_fino_ms = u64::MAX;
        if self.di_fila < 3 {
            return None;
        }
        let pausa = PAUSE_MS[(self.riaccese as usize).min(PAUSE_MS.len() - 1)];
        self.riprova_ms = now_ms + pausa as u64;
        self.riaccese = self.riaccese.saturating_add(1);
        Some(pausa)
    }

    /// Un fotogramma è arrivato intero. `true` se prima c'era un guasto.
    pub fn buono(&mut self, now_ms: u64) -> bool {
        if self.di_fila == 0 {
            if self.livello != 0 && now_ms >= self.semplice_fino_ms {
                self.livello = 0;
            }
            return false;
        }
        self.semplice_fino_ms = now_ms + SEMPLICE_MS[(self.guasti as usize).min(SEMPLICE_MS.len() - 1)] as u64;
        self.guasti = self.guasti.saturating_add(1);
        (self.di_fila, self.riaccese, self.riprova_ms) = (0, 0, 0);
        true
    }

    /// Quanto semplice va disegnato il prossimo fotogramma: 0 intero, 1 senza lettere di contorni, 2 senza contorni.
    pub const fn semplice(&self) -> u8 {
        self.livello
    }

    /// Fra quanto si torna al disegno intero, per ridisegnare una pagina ferma: `None` se è già quello.
    pub fn intero_fra_ms(&self, now_ms: u64) -> Option<u64> {
        (self.livello != 0 && self.di_fila == 0).then(|| self.semplice_fino_ms.saturating_sub(now_ms))
    }

    /// Si aspetta prima di riaccendere: fino ad allora non si disegna.
    pub const fn aspetta(&self) -> bool {
        self.riprova_ms != 0
    }

    pub fn aspetta_ms(&self, now_ms: u64) -> u64 {
        self.riprova_ms.saturating_sub(now_ms)
    }

    /// È ora di riaccendere tutto e riprovare. Vero una volta per ogni attesa.
    pub fn riaccendi(&mut self, now_ms: u64) -> bool {
        let ora = self.riprova_ms != 0 && now_ms >= self.riprova_ms;
        if ora {
            self.riprova_ms = 0;
        }
        ora
    }

    /// Quante volte si è riacceso tutto, senza ancora un'immagine.
    pub const fn volta(&self) -> u8 {
        self.riaccese
    }

    /// Riaccendere non basta: serve un riavvio degli occhiali, se si può.
    pub const fn disperata(&self) -> bool {
        self.riaccese > PRIMA_DEL_RIAVVIO
    }
}

/// Se gli occhiali si possono riavviare per l'immagine. `nostro`: il riavvio riparte con questo sistema, e non con quello
/// di fabbrica (una versione nuova ancora in prova). Mai più di [`RIAVVII`] di fila.
pub const fn si_riavvia(nostro: bool, fatti: u8) -> bool {
    nostro && fatti < RIAVVII
}

/// Per quanto chi disegna può non farsi vivo con la lente accesa. Una pagina ferma dorme cinque secondi al massimo.
pub const FERMO_MS: u32 = 12_000;
/// E per quanti giri di fila del guardiano, due al secondo, prima di crederci.
pub const GIRI_FERMI: u8 = 6;

/// Chi disegna è fermo: `visto_ms` è l'ultima volta che è passato (0: non ha ancora cominciato). A lente spenta aspetta
/// quanto vuole, a meno che la fila di quello che dovrebbe leggere sia piena.
pub const fn chi_disegna_e_fermo(now_ms: u32, visto_ms: u32, accesa: bool, fila_piena: bool) -> bool {
    let da = now_ms.wrapping_sub(visto_ms);
    visto_ms != 0 && (accesa || fila_piena) && da >= FERMO_MS && da < u32::MAX / 2
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Il chip si ferma ogni volta che il disegno è più ricco di `regge`. Dà quando torna l'immagine.
    fn torna(r: &mut Ripresa, mut now: u64, regge: Option<u8>) -> Option<u64> {
        for _ in 0..40 {
            if r.aspetta() {
                now += r.aspetta_ms(now);
                assert!(r.riaccendi(now) && !r.riaccendi(now));
            }
            // 200 ms che non risponde, e un po' per rimetterlo a posto.
            if regge.is_some_and(|regge| r.semplice() >= regge) {
                assert!(r.buono(now + 16));
                return Some(now + 16);
            }
            now += 250;
            r.errore(now);
            if r.disperata() {
                return None;
            }
        }
        panic!("non finisce mai");
    }

    #[test]
    fn un_disegno_che_il_chip_non_regge_ferma_l_immagine_meno_di_un_secondo() {
        for regge in [0, 1, 2] {
            let mut r = Ripresa::new();
            r.errore(1_000);
            assert!(torna(&mut r, 1_000, Some(regge)).unwrap() < 2_000, "{regge}");
            assert!(!r.disperata() && !r.aspetta());
        }
    }

    #[test]
    fn un_chip_che_non_torna_porta_al_riavvio_in_pochi_secondi_e_non_prima_di_averlo_riacceso() {
        let mut r = Ripresa::new();
        assert_eq!((r.errore(1_000), r.errore(1_250)), (None, None));
        assert_eq!(r.errore(1_500), Some(300));
        assert!(!r.disperata());
        assert_eq!(torna(&mut r, 1_500, None), None);
        assert!(r.riaccese == PRIMA_DEL_RIAVVIO + 1);
        // Se riavviare non si può si continua a provare, sempre più di rado.
        let mut ultima = 0;
        for _ in 0..20 {
            ultima = r.errore(20_000).unwrap();
        }
        assert_eq!(ultima, 60_000);
    }

    #[test]
    fn il_disegno_semplice_dura_un_poco_e_ogni_volta_di_piu() {
        let mut r = Ripresa::new();
        let mut now = 1_000;
        for dura in [4_000, 20_000, 120_000, 600_000, 600_000] {
            r.errore(now);
            assert_eq!(r.semplice(), 1);
            assert!(r.buono(now + 100));
            assert_eq!(r.intero_fra_ms(now + 100), Some(dura));
            assert!(!r.buono(now + 99 + dura) && r.semplice() == 1);
            assert!(!r.buono(now + 100 + dura) && r.semplice() == 0 && r.intero_fra_ms(now).is_none());
            now += dura + 1_000;
        }
        // Un quarto d'ora senza guasti, e si riparte da poco.
        r.errore(now + 1_000_000);
        r.buono(now + 1_000_000);
        assert_eq!(r.intero_fra_ms(now + 1_000_000), Some(4_000));
    }

    #[test]
    fn non_si_riavvia_verso_il_sistema_di_fabbrica_ne_in_tondo() {
        assert!(!si_riavvia(false, 0));
        assert!(si_riavvia(true, 0) && si_riavvia(true, RIAVVII - 1));
        assert!(!si_riavvia(true, RIAVVII));
    }

    #[test]
    fn il_guardiano_vede_chi_e_fermo_e_non_chi_dorme() {
        assert!(!chi_disegna_e_fermo(90_000, 0, true, true), "non ha ancora cominciato");
        assert!(!chi_disegna_e_fermo(90_000, 84_000, true, false), "una pagina ferma");
        assert!(!chi_disegna_e_fermo(900_000, 84_000, false, false), "lente spenta");
        assert!(chi_disegna_e_fermo(96_000, 84_000, true, false));
        assert!(chi_disegna_e_fermo(96_000, 84_000, false, true), "nessuno legge quello che arriva");
        assert!(!chi_disegna_e_fermo(84_000, 84_001, true, true), "è passato proprio adesso");
    }
}
