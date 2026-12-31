//! Le pagine oltre la Home, in stile StandBy (vedi `io_local_ui::standby`): gli elenchi sono rulli, i testi hanno una misura
//! sola. Cosa dire lo decidono la bacheca e l'app; qui si decide solo dove sta.

use core::fmt::Write;

use super::*;
use io_local_ui::grande::{self, Cifre};
use io_local_ui::standby::{self, CORPO, LEFT, LIEVE, MEDIA, PICCOLA, PIENA, RIGHT, Segno};
use io_local_ui::stroke::{self, Glyph};

const LARGO: f32 = RIGHT - LEFT;
/// La base della riga in alto, il titolo della pagina, e di quella in fondo.
const ALTO: f32 = 34.0;
pub(crate) const BASSO: f32 = 207.0;
/// I titoli, e il testo da leggere a lungo.
const TITOLO: f32 = 18.0;
const LUNGO: f32 = 17.0;
const PASSO_LUNGO: f32 = 26.0;
/// Da dove comincia quello che c'è sotto il titolo.
const SOTTO: f32 = 48.0;

/// Il calendario: quanti impegni si vedono insieme, e dove finisce la loro colonna. A destra c'è il mese.
pub(crate) const RIGHE_GIORNO: usize = 5;
const GIORNO_X: f32 = 326.0;
/// Quante righe di un momento del Life Log si vedono insieme.
pub(crate) const RIGHE_MOMENTO: usize = 6;

/// Quello che gli occhiali o il telefono dicono per un momento: copre il fondo da `da` in giù, e poi se ne va.
pub(crate) fn avviso<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, parole: &str, da: f32) {
    if parole.is_empty() {
        return;
    }
    painter.fill_rect(RectF::from_min_max(0.0, da, 540.0, 240.0), 0.0, 0, 255);
    standby::riga(painter, parole, LEFT, BASSO, PICCOLA, LARGO, PIENA, TextAlign::Left);
}

/// Il titolo della pagina in alto a sinistra, e quello che lo accompagna subito dopo.
fn testata<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, titolo: &str, accanto: &str, fino: f32) {
    let largo = standby::riga(painter, titolo, LEFT, ALTO, TITOLO, fino - LEFT, PIENA, TextAlign::Left);
    standby::riga(painter, accanto, LEFT + largo + 12.0, ALTO, PICCOLA - 1.0, fino - LEFT - largo - 12.0, LIEVE, TextAlign::Left);
}

/// In alto a destra, solo quando serve: che il telefono non sta ascoltando, o il timer che corre. Dà quanto occupa.
fn angolo<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, sys: &SystemSnapshot) -> f32 {
    let mut parole = String::<16>::new();
    let segno = if let Some((minuti, _)) = board().paused(sys.hour as u16 * 60 + sys.minute as u16) {
        let _ = write!(parole, "{minuti} min");
        Glyph::Pause
    } else if let Some((resta, _, quanti)) = board().timer(uptime_ms()) {
        let _ = match (resta / 3600, resta / 60 % 60, resta % 60) {
            (0, minuti, secondi) => write!(parole, "{minuti}:{secondi:02}"),
            (ore, minuti, secondi) => write!(parole, "{ore}:{minuti:02}:{secondi:02}"),
        };
        if quanti > 1 {
            let _ = write!(parole, " +{}", quanti - 1);
        }
        Glyph::Timer
    } else {
        return 0.0;
    };
    let largo = standby::riga(painter, &parole, RIGHT, ALTO, PICCOLA, 120.0, MEDIA, TextAlign::Right);
    stroke::draw_glyph_stroked(painter, segno, RIGHT - largo - 16.0, ALTO - 8.0, 20.0, 2.2, MEDIA);
    largo + 38.0
}

/// Di quante righe può scorrere il calendario.
pub(crate) fn da_scorrere(board: &Board) -> usize {
    home::events(board).count().saturating_sub(RIGHE_GIORNO)
}

/// Da dove comincia: dal primo impegno non ancora finito, se sotto ce ne sono abbastanza.
pub(crate) fn da_dove(board: &Board, now: u16) -> u8 {
    home::events(board).take_while(|event| event.end <= now).count().min(da_scorrere(board)) as u8
}

/// Gli impegni di oggi, l'ora in colonna e poi cosa. Quello di adesso, o il prossimo, è acceso; quelli finiti sono spenti.
fn calendario<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, sys: &SystemSnapshot, elenco: f32) {
    const PASSO: f32 = 32.0;
    let now = sys.hour as u16 * 60 + sys.minute as u16;
    let quanti = home::events(board()).count();
    let mut accanto = String::<24>::new();
    let _ = match quanti {
        0 => Ok(()),
        1 => write!(accanto, "un impegno"),
        n => write!(accanto, "{n} impegni"),
    };
    testata(painter, "Oggi", &accanto, GIORNO_X);
    focus::mese(painter, sys);
    if quanti == 0 {
        standby::riga(painter, "Nessun impegno", LEFT, 76.0, TITOLO, GIORNO_X - LEFT, MEDIA, TextAlign::Left);
        // Il telefono sa anche del primo dei giorni dopo.
        let mut poi = String::<128>::new();
        let detto = board().text(FIELD_NEXT_EVENT).unwrap_or("");
        home::plain(detto.strip_prefix("Next: ").unwrap_or(detto), &mut poi);
        standby::testo(painter, &poi, RectF::from_min_max(LEFT, 92.0, GIORNO_X, 170.0), PICCOLA, PICCOLA, LIEVE);
        return;
    }
    let acceso = home::events(board()).position(|event| event.end > now);
    painter.with_clip(RectF::from_min_max(0.0, SOTTO, GIORNO_X + 8.0, 219.0), |painter| {
        for (n, home::Event { start, end, title, .. }) in home::events(board()).enumerate() {
            let base = 74.0 + (n as f32 - elenco) * PASSO;
            if !(SOTTO..240.0).contains(&base) {
                continue;
            }
            let luce = if Some(n) == acceso { PIENA } else if end <= now { LIEVE } else { MEDIA };
            let mut ora = String::<8>::new();
            if start == 0 && end >= 1439 {
                let _ = ora.push_str("Oggi");
            } else {
                home::clock_words(start, true, &mut ora);
            }
            standby::riga(painter, &ora, LEFT + 46.0, base, PICCOLA, 50.0, luce, TextAlign::Right);
            standby::riga(painter, title, LEFT + 60.0, base, PICCOLA + 1.0, GIORNO_X - LEFT - 60.0, luce, TextAlign::Left);
        }
    });
}

/// Chi scrive, quando, e quello che dice.
fn notizia<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, notice: &board::Notice, now: u16, libero: f32, fondo: f32) {
    let mut ago = String::<16>::new();
    match notice.age_min(now) {
        0 => push_clipped(&mut ago, "adesso"),
        DAY_MIN.. => push_clipped(&mut ago, "ieri"),
        minuti => home::span_words(minuti, &mut ago),
    }
    let (x, y, largo) = standby::SEGNO_MESSAGGIO;
    stroke::draw_glyph_stroked(painter, Glyph::Bell, x, y, largo, 2.4, PIENA);
    let chi = if notice.from.is_empty() { notice.app.as_str() } else { notice.from.as_str() };
    let destra = if libero > 0.0 { libero } else { standby::riga(painter, &ago, RIGHT, 44.0, PICCOLA - 1.0, 120.0, LIEVE, TextAlign::Right) };
    standby::messaggio_fra(painter, chi, &notice.body, destra, fondo);
}

/// Il testo di un momento: cos'è successo, e poi le cose da fare che ne sono uscite.
fn momento(meeting: &MeetingNote, mut riga: impl FnMut(usize, &str, bool)) -> usize {
    let mut n = grande::a_capo(&meeting.summary, LUNGO, LARGO, |i, parole| riga(i, parole, false));
    if !meeting.actions.is_empty() {
        let da = n + usize::from(n > 0);
        riga(da, "Da fare", true);
        n = da + 1 + grande::a_capo(&meeting.actions, LUNGO, LARGO, |i, parole| riga(da + 1 + i, parole, false));
    }
    n
}

pub(crate) fn righe_momento(meeting: &MeetingNote) -> usize {
    momento(meeting, |_, _, _| {})
}

/// Il segno di una frase e dove cominciano le sue parole.
fn segno_frase(kind: LiveKind) -> (Option<Glyph>, f32) {
    match kind {
        LiveKind::Heard => (None, LEFT),
        LiveKind::Task => (Some(Glyph::Todo), LEFT + 30.0),
        LiveKind::Reminder => (Some(Glyph::Bell), LEFT + 30.0),
        _ => (Some(Glyph::Spark), LEFT + 30.0),
    }
}

/// Quanti punti occupano le frasi da `da` a `a`, a capo come si disegnano.
pub(crate) fn alte(lines: &[LiveLine], da: usize, a: usize) -> f32 {
    let altezza = |mut da: usize, a: usize| {
        let mut alta = 0.0;
        while da < a {
            let fine = da + 1 + lines[da + 1..a].iter().take_while(|line| line.kind == LiveKind::More).count();
            let parole = board::joined::<{ board::CARD_BYTES }>(&lines[da..fine]);
            alta += grande::a_capo(&parole, LUNGO, RIGHT - segno_frase(lines[da].kind).1, |_, _| {}) as f32 * PASSO_LUNGO + 6.0;
            da = fine;
        }
        alta
    };
    // Il resto di una scheda va insieme alla sua prima riga.
    let inizio = lines.get(da).map_or(da, |_| board::card_start(lines, da));
    altezza(inizio, a) - altezza(inizio, da)
}

/// Quello che si dice, dal basso: l'ultima frase è accesa, quelle prima salgono e si spengono. Le schede hanno il loro segno.
/// Se ne mostrano `fino`; `spinta` è quanto sono ancora lontane dal loro posto.
fn in_diretta<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, lines: &[LiveLine], fino: usize, fondo: f32, spinta: f32) {
    let frase = |painter: &mut StereoPainter<'_, B>, da: usize, fine: usize, base: f32, dall_alto: bool| -> f32 {
        let parole = board::joined::<{ board::CARD_BYTES }>(&lines[da..fine]);
        let (segno, x) = segno_frase(lines[da].kind);
        let luce = if fine == fino { PIENA } else if segno.is_some() { MEDIA } else { LIEVE };
        let salto = (grande::a_capo(&parole, LUNGO, RIGHT - x, |_, _| {}).max(1) - 1) as f32 * PASSO_LUNGO;
        let prima = if dall_alto { base } else { base - salto };
        grande::a_capo(&parole, LUNGO, RIGHT - x, |n, parole| {
            let y = prima + n as f32 * PASSO_LUNGO;
            if y > SOTTO && y < 236.0 {
                painter.draw_big(parole, x, y, LUNGO, Cifre::Alte, luce, 255, TextAlign::Left);
            }
        });
        if let Some(segno) = segno.filter(|_| prima > SOTTO && prima < 236.0) {
            stroke::draw_glyph_stroked(painter, segno, LEFT + 10.0, prima - LUNGO * 0.5, 20.0, 2.2, luce);
        }
        if dall_alto { base + salto } else { prima }
    };
    painter.with_clip(RectF::from_min_max(0.0, SOTTO, 540.0, if fondo < BASSO { fondo + 8.0 } else { 219.0 }), |painter| {
        // Andando indietro nel tempo quelle dopo escono dal basso.
        let (mut base, mut da) = (fondo + spinta, fino);
        while spinta < 0.0 && da < lines.len() && base < 219.0 {
            let fine = da + 1 + lines[da + 1..].iter().take_while(|line| line.kind == LiveKind::More).count();
            base = frase(painter, da, fine, base + PASSO_LUNGO + 6.0, true);
            da = fine;
        }
        let (mut base, mut fine) = (fondo + spinta, fino);
        while fine > 0 && base > SOTTO {
            let da = board::card_start(lines, fine - 1);
            base = frase(painter, da, fine, base, false) - PASSO_LUNGO - 6.0;
            fine = da;
        }
    });
}

/// "-45 s", "-2 min": quanto si è tornati indietro.
fn indietro(secondi: u32) -> String<16> {
    let mut out = String::new();
    let _ = match (secondi / 60, secondi % 60) {
        (0, s) => write!(out, "{s} s fa"),
        (m, 0) => write!(out, "{m} min fa"),
        (m, s) => write!(out, "{m} min {s} s fa"),
    };
    out
}

impl DashboardApp {
    /// Tutte le pagine tranne la Home.
    pub(crate) fn draw_pagina<B: RenderBackend>(&self, painter: &mut StereoPainter<'_, B>, sys: &SystemSnapshot) {
        let moves = self.moves.frame(self.policy);
        let board = board();
        let testo = |field| board.text(field).unwrap_or("");
        let now = sys.hour as u16 * 60 + sys.minute as u16;
        let elenco = moves.elenco;
        // Con un avviso in fondo i testi finiscono prima.
        let fondo = if self.avviso(sys).is_empty() { BASSO } else { 172.0 };
        match self.view {
            View::Glance => {}
            View::Todos => {
                let todos = board.todos();
                if todos.is_empty() {
                    standby::vuoto(painter, Segno::Cerchio(true), "Tutto fatto", "");
                }
                for (n, todo) in todos.iter().enumerate() {
                    let mut quando = String::<24>::new();
                    italiano::due(&todo.due, &mut quando);
                    let vuoto = if n >= moves.vuoto.0 as usize { moves.vuoto.1 } else { 0.0 };
                    standby::voce(painter, n as f32 - elenco + vuoto, Segno::Cerchio(false), &todo.title, &quando);
                }
            }
            View::Day => calendario(painter, sys, elenco),
            View::Notices => {
                let notices = board.notices();
                if notices.is_empty() {
                    return standby::vuoto(painter, Segno::Glifo(Glyph::Bell), "Nessuna notifica", "");
                }
                let libero = angolo(painter, sys);
                // Una pagina intera per notifica: scorrono una sopra l'altra come il rullo.
                for (n, notice) in notices.iter().enumerate() {
                    let y = (n as f32 - elenco) * 220.0;
                    if y.abs() < 219.5 {
                        painter.with_offset(0.0, y, |painter| notizia(painter, notice, now, libero, fondo));
                    }
                }
            }
            View::Translate => {
                angolo(painter, sys);
                let (detto, sentito) = (testo(FIELD_TRANSLATION), testo(FIELD_HEARD));
                let acceso = board.voice() == Voice::Translating;
                if self.attesa.is_some_and(|(prima, _)| prima != Voice::Translating) || self.traduci_due {
                    return standby::vuoto(painter, Segno::Menu(io_local_ui::MenuIcon::Traduci), "Un attimo", "");
                }
                if !acceso {
                    return standby::vuoto(painter, Segno::Menu(io_local_ui::MenuIcon::Traduci), "Traduzione in pausa", "Premi per riprendere");
                }
                if detto.is_empty() && sentito.is_empty() {
                    return standby::vuoto(painter, Segno::Menu(io_local_ui::MenuIcon::Traduci), "Ti ascolto e traduco", "Premi per fermare");
                }
                // La traduzione, e sotto le parole vere: le ultime, se sono tante.
                standby::testo(painter, detto, RectF::from_min_max(LEFT, 44.0, RIGHT, if sentito.is_empty() { fondo } else { 150.0 }), CORPO, 15.0, PIENA);
                if fondo == BASSO {
                    standby::testo(painter, sentito, RectF::from_min_max(LEFT, 168.0, RIGHT, 208.0), PICCOLA, 13.0, LIEVE);
                }
            }
            View::Live => match (self.in_diretta(), self.momento()) {
                (true, _) => {
                    let libero = angolo(painter, sys);
                    let secondi = self.rewound_s();
                    testata(painter, "In diretta", &if secondi > 0 { indietro(secondi) } else { String::new() }, RIGHT - libero);
                    if let (Some((_, fino)), 0) = (board.paused(now), secondi) {
                        let mut quando = String::<24>::new();
                        push_clipped(&mut quando, "Fino alle ");
                        home::clock_words(fino, true, &mut quando);
                        return standby::vuoto(painter, Segno::Glifo(Glyph::Pause), "Ascolto in pausa", &quando);
                    }
                    if board.live().is_empty() {
                        let mode = testo(FIELD_MODE);
                        let acceso = mode.starts_with("LISTENING") || mode.starts_with("REC");
                        let (parole, sotto) = if acceso { ("Ti ascolto", "Quello che si dice compare qui") } else { ("L’ascolto è spento", "Si accende dall’app sul telefono") };
                        return standby::vuoto(painter, Segno::Glifo(Glyph::Mic), parole, sotto);
                    }
                    in_diretta(painter, board.live(), self.live_lines().len(), self.fondo_diretta(sys), moves.voci);
                    if secondi > 0 {
                        standby::avanzamento(painter, LEFT, 202.0, LARGO, 1.0 - (secondi as f32 / board::LIVE_KEEP_S as f32).min(1.0));
                    } else if libero == 0.0 {
                        painter.fill_circle(RIGHT - 5.0, ALTO - 9.0, 4.0, PIENA, 255);
                    }
                }
                (_, Some(meeting)) => {
                    let mut quando = String::<24>::new();
                    italiano::due(&meeting.when, &mut quando);
                    let largo = standby::riga(painter, &quando, RIGHT, ALTO, PICCOLA - 1.0, 160.0, LIEVE, TextAlign::Right);
                    standby::riga(painter, &meeting.title, LEFT, ALTO, TITOLO, LARGO - largo - 16.0, PIENA, TextAlign::Left);
                    painter.with_clip(RectF::from_min_max(0.0, SOTTO, 540.0, 219.0), |painter| {
                        momento(meeting, |n, parole, titolo| {
                            let base = 74.0 + (n as f32 - elenco) * PASSO_LUNGO;
                            if base > SOTTO && base < 240.0 {
                                painter.draw_big(parole, LEFT, base, LUNGO, Cifre::Alte, if titolo { PIENA } else { MEDIA }, 255, TextAlign::Left);
                            }
                        });
                    });
                }
                _ => {
                    let in_pausa = board.paused(now);
                    standby::voce(painter, -elenco, Segno::Menu(io_local_ui::MenuIcon::Live), "In diretta", if in_pausa.is_some() { "in pausa" } else { "ora" });
                    for (n, meeting) in board.meetings().iter().enumerate() {
                        let mut quando = String::<24>::new();
                        italiano::due(&meeting.when, &mut quando);
                        standby::voce(painter, n as f32 + 1.0 - elenco, Segno::Glifo(Glyph::Calendar), &meeting.title, &quando);
                    }
                    let (parola, valore) = if in_pausa.is_some() { ("Riprendi l’ascolto", "") } else { ("Metti in pausa", "30 min") };
                    let mut resta = String::<16>::new();
                    if let Some((minuti, _)) = in_pausa {
                        let _ = write!(resta, "{minuti} min");
                    }
                    let valore = if resta.is_empty() { valore } else { &resta };
                    standby::voce(painter, board.meetings().len() as f32 + 1.0 - elenco, Segno::Glifo(if in_pausa.is_some() { Glyph::Mic } else { Glyph::Pause }), parola, valore);
                }
            },
        }
    }
}
