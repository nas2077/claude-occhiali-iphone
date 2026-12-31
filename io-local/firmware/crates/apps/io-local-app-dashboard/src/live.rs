//! The Live page: what was just said, small and dim, and between it the cards that came up by
//! themselves, larger and bright, each with a mark for what it is. The newest is at the bottom.

use heapless::{String, Vec};

use crate::board::{CARD_BYTES, LiveKind, LiveLine, card_start, joined};
use crate::{RULE_BOTTOM_Y, RULE_TOP_Y, push_clipped};

/// Rows of text the page has room for when every one is small.
pub const MAX_ROWS: usize = 8;
/// Rows one line may take: the whole page. Every line the phone sends fits in that many, so
/// nothing said is cut short; only what would not fit the page by itself ends in dots.
const LINE_ROWS: usize = MAX_ROWS;
const HEARD_STEP: f32 = 17.0;
const CARD_STEP: f32 = 21.0;
/// Space between one line and the next.
const GAP: f32 = 4.0;
const TOP: f32 = RULE_TOP_Y + 6.0;
const ROOM: f32 = RULE_BOTTOM_Y - 5.0 - TOP;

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
