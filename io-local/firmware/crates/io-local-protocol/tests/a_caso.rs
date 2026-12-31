//! Quello che arriva dal telefono può essere mozzo, sbagliato o senza senso: si rifiuta, e non ferma mai gli occhiali.

use io_local_protocol::{AppPayload, NotifyMessage, SystemMessage, hosted, mirror};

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
}

#[test]
fn nessun_messaggio_senza_senso_ferma_gli_occhiali() {
    let mut caso = Caso(0x1234_5678_9ABC_DEF1);
    let (mut capiti, mut disegni) = (0u32, 0u32);
    let mut specchio = Box::new(mirror::Viewer::new());
    for giro in 0..1_000_000u32 {
        let lungo = caso.n([4, 24, 80, 240][caso.0 as usize % 4]) + 1;
        let mut byte: Vec<u8> = (0..lungo).map(|_| caso.byte()).collect();
        byte[0] = 1;
        if giro % 2 == 0 && lungo > 1 {
            byte[1] = 1 + caso.n(4) as u8;
        }
        let mut dopo = [0u8; 2_048];
        if let Ok(messaggio) = AppPayload::decode(&byte) {
            capiti += 1;
            // Quello che si capisce si riscrive, e vuol dire la stessa cosa.
            if let Ok(scritti) = messaggio.encode(&mut dopo) {
                assert!(AppPayload::decode(&dopo[..scritti]).is_ok(), "{messaggio:?}");
            }
        }
        capiti += SystemMessage::decode(&byte).is_ok() as u32 + NotifyMessage::decode(&byte).is_ok() as u32;
        disegni += hosted::check_frame(&byte).is_ok() as u32;
        if let [w, h, bits, resto @ ..] = &byte[..] {
            // Uno o due bit per punto: altro `Op::read` non lo lascia passare.
            hosted::bitmap_runs(*w, *h, 1 + bits % 2, resto, &mut |_, _, _, _| {});
        }
        let di_specchio: Vec<u8> = mirror::HEAD.iter().copied().chain(byte.iter().copied()).collect();
        let _ = (mirror::Ask::read(&di_specchio), specchio.take(&di_specchio));
    }
    assert!(capiti > 10_000 && disegni > 10_000, "{capiti} capiti, {disegni} disegni: la prova deve arrivare in fondo ai messaggi");
}
