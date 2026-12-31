//! Lo stile delle lenti: come le app originali degli occhiali. Scritte piccole e sottili, e solo l'ora è grande.
//!
//! - Un carattere solo ([`crate::grande`]), alto e stretto, e tre luci: piena per la cosa da leggere, media per quello
//!   che la accompagna, bassa per i segni.
//! - Ogni elenco è un rullo di cinque righe tutte uguali: quella scelta sta al centro ed è accesa. Girando si spostano e
//!   cambiano luce, ma mai misura: così le lettere sono sempre quelle già pronte e il rullo resta fluido.
//! - Un testo ha sempre la stessa altezza ([`CORPO`]); si stringe solo se se no non ci sta.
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
pub const PICCOLA: f32 = 16.0;
pub const NORMALE: f32 = 20.0;
/// Quello che si legge: messaggi, schede, traduzioni.
pub const CORPO: f32 = 18.0;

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
    // A punti interi: così il chip l'ha già pronto.
    let lato = if lato >= 8.0 { libm::roundf(lato) } else { lato };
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
/// lo mette chi chiama, al centro di [`SEGNO_MESSAGGIO`].
pub fn messaggio<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, chi: &str, quando: &str, parole: &str) {
    let largo = riga(painter, quando, RIGHT, 44.0, PICCOLA, 120.0, LIEVE, TextAlign::Right);
    messaggio_fra(painter, chi, parole, largo, 206.0);
}

/// Il segno accanto a chi scrive: il centro, e quanto è largo.
pub const SEGNO_MESSAGGIO: (f32, f32, f32) = (LEFT + 11.0, 35.0, 24.0);

/// Lo stesso, lasciando libero `destra` accanto al nome e tutto quello che c'è sotto `fondo`.
pub fn messaggio_fra<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, chi: &str, parole: &str, destra: f32, fondo: f32) {
    riga(painter, chi, LEFT + 34.0, 44.0, PICCOLA + 2.0, RIGHT - LEFT - 50.0 - destra, MEDIA, TextAlign::Left);
    testo(painter, parole, RectF::from_min_max(LEFT, 68.0, RIGHT, fondo), CORPO, 15.0, PIENA);
}

/// Il testo intero dentro `dove`, più grande che può fra `grande` e `piccola`, dall'alto. Dà la misura usata e dove finisce.
pub fn testo<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, testo: &str, dove: RectF, grande: f32, piccola: f32, luce: u8) -> (f32, f32) {
    // Tante lettere grandi non stanno in un fotogramma del chip: oltre questo numero si resta fra quelle già pronte.
    let grande = if testo.chars().count() > TANTE { grande.min(PRONTE_H) } else { grande };
    let righe = |h: f32| (1.0 + (dove.h - h).max(0.0) / (h * RIGA)) as usize;
    let h = grande::misura_in(testo, dove.w, grande, piccola, dove.h.to_bits() | 1, righe);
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

/// Il passo del rullo: cinque righe sulla lente.
pub const PASSO: f32 = 41.0;
/// Quante righe sopra e sotto quella scelta si vedono, e in quanto spazio svaniscono: prima di toccare il bordo.
const VISTE: f32 = 2.0;
const SVANISCE: f32 = 0.35;
/// Una riga lunga si stringe fino a qui, e poi va su due, più piccole perché due voci lunghe di fila non si tocchino.
const STRETTA: f32 = 16.0;
const SU_DUE: f32 = 14.0;
pub const SEGNO_X: f32 = 31.0;
pub const PAROLE_X: f32 = 60.0;
const SEGNO: (f32, f32) = (24.0, 2.4);

/// Quanto una voce a distanza `d` dal centro è quella scelta: 1 al centro, 0 da una voce in là.
pub fn vicina(d: f32) -> f32 {
    (1.0 - libm::fabsf(d)).clamp(0.0, 1.0)
}

/// Una voce del rullo, `d` voci sotto il centro (sopra, se negativo). `valore` sta a destra sulla stessa riga.
pub fn voce<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, d: f32, segno: Segno, parola: &str, valore: &str) {
    let lontana = libm::fabsf(d);
    if lontana >= VISTE + SVANISCE {
        return;
    }
    let k = vicina(d);
    let y = MID_Y + d * PASSO;
    let resta = ((VISTE + SVANISCE - lontana) / SVANISCE).clamp(0.0, 1.0);
    let luce = ((0.44 + 0.56 * k) * resta * 255.0) as u8;
    let x = if segno == Segno::Niente { LEFT } else { PAROLE_X };
    disegna_segno(painter, segno, y, luce);
    // Il valore è più tenue della parola, e le lascia almeno due terzi della riga.
    let destra = if valore.is_empty() {
        RIGHT
    } else {
        let luce = ((0.42 + 0.3 * k) * resta * 255.0) as u8;
        RIGHT - riga(painter, valore, RIGHT, y + STRETTA * 0.5, STRETTA, (RIGHT - x) * 0.4, luce, TextAlign::Right) - 18.0
    };
    parola_in(painter, parola, x, y, destra - x, luce);
}

fn disegna_segno<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, segno: Segno, y: f32, luce: u8) {
    match segno {
        Segno::Niente => {}
        Segno::Menu(icon) => draw_menu_icon(painter, icon, SEGNO_X, y, SEGNO.0, SEGNO.1, luce, 255),
        Segno::Glifo(glyph) => stroke::draw_glyph_stroked(painter, glyph, SEGNO_X, y, SEGNO.0, SEGNO.1, luce),
        Segno::Cerchio(fatto) => {
            painter.stroke_circle(SEGNO_X, y, 10.0, 2.2, luce, 255);
            if fatto {
                spunta(painter, SEGNO_X, y, 10.0, 2.2, luce, 1.0);
            }
        }
    }
}

/// Una parola su una riga alta [`NORMALE`]; se è lunga si stringe, e se ancora non ci sta va su due righe. Non dipende da
/// dove sta la voce: girando non cambia mai.
fn parola_in<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, parola: &str, x: f32, y: f32, largo: f32, luce: u8) {
    let h = libm::floorf(largo / grande::larga(parola, Cifre::Alte, 1.0).max(0.01)).min(NORMALE);
    if h >= STRETTA {
        painter.draw_big(parola, x, y + h * 0.5, h, Cifre::Alte, luce, 255, TextAlign::Left);
        return;
    }
    let intero = SU_DUE * (1.0 + RIGA);
    testo(painter, parola, RectF::new(x, y - intero * 0.5, largo, intero + 0.5), SU_DUE, SU_DUE, luce);
}

/// Una voce col suo valore che si apre per cambiarlo: la parola resta e sale, il valore va sotto, da solo.
/// `t` va da 0, la voce scelta di [`voce`], a 1; `quanto` è la barra sotto, per quello
/// che si misura.
pub fn aperta<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, t: f32, icon: MenuIcon, parola: &str, valore: &str, quanto: Option<f32>) {
    let t = t.clamp(0.0, 1.0);
    let y = MID_Y - 42.0 * t;
    draw_menu_icon(painter, icon, SEGNO_X, y, SEGNO.0, SEGNO.1, PIENA, 255);
    parola_in(painter, parola, PAROLE_X, y, RIGHT - PAROLE_X, (255.0 - (PIENA - MEDIA) as f32 * t) as u8);
    painter.with_opacity(t, |painter| {
        riga(painter, valore, PAROLE_X, MID_Y + 24.0, APERTO, RIGHT - PAROLE_X, PIENA, TextAlign::Left);
        if let Some(quanto) = quanto {
            avanzamento(painter, PAROLE_X, MID_Y + 48.0, RIGHT - PAROLE_X, quanto);
        }
    });
    painter.with_opacity(1.0 - t, |painter| {
        riga(painter, valore, RIGHT, MID_Y + STRETTA * 0.5, STRETTA, 180.0, 184, TextAlign::Right);
    });
}

/// Il valore che si sta cambiando.
const APERTO: f32 = 28.0;

/// Una frase sola quando in una pagina non c'è niente: il segno e le parole, al centro, e sotto cosa fare.
pub fn vuoto<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, segno: Segno, parole: &str, sotto: &str) {
    let y = if sotto.is_empty() { MID_Y } else { MID_Y - 14.0 };
    disegna_segno(painter, segno, y, PIENA);
    parola_in(painter, parole, PAROLE_X, y, RIGHT - PAROLE_X, PIENA);
    riga(painter, sotto, PAROLE_X, y + 34.0, PICCOLA - 1.0, RIGHT - PAROLE_X, MEDIA, TextAlign::Left);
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
