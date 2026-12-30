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

/// Where a side page's words run from and to: the same margins as home.
pub(crate) const SIDE_LEFT: f32 = 56.0;
pub(crate) const SIDE_RIGHT: f32 = 484.0;
/// The size of a side page's words, and of its top and bottom lines.
pub(crate) const SIDE_BODY_SIZE: u8 = 19;
const SIDE_SMALL_SIZE: u8 = 16;

/// A side page, in the look of home: its icon and name, a rule, the words, a rule, and a
/// bottom line that points back the way home is. `side` is -1 for the page on the left.
pub(crate) fn draw_page<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, page: Page, screen: &Screen, side: i8, sys: &SystemSnapshot) {
    stroke::draw_glyph(painter, page_glyph(page), SIDE_LEFT + 10.0, HEADER_Y, 20.0, tier::PEAK);
    painter.draw_text(&screen.header, SIDE_LEFT + 28.0, HEADER_Y, SIDE_SMALL_SIZE, tier::TEXT, 255, TextAlign::Left);
    painter.stroke_line(SIDE_LEFT, RULE_TOP_Y + 2.0, SIDE_RIGHT, RULE_TOP_Y + 2.0, 2.0, false, tier::TRACE, 255);
    painter.stroke_line(SIDE_LEFT, RULE_BOTTOM_Y, SIDE_RIGHT, RULE_BOTTOM_Y, 2.0, false, tier::TRACE, 255);
    // The page of the day has the day as a line first, with the meetings marked on it and a
    // marker where now is; its words start under that.
    let (first, room) = if page == Page::Today {
        horizon::draw_day(painter, &horizon::day(board(), sys), SIDE_LEFT, SIDE_RIGHT, BODY_Y + 2.0);
        (2, 3)
    } else {
        (0, BODY_LINES)
    };
    for (at, line) in screen.lines.iter().take(room).enumerate() {
        let at = at + first;
        let tone = match line.tone {
            Tone::Normal => tier::TEXT,
            Tone::Bright => tier::PEAK,
            Tone::Dim => tier::QUIET,
        };
        painter.draw_text(&line.text, SIDE_LEFT, BODY_Y + 4.0 + at as f32 * LINE_HEIGHT, SIDE_BODY_SIZE, tone, 255, TextAlign::Left);
    }
    // Home is back the way the head came: to the right of the left page, and the other way round.
    let y = FOOTER_Y + 4.0;
    if side < 0 {
        painter.draw_text(&screen.footer, SIDE_LEFT, y, SIDE_SMALL_SIZE, tier::TEXT, 255, TextAlign::Left);
        painter.draw_text("Home", SIDE_RIGHT - 20.0, y, SIDE_SMALL_SIZE, tier::TEXT, 255, TextAlign::Right);
        stroke::draw_glyph(painter, Glyph::ChevRight, SIDE_RIGHT - 8.0, y, 18.0, tier::TEXT);
    } else {
        stroke::draw_glyph(painter, Glyph::ChevLeft, SIDE_LEFT + 8.0, y, 18.0, tier::TEXT);
        painter.draw_text("Home", SIDE_LEFT + 20.0, y, SIDE_SMALL_SIZE, tier::TEXT, 255, TextAlign::Left);
        painter.draw_text(&screen.footer, SIDE_RIGHT, y, SIDE_SMALL_SIZE, tier::TEXT, 255, TextAlign::Right);
    }
}

/// The icon that stands for a side page at the edge of home.
fn page_glyph(page: Page) -> Glyph {
    match page {
        Page::Today => Glyph::Calendar,
        Page::Todos => Glyph::Todo,
        Page::Card | Page::Answer => Glyph::Spark,
        Page::Notices => Glyph::Bell,
        Page::Made => Glyph::Todo,
    }
}

/// How far in from each edge of the lens the marks sit, and how high.
const EDGE_X: f32 = 20.0;
const EDGE_Y: f32 = 110.0;

/// The marks at the two edges of home: an arrowhead between two short ticks where a side has
/// something. Once the head starts towards a side (`named`), home's one line of words gives
/// way to the names of what is on each side.
pub(crate) fn draw_edges<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, pages: [Option<Page>; 2], named: [bool; 2], landed: f32) {
    let sides = [(0usize, -1.0f32, Glyph::ChevLeft), (1, 1.0, Glyph::ChevRight)];
    for (at, way, chevron) in sides {
        if pages[at].is_none() {
            continue;
        }
        let x = if way < 0.0 { EDGE_X } else { PAGE_W - EDGE_X };
        let going = named[at];
        // The right mark brightens once, and settles, when a card lands there (`landed`).
        let rest = if going { tier::PEAK } else { tier::TEXT };
        let tone = if way > 0.0 { rest + ((tier::PEAK - rest) as f32 * landed.clamp(0.0, 1.0)) as u8 } else { rest };
        stroke::draw_glyph_stroked(painter, chevron, x, EDGE_Y, 26.0, 3.0, tone);
        let tick = x - 5.0 * way;
        painter.stroke_line(tick, EDGE_Y - 26.0, tick, EDGE_Y - 18.0, 2.0, true, tier::QUIET, 255);
        painter.stroke_line(tick, EDGE_Y + 18.0, tick, EDGE_Y + 26.0, 2.0, true, tier::QUIET, 255);
    }
    if !named[0] && !named[1] {
        return;
    }
    painter.fill_rect(focus::WORDS_BAND, 0.0, 0, 255);
    for (at, way, _) in sides {
        let Some(page) = pages[at] else {
            continue;
        };
        let tone = if named[at] { tier::PEAK } else { tier::TEXT };
        let (icon_x, text_x, align) = if way < 0.0 { (38.0, 54.0, TextAlign::Left) } else { (PAGE_W - 38.0, PAGE_W - 54.0, TextAlign::Right) };
        stroke::draw_glyph(painter, page_glyph(page), icon_x, 198.0, 20.0, tone);
        painter.draw_text(page.label(), text_x, 201.0, 16, tone, 255, align);
    }
}
