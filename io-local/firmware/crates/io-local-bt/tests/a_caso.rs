//! I servizi dell'iPhone (avvisi, musica) e l'accoppiamento, con risposte mozze, fuori posto e senza senso.

use io_local_bt::{ams::Ams, ancs::Ancs, smp::Smp};

// Una prova non ha interruzioni da fermare.
#[unsafe(no_mangle)]
extern "C" fn _critical_section_1_0_acquire() {}

#[unsafe(no_mangle)]
extern "C" fn _critical_section_1_0_release() {}

struct Caso(u64);

impl Caso {
    fn n(&mut self, sotto: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % sotto
    }

    /// Spesso piccolo, a volte al limite: sono i numeri che fanno sbagliare i conti.
    fn byte(&mut self) -> u8 {
        match self.n(6) {
            0 => self.n(256) as u8,
            1 => [0, 0x7F, 0x80, 0xFF][self.n(4)],
            _ => self.n(12) as u8,
        }
    }

    /// Una risposta ATT: il codice di una vera, il resto a caso, a volte con maniglie e lunghezze giuste.
    fn att(&mut self) -> Vec<u8> {
        let codice = [0x01, 0x05, 0x07, 0x09, 0x0B, 0x11, 0x13, 0x1B, 0x1D, 0x03][self.n(10)];
        let tetto = [3, 12, 30, 250][self.n(4)];
        let lungo = self.n(tetto);
        let mut pdu = vec![codice];
        pdu.extend((0..lungo).map(|_| self.byte()));
        pdu
    }
}

#[test]
fn risposte_senza_senso_dell_iphone_non_fermano_gli_occhiali() {
    let mut caso = Caso(0xFEED_5678_9ABC_DEF1);
    let (mut musica, mut avvisi) = (Box::new(Ams::new()), Box::new(Ancs::new()));
    for giro in 0..2_000_000u32 {
        let mut fuori = [0u8; 250];
        let spazio = [250, 23, 20, 7][caso.n(4)];
        match caso.n(12) {
            0 => {
                musica.want(true);
                musica.start();
                avvisi.start();
            }
            1 if caso.n(40) == 0 => {
                musica.reset();
                avvisi.reset();
            }
            2..=4 => {
                assert!(musica.next_request(&mut fuori[..spazio]) <= spazio);
                assert!(avvisi.next_request(&mut fuori[..spazio]) <= spazio);
            }
            _ => {
                let pdu = caso.att();
                musica.on_pdu(&pdu, giro.wrapping_mul(977));
                assert!(avvisi.on_pdu(&pdu, &mut fuori[..spazio]).0 <= spazio);
                let _ = musica.take_changed().map(|ora| (ora.position_ms(giro.wrapping_mul(4_001)), ora.name().len()));
            }
        }
    }
}

#[test]
fn un_accoppiamento_senza_senso_non_ferma_gli_occhiali() {
    let mut caso = Caso(0xBEEF_5678_9ABC_DEF1);
    let mut smp = Smp::new();
    for _ in 0..200_000 {
        match caso.n(12) {
            0 => smp.connected([caso.byte(); 6], caso.n(2) == 0),
            1 => smp.disconnected(),
            2 => smp.add_random(&[caso.byte(); 8]),
            3 => drop(smp.encryption_changed(caso.n(2) == 0)),
            _ => {
                let codice = caso.n(16) as u8;
                let giusta = [1, 7, 7, 17, 17, 2, 17, 11, 17, 8, 17, 2, 65, 17, 2, 1][codice as usize];
                let lungo = if caso.n(3) == 0 { caso.n(70) } else { giusta - 1 };
                let pdu: Vec<u8> = std::iter::once(codice).chain((0..lungo).map(|_| caso.byte())).collect();
                assert!(smp.on_pdu(&pdu).iter().all(|risposta| risposta.len() <= 65));
            }
        }
    }
    assert!(smp.on_pdu(&[]).is_empty());
}
