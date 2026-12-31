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
use io_local_ui::grande;
use io_local_ui::motion::{self, ClockFrame, ClockMotion, EdgePulse, Glide, ListeningMark, MotionPolicy, Ms, Run, Settle, TurnSweep};
use io_local_ui::standby::{self, Segno};
use io_local_ui::stroke::{self, Glyph, tier};
use io_local_ui::{RenderBackend, StereoPainter, TextAlign, VisualProps};

use crate::board::*;
use crate::{home, italiano};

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
        0..60 => write!(out, "ritardo {}m", minutes),
        _ => write!(out, "ritardo {}h", minutes / 60),
    };
}

/// "1:00 PM" as minutes after midnight.
pub(crate) fn minute_of(time: &str) -> Option<u16> {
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
    row.late = starts_with(&todo.due, "overdue");
    italiano::due(&todo.due, &mut row.due);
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
        _ => italiano::due(if day.is_empty() { when } else { day }, &mut row.due),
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
    const MONTHS: [&str; 12] = ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic"];
    let month = MONTHS.get(sys.month.wrapping_sub(1) as usize).copied().unwrap_or("");
    let _ = write!(out.date, "{} {} {}", sys.weekday_it(), sys.day, month);

    // The weather: the sky, the degrees, and a word or two.
    let rain = home::rain(text(FIELD_RAIN), now);
    let (degrees, sky) = home::weather(board);
    if !degrees.is_empty() {
        out.sky = Some(if rain.is_some() { Glyph::Rain } else { sky_glyph(&sky, sys.hour) });
        out.degrees = degrees;
        let words = rain.as_ref().map_or(italiano::sky(&sky), |rain| rain.words.as_str());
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
            let _ = out.detail.push_str("parti entro le ");
            home::clock_words(leave, false, &mut out.detail);
        } else {
            let mut time = String::new();
            home::clock_words(event.start, false, &mut time);
            out.big = Big::Time(time);
            let _ = out.detail.push_str("parti ora");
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
            let _ = out.detail.push_str("finisce alle ");
            home::clock_words(event.end, false, &mut out.detail);
        } else {
            let mut time = String::new();
            home::clock_words(event.end, false, &mut time);
            out.big = Big::Time(time);
            let _ = out.detail.push_str("finisce tra ");
            home::span_words(left, &mut out.detail);
        }
        if let Some(next) = next {
            let _ = out.detail.push_str(" \u{b7} poi ");
            home::plain(next.title, &mut out.detail);
        }
    } else if let Some(rain) = soon_rain {
        out.rule = Rule::Rain;
        out.big = Big::Icon(Glyph::Rain);
        let _ = out.title.push_str(&rain.words);
        // Starting soon: how long it then lasts, if it stops within the hour.
        let first = rain.bars.iter().position(|bar| *bar > 0).unwrap_or(0);
        if first > 0 {
            if let Some(length) = rain.bars[first..].iter().position(|bar| *bar == 0) {
                let _ = write!(out.detail, "per {} min", length * 5);
            }
        }
    } else if let Some(event) = next {
        out.rule = Rule::Next;
        shown = Some(event);
        let mut time = String::new();
        home::clock_words(event.start, false, &mut time);
        out.big = Big::Time(time);
        let _ = out.detail.push_str("tra ");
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
        let _ = out.title.push_str(if none_today { "Oggi libero" } else { "Per oggi basta" });
        let line = text(FIELD_NEXT_EVENT);
        home::plain(line.strip_prefix("Next: ").unwrap_or(line), &mut out.detail);
    }
    if let Some(event) = shown {
        home::plain(event.title, &mut out.title);
    }

    // What is going on now, beside the focus: at most three lines.
    if let Some(words) = timer_line(board) {
        let _ = out.live.push(LiveLine { icon: Glyph::Timer, words, peak: false });
    }
    let unread = board.unread();
    if unread > 0 {
        let mut words = String::new();
        let _ = write!(words, "{} {}", unread, if unread == 1 { "nuova" } else { "nuove" });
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
    /// Dove sta il rullo della Home: -1 è l'ora, 0 la prima cosa da fare.
    pub riga: f32,
    /// Dove sta il rullo dell'elenco aperto.
    pub elenco: f32,
    /// Di quanti punti tutta la pagina sta cedendo a uno scatto a vuoto.
    pub cede: f32,
    /// Da che voce in poi l'elenco è ancora più in basso, e di quanto: ne è appena stata tolta una.
    pub vuoto: (u8, f32),
    /// Quanto è arrivata la pagina che ha preso il posto di un'altra, e da che parte: -1 dall'alto, 1 dal basso.
    pub pagina: (f32, f32),
}

impl Moves<'_> {
    /// Nothing moving: everything where it rests.
    pub const REST: Self = Self { clock: ClockFrame::Rest, clock_was: "", count: 1.0, live: 1.0, bars: None, edge: 0.0, turn: 1.0, arrow: None, ticking: Ticking::REST, riga: -1.0, elenco: 0.0, cede: 0.0, vuoto: (0, 0.0), pagina: (1.0, 1.0) };
}

/// Draw the resting dashboard, at rest.
pub fn draw<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, home: &Focus) {
    draw_moving(painter, home, &Moves::REST);
}

/// L'ora: alta quasi quanto la lente, così si legge camminando e senza guardarla davvero.
const ORA_H: f32 = 176.0;
const ORA_X: f32 = 14.0;
/// Il posto più largo che può prendere: a destra resta sempre una colonna per il resto.
const ORA_MAX: f32 = 358.0;
/// La colonna accanto all'ora non è mai più bassa di così: quattro righe alte 24, con l'aria per le lettere che scendono.
const COLONNA_MIN: f32 = 132.0;
/// Quanto è lontana dall'ora la prima voce del rullo, quando non si è ancora girata la corona: fuori dalla lente.
const SOTTO: f32 = 134.0;

/// Draw the resting dashboard with what is moving on it where `moves` says.
///
/// La Home è la prima voce di un rullo: girando la corona sale via, e da sotto arrivano le cose da fare.
pub fn draw_moving<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, home: &Focus, moves: &Moves<'_>) {
    if let Some(quanto) = moves.ticking.undo {
        return draw_fatto(painter, home, moves, quanto);
    }
    let via = (moves.riga + 1.0).clamp(0.0, 1.0);
    if via < 1.0 {
        painter.with_offset(0.0, -via * 220.0, |painter| draw_ora(painter, home, moves));
    }
    if via > 0.0 {
        for (at, row) in home.rows.iter().filter(|row| row.todo.is_some() && !row.done).enumerate() {
            let d = at as f32 - moves.riga;
            painter.with_offset(0.0, (1.0 - via) * SOTTO, |painter| standby::voce(painter, d, Segno::Cerchio(false), &row.title, &row.due));
        }
    }
}

/// L'ora, e accanto il giorno, il tempo e la sola cosa che conta adesso.
fn draw_ora<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, home: &Focus, moves: &Moves<'_>) {
    // Con le cifre più larghe l'ora si abbassa quanto basta, e resta a metà altezza.
    let h = ORA_H.min(ORA_MAX / grande::larga(&home.clock, standby::cifre(), 1.0).max(0.01));
    // La cima e la base dell'ora sono quelle di tutto il resto.
    let base = standby::MID_Y + h * 0.5;
    let wide = standby::ora(painter, moves.clock, moves.clock_was, &home.clock, ORA_X, base, h, tier::PEAK);
    let x = (ORA_X + wide + 26.0).max(380.0);
    let largo = standby::RIGHT - x;

    // In alto il giorno, alla stessa altezza della cima dell'ora; sotto il tempo che fa.
    // Quattro righe alla stessa distanza, dalla cima dell'ora alla sua base.
    // Con un'ora più bassa restano alla stessa distanza: più vicine si toccherebbero.
    let colonna = h.max(COLONNA_MIN);
    let (alto, base) = (standby::MID_Y - colonna * 0.5, standby::MID_Y + colonna * 0.5);
    let passo = (colonna - 24.0) / 3.0;
    standby::riga_stretta(painter, &home.date, x, alto + 24.0, 24.0, largo, tier::PEAK);
    let y = alto + 24.0 + passo;
    // Quello che sta succedendo prende il posto del tempo: una cosa per volta.
    let entra = 1.0 - moves.live.clamp(0.0, 1.0);
    let adesso = home.live.first();
    if let Some(line) = adesso {
        painter.with_layer(VisualProps::IDENTITY.with_offset(entra * 3.0 * motion::TRAVEL_PX, 0.0).with_opacity(1.0 - entra), |painter| {
            let luce = if line.peak { tier::PEAK } else { tier::TEXT };
            stroke::draw_glyph_stroked(painter, line.icon, x + 12.0, y - 10.0, 24.0, 2.6, luce);
            standby::riga_col_numero(painter, &line.words, x + 32.0, y, 24.0, largo - 32.0, luce);
        });
    }
    let mut dopo = x;
    if let Some(sky) = home.sky.filter(|_| adesso.is_none()) {
        stroke::draw_glyph_stroked(painter, sky, x + 15.0, y - 9.0, 30.0, 2.8, tier::PEAK);
        let mut gradi = String::<12>::new();
        let _ = write!(gradi, "{}\u{b0}", home.degrees);
        dopo = x + 36.0 + standby::riga(painter, &gradi, x + 36.0, y, 24.0, 60.0, tier::PEAK, TextAlign::Left) + 16.0;
    }
    // Accanto al tempo solo le eccezioni: batteria bassa, telefono lontano, ascolto in pausa. Se tutto va bene, niente.
    let mut destra = if adesso.is_some() { dopo } else { standby::RIGHT };
    for chip in &home.chips {
        let parole = grande::larga(&chip.words, grande::Cifre::Alte, standby::PICCOLA);
        let serve = parole + if chip.words.is_empty() { 24.0 } else { 30.0 };
        if destra - serve < dopo {
            break;
        }
        standby::riga(painter, &chip.words, destra, y, standby::PICCOLA, 80.0, tier::TEXT, TextAlign::Right);
        stroke::draw_glyph_stroked(painter, chip.icon, destra - serve + 11.0, y - 10.0, 22.0, 2.4, tier::TEXT);
        destra -= serve + 10.0;
    }
    if destra - 24.0 >= dopo {
        match (moves.bars, home.listening) {
            (Some(bars), _) => ListeningMark::draw(painter, bars, destra - 11.0, y - 10.0, tier::TEXT),
            (None, Some(registra)) => stroke::draw_glyph_stroked(painter, Glyph::Mic, destra - 11.0, y - 10.0, 22.0, 2.4, if registra { tier::PEAK } else { tier::QUIET }),
            (None, None) => {}
        }
    }

    // In basso la prossima cosa: cos'è, e quando. Poggia sulla stessa riga dell'ora.
    let mut quando = String::<72>::new();
    match (&home.big, home.rule) {
        (Big::Count { number, .. }, Rule::Meeting) => {
            let _ = write!(quando, "ancora {number} min");
        }
        (Big::Count { number, .. }, Rule::Leave) => {
            let _ = write!(quando, "parti tra {number} min");
        }
        (Big::Count { number, .. }, _) => {
            let _ = write!(quando, "tra {number} min");
        }
        (Big::Time(_), Rule::Leave) => {
            let _ = quando.push_str("parti ora");
        }
        (Big::Time(time), Rule::Meeting) => {
            let _ = write!(quando, "fino alle {time}");
        }
        (Big::Time(time), _) => {
            let _ = quando.push_str(time);
        }
        _ => {
            let _ = quando.push_str(&home.detail);
        }
    }
    let luce = if home.peak { tier::PEAK } else { tier::TEXT };
    let sotto = if quando.is_empty() { base } else { base - passo };
    standby::riga_stretta(painter, &home.title, x, sotto, 24.0, largo, luce);
    standby::riga_stretta(painter, &quando, x, base, 24.0, largo, tier::PEAK);
}

/// Una cosa appena spuntata: il segno si disegna, il titolo si spegne, e una riga dice quanto tempo resta per riaverla.
fn draw_fatto<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, home: &Focus, moves: &Moves<'_>, resta: f32) {
    let ticking = &moves.ticking;
    painter.stroke_circle(66.0, 92.0, 33.0, 6.0, tier::PEAK, 255);
    standby::spunta(painter, 66.0, 92.0, 33.0, 6.0, tier::PEAK, ticking.strike);
    painter.draw_big("Fatto", 134.0, 118.0, 60.0, grande::Cifre::Alte, tier::PEAK, 255, TextAlign::Left);
    if let Some(row) = home.rows.iter().find(|row| row.done) {
        standby::riga(painter, &row.title, 134.0, 34.0, standby::PICCOLA, standby::RIGHT - 134.0, tier::QUIET, TextAlign::Left);
    }
    standby::riga(painter, "Premi per annullare", 134.0, 160.0, standby::PICCOLA, 380.0, tier::TEXT, TextAlign::Left);
    standby::avanzamento(painter, 134.0, 184.0, standby::RIGHT - 134.0, resta);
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
                // Mentre la riga si barra e se ne va, lo stesso passo di ogni movimento.
                let si_muove = ticked.ms < motion::ms::IN + motion::ms::OUT + motion::ms::IN;
                let dt_s = if si_muove { io_local_anim::passo(dt_s, ticked.ms == 0) } else { dt_s.min(60.0) };
                ticked.ms = ticked.ms.saturating_add((dt_s * 1000.0) as u32);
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
    riga: Glide,
    elenco: Glide,
    /// Una pagina intera che cede a uno scatto a vuoto, in altezze di lente.
    cede: Glide,
    /// Il posto lasciato da una voce tolta, che si chiude da 1 a 0.
    vuoto: Glide,
    vuoto_da: u8,
    /// Quale pagina è davanti: cambiandola il rullo non corre, parte già al suo posto, ed è la pagina che arriva.
    quale: Option<u8>,
    pagina: Run,
    da_sotto: bool,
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
            riga: Glide::at(-1.0),
            elenco: Glide::at(0.0),
            cede: Glide::at(0.0),
            vuoto: Glide::at(0.0),
            vuoto_da: 0,
            quale: None,
            pagina: Run::REST,
            da_sotto: true,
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
        self.riga.snap(-1.0);
    }

    /// Go on by `dt_s`, with what the resting dashboard shows now (none when it is not in
    /// front), the newest card's number (0 for none), a number that changes with the turn
    /// ahead (0 for none), how loud the speech heard is (0 for none), and the way to walk in
    /// degrees to the right of where the head faces (none when no walking arrow is shown).
    #[allow(clippy::too_many_arguments)]
    pub fn tick(&mut self, dt_s: f32, home: Option<&Focus>, card: u32, turn: u32, speech: u8, arrow: Option<f32>, policy: MotionPolicy) {
        if dt_s.is_finite() && dt_s > 0.0 {
            // Finché qualcosa si muove, un fotogramma lento lo rallenta: non ne salta un pezzo.
            let dt_s = if self.moving() { io_local_anim::passo(dt_s, false) } else { dt_s };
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

    /// Quale pagina è davanti.
    pub const fn davanti(&self) -> Option<u8> {
        self.quale
    }

    /// La pagina è questa, senza farla arrivare.
    pub fn sta_su(&mut self, quale: u8) {
        self.quale = Some(quale);
    }

    /// Uno scatto dove non c'è altro: quello che è davanti cede un poco e torna. Un rullo di un ottavo di voce, una
    /// pagina intera di una decina di punti.
    pub fn tira(&mut self, avanti: bool, pagina_intera: bool, policy: MotionPolicy) {
        let quanto = if pagina_intera { 0.05 } else { 0.12 };
        let quanto = if avanti { quanto } else { -quanto };
        let chi = match self.quale {
            _ if pagina_intera => &mut self.cede,
            Some(quale) if quale & 15 == 0 => &mut self.riga,
            _ => &mut self.elenco,
        };
        chi.tira(self.now, quanto, policy);
        self.settle.wants(true);
    }

    /// La voce `da` dell'elenco non c'è più: quelle dopo salgono a prendere il suo posto, invece di trovarcisi.
    pub fn togli(&mut self, da: u8, policy: MotionPolicy) {
        self.vuoto_da = da;
        self.vuoto.snap(self.vuoto.value(self.now) + 1.0);
        self.vuoto.set(self.now, 0.0, policy);
        self.settle.wants(true);
    }

    /// Dove deve andare il rullo della Home, e quello dell'elenco aperto. La pagina 0 è la Home: ci si torna dall'alto.
    pub fn gira(&mut self, riga: f32, quale: u8, elenco: f32, policy: MotionPolicy) {
        let now = self.now;
        if self.riga.target() != riga {
            self.riga.set(now, riga, policy);
        }
        if self.quale != Some(quale) {
            // La prima è già arrivata con l'app.
            if self.quale.is_some() {
                self.pagina = Run::begin(now, motion::ms::IN, policy);
                self.da_sotto = quale != 0;
            }
            self.quale = Some(quale);
            self.elenco.snap(elenco);
        } else if self.elenco.target() != elenco {
            self.elenco.set(now, elenco, policy);
        }
        let moving = self.moving();
        self.settle.wants(moving);
    }

    /// Whether anything is on its way: frames are wanted one after another only while it is.
    pub fn moving(&self) -> bool {
        let now = self.now;
        self.riga.wants_frame(now) || self.pagina.wants_frame(now) || self.elenco.wants_frame(now) || self.vuoto.wants_frame(now) || self.cede.wants_frame(now) || self.clock.wants_frame(now) || self.count.wants_frame(now) || self.live.wants_frame(now) || self.edge.wants_frame(now) || self.turn.wants_frame(now) || (self.arrow_on && self.arrow.wants_frame(now))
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
            riga: self.riga.value(now),
            elenco: self.elenco.value(now),
            cede: self.cede.value(now) * 220.0,
            vuoto: (self.vuoto_da, self.vuoto.value(now)),
            pagina: (if self.pagina.wants_frame(now) { self.pagina.eased(now) } else { 1.0 }, if self.da_sotto { 1.0 } else { -1.0 }),
        }
    }
}

impl Default for HomeMotion {
    fn default() -> Self {
        Self::new()
    }
}
