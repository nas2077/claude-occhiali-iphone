//! What is beside the resting dashboard when "Look around" is on: counting what there is, the
//! words of each side page, and drawing them and the marks at the edge of home. Where the view
//! is, is decided in `look`.

use super::*;
use crate::look::{Context, Page};
use io_local_ui::stroke::{self, Glyph, tier};

/// The width of the lens: the pages sit this far apart.
pub(crate) const PAGE_W: f32 = 540.0;

fn text(field: u8) -> &'static str {
    board().text(field).unwrap_or("")
}

/// What there is to show now.
pub(crate) fn context(sys: &SystemSnapshot) -> Context {
    let board = board();
    let now = sys.hour as u16 * 60 + sys.minute as u16;
    Context {
        timer: board.timer(uptime_ms()).is_some(),
        soon: home::coming(board, now).next().is_some_and(|event| event.start <= now + 60),
        events: home::coming(board, now).count().min(255) as u8,
        todos: board.todos().len().min(255) as u8,
        card: board.newest_card().is_some(),
        answer: !text(FIELD_LAST_ANSWER).is_empty(),
        unread: board.unread().min(255) as u8,
    }
}

fn row(lines: &mut Vec<Line, BODY_LINES>, words: &str, tone: Tone, measure: &dyn Fn(&str) -> f32) {
    let mut line = Line { tone, ..Line::default() };
    fit(&mut line.text, words, measure);
    let _ = lines.push(line);
}

/// The words of a side page. The bottom line says what a press does there, if anything.
pub(crate) fn screen(page: Page, sys: &SystemSnapshot, measure: &dyn Fn(&str) -> f32) -> Screen {
    use core::fmt::Write;
    let board = board();
    let now = sys.hour as u16 * 60 + sys.minute as u16;
    let mut screen = Screen::default();
    let mut words = String::<160>::new();
    match page {
        Page::Today => {
            push_clipped(&mut screen.header, "OGGI");
            if let Some((left, label, count)) = board.timer(uptime_ms()) {
                let _ = match (left / 3600, left / 60 % 60, left % 60) {
                    (0, minutes, seconds) => write!(words, "Timer {}:{:02}", minutes, seconds),
                    (hours, minutes, seconds) => write!(words, "Timer {}:{:02}:{:02}", hours, minutes, seconds),
                };
                if !label.is_empty() {
                    let _ = write!(words, " - {}", label);
                }
                if count > 1 {
                    let _ = write!(words, " (+{} altri)", count - 1);
                }
                row(&mut screen.lines, &words, Tone::Bright, measure);
            }
            for home::Event { start, end, title, .. } in home::coming(board, now) {
                if screen.lines.is_full() {
                    break;
                }
                words.clear();
                if start <= now {
                    let _ = words.push_str("Ora - ");
                    let _ = words.push_str(title);
                    let _ = words.push_str(" - finisce tra ");
                    home::span_words(end - now, &mut words);
                    row(&mut screen.lines, &words, Tone::Bright, measure);
                } else {
                    home::clock_words(start, true, &mut words);
                    let _ = words.push_str(" - ");
                    let _ = words.push_str(title);
                    row(&mut screen.lines, &words, Tone::Normal, measure);
                }
            }
            if screen.lines.is_empty() {
                row(&mut screen.lines, "Per oggi basta.", Tone::Dim, measure);
            }
        }
        Page::Todos => {
            let _ = write!(screen.header, "COSE DA FARE - {}", board.todos().len());
            for todo in board.todos().iter().take(BODY_LINES) {
                words.clear();
                let _ = words.push_str(&todo.title);
                if !todo.due.is_empty() {
                    let _ = words.push_str(" - ");
                    italiano::due(&todo.due, &mut words);
                }
                row(&mut screen.lines, &words, Tone::Normal, measure);
            }
            push_clipped(&mut screen.footer, "Premi: apri");
        }
        Page::Card => {
            let (kind, card) = board.newest_card().unwrap_or((LiveKind::Card, String::new()));
            push_clipped(
                &mut screen.header,
                match kind {
                    LiveKind::Task => "DA FARE",
                    LiveKind::Reminder => "PROMEMORIA",
                    _ => "ULTIMA SCHEDA",
                },
            );
            wrap(&mut screen.lines, &card, Tone::Bright, BODY_LINES, measure);
            push_clipped(&mut screen.footer, "Premi: tutte le schede");
        }
        Page::Answer => {
            push_clipped(&mut screen.header, "RISPOSTA");
            wrap(&mut screen.lines, text(FIELD_LAST_QUESTION), Tone::Dim, 1, measure);
            wrap(&mut screen.lines, text(FIELD_LAST_ANSWER), Tone::Normal, BODY_LINES, measure);
            push_clipped(&mut screen.footer, "Premi: chiedi ancora");
        }
        Page::Notices => {
            let unread = board.unread();
            let _ = write!(screen.header, "{} NUOVE", unread);
            for notice in board.notices().iter().take(unread.clamp(1, BODY_LINES)) {
                words.clear();
                for part in [notice.app.as_str(), notice.from.as_str()] {
                    if !part.is_empty() {
                        let _ = words.push_str(part);
                        let _ = words.push_str(": ");
                    }
                }
                let _ = words.push_str(&notice.body);
                row(&mut screen.lines, &words, Tone::Normal, measure);
            }
            push_clipped(&mut screen.footer, "Premi: apri");
        }
        // Drawn from its own layout, not from lines of words.
        Page::Made => {}
    }
    screen
}

/// I segni ai due bordi della Home: solo quando la testa va da quella parte, o quando a destra è appena arrivata una
/// scheda (`landed`). A riposo la Home è una cosa sola.
pub(crate) fn draw_edges<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, pages: [Option<Page>; 2], named: [bool; 2], landed: f32) {
    for (at, x, chevron) in [(0usize, 8.0f32, Glyph::ChevLeft), (1, PAGE_W - 8.0, Glyph::ChevRight)] {
        let arrivata = if at == 1 { landed.clamp(0.0, 1.0) } else { 0.0 };
        let luce = if named[at] { 1.0 } else { arrivata };
        if pages[at].is_some() && luce > 0.0 {
            stroke::draw_glyph_stroked(painter, chevron, x, 110.0, 26.0, 4.0, (tier::PEAK as f32 * luce) as u8);
        }
    }
}
