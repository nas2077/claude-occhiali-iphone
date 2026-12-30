//! The Live page: what was just said, small and dim, and between it the cards that came up by
//! themselves, larger and bright, each with a mark for what it is. The newest is at the bottom.

use heapless::{String, Vec};
use io_local_ui::{RectF, RenderBackend, StereoPainter, TextAlign, luma};

use crate::board::{CARD_BYTES, LIVE_KEEP_S, LiveKind, LiveLine, card_start, joined};
use crate::{BODY_SIZE, HEADER_Y, RULE_BOTTOM_Y, RULE_TOP_Y, SMALL_SIZE, TEXT_WIDTH, TEXT_X, push_clipped};

/// Rows of text the page has room for when every one is small.
pub const MAX_ROWS: usize = 8;
/// Rows one line may take: the whole page. Every line the phone sends fits in that many, so
/// nothing said is cut short; only what would not fit the page by itself ends in dots.
const LINE_ROWS: usize = MAX_ROWS;
const HEARD_SIZE: u8 = SMALL_SIZE;
const CARD_SIZE: u8 = 17;
const HEARD_STEP: f32 = 17.0;
const CARD_STEP: f32 = 21.0;
/// Space between one line and the next.
const GAP: f32 = 4.0;
const TOP: f32 = RULE_TOP_Y + 6.0;
const ROOM: f32 = RULE_BOTTOM_Y - 5.0 - TOP;
/// A card's words start this far in, after its mark.
const CARD_INDENT: f32 = 18.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub text: String<96>,
    pub kind: LiveKind,
    /// The first row of its line, where a card's mark goes.
    pub first: bool,
}

fn step(kind: LiveKind) -> f32 {
    if kind == LiveKind::Heard { HEARD_STEP } else { CARD_STEP }
}

/// A card's mark where there is only text to show it with.
pub fn mark_words(kind: LiveKind) -> &'static str {
    match kind {
        LiveKind::Heard => "",
        LiveKind::Card | LiveKind::More => "* ",
        LiveKind::Task => "[ ] ",
        LiveKind::Reminder => "(!) ",
    }
}

/// How far back: "-15s", "-1m", "-1m 15s".
pub fn span_words<const N: usize>(seconds: u32, out: &mut String<N>) {
    use core::fmt::Write;
    let _ = match (seconds / 60, seconds % 60) {
        (0, seconds) => write!(out, "-{seconds}s"),
        (minutes, 0) => write!(out, "-{minutes}m"),
        (minutes, seconds) => write!(out, "-{minutes}m {seconds}s"),
    };
}

/// Shorten `out` until it and "..." fit, then add the "...".
fn end_with_dots(out: &mut String<96>, width: f32, measure: &dyn Fn(&str) -> f32) {
    while !out.is_empty() && (out.len() + 3 > 96 || measure(out) + measure("...") > width) {
        out.pop();
    }
    while out.ends_with(' ') {
        out.pop();
    }
    let _ = out.push_str("...");
}

/// `text` broken at spaces into rows no wider than `width`.
fn wrapped(text: &str, width: f32, measure: &dyn Fn(&str) -> f32) -> Vec<String<96>, LINE_ROWS> {
    let mut out = Vec::new();
    let mut current = String::<96>::new();
    for word in text.split(' ').filter(|word| !word.is_empty()) {
        let mut longer = current.clone();
        if !longer.is_empty() {
            let _ = longer.push(' ');
        }
        let whole = longer.len() + word.len() <= 92;
        push_clipped(&mut longer, word);
        if !current.is_empty() && whole && measure(&longer) <= width {
            current = longer;
            continue;
        }
        if !current.is_empty() {
            // `word` belongs on the next row. If there is none, show that the line goes on.
            if out.len() + 1 == LINE_ROWS {
                end_with_dots(&mut current, width, measure);
                break;
            }
            let _ = out.push(core::mem::take(&mut current));
        }
        push_clipped(&mut current, word);
        // A single word wider than the page is cut to fit.
        while measure(&current) > width && current.pop().is_some() {}
    }
    if !current.is_empty() {
        let _ = out.push(current);
    }
    out
}

/// The rows to show for `lines`, oldest first: as many of the newest lines as the page has room
/// for, each of them whole. `heard` and `card` measure text at the size each is drawn.
pub fn rows(
    lines: &[LiveLine],
    heard: &dyn Fn(&str) -> f32,
    card: &dyn Fn(&str) -> f32,
    heard_width: f32,
    card_width: f32,
) -> Vec<Row, MAX_ROWS> {
    // A card that goes on in the lines after it is one text, wrapped as one. `whole` takes the
    // lines of one card (or the one line of something heard) and gives its kind and its rows.
    let whole = |part: &[LiveLine]| {
        let kind = match part[0].kind {
            // What it went on from is no longer kept: what is left is shown as a card.
            LiveKind::More => LiveKind::Card,
            kind => kind,
        };
        if kind == LiveKind::Heard {
            (kind, wrapped(&part[0].text, heard_width, heard))
        } else {
            (kind, wrapped(&joined::<CARD_BYTES>(part), card_width, card))
        }
    };
    let mut room = ROOM;
    let mut from = lines.len();
    let mut end = lines.len();
    while end > 0 {
        let start = card_start(lines, end - 1);
        let (kind, wrapped) = whole(&lines[start..end]);
        let need = wrapped.len() as f32 * step(kind) + GAP;
        // The newest is shown whatever it takes.
        if need > room && from < lines.len() {
            break;
        }
        room -= need;
        from = start;
        end = start;
    }
    let mut out = Vec::new();
    let mut start = from;
    while start < lines.len() {
        let end = (start + 1..lines.len()).find(|at| lines[*at].kind != LiveKind::More).unwrap_or(lines.len());
        let (kind, wrapped) = whole(&lines[start..end]);
        // One taller than the page, which the phone never sends, shows its end.
        let fit = (ROOM / step(kind)) as usize;
        let skip = wrapped.len().saturating_sub(fit.max(1));
        for (row, text) in wrapped.into_iter().enumerate().skip(skip) {
            let _ = out.push(Row { text, kind, first: row == 0 });
        }
        start = end;
    }
    out
}

fn draw_mark<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, x: f32, y: f32, kind: LiveKind) {
    match kind {
        LiveKind::Heard => {}
        LiveKind::Card | LiveKind::More => painter.fill_circle(x, y, 3.5, luma::BRIGHT, 255),
        // A box to tick.
        LiveKind::Task => {
            painter.stroke_rect(RectF::from_min_max(x - 4.5, y - 4.5, x + 4.5, y + 4.5), 2.0, 1.5, luma::BRIGHT, 255)
        }
        // A clock face.
        LiveKind::Reminder => {
            painter.stroke_circle(x, y, 5.5, 1.5, luma::BRIGHT, 255);
            painter.stroke_line(x, y, x, y - 3.0, 1.5, true, luma::BRIGHT, 255);
            painter.stroke_line(x, y, x + 2.5, y, 1.5, true, luma::BRIGHT, 255);
        }
    }
}

/// The top line and the words of the Live page; the frame around them is the caller's.
/// `rewound_s` is how far back `lines` end, 0 when they end now. `paused` is "PAUSED 29m" while
/// the phone keeps nothing it hears, else empty.
pub fn draw<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, lines: &[LiveLine], rewound_s: u32, paused: &str) {
    let rows = {
        let heard = |text: &str| painter.measure_text(text, HEARD_SIZE).0;
        let card = |text: &str| painter.measure_text(text, CARD_SIZE).0;
        rows(lines, &heard, &card, TEXT_WIDTH, TEXT_WIDTH - CARD_INDENT)
    };
    if rewound_s == 0 {
        // A lit dot: this is happening now.
        painter.fill_circle(TEXT_X + 4.0, HEADER_Y, 3.0, luma::BRIGHT, 255);
        painter.draw_text("DAL VIVO", TEXT_X + 13.0, HEADER_Y, SMALL_SIZE, luma::DIM, 255, TextAlign::Left);
    } else {
        let mut back = String::<16>::new();
        span_words(rewound_s, &mut back);
        painter.draw_text("INDIETRO", TEXT_X, HEADER_Y, SMALL_SIZE, luma::TEXT, 255, TextAlign::Left);
        let x = TEXT_X + painter.measure_text("INDIETRO", SMALL_SIZE).0 + 8.0;
        painter.draw_text(&back, x, HEADER_Y, BODY_SIZE, luma::BRIGHT, 255, TextAlign::Left);
        let x = x + painter.measure_text(&back, BODY_SIZE).0 + 14.0;
        painter.draw_text(paused, x, HEADER_Y, SMALL_SIZE, luma::BRIGHT, 255, TextAlign::Left);
        // The bottom hairline is the last few minutes, now at its right end.
        let end = TEXT_X + TEXT_WIDTH;
        let at = end - TEXT_WIDTH * (rewound_s as f32 / LIVE_KEEP_S as f32).min(1.0);
        painter.stroke_line(at, RULE_BOTTOM_Y, end, RULE_BOTTOM_Y, 2.0, false, luma::TEXT, 255);
        painter.fill_circle(at, RULE_BOTTOM_Y, 3.0, luma::BRIGHT, 255);
    }
    let newest = rows.iter().rposition(|row| row.first).unwrap_or(0);
    let mut y = TOP;
    for (index, row) in rows.iter().enumerate() {
        if row.first && index > 0 {
            y += GAP;
        }
        let middle = y + step(row.kind) / 2.0;
        y += step(row.kind);
        if row.kind == LiveKind::Heard {
            // The line the page ends on is a little brighter, to find it by.
            let tone = if index >= newest { luma::TEXT } else { luma::DIM };
            painter.draw_text(&row.text, TEXT_X, middle, HEARD_SIZE, tone, 255, TextAlign::Left);
        } else {
            if row.first {
                draw_mark(painter, TEXT_X + 6.0, middle, row.kind);
            }
            painter.draw_text(&row.text, TEXT_X + CARD_INDENT, middle, CARD_SIZE, luma::BRIGHT, 255, TextAlign::Left);
        }
    }
}
