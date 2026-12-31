//! Il testo tenuto sugli occhiali: un pezzo per volta di uno che sta sul telefono, già diviso in righe.

use heapless::Vec;
use io_local_ui::grande::{self, Cifre};

use crate::wrap::{self, LineSpan, MAX_LINES};

/// Quanto testo si tiene.
pub const CAPACITA: usize = 4096;
/// Le righe sopra a quella che si legge che non si buttano mai.
const SOPRA: usize = 8;
/// Le lettere degli altri alfabeti hanno larghezze a occhio: si va a capo un po' prima.
const PRUDENZA: f32 = 0.94;

/// Cosa ha fatto un pezzo arrivato.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Messo {
    Niente,
    Dopo,
    Prima,
}

#[derive(Debug, Clone)]
pub struct Testo {
    pub(crate) id: u32,
    /// Quanto è lungo quello intero, e da che byte comincia quello che sta qui.
    pub(crate) totale: u32,
    pub(crate) da: u32,
    byte: [u8; CAPACITA],
    lungo: usize,
    pub(crate) righe: Vec<LineSpan, MAX_LINES>,
    /// Quanto sono alte le maiuscole, e quanto è larga una riga.
    pub(crate) alte: f32,
    largo: f32,
    /// Le lettere della lente sanno scriverlo tutto; se no si usa il carattere di riserva.
    pub(crate) scrivibile: bool,
    /// La parola accesa: dove comincia, in byte di quello tenuto qui.
    pub(crate) parola: usize,
    /// Dove si è nello scorrere, in righe: verso dove va, e i due passi del filtro che ci porta.
    mezzo: f32,
    pub(crate) dove: f32,
}

impl Testo {
    pub const fn new() -> Self {
        Self {
            id: 0,
            totale: 0,
            da: 0,
            byte: [0; CAPACITA],
            lungo: 0,
            righe: Vec::new(),
            alte: 20.0,
            largo: 1.0,
            scrivibile: true,
            parola: 0,
            mezzo: 0.0,
            dove: 0.0,
        }
    }

    pub(crate) fn apri(&mut self, id: u32, totale: u32, da: u32, alte: f32, largo: f32) {
        (self.id, self.totale, self.alte, self.largo) = (id, totale, alte, largo);
        self.svuota(da);
    }

    fn svuota(&mut self, da: u32) {
        (self.da, self.lungo, self.parola) = (da, 0, 0);
        (self.mezzo, self.dove, self.scrivibile) = (0.0, 0.0, true);
        self.righe.clear();
    }

    pub fn testo(&self) -> &str {
        core::str::from_utf8(&self.byte[..self.lungo]).unwrap_or("")
    }

    /// Il corpo del carattere di riserva, alto come le lettere della lente.
    pub(crate) fn corpo(&self) -> u8 {
        (self.alte * 1.2) as u8
    }

    pub const fn fine(&self) -> u32 {
        self.da + self.lungo as u32
    }

    pub(crate) const fn tutto(&self) -> bool {
        self.fine() >= self.totale
    }

    pub(crate) fn vuoto(&self) -> bool {
        self.righe.is_empty()
    }

    pub(crate) fn riga_di(&self, byte: usize) -> usize {
        self.righe.partition_point(|riga| riga.start as usize <= byte).saturating_sub(1)
    }

    pub(crate) fn riga(&self) -> usize {
        self.riga_di(self.parola)
    }

    pub(crate) fn parole_di(&self, riga: usize) -> &str {
        self.righe.get(riga).map_or("", |r| r.slice(self.testo()))
    }

    /// Dove si è, in byte di quello intero.
    pub fn qui(&self) -> u32 {
        self.da + self.parola as u32
    }

    /// La prima parola da `da` in poi.
    pub(crate) fn prossima(&self, da: usize) -> Option<usize> {
        self.testo().get(da..)?.find(|c: char| !c.is_whitespace()).map(|n| da + n)
    }

    /// Dove finisce la parola che comincia a `da`. Una più larga della lente si legge una riga per volta: accesa tutta insieme,
    /// il resto starebbe sotto senza mai salire.
    pub(crate) fn fine_parola(&self, da: usize) -> usize {
        let testo = self.testo();
        let spazio = testo.get(da..).and_then(|r| r.find(char::is_whitespace)).map_or(testo.len(), |n| da + n);
        match self.righe.get(self.riga_di(da)) {
            Some(riga) if (da + 1..spazio).contains(&(riga.end as usize)) => riga.end as usize,
            _ => spazio,
        }
    }

    /// Accende la parola che comincia a `byte`, o quella dopo se lì c'è uno spazio.
    pub(crate) fn accendi(&mut self, byte: usize) {
        self.parola = self.prossima(byte.min(self.lungo)).unwrap_or(self.parola);
    }

    /// Lo scorrere segue la riga accesa. `true` se si è mosso.
    pub(crate) fn segui(&mut self, dt: f32, tau: f32) -> bool {
        let meta = self.riga() as f32;
        if self.dove == meta && self.mezzo == meta {
            return false;
        }
        let k = 1.0 - libm::expf(-dt / tau);
        self.mezzo += (meta - self.mezzo) * k;
        self.dove += (self.mezzo - self.dove) * k;
        if libm::fabsf(meta - self.dove) < 0.008 && libm::fabsf(meta - self.mezzo) < 0.008 {
            (self.mezzo, self.dove) = (meta, meta);
        }
        true
    }

    pub(crate) fn scorre(&self) -> bool {
        self.dove != self.riga() as f32
    }

    /// Rifà le righe; quello che si legge resta dov'è sulla lente.
    fn a_capo(&mut self, prima: usize) {
        self.scrivibile = grande::sa(self.testo());
        let (alte, corpo) = (self.alte, self.corpo());
        let mut righe = core::mem::take(&mut self.righe);
        if self.scrivibile {
            wrap::wrap_lines_with(self.testo(), self.largo, |c| grande::larga(c.encode_utf8(&mut [0; 4]), Cifre::Alte, alte), &mut righe);
        } else {
            wrap::wrap_lines_with(self.testo(), self.largo * PRUDENZA, |c| wrap::estimated_char_width(c, corpo), &mut righe);
        }
        self.righe = righe;
        // Tante righe corte riempiono la tabella prima del testo: quello che non ha una riga si lascia, e si richiede quando ci
        // si arriva. Tenendolo, la lettura andrebbe avanti con la lente ferma.
        if let Some(ultima) = self.righe.get(MAX_LINES - 1)
            && self.testo()[ultima.end as usize..].contains(|c: char| !c.is_whitespace())
        {
            self.lungo = ultima.start as usize;
            self.righe.pop();
        }
        let sposta = self.riga() as f32 - prima as f32;
        (self.mezzo, self.dove) = (self.mezzo + sposta, self.dove + sposta);
    }

    /// Un pezzo di testo dal telefono, che comincia al byte `da`.
    pub(crate) fn metti(&mut self, da: u32, pezzo: &str) -> Messo {
        let (fine, a) = (self.fine(), da.saturating_add(pezzo.len() as u32));
        if self.lungo == 0 {
            // Il primo può cominciare qualche byte dopo, se si era chiesto a metà di una lettera.
            if da.wrapping_sub(self.da) < 4 {
                self.da = da;
                return self.in_fondo(pezzo);
            }
        } else if da >= self.da && da <= fine {
            let gia = (fine - da) as usize;
            if let Some(nuovo) = pezzo.get(gia..).filter(|nuovo| !nuovo.is_empty()) {
                return self.in_fondo(nuovo);
            }
        } else if da < self.da
            && a >= self.da
            && let Some(prima) = pezzo.get(..(self.da - da) as usize)
        {
            return self.in_cima(prima);
        }
        // Un pezzo che non tocca quello che c'è è una risposta tarda: prenderlo farebbe saltare la lettura.
        Messo::Niente
    }

    /// Per fare posto si butta dall'inizio, a righe intere, mai quello che si sta leggendo: se non basta, il pezzo si lascia e si
    /// richiede più tardi.
    fn in_fondo(&mut self, pezzo: &str) -> Messo {
        let nuovi = pezzo.as_bytes();
        if nuovi.is_empty() || nuovi.len() > CAPACITA {
            return Messo::Niente;
        }
        let riga = self.riga();
        let serve = (self.lungo + nuovi.len()).saturating_sub(CAPACITA);
        let mut via = self.righe.iter().map(|r| r.start as usize).find(|&inizio| inizio >= serve).unwrap_or(self.lungo);
        if self.righe.len() >= MAX_LINES - 48 {
            via = via.max(self.righe[riga.saturating_sub(SOPRA)].start as usize);
        }
        if via > 0 && via > self.righe.get(riga).map_or(0, |r| r.start as usize) {
            return Messo::Niente;
        }
        self.byte.copy_within(via..self.lungo, 0);
        self.lungo -= via;
        self.da += via as u32;
        self.parola = self.parola.saturating_sub(via);
        self.byte[self.lungo..self.lungo + nuovi.len()].copy_from_slice(nuovi);
        self.lungo += nuovi.len();
        self.a_capo(riga);
        self.totale = self.totale.max(self.fine());
        Messo::Dopo
    }

    /// Il testo che viene prima. Quello che non ci sta più va via dalla fine.
    fn in_cima(&mut self, pezzo: &str) -> Messo {
        let quanti = pezzo.len();
        if quanti == 0 || quanti > CAPACITA / 2 {
            return Messo::Niente;
        }
        let riga = self.riga();
        let mut tieni = self.lungo.min(CAPACITA - quanti);
        if let Some(r) = self.righe.get(MAX_LINES - 48) {
            tieni = tieni.min(r.start as usize);
        }
        if tieni < self.lungo {
            tieni = self.righe.iter().rev().map(|r| r.start as usize).find(|&inizio| inizio <= tieni).unwrap_or(0);
            // Intanto si è andati avanti: il testo di prima non serve più, e per fargli posto si perderebbe quello che si legge.
            if tieni <= self.parola {
                return Messo::Niente;
            }
        }
        self.byte.copy_within(0..tieni, quanti);
        self.byte[..quanti].copy_from_slice(pezzo.as_bytes());
        self.lungo = tieni + quanti;
        self.da -= quanti as u32;
        self.parola += quanti;
        self.a_capo(riga);
        Messo::Prima
    }

    /// Quanto si è letto, da 0 a 1000.
    pub fn mille(&self, finito: bool) -> u16 {
        let totale = u64::from(self.totale.max(self.fine()));
        if finito || totale == 0 {
            return if finito { 1000 } else { 0 };
        }
        ((u64::from(self.qui()) * 1000 + totale / 2) / totale).min(1000) as u16
    }
}
