//! Le scritte grandi: lettere alte e strette disegnate dal loro contorno, a qualunque misura.
//!
//! La lente è larga 540 punti e alta 220: un carattere stretto è quello che riempie l'altezza senza uscire dai lati.
//! I contorni stanno nell'immagine (`lettere.bin`, fatto da `tools/lettere-lenti`), quindi una scritta grande non legge
//! mai la memoria lenta dei caratteri e può crescere o rimpicciolire a ogni fotogramma restando nitida.
//! Le misure sono in altezze di una maiuscola: `h` è quanti punti è alta una H o una cifra.

use core::sync::atomic::{AtomicU16, AtomicU32, Ordering};

static DATI: &[u8] = include_bytes!("lettere.bin");

/// Unità del disegno per l'altezza di una maiuscola.
pub const CAPO: f32 = 400.0;

/// Con quale disegno si scrivono le cifre. Le lettere sono sempre quelle alte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cifre {
    #[default]
    Alte,
    Piene,
    Tonde,
}

impl Cifre {
    pub const fn da(n: u8) -> Self {
        match n {
            1 => Self::Piene,
            2 => Self::Tonde,
            _ => Self::Alte,
        }
    }
}

/// Dove finisce un contorno.
pub trait Penna {
    fn vai(&mut self, x: f32, y: f32);
    fn linea(&mut self, x: f32, y: f32);
    fn curva(&mut self, cx: f32, cy: f32, x: f32, y: f32);
    fn chiudi(&mut self);
}

fn u16_a(da: usize) -> usize {
    match (DATI.get(da), DATI.get(da + 1)) {
        (Some(a), Some(b)) => *a as usize | (*b as usize) << 8,
        _ => 0,
    }
}

struct Serie {
    lettere: usize,
    quante: usize,
    coppie: usize,
    quante_coppie: usize,
}

impl Serie {
    fn di(cifre: Cifre) -> Self {
        let inizio = u16_a(cifre as usize * 2);
        let (quante, quante_coppie) = (u16_a(inizio), u16_a(inizio + 2));
        Self { lettere: inizio + 4 + quante_coppie * 3, quante, coppie: inizio + 4, quante_coppie }
    }

    fn trova(&self, ch: char) -> Option<usize> {
        // Le lettere sono in ordine e quelle comuni ci sono tutte: il posto si sa già, senza cercare.
        let diretto = (ch as usize).wrapping_sub(32);
        if diretto < self.quante.min(95) && u16_a(self.lettere + diretto * 6) as u32 == ch as u32 {
            return Some(diretto);
        }
        let (mut da, mut a) = (0, self.quante);
        while da < a {
            let mezzo = (da + a) / 2;
            match (u16_a(self.lettere + mezzo * 6) as u32).cmp(&(ch as u32)) {
                core::cmp::Ordering::Equal => return Some(mezzo),
                core::cmp::Ordering::Less => da = mezzo + 1,
                core::cmp::Ordering::Greater => a = mezzo,
            }
        }
        None
    }

    fn passo(&self, i: usize) -> f32 {
        u16_a(self.lettere + i * 6 + 2) as f32
    }

    /// Quanto si avvicinano due lettere vicine, come la T e la r.
    fn coppia(&self, a: usize, b: usize) -> f32 {
        let fino = self.prima_coppia(a + 1);
        for n in self.prima_coppia(a)..fino {
            let qui = self.coppie + n * 3;
            if DATI[qui + 1] as usize >= b {
                return if DATI[qui + 1] as usize == b { DATI[qui + 2] as i8 as f32 } else { 0.0 };
            }
        }
        0.0
    }

    /// Dove cominciano le coppie che hanno per prima la lettera `a`. Quelle delle lettere alte, che si chiedono centinaia di
    /// volte a fotogramma, si cercano una volta sola.
    fn prima_coppia(&self, a: usize) -> usize {
        let tiene = if self.coppie == u16_a(0) + 4 { INIZI.get(a) } else { None };
        if let Some(n) = tiene.map(|n| n.load(Ordering::Relaxed)).filter(|n| *n != 0) {
            return n as usize - 1;
        }
        let (mut da, mut fino) = (0, self.quante_coppie);
        while da < fino {
            let mezzo = (da + fino) / 2;
            if (DATI[self.coppie + mezzo * 3] as usize) < a { da = mezzo + 1 } else { fino = mezzo }
        }
        if let Some(n) = tiene {
            n.store(da as u16 + 1, Ordering::Relaxed);
        }
        da
    }
}

/// Dove comincia ogni lettera fra le coppie delle lettere alte, più uno: zero è «non ancora cercato».
static INIZI: [AtomicU16; 257] = [const { AtomicU16::new(0) }; 257];

/// Mette in fila le lettere una per volta, e sa sempre quanto è lunga la fila.
struct Fila {
    serie: Serie,
    cifre: Cifre,
    cifra: f32,
    k: f32,
    x: f32,
    prima: Option<usize>,
}

impl Fila {
    fn nuova(cifre: Cifre, h: f32) -> Self {
        let serie = Serie::di(cifre);
        // Le cifre sono tutte larghe uguali: i minuti che passano non spostano quello che hanno accanto.
        let cifra = serie.trova('0').map_or(0.0, |i| serie.passo(i));
        Self { serie, cifre, cifra, k: h / CAPO, x: 0.0, prima: None }
    }

    /// La lettera dopo: quale disegno è, e dove sta.
    fn metti(&mut self, ch: char) -> Option<(usize, f32)> {
        let ch = if ch == '\u{2019}' && self.cifre != Cifre::Alte { '\'' } else { ch };
        let i = self.serie.trova(ch)?;
        if let Some(p) = self.prima {
            self.x += self.serie.coppia(p, i) * self.k;
        }
        let passo = self.serie.passo(i);
        let largo = if ch.is_ascii_digit() { self.cifra } else { passo };
        let qui = self.x + (largo - passo) * 0.5 * self.k;
        self.x += largo * self.k;
        self.prima = (!ch.is_ascii_digit()).then_some(i);
        Some((i, qui))
    }
}

/// Una lettera al suo posto: dove comincia, in punti, e il disegno.
#[derive(Clone, Copy)]
pub struct Lettera {
    pub x: f32,
    dove: usize,
}

impl Lettera {
    /// Un numero solo per ogni disegno, da qualunque serie venga.
    pub fn segno(self) -> usize {
        self.dove
    }
}

/// Le lettere di `testo` alte `h`, da sinistra. Dà la larghezza. Quello che il carattere non ha (faccine, segni) si salta.
pub fn componi(testo: &str, cifre: Cifre, h: f32, mut a: impl FnMut(Lettera)) -> f32 {
    let mut fila = Fila::nuova(cifre, h);
    for ch in testo.chars() {
        if let Some((i, x)) = fila.metti(ch) {
            let serie = &fila.serie;
            a(Lettera { x, dove: serie.lettere + serie.quante * 6 + u16_a(serie.lettere + i * 6 + 4) });
        }
    }
    fila.x
}

pub fn larga(testo: &str, cifre: Cifre, h: f32) -> f32 {
    let mut fila = Fila::nuova(cifre, h);
    testo.chars().for_each(|ch| _ = fila.metti(ch));
    fila.x
}

/// Ogni lettera di `testo` c'è. Un nome in arabo o in cinese si scrive col carattere di sempre.
pub fn sa(testo: &str) -> bool {
    let serie = Serie::di(Cifre::Alte);
    testo.chars().all(|c| !c.is_alphanumeric() || serie.trova(c).is_some())
}

struct Lettore(usize);

impl Lettore {
    fn byte(&mut self) -> u8 {
        let b = DATI.get(self.0).copied().unwrap_or(0);
        self.0 += 1;
        b
    }

    fn numero(&mut self) -> u32 {
        let (mut n, mut giu) = (0, 0);
        loop {
            let b = self.byte();
            n |= ((b & 127) as u32) << giu;
            giu += 7;
            if b < 128 || giu > 21 {
                return n;
            }
        }
    }
}

fn segno(n: u32) -> f32 {
    ((n >> 1) as i32 ^ -((n & 1) as i32)) as f32
}

/// Disegna una lettera: l'angolo in basso a sinistra in `(x, base)`, alta `h`.
pub fn traccia(lettera: Lettera, x: f32, base: f32, h: f32, penna: &mut impl Penna) {
    let k = h / CAPO;
    let mut l = Lettore(lettera.dove);
    for _ in 0..l.byte() {
        let punti = l.byte();
        let (mut px, mut py) = (0.0, 0.0);
        let (mut inizio, mut fuori) = ((0.0, 0.0), None);
        for n in 0..punti {
            let primo = l.numero();
            px += segno(primo >> 1);
            py += segno(l.numero());
            let qui = (x + px * k, base + py * k);
            if n == 0 {
                inizio = qui;
                penna.vai(qui.0, qui.1);
            } else if primo & 1 == 1 {
                match fuori.take() {
                    Some((cx, cy)) => penna.curva(cx, cy, qui.0, qui.1),
                    None => penna.linea(qui.0, qui.1),
                }
            } else {
                if let Some((cx, cy)) = fuori {
                    penna.curva(cx, cy, (cx + qui.0) * 0.5, (cy + qui.1) * 0.5);
                }
                fuori = Some(qui);
            }
        }
        if let Some((cx, cy)) = fuori {
            penna.curva(cx, cy, inizio.0, inizio.1);
        }
        penna.chiudi();
    }
}

/// Le righe di `testo` larghe al massimo `max` quando le lettere sono alte `h`: si va a capo fra le parole, e una parola
/// più lunga della riga si spezza. Dà quante righe servono in tutto, anche oltre quelle passate ad `a`.
pub fn a_capo<'t>(testo: &'t str, h: f32, max: f32, mut a: impl FnMut(usize, &'t str)) -> usize {
    let mut riga = 0;
    for pezzo in testo.split('\n') {
        let mut resto = pezzo.trim();
        while !resto.is_empty() {
            // Una lettera per volta, una volta sola: la fila sa quanto è lunga senza ricominciare da capo a ogni parola.
            let (mut fila, mut ultimo, mut taglio) = (Fila::nuova(Cifre::Alte, h), None, resto.len());
            for (i, c) in resto.char_indices() {
                if c == ' ' {
                    ultimo = Some(i);
                }
                fila.metti(c);
                if fila.x > max && c != ' ' {
                    // Una parola più lunga della riga si spezza: almeno una lettera ci sta sempre.
                    taglio = ultimo.unwrap_or(if i == 0 { c.len_utf8() } else { i });
                    break;
                }
            }
            a(riga, resto[..taglio].trim_end());
            riga += 1;
            resto = resto[taglio..].trim_start();
        }
    }
    riga
}

/// Le ultime misure trovate, e per che cosa: una pagina ferma o che scorre chiede sempre le stesse.
static TROVATE: [(AtomicU32, AtomicU16); 8] = [const { (AtomicU32::new(0), AtomicU16::new(0)) }; 8];
static PROSSIMA: AtomicU16 = AtomicU16::new(0);

/// La misura più grande, da `grande` in giù fino a `piccola`, con cui `testo` sta in `righe(h)` righe. Sempre intera: solo le
/// misure intere hanno le lettere già pronte.
pub fn misura_in(testo: &str, max: f32, grande: f32, piccola: f32, chiave: u32, righe: impl Fn(f32) -> usize) -> f32 {
    let mut segno = 0x811c_9dc5u32;
    let numeri = [max.to_bits(), grande.to_bits(), piccola.to_bits(), chiave];
    for b in testo.bytes().chain(numeri.iter().flat_map(|n| n.to_le_bytes())) {
        segno = (segno ^ b as u32).wrapping_mul(0x0100_0193);
    }
    let segno = segno | 1;
    if let Some((_, h)) = TROVATE.iter().find(|(s, _)| s.load(Ordering::Relaxed) == segno) {
        return h.load(Ordering::Relaxed) as f32;
    }
    let tutto = larga(testo, Cifre::Alte, 1.0);
    let mut h = libm::floorf(grande);
    // Più lungo di tutte le righe messe in fila non ci sta di sicuro: non serve provare.
    while h > piccola && (tutto * h > max * righe(h) as f32 || a_capo(testo, h, max, |_, _| {}) > righe(h)) {
        h -= 1.0;
    }
    let h = h.max(libm::ceilf(piccola));
    let (s, m) = &TROVATE[PROSSIMA.fetch_add(1, Ordering::Relaxed) as usize % TROVATE.len()];
    m.store(h as u16, Ordering::Relaxed);
    s.store(segno, Ordering::Relaxed);
    h
}

/// Lo stesso, con un numero di righe fisso.
pub fn misura(testo: &str, max: f32, grande: f32, piccola: f32, righe: usize) -> f32 {
    misura_in(testo, max, grande, piccola, righe as u32, |_| righe)
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::{vec, vec::Vec};

    #[derive(Default)]
    struct Riquadro {
        punti: Vec<(f32, f32)>,
        chiusi: usize,
    }
    impl Penna for Riquadro {
        fn vai(&mut self, x: f32, y: f32) {
            self.punti.push((x, y));
        }
        fn linea(&mut self, x: f32, y: f32) {
            self.punti.push((x, y));
        }
        fn curva(&mut self, _: f32, _: f32, x: f32, y: f32) {
            self.punti.push((x, y));
        }
        fn chiudi(&mut self) {
            self.chiusi += 1;
        }
    }

    fn alto(testo: &str, cifre: Cifre, h: f32) -> (f32, f32) {
        let mut r = Riquadro::default();
        componi(testo, cifre, h, |l| traccia(l, l.x, 0.0, h, &mut r));
        (r.punti.iter().map(|p| p.1).fold(f32::MAX, f32::min), r.punti.iter().map(|p| p.1).fold(f32::MIN, f32::max))
    }

    #[test]
    fn una_maiuscola_e_alta_quanto_chiesto_e_poggia_sulla_base() {
        for cifre in [Cifre::Alte, Cifre::Piene, Cifre::Tonde] {
            let (su, giu) = alto("0", cifre, 100.0);
            assert!((-104.0..=-96.0).contains(&su) && (-1.0..=4.0).contains(&giu), "{cifre:?} {su} {giu}");
        }
        assert_eq!(alto("H", Cifre::Alte, 200.0), (-200.0, 0.0));
    }

    #[test]
    fn tutto_l_italiano_c_e_e_il_resto_si_riconosce() {
        assert!(sa("Perché così? L’aria è più fresca: 12 °C, già giù. «Sì» … — €"));
        assert!(sa("Straße, señor, château 🙂"));
        assert!(!sa("مرحبا") && !sa("你好"));
        let mut quante = 0;
        assert!(componi("a🙂b", Cifre::Alte, 10.0, |_| quante += 1) > 0.0);
        assert_eq!(quante, 2);
    }

    #[test]
    fn ogni_contorno_letto_finisce_dove_comincia_il_prossimo() {
        for cifre in [Cifre::Alte, Cifre::Piene, Cifre::Tonde] {
            let serie = Serie::di(cifre);
            for i in 0..serie.quante {
                let ch = char::from_u32(u16_a(serie.lettere + i * 6) as u32).unwrap();
                let mut r = Riquadro::default();
                let mut b = [0; 4];
                componi(ch.encode_utf8(&mut b), cifre, CAPO, |l| traccia(l, l.x, 0.0, CAPO, &mut r));
                let largo = larga(ch.encode_utf8(&mut b), cifre, CAPO);
                assert!(r.punti.iter().all(|p| (-120.0..largo + 120.0).contains(&p.0) && (-640.0..200.0).contains(&p.1)), "{ch}");
                assert!(ch == ' ' || r.chiusi > 0, "{ch} non ha disegno");
            }
        }
    }

    #[test]
    fn i_minuti_non_spostano_quello_che_hanno_accanto() {
        for cifre in [Cifre::Alte, Cifre::Piene, Cifre::Tonde] {
            assert_eq!(larga("11:11", cifre, 176.0), larga("20:48", cifre, 176.0));
        }
    }

    #[test]
    fn le_lettere_vicine_si_avvicinano() {
        assert!(larga("Tr", Cifre::Alte, 100.0) < larga("T", Cifre::Alte, 100.0) + larga("r", Cifre::Alte, 100.0) - 3.0);
    }

    #[test]
    fn si_va_a_capo_fra_le_parole_e_nessuna_riga_esce() {
        let testo = "Domani alle nove hai il dentista in via Carducci, poi pranzo con Filippo";
        let mut righe = vec![];
        let quante = a_capo(testo, 60.0, 504.0, |_, r| righe.push(r));
        assert_eq!(quante, righe.len());
        assert_eq!(righe.join(" "), testo);
        assert!(righe.iter().all(|r| larga(r, Cifre::Alte, 60.0) <= 504.0), "{righe:?}");
        let mut pezzi = vec![];
        a_capo("precipitevolissimevolmenteprecipitevolissimevolmente", 80.0, 300.0, |_, r| pezzi.push(r));
        assert!(pezzi.len() > 1 && pezzi.iter().all(|r| larga(r, Cifre::Alte, 80.0) <= 300.0), "{pezzi:?}");
        assert_eq!(a_capo("  ", 60.0, 504.0, |_, _| panic!()), 0);
    }

    #[test]
    fn la_misura_e_la_piu_grande_che_ci_sta() {
        let h = misura("Dov’è il binario?", 504.0, 118.0, 30.0, 1);
        assert!(h > 60.0 && larga("Dov’è il binario?", Cifre::Alte, h) <= 504.0 && larga("Dov’è il binario?", Cifre::Alte, h + 1.0) > 504.0 || h == 118.0, "{h}");
    }
}
