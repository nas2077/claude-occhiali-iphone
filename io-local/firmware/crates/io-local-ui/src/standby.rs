//! Lo stile delle lenti: StandBy. Una cosa sola per volta, grande quanto la lente.
//!
//! - Un carattere solo ([`crate::grande`]), alto e stretto, e tre luci: piena per la cosa da leggere, media per quello
//!   che la accompagna, bassa per i segni.
//! - Ogni elenco è un rullo: la voce scelta sta al centro ed è grande, le altre salgono e scendono nel verso della corona.
//! - Ogni testo è grande quanto può restando intero: poche parole riempiono la lente, molte si stringono.
//! - Niente righe, cornici o istruzioni: quello che si può fare è quello che si vede.

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use heapless::String;

use crate::backend::{RectF, RenderBackend, StereoPainter, TextAlign, luma};
use crate::grande::{self, Cifre};
use crate::icons_menu::{MenuIcon, draw_menu_icon};
use crate::motion::ClockFrame;
use crate::stroke::{self, Glyph};

/// Il margine: uguale ai quattro lati per le scritte più grandi.
pub const LEFT: f32 = 18.0;
pub const RIGHT: f32 = 522.0;
pub const MID_Y: f32 = 110.0;

/// Le tre luci delle parole. Sotto [`LIEVE`] sulla lente, di giorno, non si legge più.
pub const PIENA: u8 = luma::BRIGHT;
pub const MEDIA: u8 = luma::TEXT;
pub const LIEVE: u8 = luma::DIM;

/// Quanto sono alte le maiuscole di quello che accompagna, e di quello che si legge accanto alla cosa grande.
pub const PICCOLA: f32 = 21.0;
pub const NORMALE: f32 = 30.0;

/// Da una riga alla prossima, in altezze di maiuscola: accenti e gambe non si toccano mai.
pub const RIGA: f32 = 1.46;

static CIFRE: AtomicU8 = AtomicU8::new(0);

/// Il disegno delle cifre scelto sul telefono.
pub fn cifre() -> Cifre {
    Cifre::da(CIFRE.load(Ordering::Relaxed))
}

/// Dice se è cambiato: allora c'è da ridisegnare.
pub fn usa_cifre(n: u8) -> bool {
    CIFRE.swap(n.min(2), Ordering::Relaxed) != n.min(2)
}

static CHATGPT: AtomicBool = AtomicBool::new(false);

/// Chi risponde alle domande: ChatGPT, o Claude. Dice se è cambiato.
pub fn usa_chatgpt(si: bool) -> bool {
    CHATGPT.swap(si, Ordering::Relaxed) != si
}

/// Il logo vero di chi risponde, col centro in (`cx`, `cy`). Sta fra le lettere grandi (`tools/lettere-lenti/loghi.py`).
pub fn marchio<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, cx: f32, cy: f32, lato: f32, luce: u8, alpha: u8) {
    let logo = if CHATGPT.load(Ordering::Relaxed) { "\u{e001}" } else { "\u{e000}" };
    painter.draw_big(logo, cx, cy + lato * 0.5, lato, Cifre::Alte, luce, alpha, TextAlign::Center);
}

/// Una scritta tagliata con i puntini perché stia in `max`.
pub fn taglia<const N: usize>(testo: &str, h: f32, max: f32) -> String<N> {
    let mut out = String::new();
    // Mezzo punto di tolleranza: una misura scelta apposta per starci non si taglia per un arrotondamento.
    let intera = grande::larga(testo, Cifre::Alte, h) <= max + 0.5;
    let max = if intera { max } else { max - grande::larga("\u{2026}", Cifre::Alte, h) };
    for c in testo.chars() {
        if out.len() + c.len_utf8() + 3 > N {
            break;
        }
        let _ = out.push(c);
        if !intera && grande::larga(&out, Cifre::Alte, h) > max {
            out.pop();
            break;
        }
    }
    if out.len() < testo.len() {
        // Meglio una parola in meno che mezza parola, se quello che resta basta a capire.
        if !testo[out.len()..].starts_with(' ')
            && let Some(spazio) = out.rfind(' ')
            && spazio * 2 > out.len()
        {
            out.truncate(spazio);
        }
        let fine = out.trim_end_matches([' ', ',', '-']).len();
        out.truncate(fine);
        let _ = out.push('\u{2026}');
    }
    out
}

/// Una riga sola, tagliata se serve. Dà la larghezza.
#[allow(clippy::too_many_arguments)]
pub fn riga<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, testo: &str, x: f32, base: f32, h: f32, max: f32, luce: u8, align: TextAlign) -> f32 {
    let testo = taglia::<160>(testo, h, max);
    // Più una lettera è grande, più il bianco alla sua sinistra si vede: così le righe grandi e piccole partono in fila.
    let x = if align == TextAlign::Left { x - (h - NORMALE).max(0.0) * 0.06 } else { x };
    painter.draw_big(&testo, x, base, h, Cifre::Alte, luce, 255, align)
}

/// Una riga che, prima di tagliarsi, si stringe fino a tre quarti.
#[allow(clippy::too_many_arguments)]
pub fn riga_stretta<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, testo: &str, x: f32, base: f32, h: f32, max: f32, luce: u8) -> f32 {
    let giusta = max / grande::larga(testo, Cifre::Alte, 1.0).max(0.01);
    riga(painter, testo, x, base, h.min(giusta).max(h * 0.75), max, luce, TextAlign::Left)
}

/// Una riga che finisce con un numero («pasta 3m», «tè 0:42 +1»): se non ci sta si accorcia il nome, mai il numero.
#[allow(clippy::too_many_arguments)]
pub fn riga_col_numero<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, testo: &str, x: f32, base: f32, h: f32, max: f32, luce: u8) -> f32 {
    let numero = testo.rmatch_indices(' ').find(|(at, _)| testo[at + 1..].starts_with(|c: char| c.is_ascii_digit())).map(|(at, _)| at);
    let piccola = h * 0.75;
    let coda = numero.map_or("", |at| &testo[at..]);
    if coda.is_empty() || grande::larga(testo, Cifre::Alte, piccola) <= max {
        return riga_stretta(painter, testo, x, base, h, max, luce);
    }
    let resta = max - grande::larga(coda, Cifre::Alte, piccola);
    if resta < piccola * 3.5 {
        // Del nome non resterebbe niente da leggere: solo il numero, che il segno accanto dice già cos'è.
        return riga_stretta(painter, coda.trim_start(), x, base, h, max, luce);
    }
    let mut corta = taglia::<80>(&testo[..testo.len() - coda.len()], piccola, resta);
    let _ = corta.push_str(coda);
    riga(painter, &corta, x, base, piccola, max, luce, TextAlign::Left)
}

/// Un titolo accanto a qualcosa, con la maiuscola alta `h` poggiata su `base`: su una riga se ci sta, se no su due più piccole
/// a cavallo dello stesso mezzo.
#[allow(clippy::too_many_arguments)]
pub fn titolo<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, testo: &str, x: f32, base: f32, h: f32, max: f32, luce: u8) {
    if grande::larga(testo, Cifre::Alte, h * 0.75) <= max {
        riga_stretta(painter, testo, x, base, h, max, luce);
        return;
    }
    let h2 = grande::misura(testo, max, h * 0.68, 19.0, 2);
    let intero = h2 * (1.0 + RIGA);
    self::testo(painter, testo, RectF::new(x, base - h * 0.5 - intero * 0.5, max, intero + 0.5), h2, h2, luce);
}

/// Quante lettere si disegnano al massimo sopra [`PRONTE_H`]: `io-local-gpu-backend` prova che ci stanno.
pub const TANTE: usize = 110;
/// Fin qui le lettere sono già pronte e costano poco (`ATLANTE_H` del chip).
pub const PRONTE_H: f32 = 34.0;

/// Un messaggio a tutta lente: chi scrive, piccolo, e quello che dice grande quanto può. `quando` sta in alto a destra; il segno
/// lo mette chi chiama, al centro di `(LEFT + 17, 36)`, largo 38.
pub fn messaggio<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, chi: &str, quando: &str, parole: &str) {
    let largo = riga(painter, quando, RIGHT, 52.0, PICCOLA, 120.0, LIEVE, TextAlign::Right);
    messaggio_fra(painter, chi, parole, largo, 206.0);
}

/// Lo stesso, lasciando libero `destra` accanto al nome e tutto quello che c'è sotto `fondo`.
pub fn messaggio_fra<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, chi: &str, parole: &str, destra: f32, fondo: f32) {
    riga(painter, chi, LEFT + 50.0, 52.0, 34.0, RIGHT - LEFT - 66.0 - destra, MEDIA, TextAlign::Left);
    testo(painter, parole, RectF::from_min_max(LEFT, 78.0, RIGHT, fondo), 78.0, 20.0, PIENA);
}

/// Il testo intero dentro `dove`, più grande che può fra `grande` e `piccola`, dall'alto. Dà la misura usata e dove finisce.
pub fn testo<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, testo: &str, dove: RectF, grande: f32, piccola: f32, luce: u8) -> (f32, f32) {
    // Tante lettere grandi non stanno in un fotogramma del chip: oltre questo numero si resta fra quelle già pronte.
    let mut h = if testo.chars().count() > TANTE { grande.min(PRONTE_H) } else { grande };
    let righe = |h: f32| (1.0 + (dove.h - h).max(0.0) / (h * RIGA)) as usize;
    while h > piccola && grande::a_capo(testo, h, dove.w, |_, _| {}) > righe(h) {
        h -= if h > 60.0 { 3.0 } else { 1.0 };
    }
    let ci_stanno = righe(h);
    let mut fine = dove.y;
    let quante = grande::a_capo(testo, h, dove.w, |_, _| {});
    grande::a_capo(testo, h, dove.w, |n, parole| {
        if n >= ci_stanno {
            return;
        }
        let base = dove.y + h + n as f32 * h * RIGA;
        fine = base;
        // Quello che proprio non ci sta lo dicono i puntini.
        if n + 1 == ci_stanno && quante > ci_stanno {
            let mut ultima = String::<160>::new();
            let _ = ultima.push_str(parole.get(..parole.len().min(150)).unwrap_or(parole));
            let _ = ultima.push_str("\u{2026}\u{2026}");
            let corta = taglia::<160>(ultima.trim_end_matches('\u{2026}'), h, dove.w - grande::larga("\u{2026}", Cifre::Alte, h));
            let mut con = corta;
            if !con.ends_with('\u{2026}') {
                let _ = con.push('\u{2026}');
            }
            painter.draw_big(&con, dove.x, base, h, Cifre::Alte, luce, 255, TextAlign::Left);
        } else {
            painter.draw_big(parole, dove.x, base, h, Cifre::Alte, luce, 255, TextAlign::Left);
        }
    });
    (h, fine)
}

/// Il segno davanti a una voce del rullo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segno {
    Niente,
    Menu(MenuIcon),
    Glifo(Glyph),
    /// Un cerchio da spuntare.
    Cerchio(bool),
}

/// Il passo del rullo, e quanto sono alte le lettere della voce scelta e delle altre.
pub const PASSO: f32 = 83.0;
const SCELTA: f32 = 80.0;
const ALTRA: f32 = 30.0;
/// Sotto questa misura una voce scelta passa su due righe.
const DUE_RIGHE: f32 = 46.0;
const SEGNO_X: f32 = 66.0;
const PAROLE_X: f32 = 134.0;

/// Quanto una voce a distanza `d` dal centro è quella scelta: 1 al centro, 0 da una voce in là.
pub fn vicina(d: f32) -> f32 {
    (1.0 - libm::fabsf(d)).clamp(0.0, 1.0)
}

/// Una voce del rullo, `d` voci sotto il centro (sopra, se negativo). `valore` sta sotto la parola, solo per quella scelta.
pub fn voce<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, d: f32, segno: Segno, parola: &str, valore: &str) {
    let lontana = libm::fabsf(d);
    if lontana > 1.7 {
        return;
    }
    let k = vicina(d);
    let y = MID_Y + d * PASSO;
    // Quella che esce o entra dal bordo si spegne prima di essere tagliata.
    let luce = ((0.42 + 0.58 * k) * ((1.7 - lontana) / 0.7).clamp(0.0, 1.0) * 255.0) as u8;
    let x = if segno == Segno::Niente { LEFT } else { PAROLE_X };
    let (icona, tratto) = (32.0 + 48.0 * k, 2.6 + 3.4 * k);
    match segno {
        Segno::Niente => {}
        Segno::Menu(icon) => draw_menu_icon(painter, icon, SEGNO_X, y, icona, tratto, luce, 255),
        Segno::Glifo(glyph) => stroke::draw_glyph_stroked(painter, glyph, SEGNO_X, y, icona, tratto, luce),
        Segno::Cerchio(fatto) => {
            let r = icona * 0.42;
            painter.stroke_circle(SEGNO_X, y, r, tratto, luce, 255);
            if fatto {
                spunta(painter, SEGNO_X, y, r, tratto, luce, 1.0);
            }
        }
    }
    let largo = RIGHT - x;
    // Quanto grande può essere la parola da scelta: la stessa misura per tutto il viaggio, così cresce liscia.
    let giusta = largo / grande::larga(parola, Cifre::Alte, 1.0).max(0.01);
    if giusta < DUE_RIGHE {
        // Lunga: di passaggio è una riga tagliata, arrivando al centro si apre su due righe intere, o tre. La prima riga è
        // sempre la stessa che cresce, e le altre si accendono sotto: niente si spegne per strada.
        let apre = ((k - 0.3) / 0.35).clamp(0.0, 1.0);
        if apre <= 0.0 {
            riga(painter, parola, x, y + ALTRA * 0.5, ALTRA, largo, luce, TextAlign::Left);
            return;
        }
        // In tutto non più di quanto lasciano libero le voci vicine.
        let (grande, sotto) = if valore.is_empty() { (37.0, 0.0) } else { (32.0, 29.0) };
        let due = grande::misura(parola, largo, grande, 25.0, 2);
        // Su due righe non ci sta: tre, più piccole.
        let h = if grande::a_capo(parola, due, largo, |_, _| {}) <= 2 { due } else { grande::misura(parola, largo, 25.0, PICCOLA, 3) };
        let tutte = grande::a_capo(parola, h, largo, |_, _| {});
        let quante = tutte.min(3);
        // Se alla fine una riga basta, il valore è grande come sotto le altre voci.
        let (sotto, piccolo) = if quante == 1 && !valore.is_empty() { (40.0, NORMALE - 2.0) } else { (sotto, PICCOLA - 2.0) };
        let intero = h + (quante as f32 - 1.0) * h * RIGA + sotto;
        let fra = |da: f32, a: f32| da + (a - da) * apre;
        let (ora, prima) = (fra(ALTRA.min(h), h), fra(y + ALTRA * 0.5, y - intero * 0.5 + h));
        let sale = (luce as f32 * apre) as u8;
        grande::a_capo(parola, h, largo, |n, parole| {
            if n >= quante {
                return;
            }
            let (base, luce) = (prima + n as f32 * ora * RIGA, if n == 0 { luce } else { sale });
            if n + 1 == quante && tutte > quante {
                let mut ultima = String::<160>::new();
                let _ = ultima.push_str(parole);
                let _ = ultima.push('\u{2026}');
                riga(painter, &ultima, x, base, ora, largo, luce, TextAlign::Left);
            } else {
                painter.draw_big(parole, x, base, ora, Cifre::Alte, luce, 255, TextAlign::Left);
            }
        });
        riga(painter, valore, x, y + intero * 0.5, piccolo, largo, (MEDIA as f32 * apre) as u8, TextAlign::Left);
        return;
    }
    let piena = giusta.min(SCELTA);
    let mut h = ALTRA.min(piena) + (piena - ALTRA.min(piena)) * k;
    let mut base = y + h * 0.5;
    if !valore.is_empty() {
        h = h.min(ALTRA + (62.0 - ALTRA) * k);
        base = y + h * 0.5 - 20.0 * k;
        if k > 0.5 {
            let luce = ((k - 0.5) * 2.0 * MEDIA as f32) as u8;
            riga(painter, valore, x, base + 44.0, NORMALE - 2.0, largo, luce, TextAlign::Left);
        }
    }
    riga(painter, parola, x, base, h, largo, luce, TextAlign::Left);
}

/// Una voce col suo valore che si apre per cambiarlo: la parola sale e si fa piccola, il valore prende la lente. `t` va da 0,
/// la voce scelta di [`voce`], a 1; `quanto` è la barra sotto, per quello che si misura.
pub fn aperta<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, t: f32, icon: MenuIcon, parola: &str, valore: &str, quanto: Option<f32>) {
    let fra = |da: f32, a: f32| da + (a - da) * t.clamp(0.0, 1.0);
    let largo = RIGHT - PAROLE_X;
    let sta = |testo: &str| largo / grande::larga(testo, Cifre::Alte, 1.0).max(0.01);
    draw_menu_icon(painter, icon, SEGNO_X, MID_Y, 80.0, 6.0, PIENA, 255);
    let scelta = sta(parola).min(62.0);
    let base = MID_Y + scelta * 0.5 - 20.0;
    riga(painter, parola, PAROLE_X, fra(base, 46.0), fra(scelta, PICCOLA + 3.0), largo, fra(PIENA as f32, MEDIA as f32) as u8, TextAlign::Left);
    let grande = sta(valore).min(96.0);
    let sotto = MID_Y + 12.0 + grande * 0.5;
    riga(painter, valore, PAROLE_X, fra(base + 44.0, sotto), fra(NORMALE - 2.0, grande), largo, fra(MEDIA as f32, PIENA as f32) as u8, TextAlign::Left);
    if let Some(quanto) = quanto {
        painter.with_opacity(t.clamp(0.0, 1.0), |painter| avanzamento(painter, PAROLE_X, 194.0, largo, quanto));
    }
}

/// La spunta che si disegna da sola, dentro un cerchio di raggio `r`.
pub fn spunta<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, x: f32, y: f32, r: f32, tratto: f32, luce: u8, quanta: f32) {
    let (a, b, c) = ((x - r * 0.45, y + r * 0.02), (x - r * 0.1, y + r * 0.38), (x + r * 0.5, y - r * 0.36));
    let (corta, lunga) = (0.36, 0.64);
    let q = quanta.clamp(0.0, 1.0);
    let fra = |da: (f32, f32), a: (f32, f32), t: f32| (da.0 + (a.0 - da.0) * t, da.1 + (a.1 - da.1) * t);
    if q <= 0.0 {
        return;
    }
    let primo = fra(a, b, (q / corta).min(1.0));
    painter.stroke_line(a.0, a.1, primo.0, primo.1, tratto, true, luce, 255);
    if q > corta {
        let fine = fra(b, c, (q - corta) / lunga);
        painter.stroke_line(b.0, b.1, fine.0, fine.1, tratto, true, luce, 255);
    }
}

/// L'ora, alta `h` e poggiata su `base`. Quando cambia un minuto la cifra vecchia sale e quella nuova arriva da sotto,
/// ferma dove non cambia niente. Dà la larghezza.
#[allow(clippy::too_many_arguments)]
pub fn ora<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, come: ClockFrame, prima: &str, adesso: &str, x: f32, base: f32, h: f32, luce: u8) -> f32 {
    let cifre = cifre();
    let ClockFrame::Roll(giro) = come else {
        return painter.draw_big(adesso, x, base, h, cifre, luce, 255, TextAlign::Left);
    };
    let largo = grande::larga(adesso, cifre, h);
    if prima.len() != adesso.len() {
        return painter.draw_big(adesso, x, base, h, cifre, luce, 255, TextAlign::Left);
    }
    // Le molle danno lo scatto per una cifra piccola: qui la strada è un terzo dell'altezza.
    let strada = h / 3.0 / crate::motion::TRAVEL_PX;
    for ((i, vecchia), nuova) in prima.char_indices().zip(adesso.chars()) {
        let sx = x + grande::larga(&adesso[..i], cifre, h);
        let mut b = [0u8; 4];
        if vecchia == nuova {
            painter.draw_big(nuova.encode_utf8(&mut b), sx, base, h, cifre, luce, 255, TextAlign::Left);
        } else {
            painter.draw_big(vecchia.encode_utf8(&mut b), sx, base + giro.old_dy * strada, h, cifre, luce, (giro.old_alpha.clamp(0.0, 1.0) * 255.0) as u8, TextAlign::Left);
            painter.draw_big(nuova.encode_utf8(&mut b), sx, base + giro.new_dy * strada, h, cifre, luce, (giro.new_alpha.clamp(0.0, 1.0) * 255.0) as u8, TextAlign::Left);
        }
    }
    largo
}

/// Quanto manca, o a che punto si è: una riga piena sopra una spenta, in fondo.
pub fn avanzamento<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, x: f32, y: f32, largo: f32, quanto: f32) {
    painter.fill_rect(RectF::new(x, y, largo, 4.0), 2.0, luma::SUBTLE, 255);
    let pieno = largo * quanto.clamp(0.0, 1.0);
    if pieno > 0.0 {
        painter.fill_rect(RectF::new(x, y, pieno.max(4.0), 4.0), 2.0, PIENA, 255);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn si_taglia_solo_quello_che_non_ci_sta() {
        assert_eq!(taglia::<64>("Dentista", 30.0, 500.0).as_str(), "Dentista");
        let corta = taglia::<64>("Riunione con tutti quelli del secondo piano", 30.0, 200.0);
        assert!(corta == "Riunione\u{2026}" && grande::larga(&corta, Cifre::Alte, 30.0) <= 200.0, "{corta}");
        let stretta = taglia::<12>("perché così lungo", 30.0, 9999.0);
        assert!(stretta.len() <= 12 && stretta.ends_with('\u{2026}'), "{stretta}");
    }

    #[test]
    fn le_cifre_cambiano_una_volta_sola() {
        assert!(usa_cifre(1) && !usa_cifre(1) && cifre() == Cifre::Piene);
        assert!(usa_cifre(9) && cifre() == Cifre::Tonde);
        assert!(usa_cifre(0) && cifre() == Cifre::Alte);
    }
}
