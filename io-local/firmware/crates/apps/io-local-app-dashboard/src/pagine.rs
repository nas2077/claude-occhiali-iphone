//! Le pagine del cruscotto in stile StandBy (vedi `io_local_ui::standby`): gli elenchi sono rulli, i testi riempiono la
//! lente. Cosa dire lo decidono `compose` e la bacheca; qui si decide solo dove e quanto grande.

use super::*;
use io_local_ui::motion::ListeningMark;
use io_local_ui::standby::{self, LEFT, LIEVE, MEDIA, PICCOLA, PIENA, RIGHT, Segno};
use io_local_ui::stroke::{self, Glyph};

const LARGO: f32 = RIGHT - LEFT;
/// La base della riga piccola in alto, e di quella in basso.
const ALTO: f32 = 36.0;
const BASSO: f32 = 206.0;

/// La riga piccola in alto: di cosa si parla.
fn sopra<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, parole: &str, largo: f32) {
    standby::riga(painter, parole, LEFT, ALTO, PICCOLA, largo, MEDIA, TextAlign::Left);
}

fn sotto<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, parole: &str) {
    standby::riga(painter, parole, LEFT, BASSO, PICCOLA, LARGO, MEDIA, TextAlign::Left);
}

/// Una frase sola, grande, al centro dell'altezza: quando non c'è altro da dire.
fn frase<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, segno: Segno, parole: &str) {
    standby::voce(painter, 0.0, segno, parole, "");
}

/// Quello che gli occhiali o il telefono dicono per un momento: copre il fondo da `da` in giù, e poi se ne va. I testi
/// gli fanno posto (vedi `Intorno`): una riga coperta a metà non si legge.
pub(crate) fn avviso<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, parole: &str, da: f32) {
    if parole.is_empty() {
        return;
    }
    painter.fill_rect(RectF::new(0.0, da, 540.0, 240.0 - da), 0.0, 0, 255);
    standby::riga(painter, parole, LEFT, BASSO, PICCOLA + 1.0, LARGO, PIENA, TextAlign::Left);
}

/// Dove comincia l'avviso sulle pagine, e in cammino, dove sopra c'è una riga in più.
pub(crate) const AVVISO: f32 = BASSO - PICCOLA - 12.0;
pub(crate) const AVVISO_STRADA: f32 = 180.0;

/// Quello che sta attorno a una pagina e le toglie posto: l'angolo in alto a destra, largo così, e l'avviso in fondo.
#[derive(Clone, Copy)]
struct Intorno {
    angolo: f32,
    avviso: bool,
}

impl Intorno {
    /// Il posto delle parole: sotto la riga in alto, sopra quella in basso, se ci sono.
    fn posto(self, sopra: bool, sotto: bool) -> RectF {
        let alto = if sopra || self.angolo > 0.0 { ALTO + 18.0 } else { 20.0 };
        RectF::from_min_max(LEFT, alto, RIGHT, if sotto || self.avviso { BASSO - PICCOLA - 14.0 } else { 204.0 })
    }
}

/// In alto a destra, solo quando serve: il timer che corre, e che il telefono non sta ascoltando.
fn nell_angolo(timer: &str, sys: &SystemSnapshot) -> Option<(Glyph, String<16>)> {
    use core::fmt::Write;
    let mut parole = String::<16>::new();
    let segno = if let Some((minuti, _)) = board().paused(sys.hour as u16 * 60 + sys.minute as u16) {
        let _ = write!(parole, "{minuti} min");
        Glyph::Pause
    } else if let Some(resta) = timer.strip_prefix("TIMER ") {
        push_clipped(&mut parole, resta);
        Glyph::Timer
    } else {
        return None;
    };
    Some((segno, parole))
}

fn angolo<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, segno: Glyph, parole: &str) {
    let largo = standby::riga(painter, parole, RIGHT, ALTO, PICCOLA, 120.0, PIENA, TextAlign::Right);
    stroke::draw_glyph_stroked(painter, segno, RIGHT - largo - 18.0, ALTO - 10.0, 22.0, 2.4, PIENA);
}

/// Gli impegni che restano, uno per riga: l'ora allineata a sinistra, poi cosa. Quello di adesso è pieno.
fn impegni<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, sys: &SystemSnapshot, intorno: Intorno) {
    use core::fmt::Write;
    let now = sys.hour as u16 * 60 + sys.minute as u16;
    let quanti = home::coming(board(), now).count().min(3);
    if quanti == 0 {
        return frase(painter, Segno::Glifo(Glyph::Calendar), "Per oggi basta");
    }
    // Uno riempie la lente, tre se la dividono.
    let (h, passo) = match quanti {
        1 => (60.0, 0.0),
        2 => (44.0, 84.0),
        _ if intorno.avviso => (32.0, 52.0),
        _ => (34.0, 60.0),
    };
    let mezzo = if intorno.avviso { (AVVISO + 6.0) * 0.5 } else { 110.0 };
    let prima = mezzo + h * 0.5 - passo * (quanti as f32 - 1.0) * 0.5;
    for (n, home::Event { start, title, .. }) in home::coming(board(), now).take(3).enumerate() {
        let mut ora = String::<8>::new();
        home::clock_words(start, true, &mut ora);
        if start <= now {
            ora.clear();
            let _ = write!(ora, "ora");
        }
        let base = prima + n as f32 * passo;
        let largo = standby_ora(h);
        standby::riga(painter, &ora, LEFT, base, h, largo, if n == 0 { PIENA } else { MEDIA }, TextAlign::Left);
        let angolo = if base - h * 1.35 < ALTO + 6.0 { intorno.angolo } else { 0.0 };
        standby::titolo(painter, title, LEFT + largo + 18.0, base, h, LARGO - largo - 18.0 - angolo, if n == 0 { PIENA } else { MEDIA });
    }
}

/// Quanto è larga la colonna delle ore: la stessa per tutte, così i titoli sono in fila.
fn standby_ora(h: f32) -> f32 {
    io_local_ui::grande::larga("00:00", io_local_ui::grande::Cifre::Alte, h)
}

/// Chi scrive, e quello che dice grande quanto può.
fn notizia<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, notice: &board::Notice, now: u16, intorno: Intorno) {
    let mut ago = String::<16>::new();
    match notice.age_min(now) {
        0 => {}
        DAY_MIN.. => push_clipped(&mut ago, "ieri"),
        minuti => home::span_words(minuti, &mut ago),
    }
    stroke::draw_glyph_stroked(painter, Glyph::Bell, LEFT + 17.0, 36.0, 38.0, 3.4, PIENA);
    let chi = if notice.from.is_empty() { notice.app.as_str() } else { notice.from.as_str() };
    // Quant'è passato, se l'angolo è libero.
    let destra = if intorno.angolo > 0.0 { intorno.angolo } else { standby::riga(painter, &ago, RIGHT, 52.0, PICCOLA, 120.0, LIEVE, TextAlign::Right) };
    standby::messaggio_fra(painter, chi, &notice.body, destra, if intorno.avviso { AVVISO - 6.0 } else { 206.0 });
}

/// La domanda, piccola, e la risposta grande quanto può.
fn risposta<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, domanda: &str, risposta: &str, intorno: Intorno) {
    sopra(painter, domanda, LARGO - intorno.angolo);
    standby::testo(painter, risposta, intorno.posto(!domanda.is_empty(), false), 84.0, 17.0, PIENA);
}

/// Quello che si dice, con l'ultima frase grande e quella di prima piccola sopra.
fn dal_vivo<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, lines: &[LiveLine], rewound_s: u32, intorno: Intorno) {
    let fine = lines.len();
    let da = board::card_start(lines, fine - 1);
    let ultima = board::joined::<{ board::CARD_BYTES }>(&lines[da..fine]);
    let kind = lines[da].kind;
    let mut back = String::<16>::new();
    if rewound_s > 0 {
        live::span_words(rewound_s, &mut back);
    }
    if da > 0 {
        let destra = io_local_ui::grande::larga(&back, io_local_ui::grande::Cifre::Alte, PICCOLA) + 20.0;
        standby::riga(painter, &lines[da - 1].text, LEFT, ALTO, PICCOLA, LARGO - destra - intorno.angolo, LIEVE, TextAlign::Left);
    }
    let mut dove = intorno.posto(true, rewound_s > 0);
    let segno = match kind {
        LiveKind::Heard => None,
        LiveKind::Task => Some(Glyph::Todo),
        LiveKind::Reminder => Some(Glyph::Bell),
        _ => Some(Glyph::Spark),
    };
    if let Some(segno) = segno {
        stroke::draw_glyph_stroked(painter, segno, LEFT + 20.0, dove.y + 24.0, 40.0, 3.6, PIENA);
        dove = RectF::from_min_max(LEFT + 56.0, dove.y, RIGHT, dove.y + dove.h);
    }
    standby::testo(painter, &ultima, dove, 58.0, 18.0, PIENA);
    if rewound_s > 0 {
        standby::riga(painter, &back, RIGHT - intorno.angolo, ALTO, PICCOLA, 120.0, PIENA, TextAlign::Right);
        standby::avanzamento(painter, LEFT, 202.0, LARGO, 1.0 - (rewound_s as f32 / board::LIVE_KEEP_S as f32).min(1.0));
    } else if intorno.angolo == 0.0 {
        painter.fill_circle(RIGHT - 6.0, ALTO - 9.0, 5.0, PIENA, 255);
    }
}

impl DashboardApp {
    /// Quale voce dell'elenco aperto è scelta.
    pub(crate) fn scelta(&self) -> u8 {
        if self.view == View::Menu { self.menu_at } else { self.at }
    }

    /// Tutte le pagine tranne la Home.
    pub(crate) fn draw_pagina<B: RenderBackend>(&self, painter: &mut StereoPainter<'_, B>, screen: &Screen, sys: &SystemSnapshot) {
        let moves = self.moves.frame(self.policy);
        let board = board();
        let testo = |field| board.text(field).unwrap_or("");
        let now = sys.hour as u16 * 60 + sys.minute as u16;
        let elenco = moves.elenco;
        // Su ogni pagina si vede se il telefono non sta ascoltando, e quanto manca al timer. Non sui rulli, che arrivano
        // fino in cima, né su quello che si sta per mandare.
        let angolo_c_e = nell_angolo(&screen.timer, sys).filter(|_| !matches!(self.view, View::Menu | View::Todos) && self.stage() != Stage::Draft);
        let intorno = Intorno {
            angolo: angolo_c_e.as_ref().map_or(0.0, |(_, parole)| io_local_ui::grande::larga(parole, io_local_ui::grande::Cifre::Alte, PICCOLA) + 44.0),
            avviso: !screen.avviso.is_empty(),
        };
        if let Some((segno, parole)) = &angolo_c_e {
            angolo(painter, *segno, parole);
        }
        // Una pagina intera per voce: scorrono una sopra l'altra come il rullo.
        let pagine = |quante: usize| (0..quante).map(move |n| (n, (n as f32 - elenco) * 220.0)).filter(|(_, y)| y.abs() < 219.5);
        match (self.stage(), self.view) {
            (Stage::Listening, _) => {
                // Chi ascolta, e sotto tre barre che crescono con la voce: anche in silenzio si vede che è acceso.
                standby::marchio(painter, 66.0, 92.0, 78.0, PIENA, 255);
                let mut bars = moves.bars.unwrap_or([0; 3]);
                for (bar, ferma) in bars.iter_mut().zip([9, 15, 9]) {
                    *bar = (*bar).max(ferma);
                }
                painter.with_layer(io_local_ui::VisualProps::IDENTITY.with_offset(66.0, 170.0).with_scale(2.6), |painter| ListeningMark::draw(painter, bars, 0.0, 0.0, PIENA));
                painter.draw_big("Ti ascolto", 134.0, 152.0, 84.0, io_local_ui::grande::Cifre::Alte, PIENA, 255, TextAlign::Left);
            }
            (Stage::Thinking, _) => frase(painter, Segno::Glifo(Glyph::Spark), "Un attimo"),
            (Stage::Draft, _) => {
                standby::testo(painter, testo(FIELD_DRAFT), intorno.posto(false, true), 66.0, 19.0, PIENA);
                sotto(painter, "Premi per inviare, gira per annullare");
            }
            _ if self.attesa.is_some() => frase(painter, Segno::Glifo(Glyph::Spark), "Un attimo"),
            (_, View::Glance) => {}
            (_, View::Menu) => {
                for (n, line) in screen.lines.iter().enumerate() {
                    let parola = line.text.get(2..).unwrap_or("");
                    let segno = [Glyph::Bell, Glyph::Spark, Glyph::Mic, Glyph::Pause][n.min(3)];
                    standby::voce(painter, n as f32 - elenco, Segno::Glifo(segno), parola, "");
                }
            }
            (_, View::Todos) => {
                let todos = board.todos();
                if todos.is_empty() {
                    frase(painter, Segno::Cerchio(true), "Tutto fatto");
                }
                for (n, todo) in todos.iter().enumerate() {
                    let mut quando = String::<24>::new();
                    italiano::due(&todo.due, &mut quando);
                    let vuoto = if n >= moves.vuoto.0 as usize { moves.vuoto.1 } else { 0.0 };
                    standby::voce(painter, n as f32 - elenco + vuoto, Segno::Cerchio(false), &todo.title, &quando);
                }
            }
            (_, View::Notices) => {
                let notices = board.notices();
                if notices.is_empty() {
                    frase(painter, Segno::Glifo(Glyph::Bell), "Niente di nuovo");
                }
                for (n, y) in pagine(notices.len()) {
                    painter.with_offset(0.0, y, |painter| notizia(painter, &notices[n], now, intorno));
                }
            }
            (_, View::Meetings) => {
                let meetings = board.meetings();
                for (n, y) in pagine(meetings.len() + 1) {
                    painter.with_offset(0.0, y, |painter| match n.checked_sub(1).and_then(|at| meetings.get(at)) {
                        None => impegni(painter, sys, intorno),
                        Some(meeting) => {
                            let cose = self.show_actions && n == self.at as usize;
                            let parole = match (cose, meeting.actions.is_empty()) {
                                (false, _) => meeting.summary.as_str(),
                                (true, true) => "Niente da fare dopo.",
                                (true, false) => meeting.actions.as_str(),
                            };
                            sopra(painter, &meeting.title, LARGO - intorno.angolo);
                            standby::testo(painter, parole, intorno.posto(true, false), 50.0, 17.0, PIENA);
                        }
                    });
                }
            }
            (_, View::Translate) => {
                let detto = testo(FIELD_TRANSLATION);
                if detto.is_empty() {
                    let acceso = board.voice() == Voice::Translating;
                    return frase(painter, Segno::Glifo(Glyph::Mic), if acceso { "Ti traduco" } else { "Premi e traduco" });
                }
                let sentito = testo(FIELD_HEARD);
                standby::testo(painter, detto, intorno.posto(false, !sentito.is_empty()), 84.0, 18.0, PIENA);
                sotto(painter, sentito);
            }
            (_, View::Ask) => match testo(FIELD_LAST_ANSWER) {
                "" => frase(painter, Segno::Glifo(Glyph::Spark), "Chiedi pure"),
                detto => risposta(painter, testo(FIELD_LAST_QUESTION), detto, intorno),
            },
            (_, View::Live) => {
                if let (Some((_, fino)), 0) = (board.paused(now), self.rewind) {
                    let mut quando = String::<24>::new();
                    push_clipped(&mut quando, "fino alle ");
                    home::clock_words(fino, true, &mut quando);
                    return standby::voce(painter, 0.0, Segno::Glifo(Glyph::Pause), "Non ascolto", &quando);
                }
                if board.live().is_empty() {
                    return frase(painter, Segno::Glifo(Glyph::Mic), "Ti ascolto");
                }
                dal_vivo(painter, self.live_lines(), self.rewound_s(), intorno);
            }
        }
    }

    /// Una pagina accanto alla Home, con «guardati intorno».
    pub(crate) fn draw_accanto<B: RenderBackend>(&self, painter: &mut StereoPainter<'_, B>, page: look::Page, sys: &SystemSnapshot) {
        let board = board();
        let testo = |field| board.text(field).unwrap_or("");
        let intorno = Intorno { angolo: 0.0, avviso: false };
        match page {
            look::Page::Today => impegni(painter, sys, intorno),
            look::Page::Todos => {
                for (n, todo) in board.todos().iter().take(2).enumerate() {
                    let mut quando = String::<24>::new();
                    italiano::due(&todo.due, &mut quando);
                    standby::voce(painter, n as f32, Segno::Cerchio(false), &todo.title, &quando);
                }
            }
            look::Page::Card => {
                let (kind, card) = board.newest_card().unwrap_or((LiveKind::Card, String::new()));
                let segno = if kind == LiveKind::Reminder { Glyph::Bell } else if kind == LiveKind::Task { Glyph::Todo } else { Glyph::Spark };
                stroke::draw_glyph_stroked(painter, segno, LEFT + 20.0, 44.0, 40.0, 3.6, PIENA);
                standby::testo(painter, &card, RectF::from_min_max(LEFT + 56.0, 20.0, RIGHT, 204.0), 66.0, 18.0, PIENA);
            }
            look::Page::Answer => risposta(painter, testo(FIELD_LAST_QUESTION), testo(FIELD_LAST_ANSWER), intorno),
            look::Page::Notices => {
                if let Some(notice) = board.notices().first() {
                    notizia(painter, notice, sys.hour as u16 * 60 + sys.minute as u16, intorno);
                }
            }
            look::Page::Made => {}
        }
    }
}

/// Fin qui la freccia prende il posto della mappa: è il momento di girare, non di orientarsi.
const VICINO_M: f32 = 500.0;

/// I metri scritti dal telefono: «450 m», «1,2 km».
fn metri(detto: &str) -> Option<f32> {
    let (numero, unita) = detto.trim().split_once([' ', '\u{a0}'])?;
    let mut n = 0.0f32;
    let mut decimale = 0.0f32;
    for c in numero.chars() {
        match c {
            '0'..='9' if decimale > 0.0 => {
                n += (c as u8 - b'0') as f32 * decimale;
                decimale *= 0.1;
            }
            '0'..='9' => n = n * 10.0 + (c as u8 - b'0') as f32,
            ',' | '.' => decimale = 0.1,
            _ => return None,
        }
    }
    Some(if unita.starts_with('k') { n * 1000.0 } else { n })
}

/// La strada: vicino alla svolta una freccia grande quanto la lente e quanto manca; lontano, le vie intorno.
pub(crate) fn draw_strada<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, swept: f32, arrow: Option<f32>, timer: &str) {
    let timer = timer.strip_prefix("TIMER ").unwrap_or(timer);
    let board = board();
    let mut parts = board.nav().split('\u{1f}');
    let mut part = || parts.next().unwrap_or("");
    let (distance, instruction, totals, _then, destination, turn) = (part(), part(), part(), part(), part(), part());
    let vicino = arrow.is_some() || board.route().len() < 2 || metri(distance).is_none_or(|m| m <= VICINO_M);
    let (numero, unita) = distance.trim().split_once([' ', '\u{a0}']).unwrap_or((distance, ""));
    let arrivo = if turn == "arrive" && instruction.is_empty() { destination } else { instruction };
    if vicino {
        match arrow {
            Some(deg) => draw_walking_arrow(painter, 88.0, 96.0, deg, 5.2),
            None => draw_turn(painter, 88.0, 96.0, turn, swept, 5.2),
        }
        let largo = painter.draw_big(numero, 178.0, 128.0, 104.0, standby::cifre(), PIENA, 255, TextAlign::Left);
        standby::riga(painter, unita, 190.0 + largo, 128.0, 34.0, 80.0, MEDIA, TextAlign::Left);
        // Sotto la freccia: accanto ai metri non c'è posto, con le cifre larghe.
        standby::riga(painter, timer, LEFT, BASSO, PICCOLA, 150.0, MEDIA, TextAlign::Left);
        standby::testo(painter, arrivo, RectF::from_min_max(178.0, 148.0, RIGHT, 178.0), 27.0, 27.0, PIENA);
        standby::riga(painter, totals, 178.0, BASSO, PICCOLA, RIGHT - 178.0, MEDIA, TextAlign::Left);
    } else {
        draw_mappa(painter, RectF::new(0.0, 0.0, 300.0, 220.0));
        draw_turn(painter, 338.0, 42.0, turn, swept, 1.8);
        let largo = painter.draw_big(numero, 318.0, 134.0, 54.0, standby::cifre(), PIENA, 255, TextAlign::Left);
        standby::riga(painter, unita, 326.0 + largo, 134.0, 26.0, 70.0, MEDIA, TextAlign::Left);
        standby::riga(painter, timer, RIGHT, 45.0, PICCOLA, 120.0, MEDIA, TextAlign::Right);
        standby::riga(painter, arrivo, 318.0, 170.0, PICCOLA + 1.0, RIGHT - 318.0, PIENA, TextAlign::Left);
        // Tutto non ci sta: si tiene la fine, che è quando si arriva.
        let mut resto = totals;
        while io_local_ui::grande::larga(resto, io_local_ui::grande::Cifre::Alte, PICCOLA - 2.0) > RIGHT - 318.0
            && let Some((_, dopo)) = resto.split_once(" - ")
        {
            resto = dopo;
        }
        standby::riga(painter, resto, 318.0, BASSO, PICCOLA - 2.0, RIGHT - 318.0, MEDIA, TextAlign::Left);
    }
}

/// Le vie intorno, con il davanti in alto e la strada da fare piena.
fn draw_mappa<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, panel: RectF) {
    let board = board();
    let (cx, cy) = (panel.x + panel.w * 0.5, panel.y + panel.h * 0.74);
    let pose = board.pose().unwrap_or(board::Pose { at: (128, 128), cos: 127, sin: 0 });
    painter.with_clip(panel, |painter| {
        let mut line = [(0.0f32, 0.0f32); board::MAX_ROUTE_POINTS];
        let mut drawn = board.route().len();
        for road in board.roads() {
            let count = road.points.len();
            let mut seen = false;
            for (slot, point) in line.iter_mut().zip(road.points.iter()) {
                *slot = on_lens(*point, pose, cx, cy);
                seen |= panel.contains(slot.0, slot.1);
            }
            // A road with no point on the panel is nearly always off it; skipping those keeps the
            // drawing list short.
            if seen && count >= 2 && drawn + count <= MAP_POINT_BUDGET {
                drawn += count;
                let width = if road.kind == 0 { 4.0 } else if road.kind == 1 { 3.0 } else { 2.0 };
                painter.stroke_polyline(&line[..count], width, false, luma::SUBTLE, 255);
            }
        }
        let route = board.route();
        for (slot, point) in line.iter_mut().zip(route.iter()) {
            *slot = on_lens(*point, pose, cx, cy);
        }
        if route.len() >= 2 {
            painter.stroke_polyline(&line[..route.len()], 7.0, false, PIENA, 255);
        }
        painter.fill_circle(cx, cy, 15.0, 0, 255);
        painter.fill_poly(&[(cx, cy - 13.0), (cx - 9.0, cy + 9.0), (cx, cy + 4.0), (cx + 9.0, cy + 9.0)], PIENA, 255);
    });
}

#[cfg(test)]
mod prove {
    use super::metri;

    #[test]
    fn i_metri_del_telefono_si_leggono() {
        assert_eq!((metri("450 m"), metri("ora"), metri("2 km")), (Some(450.0), None, Some(2000.0)));
        assert!((metri("1,2 km").unwrap() - 1200.0).abs() < 0.5);
    }
}
