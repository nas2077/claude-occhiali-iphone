//! What the resting dashboard says, worked out from what the phone sent and the glasses' own
//! clock. The clock is the glasses', so "in 12 min" counts down without the phone.

use core::fmt::Write;

use heapless::{String, Vec};
use io_local_app_sdk::SystemSnapshot;

use crate::board::*;
use crate::italiano;

/// The working day the bar under the date spans, in minutes after midnight.
pub const DAY_START: u16 = 8 * 60;
pub const DAY_END: u16 = 18 * 60;
/// Battery at or below this is worth a place on the screen.
pub const LOW_BATTERY: u8 = 20;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    /// Something waiting on the wearer, drawn with an arrow instead of a ring.
    pub urgent: bool,
    pub text: String<96>,
    pub when: String<24>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rain {
    pub words: String<24>,
    /// How hard it rains in each five minutes of the coming hour, 0 to 9.
    pub bars: [u8; 12],
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Home {
    pub clock: String<8>,
    pub half: &'static str,
    pub date: String<24>,
    /// How far through the working day it is, 0 to 1, and where today's meetings start.
    pub day: Option<f32>,
    pub ticks: Vec<f32, 6>,

    pub degrees: String<8>,
    pub sky: String<48>,
    pub range: String<24>,
    pub rain: Option<Rain>,
    pub sunset: String<24>,
    /// The town the weather is for.
    pub place: String<32>,

    pub label: &'static str,
    pub corner: String<48>,
    pub corner_bright: bool,
    pub title: String<96>,
    pub sub: String<96>,
    /// The bar under the event: how much of a meeting has gone, or how close the next one is.
    pub progress: Option<f32>,

    pub section: &'static str,
    pub rows: Vec<Row, 2>,
    pub foot_label: String<16>,
    pub foot: String<240>,
}

/// `str::split_once` for a part that is not empty, found by bytes: the same two halves,
/// without core's string searcher (2 KB) in the image.
pub(crate) fn cut_once<'a>(text: &'a str, part: &str) -> Option<(&'a str, &'a str)> {
    let at = text.as_bytes().windows(part.len()).position(|here| here == part.as_bytes())?;
    Some((&text[..at], &text[at + part.len()..]))
}

/// The letters of Italian and the plain ones: a degree sign goes and a middle dot is a dash.
pub(crate) fn plain<const N: usize>(text: &str, out: &mut String<N>) {
    for c in text.chars() {
        let c = match c {
            '\u{b0}' => continue,
            '\u{b7}' => '-',
            c if c.is_ascii() || ('\u{c0}'..='\u{ff}').contains(&c) => c,
            '\u{2018}' | '\u{2019}' => '\'',
            _ => continue,
        };
        if out.push(c).is_err() {
            break;
        }
    }
}

/// "3:35", or with `half` "3:35 PM".
pub fn clock_words<const N: usize>(minute: u16, half: bool, out: &mut String<N>) {
    let (hour, minute) = ((minute / 60) % 24, minute % 60);
    // In Italian the day has 24 hours, so there is no half to name.
    let _ = half;
    let _ = write!(out, "{}:{:02}", hour, minute);
}

/// "8 min", "1h", "1h 20m".
pub fn span_words<const N: usize>(minutes: u16, out: &mut String<N>) {
    let _ = match (minutes / 60, minutes % 60) {
        (0, m) => write!(out, "{} min", m),
        (h, 0) => write!(out, "{}h", h),
        (h, m) => write!(out, "{}h {}m", h, m),
    };
}

struct Entry<'a> {
    start: u16,
    end: u16,
    leave: Option<u16>,
    title: &'a str,
}

fn agenda(text: &str) -> impl Iterator<Item = Entry<'_>> {
    text.split('\n').filter_map(|line| {
        let mut parts = line.splitn(4, ' ');
        let start = parts.next()?.parse().ok()?;
        let end = parts.next()?.parse().ok()?;
        let leave = parts.next()?.parse().ok();
        let title = parts.next()?.trim();
        (start < 1440 && end >= start && !title.is_empty()).then_some(Entry { start, end, leave, title })
    })
}

/// One of today's events: when it starts and ends and when to leave for it, in minutes after
/// midnight, and what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event<'a> {
    pub start: u16,
    pub end: u16,
    pub leave: Option<u16>,
    pub title: &'a str,
}

/// All of today's events the phone sent, soonest first.
pub fn events(board: &Board) -> impl Iterator<Item = Event<'_>> {
    agenda(board.text(FIELD_AGENDA).unwrap_or("")).map(|entry| Event { start: entry.start, end: entry.end, leave: entry.leave, title: entry.title })
}

/// Today's events that are not over at `now`, soonest first.
pub fn coming(board: &Board, now: u16) -> impl Iterator<Item = Event<'_>> {
    events(board).filter(move |event| event.end > now)
}

/// The temperature's digits and the sky in words, from "64°F Clear · H 68° L 54°".
pub fn weather(board: &Board) -> (String<8>, String<48>) {
    let weather = board.text(FIELD_WEATHER).unwrap_or("");
    let first = cut_once(weather, " \u{b7} ").or_else(|| cut_once(weather, " - ")).map_or(weather, |(first, _)| first);
    let mut out = (String::new(), String::new());
    if first.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
        let (degrees, sky) = first.split_once(' ').unwrap_or((first, ""));
        for c in degrees.chars().filter(|c| c.is_ascii_digit() || *c == '-') {
            let _ = out.0.push(c);
        }
        plain(sky, &mut out.1);
    } else {
        plain(first, &mut out.1);
    }
    out
}

pub(crate) fn rain(text: &str, now: u16) -> Option<Rain> {
    let (at, digits) = text.split_once(' ')?;
    let at: u16 = at.parse().ok()?;
    // The forecast is for the hour after `at`; drop the part of it that has already gone by.
    let gone = (((now + 1440 - at % 1440) % 1440) / 5) as usize;
    let mut bars = [0u8; 12];
    for (slot, digit) in digits.bytes().skip(gone).take(12).enumerate() {
        bars[slot] = digit.wrapping_sub(b'0').min(9);
    }
    let first = bars.iter().position(|bar| *bar > 0)?;
    let mut words = String::new();
    if first > 0 {
        let _ = write!(words, "Pioggia tra {} min", first * 5);
    } else if let Some(dry) = bars.iter().position(|bar| *bar == 0) {
        let _ = write!(words, "Pioggia per {} min", dry * 5);
    } else {
        let _ = words.push_str("Piove");
    }
    Some(Rain { words, bars })
}

pub fn home(board: &Board, sys: &SystemSnapshot) -> Home {
    let text = |field| board.text(field).unwrap_or("");
    let now = sys.hour as u16 * 60 + sys.minute as u16;
    let mut home = Home::default();

    clock_words(now, false, &mut home.clock);
    home.half = "";
    const MONTHS: [&str; 12] = ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic"];
    let month = MONTHS.get(sys.month.wrapping_sub(1) as usize).copied().unwrap_or("");
    let _ = write!(home.date, "{} {} {}", sys.weekday_it(), sys.day, month);
    let along = |minute: u16| (minute.clamp(DAY_START, DAY_END) - DAY_START) as f32 / (DAY_END - DAY_START) as f32;
    if (DAY_START..=DAY_END).contains(&now) {
        home.day = Some(along(now));
        for entry in agenda(text(FIELD_AGENDA)).filter(|entry| (DAY_START..=DAY_END).contains(&entry.start)) {
            let _ = home.ticks.push(along(entry.start));
        }
    }

    // "64°F Clear · H 68° L 54°", or with rain on the way "Rain in 12 min · 64°F".
    let weather = text(FIELD_WEATHER);
    // An older Lens turns the mark between the halves into a dash.
    let (first, second) = cut_once(weather, " \u{b7} ").or_else(|| cut_once(weather, " - ")).unwrap_or((weather, ""));
    let (degrees, sky, range) = if first.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
        let (degrees, sky) = first.split_once(' ').unwrap_or((first, ""));
        (degrees, sky, second)
    } else {
        (second, first, "")
    };
    for c in degrees.chars().filter(|c| c.is_ascii_digit() || *c == '-') {
        let _ = home.degrees.push(c);
    }
    plain(italiano::sky(sky), &mut home.sky);
    plain(range, &mut home.range);
    home.rain = rain(text(FIELD_RAIN), now);
    plain(text(FIELD_PLACE), &mut home.place);
    if let Ok(minute) = text(FIELD_SUN).parse::<u16>() {
        if minute > now {
            let _ = home.sunset.push_str("Tramonto ");
            clock_words(minute, true, &mut home.sunset);
        }
    }

    // The top right corner: low battery first, then what the phone is doing (recording).
    // Before either: that the phone is keeping nothing it hears, and for how much longer.
    let battery = sys.battery_left_pct.min(sys.battery_right_pct);
    if let Some((left, _)) = board.paused(now) {
        let _ = write!(home.corner, "IN PAUSA {}m", left);
        home.corner_bright = true;
        if !text(FIELD_MODE).is_empty() {
            let _ = home.corner.push_str(" - ");
            plain(text(FIELD_MODE), &mut home.corner);
        }
    } else if battery <= LOW_BATTERY {
        let _ = write!(home.corner, "Batteria {}%", battery);
        home.corner_bright = true;
    } else {
        plain(text(FIELD_MODE), &mut home.corner);
    }

    let mut entries = agenda(text(FIELD_AGENDA)).filter(|entry| entry.end > now);
    let (first, after) = (entries.next(), entries.next());
    match first {
        Some(entry) if entry.start <= now => {
            home.label = "ORA";
            plain(entry.title, &mut home.title);
            let _ = home.sub.push_str("finisce tra ");
            span_words(entry.end - now, &mut home.sub);
            if let Some(next) = after {
                let _ = home.sub.push_str(" - poi ");
                plain(next.title, &mut home.sub);
            }
            let length = (entry.end - entry.start).max(1) as f32;
            home.progress = Some((now - entry.start) as f32 / length);
        }
        Some(entry) => {
            home.label = "DOPO";
            plain(entry.title, &mut home.title);
            let away = entry.start - now;
            let _ = home.sub.push_str("tra ");
            span_words(away, &mut home.sub);
            match entry.leave {
                Some(leave) if leave <= now => {
                    let _ = home.sub.push_str(" - parti ora");
                }
                Some(leave) => {
                    let _ = home.sub.push_str(" - parti entro le ");
                    clock_words(leave, false, &mut home.sub);
                }
                None => {
                    let _ = home.sub.push_str(" - alle ");
                    clock_words(entry.start, true, &mut home.sub);
                }
            }
            home.progress = (away <= 60).then(|| 1.0 - away as f32 / 60.0);
        }
        None => {
            // Nothing more today: the phone's own line, which may be about tomorrow.
            let line = text(FIELD_NEXT_EVENT);
            let line = line.strip_prefix("Next: ").unwrap_or(line);
            if !line.is_empty() {
                home.label = "DOPO";
                let (title, when) = cut_once(line, " \u{b7} ").unwrap_or((line, ""));
                plain(title, &mut home.title);
                plain(when, &mut home.sub);
            } else if sys.ble_connected {
                home.label = "OGGI";
                let _ = home.title.push_str("Nessun impegno");
            } else {
                home.label = "TELEFONO";
                let _ = home.title.push_str("Non collegato");
                let _ = home.sub.push_str("Apri l'app sul telefono.");
            }
        }
    }

    // Two rows: an agent that is waiting comes before anything else.
    let agents = text(FIELD_AGENTS);
    let waiting = cut_once(agents, " - ").map_or(agents, |(first, _)| first);
    home.section = "PROMEMORIA";
    if waiting.starts_with("Needs you") || waiting.ends_with("need you") {
        home.section = "TI ASPETTA";
        let mut row = Row { urgent: true, ..Row::default() };
        match waiting.strip_prefix("Needs you: ") {
            Some(name) => {
                plain(name, &mut row.text);
                let _ = row.text.push_str(" ti aspetta");
            }
            None => plain(waiting, &mut row.text),
        }
        let _ = home.rows.push(row);
    }
    for todo in board.todos() {
        let mut row = Row::default();
        plain(&todo.title, &mut row.text);
        italiano::due(&todo.due, &mut row.when);
        if home.rows.push(row).is_err() {
            break;
        }
    }

    // The bottom: new notifications, else the newest thing Lens thought worth reading.
    let unread = board.unread();
    if unread > 0 {
        let _ = write!(home.foot_label, "{} NUOVE", unread);
        for notice in board.notices().iter().take(unread.min(3)) {
            if !home.foot.is_empty() {
                let _ = home.foot.push_str(", ");
            }
            if !notice.app.is_empty() {
                plain(&notice.app, &mut home.foot);
                let _ = home.foot.push_str(": ");
            }
            plain(&notice.from, &mut home.foot);
        }
    } else if !text(FIELD_HIGHLIGHT).is_empty() {
        let _ = home.foot_label.push_str("ADESSO");
        plain(text(FIELD_HIGHLIGHT), &mut home.foot);
    }
    home
}
