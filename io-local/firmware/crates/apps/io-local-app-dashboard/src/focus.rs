//! The resting dashboard, "Focus + list": a small clock, the date, the weather and the few
//! exceptions on one line at the top; under it the one thing that matters now, with a large
//! numeral; under a rule, up to four rows of what else the day holds: what is late, the
//! events after this one, the next reminder and the to-dos.
//!
//! [`focus`] works out what to say from what the phone sent and the glasses' own clock;
//! [`draw`] puts it on the lens; [`TickOff`] is the choosing and ticking off of a to-do there,
//! and [`HomeMotion`] what moves.

use core::fmt::Write;

use heapless::{String, Vec};
use io_local_app_sdk::SystemSnapshot;
use io_local_ui::icons_menu::draw_round_brackets;
use io_local_ui::motion::{self, ClockFrame, ClockMotion, EdgePulse, Glide, ListeningMark, MotionPolicy, Ms, Run, Settle, TurnSweep};
use io_local_ui::stroke::{self, Glyph, tier};
use io_local_ui::{RectF, RenderBackend, StereoPainter, TextAlign};

use crate::board::*;
use crate::home;

/// An event, or the time to leave for it, this near gets the count in place of its time.
pub const SOON_MIN: u16 = 10;
/// Rain starting or stopping within this is worth the focus.
pub const RAIN_MIN: u16 = 30;
/// After this hour, with nothing left today, work is left alone.
pub const EVENING_H: u8 = 18;
/// The rows under the rule.
pub const ROWS: usize = 4;
/// Seconds after the last turn of the crown that the choice of a row is let go.
pub const SELECT_IDLE_S: f32 = 8.0;
/// How long a to-do that was ticked off can be had back, in milliseconds.
pub const UNDO_MS: u32 = 3000;
/// How long past that the glasses wait for the phone's list to be whole before giving up.
pub const UNDO_WAIT_MS: u32 = 5000;

/// Why the focus says what it says: the first of these that holds, in this order. (A route
/// that is running comes before them all, and has the driving screen in place of this one.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// It is time to leave for the next event, or will be within [`SOON_MIN`].
    Leave,
    /// The next event starts within [`SOON_MIN`].
    Soon,
    /// An event is on now.
    Meeting,
    /// An agent is waiting for an answer.
    Agent,
    /// Rain starts, or stops, within [`RAIN_MIN`].
    Rain,
    /// The next event, later today.
    Next,
    /// No event is left today.
    Quiet,
}

/// The large thing at the left of the focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Big {
    None,
    /// A time of day: when the next event starts.
    Time(String<8>),
    /// Minutes, with "min" after them: until something starts (`peak`), or left of what is on.
    Count { number: String<4>, peak: bool },
    Icon(Glyph),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Event,
    Reminder,
    Todo,
}

/// One row under the rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub kind: RowKind,
    pub title: String<64>,
    /// At the right: a time, a day, or how late.
    pub due: String<16>,
    pub late: bool,
    /// Which of the phone's to-dos this is: only these can be ticked off.
    pub todo: Option<u8>,
    /// Ticked off a moment ago, and still to be had back.
    pub done: bool,
}

/// Something going on now, at the top right of the focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveLine {
    pub icon: Glyph,
    pub words: String<32>,
    pub peak: bool,
}

/// A small exception at the right of the top line: an icon and perhaps a few characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    pub icon: Glyph,
    pub words: String<8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focus {
    pub rule: Rule,
    pub clock: String<8>,
    pub date: String<16>,
    pub sky: Option<Glyph>,
    pub degrees: String<8>,
    /// A word or two about the weather: "rain in 10 min", "partly cloudy".
    pub phrase: String<24>,
    /// The phone is listening (`Some(true)`: it records a meeting besides).
    pub listening: Option<bool>,
    /// Rightmost first.
    pub chips: Vec<Chip, 3>,
    pub big: Big,
    pub title: String<64>,
    /// The title at full brightness: it is about to start, or is waiting for the wearer.
    pub peak: bool,
    pub detail: String<64>,
    pub live: Vec<LiveLine, 3>,
    pub rows: Vec<Row, ROWS>,
    /// Reminders and to-dos there was no row for.
    pub more: u8,
    /// Nothing left to do: no event, no reminder, no to-do.
    pub all_done: bool,
}

/// A to-do ticked off and not yet told to the phone, as [`focus`] is to show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ticked<'a> {
    None,
    /// Still in its row, struck through.
    Struck(&'a str),
    /// Gone from the list, with the fourth row's place kept for the word about it.
    Gone(&'a str),
}

/// The icon for the sky in words, as the phone's weather service says it.
pub(crate) fn sky_glyph(words: &str, hour: u8) -> Glyph {
    match crate::Sky::of(words, hour) {
        crate::Sky::Sun => Glyph::Sun,
        crate::Sky::Moon => Glyph::Moon,
        crate::Sky::PartCloud => Glyph::Partly,
        crate::Sky::Cloud | crate::Sky::Fog => Glyph::Cloud,
        crate::Sky::Rain | crate::Sky::Storm => Glyph::Rain,
        crate::Sky::Snow => Glyph::Snow,
    }
}

pub(crate) fn starts_with(text: &str, part: &str) -> bool {
    text.len() >= part.len() && text.as_bytes()[..part.len()].eq_ignore_ascii_case(part.as_bytes())
}

/// "late 20m", "late 2h": how long past its time something is.
fn late_words(minutes: u16, out: &mut String<16>) {
    let _ = match minutes {
        0..60 => write!(out, "late {}m", minutes),
        _ => write!(out, "late {}h", minutes / 60),
    };
}

/// "1:00 PM" as minutes after midnight.
fn minute_of(time: &str) -> Option<u16> {
    let (clock, half) = time.trim().split_once(' ')?;
    let (hour, minute) = clock.split_once(':')?;
    let (hour, minute): (u16, u16) = (hour.parse().ok()?, minute.parse().ok()?);
    let pm = half.eq_ignore_ascii_case("PM");
    (hour >= 1 && hour <= 12 && minute < 60 && (pm || half.eq_ignore_ascii_case("AM"))).then_some((hour % 12 + if pm { 12 } else { 0 }) * 60 + minute)
}

/// A to-do's row. The relay's word for when it is due is "overdue 2h", "3:00 PM" (today),
/// "tmrw", "Fri" or a date.
pub(crate) fn todo_row(todo: &Todo, index: usize) -> Row {
    let mut row = Row { kind: RowKind::Todo, title: String::new(), due: String::new(), late: false, todo: Some(index as u8), done: false };
    home::plain(&todo.title, &mut row.title);
    let due = todo.due.as_str();
    if starts_with(due, "overdue") {
        row.late = true;
        let _ = row.due.push_str("late");
        home::plain(&due["overdue".len()..], &mut row.due);
    } else {
        let due = due.strip_suffix(" AM").or_else(|| due.strip_suffix(" PM")).unwrap_or(due);
        home::plain(due, &mut row.due);
    }
    row
}

/// The row for the phone's one line about the next reminder, "Next: Call the dentist \u{b7} Tue,
/// 1:00 PM (+2)", and how many more reminders there are after it.
pub(crate) fn reminder_row(line: &str, sys: &SystemSnapshot) -> Option<(Row, u8)> {
    let line = line.strip_prefix("Next: ").unwrap_or(line).trim();
    let (line, extra) = match home::cut_once(line, " (+") {
        Some((first, count)) if count.ends_with(')') => (first, count[..count.len() - 1].parse::<u8>().unwrap_or(0)),
        _ => (line, 0),
    };
    if line.is_empty() {
        return None;
    }
    let (title, when) = home::cut_once(line, " \u{b7} ").unwrap_or((line, ""));
    let mut row = Row { kind: RowKind::Reminder, title: String::new(), due: String::new(), late: false, todo: None, done: false };
    home::plain(title, &mut row.title);
    let (day, time) = home::cut_once(when, ", ").unwrap_or(("", when));
    let now = sys.hour as u16 * 60 + sys.minute as u16;
    match minute_of(time) {
        // Today: the time alone, or how late it is. (The relay drops it an hour after.)
        Some(minute) if day.is_empty() || day == sys.weekday_zh() => {
            if minute <= now {
                row.late = true;
                late_words(now - minute, &mut row.due);
            } else {
                home::clock_words(minute, false, &mut row.due);
            }
        }
        _ => home::plain(if day.is_empty() { when } else { day }, &mut row.due),
    }
    Some((row, extra))
}

/// "Tea 5m": the timer that ends first, and how many more there are.
pub(crate) fn timer_line(board: &Board) -> Option<String<32>> {
    let (left, label, count) = board.timer(uptime_ms())?;
    let mut words = String::<32>::new();
    for c in label.chars().take(14) {
        let _ = words.push(c);
    }
    if !words.is_empty() {
        let _ = words.push(' ');
    }
    // Whole minutes, rounded up, until the last one: the resting dashboard is then drawn
    // once a minute, timer or no timer, and each second only for the last sixty.
    let minutes = left.div_ceil(60);
    let _ = match (left > 60, minutes / 60) {
        (false, _) => write!(words, "0:{:02}", left),
        (true, 0) => write!(words, "{}m", minutes),
        (true, hours) => write!(words, "{}h{:02}", hours, minutes % 60),
    };
    if count > 1 {
        let _ = write!(words, " +{}", count - 1);
    }
    Some(words)
}

impl Focus {
    /// Everything that is drawn, for telling whether the display must be drawn again.
    pub fn mark(&self, hasher: &mut io_local_ui::StateHasher) {
        hasher.write_u8(self.rule as u8);
        for words in [self.clock.as_str(), self.date.as_str(), self.degrees.as_str(), self.phrase.as_str(), self.title.as_str(), self.detail.as_str()] {
            hasher.write_str(words);
            hasher.write_u8(0xFF);
        }
        hasher.write_u8(self.sky.map_or(u8::MAX, |sky| sky as u8));
        hasher.write_u8(self.listening.map_or(2, u8::from));
        hasher.write_bool(self.peak);
        match &self.big {
            Big::None => hasher.write_u8(0),
            Big::Time(time) => {
                hasher.write_u8(1);
                hasher.write_str(time);
            }
            Big::Count { number, peak } => {
                hasher.write_u8(2 + u8::from(*peak));
                hasher.write_str(number);
            }
            Big::Icon(icon) => {
                hasher.write_u8(4);
                hasher.write_u8(*icon as u8);
            }
        }
        hasher.write_u8(self.chips.len() as u8);
        for chip in &self.chips {
            hasher.write_u8(chip.icon as u8);
            hasher.write_str(&chip.words);
        }
        hasher.write_u8(self.live.len() as u8);
        for line in &self.live {
            hasher.write_u8(line.icon as u8);
            hasher.write_str(&line.words);
            hasher.write_bool(line.peak);
        }
        hasher.write_u8(self.rows.len() as u8);
        for row in &self.rows {
            hasher.write_u8(row.kind as u8);
            hasher.write_str(&row.title);
            hasher.write_u8(0xFF);
            hasher.write_str(&row.due);
            hasher.write_u8(u8::from(row.late) | u8::from(row.done) << 1);
            hasher.write_u8(row.todo.unwrap_or(u8::MAX));
        }
        hasher.write_u8(self.more);
        hasher.write_bool(self.all_done);
    }

    /// The to-dos that have a row, top to bottom: the ones the crown can choose.
    pub fn choosable(&self) -> Vec<u8, ROWS> {
        self.rows.iter().filter(|row| !row.done).filter_map(|row| row.todo).collect()
    }
}

pub fn focus(board: &Board, sys: &SystemSnapshot, ticked: Ticked<'_>) -> Focus {
    let text = |field| board.text(field).unwrap_or("");
    let now = sys.hour as u16 * 60 + sys.minute as u16;
    let mut out = Focus {
        rule: Rule::Quiet,
        clock: String::new(),
        date: String::new(),
        sky: None,
        degrees: String::new(),
        phrase: String::new(),
        listening: None,
        chips: Vec::new(),
        big: Big::None,
        title: String::new(),
        peak: false,
        detail: String::new(),
        live: Vec::new(),
        rows: Vec::new(),
        more: 0,
        all_done: false,
    };
    home::clock_words(now, false, &mut out.clock);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = MONTHS.get(sys.month.wrapping_sub(1) as usize).copied().unwrap_or("");
    let _ = write!(out.date, "{} {} {}", sys.weekday_zh(), sys.day, month);

    // The weather: the sky, the degrees, and a word or two.
    let rain = home::rain(text(FIELD_RAIN), now);
    let (degrees, sky) = home::weather(board);
    if !degrees.is_empty() {
        out.sky = Some(if rain.is_some() { Glyph::Rain } else { sky_glyph(&sky, sys.hour) });
        out.degrees = degrees;
        let words = rain.as_ref().map_or(sky.as_str(), |rain| rain.words.as_str());
        for c in words.chars().take(18) {
            let _ = out.phrase.push(c.to_ascii_lowercase());
        }
    }

    // The exceptions, rightmost first. What is as usual is not said.
    let battery = sys.battery_left_pct.min(sys.battery_right_pct);
    if battery <= home::LOW_BATTERY {
        let mut words = String::new();
        let _ = write!(words, "{}%", battery);
        let _ = out.chips.push(Chip { icon: Glyph::Battery, words });
    }
    if !sys.ble_connected {
        let _ = out.chips.push(Chip { icon: Glyph::LinkLost, words: String::new() });
    }
    let mode = text(FIELD_MODE);
    if let Some((left, _)) = board.paused(now) {
        let mut words = String::new();
        let _ = write!(words, "{}m", left);
        let _ = out.chips.push(Chip { icon: Glyph::Pause, words });
    } else if mode.starts_with("REC") {
        out.listening = Some(true);
    } else if mode.starts_with("LISTENING") {
        out.listening = Some(false);
    }

    // What is on now, and what comes next.
    let mut coming = home::coming(board, now);
    let first = coming.next();
    let (current, next) = match first {
        Some(event) if event.start <= now => (Some(event), coming.next()),
        other => (None, other),
    };
    let number = |minutes: u16| {
        let mut number = String::new();
        let _ = write!(number, "{}", minutes);
        number
    };
    let agents = text(FIELD_AGENTS);
    let waiting = home::cut_once(agents, " - ").map_or(agents, |(first, _)| first);
    let evening = sys.hour >= EVENING_H && current.is_none() && next.is_none();
    let needs = sys.ble_connected && !evening && (waiting.starts_with("Needs you") || waiting.ends_with("need you"));
    let mut needs_words = String::<32>::new();
    if needs {
        match waiting.strip_prefix("Needs you: ") {
            Some(name) => {
                home::plain(name, &mut needs_words);
                let _ = needs_words.push_str(" needs you");
            }
            None => home::plain(waiting, &mut needs_words),
        }
    }
    let soon_rain = rain.as_ref().filter(|rain| {
        let first = rain.bars.iter().position(|bar| *bar > 0).unwrap_or(12) as u16;
        let dry = rain.bars.iter().position(|bar| *bar == 0).unwrap_or(12) as u16;
        if first > 0 { first * 5 <= RAIN_MIN } else { dry * 5 <= RAIN_MIN }
    });

    // The focus. `shown` is the event it is about, which the rows under it then leave out.
    let mut shown = None;
    let leave = next.and_then(|event| event.leave.map(|leave| (event, leave))).filter(|(_, leave)| *leave <= now + SOON_MIN);
    if let Some((event, leave)) = leave {
        out.rule = Rule::Leave;
        out.peak = true;
        shown = Some(event);
        if leave > now {
            out.big = Big::Count { number: number(leave - now), peak: true };
            let _ = out.detail.push_str("leave by ");
            home::clock_words(leave, false, &mut out.detail);
        } else {
            let mut time = String::new();
            home::clock_words(event.start, false, &mut time);
            out.big = Big::Time(time);
            let _ = out.detail.push_str("leave now");
        }
    } else if let Some(event) = next.filter(|event| event.start - now <= SOON_MIN) {
        out.rule = Rule::Soon;
        out.peak = true;
        shown = Some(event);
        out.big = Big::Count { number: number(event.start - now), peak: true };
        home::clock_words(event.start, false, &mut out.detail);
    } else if let Some(event) = current {
        out.rule = Rule::Meeting;
        shown = Some(event);
        let left = event.end - now;
        if left <= 99 {
            out.big = Big::Count { number: number(left), peak: false };
            let _ = out.detail.push_str("ends ");
            home::clock_words(event.end, false, &mut out.detail);
        } else {
            let mut time = String::new();
            home::clock_words(event.end, false, &mut time);
            out.big = Big::Time(time);
            let _ = out.detail.push_str("ends in ");
            home::span_words(left, &mut out.detail);
        }
        if let Some(next) = next {
            let _ = out.detail.push_str(" \u{b7} then ");
            home::plain(next.title, &mut out.detail);
        }
    } else if needs {
        out.rule = Rule::Agent;
        out.peak = true;
        out.big = Big::Icon(Glyph::Spark);
        let _ = out.title.push_str(&needs_words);
        let _ = out.detail.push_str("waiting for your answer");
    } else if let Some(rain) = soon_rain {
        out.rule = Rule::Rain;
        out.big = Big::Icon(Glyph::Rain);
        let _ = out.title.push_str(&rain.words);
        // Starting soon: how long it then lasts, if it stops within the hour.
        let first = rain.bars.iter().position(|bar| *bar > 0).unwrap_or(0);
        if first > 0 {
            if let Some(length) = rain.bars[first..].iter().position(|bar| *bar == 0) {
                let _ = write!(out.detail, "for {} min", length * 5);
            }
        }
    } else if let Some(event) = next {
        out.rule = Rule::Next;
        shown = Some(event);
        let mut time = String::new();
        home::clock_words(event.start, false, &mut time);
        out.big = Big::Time(time);
        let _ = out.detail.push_str("in ");
        match event.start - now {
            minutes @ 0..60 => {
                let _ = write!(out.detail, "{} min", minutes);
            }
            minutes if minutes % 60 == 0 => {
                let _ = write!(out.detail, "{} h", minutes / 60);
            }
            minutes => {
                let _ = write!(out.detail, "{} h {} min", minutes / 60, minutes % 60);
            }
        }
    } else {
        // Nothing more today. The phone's own line may be about tomorrow.
        let none_today = home::events(board).next().is_none();
        let _ = out.title.push_str(if none_today { "No events today" } else { "Nothing more today" });
        let line = text(FIELD_NEXT_EVENT);
        home::plain(line.strip_prefix("Next: ").unwrap_or(line), &mut out.detail);
    }
    if let Some(event) = shown {
        home::plain(event.title, &mut out.title);
    }

    // What is going on now, beside the focus: at most three lines.
    if needs && out.rule != Rule::Agent {
        let _ = out.live.push(LiveLine { icon: Glyph::Spark, words: needs_words, peak: true });
    }
    if let Some(words) = timer_line(board) {
        let _ = out.live.push(LiveLine { icon: Glyph::Timer, words, peak: false });
    }
    let unread = board.unread();
    if unread > 0 {
        let mut words = String::new();
        let _ = write!(words, "{} new", unread);
        let _ = out.live.push(LiveLine { icon: Glyph::Bell, words, peak: false });
    }

    // The rows: what is late first, then the events after the one above, then the next
    // reminder, then the to-dos.
    let (struck, gone) = match ticked {
        Ticked::None => (None, None),
        Ticked::Struck(title) => (Some(title), None),
        Ticked::Gone(title) => (None, Some(title)),
    };
    let hidden = |todo: &Todo| gone == Some(todo.title.as_str());
    let reminder = reminder_row(text(FIELD_NEXT_REMINDER), sys);
    let late_todo = board.todos().iter().position(|todo| starts_with(&todo.due, "overdue") && !hidden(todo));
    let late_reminder = reminder.as_ref().is_some_and(|(row, _)| row.late);
    let mut tasks = Vec::<Row, 16>::new();
    if let Some((row, _)) = reminder.as_ref().filter(|_| late_reminder) {
        let _ = tasks.push(row.clone());
    } else if let Some(at) = late_todo {
        let _ = tasks.push(todo_row(&board.todos()[at], at));
    }
    let late = !tasks.is_empty();
    if let Some((row, _)) = reminder.as_ref().filter(|_| !late_reminder) {
        let _ = tasks.push(row.clone());
    }
    for (at, todo) in board.todos().iter().enumerate() {
        if hidden(todo) || (!late_reminder && late_todo == Some(at)) {
            continue;
        }
        let mut row = todo_row(todo, at);
        // Only the one at the top is marked as late: one thing at full brightness.
        row.late = false;
        row.done = struck == Some(todo.title.as_str());
        let _ = tasks.push(row);
    }
    let extra = reminder.as_ref().map_or(0, |(_, extra)| *extra);
    let mut tasks = tasks.into_iter();
    if late {
        let _ = out.rows.extend(tasks.next());
    }
    let following = home::coming(board, now).filter(|event| Some(*event) != shown && event.start > now);
    for event in following.take(if late { 1 } else { 2 }) {
        let mut row = Row { kind: RowKind::Event, title: String::new(), due: String::new(), late: false, todo: None, done: false };
        home::plain(event.title, &mut row.title);
        home::clock_words(event.start, false, &mut row.due);
        let _ = out.rows.push(row);
    }
    // While a to-do is being ticked off the last row's place is kept for the word about it,
    // unless the one struck through is in it.
    let mut left = 0u8;
    for row in tasks {
        let room = if ticked == Ticked::None || row.done { ROWS } else { ROWS - 1 };
        if out.rows.len() < room {
            let _ = out.rows.push(row);
        } else {
            left = left.saturating_add(1);
        }
    }
    out.more = left.saturating_add(extra);
    out.all_done = out.rows.is_empty() && shown.is_none() && current.is_none() && next.is_none() && ticked == Ticked::None;
    out
}

// Where things are, in the 540 x 220 picture. Everything keeps between LEFT and RIGHT.
const LEFT: f32 = 56.0;
const RIGHT: f32 = 484.0;
/// The top of the small clock, the date and the weather.
const TOP_Y: f32 = 14.0;
const CLOCK_H: f32 = 24.0;
const CLOCK_STROKE: f32 = 2.8;
/// The middle of the chips.
const CHIP_Y: f32 = 26.0;
/// The top of the focus.
const FOCUS_Y: f32 = 50.0;
/// Where the title and the detail stop when something is going on beside them.
const LIVE_LIMIT: f32 = 318.0;
const LIVE_X: f32 = 338.0;
/// The rule between the focus and the rows.
const RULE_Y: f32 = 108.0;
/// The top of the first row, and from one row to the next.
const ROWS_Y: f32 = 116.0;
const ROW_PITCH: f32 = 24.0;
const SIZE_TITLE: u8 = 22;
const SIZE_BODY: u8 = 19;
const SIZE_CAPTION: u8 = 16;

/// The band at the bottom that the names of the side pages take, when "Look around" shows
/// them: the last row's place.
pub(crate) const WORDS_BAND: RectF = RectF::new(0.0, ROWS_Y + 3.0 * ROW_PITCH, 540.0, 220.0 - (ROWS_Y + 3.0 * ROW_PITCH));

/// The middle of text `size` tall whose top is at `top`: the mock-ups place text by its top.
fn mid(top: f32, size: u8) -> f32 {
    top + size as f32 * 0.8
}

/// `text` cut to `width` at `size`, ending in "..." when it is cut.
fn cut<B: RenderBackend>(painter: &StereoPainter<'_, B>, text: &str, size: u8, width: f32) -> String<64> {
    let mut out = String::<64>::new();
    if painter.measure_text(text, size).0 <= width {
        for ch in text.chars() {
            if out.push(ch).is_err() {
                break;
            }
        }
        return out;
    }
    let dots = painter.measure_text("...", size).0;
    // A line is as wide as its letters are together: each is measured once.
    let mut wide = 0.0;
    let mut letter = [0u8; 4];
    for ch in text.chars() {
        if out.len() + ch.len_utf8() + 3 > 64 {
            break;
        }
        wide += painter.measure_text(ch.encode_utf8(&mut letter), size).0;
        if wide + dots > width {
            break;
        }
        let _ = out.push(ch);
    }
    while out.ends_with(' ') {
        out.pop();
    }
    let _ = out.push_str("...");
    out
}

/// What is moving in the rows while a to-do is chosen or ticked off.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ticking {
    /// The to-do the brackets are on.
    pub chosen: Option<u8>,
    /// How much of the line through the ticked-off row is drawn, 0 to 1.
    pub strike: f32,
    /// How far the ticked-off row has slid away, 0 to 1.
    pub slide: f32,
    /// How far the rows under it have closed up, 0 to 1.
    pub close: f32,
    /// How much of the time to have it back is left, 1 to 0; none when nothing is ticked off.
    pub undo: Option<f32>,
}

impl Ticking {
    pub const REST: Self = Self { chosen: None, strike: 1.0, slide: 0.0, close: 0.0, undo: None };
}

/// Where the things that move on the resting dashboard are at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moves<'a> {
    pub clock: ClockFrame,
    /// What the clock showed before the minute changed.
    pub clock_was: &'a str,
    /// How much of the large numeral is written, 0 to 1.
    pub count: f32,
    /// How far in the lines beside the focus have come, 0 to 1.
    pub live: f32,
    /// The listening mark's three bars, while speech is heard.
    pub bars: Option<[u8; 3]>,
    /// The mark at the right edge, between its resting brightness (0) and peak (1).
    pub edge: f32,
    /// How far along the turn arrow the bright part reaches, 0 to 1.
    pub turn: f32,
    /// While walking a route with a compass that can be believed: the way to go, degrees to
    /// the right of where the head faces. `None`: the turn's own arrow is drawn.
    pub arrow: Option<f32>,
    pub ticking: Ticking,
}

impl Moves<'_> {
    /// Nothing moving: everything where it rests.
    pub const REST: Self = Self { clock: ClockFrame::Rest, clock_was: "", count: 1.0, live: 1.0, bars: None, edge: 0.0, turn: 1.0, arrow: None, ticking: Ticking::REST };
}

/// The mark at the left of a row.
fn row_mark<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, row: &Row, x: f32, y: f32, tone: u8) {
    match row.kind {
        RowKind::Event => painter.fill_circle(x, y, 4.5, tone, 255),
        RowKind::Reminder => stroke::draw_glyph(painter, Glyph::Bell, x, y, 17.0, tone),
        RowKind::Todo => {
            painter.stroke_circle(x, y, 5.5, 2.0, tone, 255);
            if row.done {
                painter.stroke_line(x - 3.0, y, x - 0.5, y + 2.6, 2.0, true, tone, 255);
                painter.stroke_line(x - 0.5, y + 2.6, x + 3.4, y - 2.6, 2.0, true, tone, 255);
            }
        }
    }
}

/// One row, its top at `y`. `shorter` is what the "+N more" at the right of the last row takes.
fn draw_row<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, row: &Row, y: f32, chosen: bool, shorter: f32, strike: f32) {
    let tone = if row.done {
        tier::QUIET
    } else if row.late || chosen {
        tier::PEAK
    } else {
        tier::TEXT
    };
    row_mark(painter, row, LEFT + 8.0, y + 13.0, tone);
    // The last row gives its time up to "+N more".
    let due = if shorter > 0.0 { "" } else { row.due.as_str() };
    let due_w = if due.is_empty() { 0.0 } else { painter.measure_text(due, SIZE_CAPTION).0 + 10.0 };
    let title = cut(painter, &row.title, SIZE_BODY, RIGHT - LEFT - 24.0 - due_w - shorter);
    let wide = painter.measure_text(&title, SIZE_BODY).0;
    painter.draw_text(&title, LEFT + 24.0, mid(y, SIZE_BODY), SIZE_BODY, tone, 255, TextAlign::Left);
    if !due.is_empty() {
        painter.draw_text(due, RIGHT, mid(y + 3.0, SIZE_CAPTION), SIZE_CAPTION, if row.late { tier::PEAK } else { tier::TEXT }, 255, TextAlign::Right);
    }
    if row.late && !row.done {
        painter.stroke_line(LEFT + 24.0, y + 25.0, LEFT + 24.0 + wide, y + 25.0, 2.0, false, tier::PEAK, 255);
    }
    if row.done {
        let (from, to) = (LEFT + 22.0, LEFT + 26.0 + wide);
        painter.stroke_line(from, y + 14.0, from + (to - from) * strike.clamp(0.0, 1.0), y + 14.0, 2.0, false, tier::QUIET, 255);
    }
    if chosen {
        draw_round_brackets(painter, LEFT - 6.0, y - 2.0, RIGHT + 6.0, y + 27.0, 9.0, 4.0, 2.0, tier::PEAK, 255);
    }
}

/// Draw the resting dashboard, at rest.
pub fn draw<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, home: &Focus) {
    draw_moving(painter, home, &Moves::REST);
}

/// Draw the resting dashboard with what is moving on it where `moves` says.
pub fn draw_moving<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, home: &Focus, moves: &Moves<'_>) {
    // The top line: the clock and the date from the left.
    let clock_w = motion::draw_clock(painter, moves.clock, moves.clock_was, &home.clock, LEFT, TOP_Y, CLOCK_H, CLOCK_STROKE, tier::TEXT, TextAlign::Left);
    let date_x = LEFT + clock_w + 12.0;
    painter.draw_text(&home.date, date_x, mid(TOP_Y, SIZE_BODY), SIZE_BODY, tier::QUIET, 255, TextAlign::Left);
    let taken = date_x + painter.measure_text(&home.date, SIZE_BODY).0 + 14.0;

    // The exceptions and the listening mark from the right, then the weather if there is room.
    let mut right = RIGHT;
    for chip in &home.chips {
        if !chip.words.is_empty() {
            let wide = painter.measure_text(&chip.words, SIZE_CAPTION).0;
            painter.draw_text(&chip.words, right, mid(TOP_Y + 2.0, SIZE_CAPTION), SIZE_CAPTION, tier::TEXT, 255, TextAlign::Right);
            right -= wide + 4.0;
        }
        stroke::draw_glyph(painter, chip.icon, right - 9.0, CHIP_Y, 18.0, tier::TEXT);
        right -= 26.0;
    }
    match (moves.bars, home.listening) {
        // Speech being heard: three small bars where the microphone was.
        (Some(bars), _) => {
            ListeningMark::draw(painter, bars, right - 9.0, CHIP_Y, tier::TEXT);
            right -= 26.0;
        }
        (None, Some(recording)) => {
            stroke::draw_glyph(painter, Glyph::Mic, right - 9.0, CHIP_Y, 18.0, if recording { tier::TEXT } else { tier::QUIET });
            right -= 26.0;
        }
        (None, None) => {}
    }
    if let Some(sky) = home.sky {
        let (tall, thick) = (14.0, 2.0);
        let degrees_w = stroke::numerals_width(&home.degrees, tall) + 7.0;
        let phrase_w = painter.measure_text(&home.phrase, SIZE_CAPTION).0;
        let whole = 22.0 + 6.0 + degrees_w;
        // The words go first when the line is full, then the weather altogether.
        let phrase = !home.phrase.is_empty() && right - phrase_w - 8.0 - whole >= taken;
        if phrase {
            painter.draw_text(&home.phrase, right, mid(TOP_Y + 2.0, SIZE_CAPTION), SIZE_CAPTION, tier::TEXT, 255, TextAlign::Right);
            right -= phrase_w + 8.0;
        }
        if right - whole >= taken {
            stroke::draw_numerals(painter, &home.degrees, right - 7.0, TOP_Y + 5.0, tall, thick, tier::TEXT, TextAlign::Right);
            stroke::draw_degree(painter, right - 5.0, TOP_Y + 5.0, tall, thick, tier::TEXT);
            stroke::draw_glyph(painter, sky, right - degrees_w - 6.0 - 11.0, CHIP_Y, 22.0, tier::TEXT);
        }
    }

    // The focus: the large numeral or icon, then the title and a line under it.
    let y = FOCUS_Y;
    let tone = if home.peak { tier::PEAK } else { tier::TEXT };
    let x = match &home.big {
        Big::None => LEFT,
        Big::Time(time) => LEFT + motion::draw_numerals_part(painter, time, LEFT, y + 6.0, 32.0, 3.4, tier::TEXT, TextAlign::Left, moves.count) + 18.0,
        Big::Count { number, peak } => {
            let tone = if *peak { tier::PEAK } else { tier::TEXT };
            let wide = motion::draw_numerals_part(painter, number, LEFT, y, 44.0, 4.0, tone, TextAlign::Left, moves.count);
            painter.draw_text("min", LEFT + wide + 6.0, mid(y + 24.0, SIZE_BODY), SIZE_BODY, tone, 255, TextAlign::Left);
            LEFT + wide + 52.0
        }
        Big::Icon(icon) => {
            stroke::draw_glyph_stroked(painter, *icon, LEFT + 20.0, y + 24.0, 40.0, 3.4, tone);
            LEFT + 56.0
        }
    };
    let limit = if home.live.is_empty() { RIGHT } else { LIVE_LIMIT };
    let title = cut(painter, &home.title, SIZE_TITLE, limit - x);
    painter.draw_text(&title, x, mid(y, SIZE_TITLE), SIZE_TITLE, tone, 255, TextAlign::Left);
    let detail = cut(painter, &home.detail, SIZE_CAPTION, limit - x);
    painter.draw_text(&detail, x, mid(y + 29.0, SIZE_CAPTION), SIZE_CAPTION, tier::TEXT, 255, TextAlign::Left);
    // What is going on now, coming in from the right when it is new.
    let slide = (1.0 - moves.live.clamp(0.0, 1.0)) * motion::TRAVEL_PX;
    for (at, line) in home.live.iter().enumerate() {
        let tone = if line.peak { tier::PEAK } else { tier::TEXT };
        let top = y - 7.0 + at as f32 * 20.0;
        stroke::draw_glyph(painter, line.icon, LIVE_X + slide, top + 11.0, 16.0, tone);
        let words = cut(painter, &line.words, SIZE_CAPTION, RIGHT - (LIVE_X + 14.0));
        painter.draw_text(&words, LIVE_X + 14.0 + slide, mid(top, SIZE_CAPTION), SIZE_CAPTION, tone, 255, TextAlign::Left);
    }

    painter.stroke_line(LEFT, RULE_Y, RIGHT, RULE_Y, 2.0, false, tier::TRACE, 255);

    // The rows.
    let ticking = &moves.ticking;
    if home.all_done {
        let done = Row { kind: RowKind::Todo, title: String::new(), due: String::new(), late: false, todo: None, done: true };
        row_mark(painter, &done, LEFT + 8.0, ROWS_Y + 13.0, tier::TEXT);
        painter.draw_text("All done", LEFT + 24.0, mid(ROWS_Y, SIZE_BODY), SIZE_BODY, tier::TEXT, 255, TextAlign::Left);
    }
    let last = home.rows.len().saturating_sub(1);
    let mut top = ROWS_Y;
    let mut closing = 0.0;
    for (at, row) in home.rows.iter().enumerate() {
        let chosen = !row.done && row.todo.is_some() && row.todo == ticking.chosen;
        let shorter = if at == last && home.more > 0 { 70.0 } else { 0.0 };
        if row.done {
            // Struck through, then away to the right; the rows under it then come up.
            if ticking.slide < 1.0 {
                painter.with_offset(ticking.slide * 3.0 * motion::TRAVEL_PX, 0.0, |painter| draw_row(painter, row, top, false, shorter, ticking.strike));
            }
            closing = ROW_PITCH * ticking.close.clamp(0.0, 1.0);
        } else {
            draw_row(painter, row, top - closing, chosen, shorter, 1.0);
        }
        top += ROW_PITCH;
    }
    if home.more > 0 && !home.rows.is_empty() {
        let mut more = String::<12>::new();
        let _ = write!(more, "+{} more", home.more);
        painter.draw_text(&more, RIGHT, mid(top - ROW_PITCH - closing + 3.0, SIZE_CAPTION), SIZE_CAPTION, tier::TEXT, 255, TextAlign::Right);
    }
    // A to-do ticked off: how to have it back, and a line that runs out with the time to.
    if let Some(left) = ticking.undo.filter(|_| home.rows.len() < ROWS || ticking.close >= 1.0) {
        let y = ROWS_Y + 3.0 * ROW_PITCH;
        painter.draw_text("Done \u{b7} press to undo", RIGHT - 58.0, mid(y + 3.0, SIZE_CAPTION), SIZE_CAPTION, tier::TEXT, 255, TextAlign::Right);
        painter.stroke_line(RIGHT - 48.0, y + 14.0, RIGHT, y + 14.0, 2.0, false, tier::TRACE, 255);
        let left = left.clamp(0.0, 1.0);
        if left > 0.0 {
            painter.stroke_line(RIGHT - 48.0, y + 14.0, RIGHT - 48.0 + 48.0 * left, y + 14.0, 3.0, false, tier::PEAK, 255);
        }
    }
}

/// What a press of the crown on the resting dashboard came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pressed {
    /// Nothing was chosen: the app menu.
    Menu,
    /// The chosen to-do is ticked off, for now on the glasses only.
    Ticked,
    /// The one ticked off a moment ago is back.
    Undone,
}

/// What to do about the to-do that was ticked off, now that it can no longer be had back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settled {
    /// Tell the phone: it is row `index` of the list at revision `rev`, as the list is now.
    Send { index: u8, rev: u8 },
    /// It is no longer on the phone's list: there is nothing to tell.
    Gone,
    /// The phone is sending its list again: wait until it is whole.
    Wait,
}

/// The to-do that was ticked off, by what it says: its place in the list can change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TickedOff {
    pub title: String<80>,
    /// Where it was in the list when it was ticked off.
    pub index: u8,
    /// Milliseconds since.
    pub ms: u32,
}

/// Choosing a to-do on the resting dashboard with the crown and ticking it off.
///
/// A turn moves the choice through the to-dos that have a row; left alone it is let go. A
/// press ticks the chosen one off on the glasses only, and for [`UNDO_MS`] another press has
/// it back. Only after that is the phone told, and what it is told is where the to-do is in
/// the list as the list is then, found again by what it says: never the row it had before.
#[derive(Debug, Clone, Default)]
pub struct TickOff {
    chosen: Option<u8>,
    idle_s: f32,
    ticked: Option<TickedOff>,
}

impl TickOff {
    pub const fn new() -> Self {
        Self { chosen: None, idle_s: 0.0, ticked: None }
    }

    /// The to-do the brackets are on, if it is one of `choosable`.
    pub fn chosen(&self, choosable: &[u8]) -> Option<u8> {
        self.chosen.filter(|chosen| choosable.contains(chosen))
    }

    pub const fn ticked(&self) -> Option<&TickedOff> {
        self.ticked.as_ref()
    }

    /// How [`focus`] is to show the to-do that was ticked off: struck through in its row
    /// until the line is drawn and the row has gone (at once when nothing moves), then not.
    pub fn shown(&self, policy: MotionPolicy) -> Ticked<'_> {
        match &self.ticked {
            None => Ticked::None,
            Some(ticked) if policy == MotionPolicy::Full && ticked.ms < motion::ms::IN + motion::ms::OUT + motion::ms::IN => Ticked::Struck(&ticked.title),
            Some(ticked) => Ticked::Gone(&ticked.title),
        }
    }

    /// Where the row's parts are, for drawing.
    pub fn ticking(&self, choosable: &[u8], policy: MotionPolicy) -> Ticking {
        let mut out = Ticking { chosen: self.chosen(choosable), ..Ticking::REST };
        if let Some(ticked) = &self.ticked {
            let part = |from: u32, length: u32| motion::EASE.sample((ticked.ms.saturating_sub(from) as f32 / length as f32).clamp(0.0, 1.0));
            let moving = policy == MotionPolicy::Full;
            out.strike = if moving { part(0, motion::ms::IN) } else { 1.0 };
            out.slide = if moving { part(motion::ms::IN, motion::ms::OUT) } else { 1.0 };
            out.close = if moving { part(motion::ms::IN + motion::ms::OUT, motion::ms::IN) } else { 1.0 };
            out.undo = Some(1.0 - (ticked.ms as f32 / UNDO_MS as f32).min(1.0));
        }
        out
    }

    /// A turn of the crown, with the to-dos that have a row, top to bottom. True when it went
    /// on past the last of them: what follows the rows is then wanted. That takes a new turn
    /// (`rested`: the crown had stopped before it); one still going stops at the last row.
    pub fn turn(&mut self, back: bool, choosable: &[u8], rested: bool) -> bool {
        self.idle_s = 0.0;
        // While one is ticked off and can be had back, the crown chooses nothing.
        if self.ticked.is_some() {
            return false;
        }
        let at = self.chosen(choosable).and_then(|chosen| choosable.iter().position(|todo| *todo == chosen));
        let (next, past) = match (at, back) {
            (None, true) => (None, false),
            (None, false) => (choosable.first().copied(), choosable.is_empty()),
            (Some(0), true) => (None, false),
            (Some(at), true) => (Some(choosable[at - 1]), false),
            (Some(at), false) => (choosable.get(at + 1).copied(), at + 1 >= choosable.len()),
        };
        if past && !rested {
            return false;
        }
        self.chosen = next;
        past
    }

    /// A press of the crown.
    pub fn press(&mut self, choosable: &[u8], todos: &[Todo]) -> Pressed {
        if self.ticked.take().is_some() {
            return Pressed::Undone;
        }
        let Some(todo) = self.chosen(choosable).and_then(|chosen| todos.get(chosen as usize).map(|todo| (chosen, todo))) else {
            self.chosen = None;
            return Pressed::Menu;
        };
        self.ticked = Some(TickedOff { title: todo.1.title.clone(), index: todo.0, ms: 0 });
        self.chosen = None;
        Pressed::Ticked
    }

    /// The to-do at `at` in the phone's list, ticked off from a made page.
    pub(crate) fn tick_at(&mut self, at: u8, todos: &[Todo]) {
        self.chosen = None;
        self.ticked = todos.get(at as usize).map(|todo| TickedOff { title: todo.title.clone(), index: at, ms: 0 });
    }

    /// Go on by `dt_s`. True once the to-do that was ticked off can no longer be had back:
    /// [`Self::settle`] then says what to do about it.
    pub fn tick(&mut self, dt_s: f32) -> bool {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return false;
        }
        if self.chosen.is_some() {
            self.idle_s += dt_s;
            if self.idle_s >= SELECT_IDLE_S {
                self.chosen = None;
            }
        }
        match &mut self.ticked {
            Some(ticked) => {
                ticked.ms = ticked.ms.saturating_add((dt_s.min(60.0) * 1000.0) as u32);
                ticked.ms >= UNDO_MS
            }
            None => false,
        }
    }

    /// What to tell the phone, with its list as it is now and the list's revision (none
    /// while a new list is half arrived).
    pub fn settle(&self, todos: &[Todo], rev: Option<u8>) -> Settled {
        let Some(ticked) = &self.ticked else {
            return Settled::Gone;
        };
        let Some(rev) = rev else {
            return if ticked.ms >= UNDO_MS + UNDO_WAIT_MS { Settled::Gone } else { Settled::Wait };
        };
        // Where it was, if that is still it; else wherever it is now.
        let same = |todo: &Todo| todo.title == ticked.title;
        let at = if todos.get(ticked.index as usize).is_some_and(same) { Some(ticked.index as usize) } else { todos.iter().position(same) };
        at.map_or(Settled::Gone, |at| Settled::Send { index: at as u8, rev })
    }

    /// The to-do that was ticked off is dealt with.
    pub fn settled(&mut self) {
        self.ticked = None;
    }

    /// Something is chosen or ticked off: the resting dashboard is not at rest.
    pub const fn busy(&self) -> bool {
        self.chosen.is_some() || self.ticked.is_some()
    }

    /// For the state hash.
    pub fn mark(&self, hasher: &mut io_local_ui::StateHasher) {
        hasher.write_u8(self.chosen.unwrap_or(u8::MAX));
        // The line that runs out is drawn again each frame while it does.
        hasher.write_u32(self.ticked.as_ref().map_or(u32::MAX, |ticked| ticked.ms));
    }
}

/// What moves on the dashboard, and when: the clock writing itself as the display comes on
/// and a numeral rolling on the minute, the large numeral writing itself when it becomes a
/// count, a line beside the focus coming in, the mark at the edge when a card lands, the turn
/// arrow, and the listening mark.
///
/// None of it is in what [`Focus::mark`] hashes: the page is drawn again when what it shows
/// changes, as ever, and frames one after another are asked for only while [`Self::moving`].
#[derive(Debug, Clone)]
pub struct HomeMotion {
    now: Ms,
    /// Milliseconds not yet whole.
    part_ms: f32,
    clock: ClockMotion,
    shown: String<8>,
    was: String<8>,
    count: Run,
    counted: bool,
    live: Run,
    lines: u8,
    edge: EdgePulse,
    card: u32,
    turn: TurnSweep,
    turn_mark: u32,
    /// The walking arrow's angle, degrees, not wrapped (so it turns the short way round),
    /// and whether there is one.
    arrow: Glide,
    arrow_on: bool,
    listen: ListeningMark,
    settle: Settle,
}

/// The walking arrow turns only when the way to go has moved by more than this (degrees): a
/// head is never quite still, and each turn of the arrow is a few frames drawn.
pub const ARROW_STEP_DEG: f32 = 10.0;
/// How long the arrow takes to turn, ms. (No run is longer than `motion::ms::CAP`.)
pub const ARROW_TURN_MS: u32 = 600;

/// `deg` brought into -180 to 180.
pub fn wrap_180(deg: f32) -> f32 {
    let wrapped = deg % 360.0;
    if wrapped > 180.0 {
        wrapped - 360.0
    } else if wrapped < -180.0 {
        wrapped + 360.0
    } else {
        wrapped
    }
}

impl HomeMotion {
    pub const fn new() -> Self {
        Self {
            now: 0,
            part_ms: 0.0,
            clock: ClockMotion::Rest,
            shown: String::new(),
            was: String::new(),
            count: Run::REST,
            counted: false,
            live: Run::REST,
            lines: 0,
            edge: EdgePulse::new(),
            card: 0,
            turn: TurnSweep::new(),
            turn_mark: 0,
            arrow: Glide::at(0.0),
            arrow_on: false,
            listen: ListeningMark::new(),
            settle: Settle::new(),
        }
    }

    /// The dashboard has come up on a display that was off or showing something else. It is
    /// whole in its first picture: the clock and a count are there to be read, not written.
    pub fn wake(&mut self) {
        self.clock = ClockMotion::Rest;
        self.count = Run::REST;
        self.shown.clear();
        self.counted = false;
        self.lines = u8::MAX;
    }

    /// Go on by `dt_s`, with what the resting dashboard shows now (none when it is not in
    /// front), the newest card's number (0 for none), a number that changes with the turn
    /// ahead (0 for none), how loud the speech heard is (0 for none), and the way to walk in
    /// degrees to the right of where the head faces (none when no walking arrow is shown).
    #[allow(clippy::too_many_arguments)]
    pub fn tick(&mut self, dt_s: f32, home: Option<&Focus>, card: u32, turn: u32, speech: u8, arrow: Option<f32>, policy: MotionPolicy) {
        if dt_s.is_finite() && dt_s > 0.0 {
            self.part_ms += dt_s.min(3600.0) * 1000.0;
            let whole = self.part_ms as u32;
            self.part_ms -= whole as f32;
            self.now += whole as Ms;
        }
        let now = self.now;
        if let Some(home) = home {
            if self.shown != home.clock {
                // The first time there is nothing to roll from.
                if !self.shown.is_empty() {
                    self.was = self.shown.clone();
                    self.clock.minute(now, policy);
                }
                self.shown = home.clock.clone();
            }
            // The count writes itself when it takes the place of a time that was showing.
            let counting = matches!(home.big, Big::Count { .. });
            if counting && !self.counted && self.lines != u8::MAX {
                self.count = Run::begin(now, motion::ms::DRAW_ON, policy);
            }
            self.counted = counting;
            // Another line beside the focus comes in; not the ones there as the display comes on.
            let lines = home.live.len() as u8;
            if lines > self.lines {
                self.live = Run::begin(now, motion::ms::IN, policy);
            }
            self.lines = lines;
        } else {
            self.shown.clear();
            self.counted = false;
            self.lines = u8::MAX;
        }
        // A card that was not there a moment ago: the mark at its edge brightens once.
        if card != self.card {
            if card != 0 && self.card != 0 {
                self.edge.landed(now, policy);
            }
            self.card = card;
        }
        // Another turn ahead: brightness runs along the arrow once.
        if turn != self.turn_mark {
            if turn != 0 {
                self.turn.sweep(now, policy);
            }
            self.turn_mark = turn;
        }
        // The walking arrow: put where it belongs when it first shows, and after that turned
        // only for a change of more than ten degrees, the short way round.
        match arrow {
            Some(to) if !self.arrow_on => {
                self.arrow.snap(wrap_180(to));
                self.arrow_on = true;
            }
            Some(to) => {
                let turn_by = wrap_180(to - self.arrow.target());
                if libm::fabsf(turn_by) > ARROW_STEP_DEG {
                    self.arrow.set_in(now, self.arrow.target() + turn_by, ARROW_TURN_MS, policy);
                } else if !self.arrow.wants_frame(now) && libm::fabsf(self.arrow.target()) > 180.0 {
                    // At rest: the same angle, written within half a turn again.
                    self.arrow.snap(wrap_180(self.arrow.target()));
                }
            }
            None => self.arrow_on = false,
        }
        if speech > 0 {
            self.listen.heard(now, speech);
        }
        let moving = self.moving();
        self.settle.wants(moving);
    }

    /// Whether anything is on its way: frames are wanted one after another only while it is.
    pub fn moving(&self) -> bool {
        let now = self.now;
        self.clock.wants_frame(now) || self.count.wants_frame(now) || self.live.wants_frame(now) || self.edge.wants_frame(now) || self.turn.wants_frame(now) || (self.arrow_on && self.arrow.wants_frame(now))
    }

    /// Where the walking arrow is going to, whole degrees, for the hash: it changes once for
    /// each turn of the arrow. `None` when there is no arrow.
    pub fn arrow_mark(&self) -> Option<i32> {
        self.arrow_on.then(|| libm::roundf(wrap_180(self.arrow.target())) as i32)
    }

    /// Whether frames are wanted: something moves, or has stopped and is not yet drawn at rest.
    pub fn wants_frames(&self) -> bool {
        self.settle.owed() || self.moving()
    }

    /// A frame is being drawn with [`Self::frame`].
    pub fn drew(&mut self, policy: MotionPolicy) {
        let moving = self.moving();
        self.settle.drew(moving);
        let bars = self.listen.bars(self.now, policy);
        self.listen.drew(bars);
    }

    /// The listening mark's bars while speech is heard, for the hash too: they change ten
    /// times a second at most.
    pub fn bars(&self, policy: MotionPolicy) -> Option<[u8; 3]> {
        self.listen.speaking_at(self.now).then(|| self.listen.bars(self.now, policy))
    }

    pub fn frame(&self, policy: MotionPolicy) -> Moves<'_> {
        let now = self.now;
        Moves {
            clock: self.clock.frame(now),
            clock_was: &self.was,
            count: if self.count.wants_frame(now) { self.count.eased(now) } else { 1.0 },
            live: if self.live.wants_frame(now) { self.live.eased(now) } else { 1.0 },
            bars: self.bars(policy),
            edge: self.edge.level(now),
            turn: if self.turn.wants_frame(now) { self.turn.head(now) } else { 1.0 },
            arrow: self.arrow_on.then(|| self.arrow.value(now)),
            ticking: Ticking::REST,
        }
    }
}

impl Default for HomeMotion {
    fn default() -> Self {
        Self::new()
    }
}
