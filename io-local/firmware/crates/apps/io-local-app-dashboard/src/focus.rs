//! La Home: la data e il tempo, l'ora, e sotto la prossima cosa; accanto il mese, gli impegni o niente, come si sceglie.
//!
//! [`focus`] works out what to say from what the phone sent and the glasses' own clock; [`draw`] puts it on the lens;
//! [`TickOff`] is a to-do ticked off on a made page, and [`HomeMotion`] what moves.

use core::fmt::Write;

use heapless::{String, Vec};
use io_local_app_sdk::SystemSnapshot;
use io_local_ui::grande;
use io_local_ui::motion::{self, ClockFrame, ClockMotion, Glide, ListeningMark, MotionPolicy, Ms, Run, Settle};
use io_local_ui::standby::{self, LEFT, LIEVE, MEDIA, PICCOLA, PIENA, RIGHT};
use io_local_ui::stroke::{self, Glyph};
use io_local_ui::{RenderBackend, StereoPainter, TextAlign, VisualProps};

use crate::board::*;
use crate::{home, italiano};

/// An event, or the time to leave for it, this near gets the count in place of its time.
pub const SOON_MIN: u16 = 10;
/// Rain starting or stopping within this is worth the focus.
pub const RAIN_MIN: u16 = 30;
/// After this hour, with nothing left today, work is left alone.
pub const EVENING_H: u8 = 18;
/// Le righe accanto all'ora, quando lì ci sono gli impegni.
pub const ROWS: usize = 4;
/// Seconds after the last turn of the crown that the choice of a row is let go.
pub const SELECT_IDLE_S: f32 = 8.0;
/// How long a to-do that was ticked off can be had back, in milliseconds.
pub const UNDO_MS: u32 = 3000;
/// How long past that the glasses wait for the phone's list to be whole before giving up.
pub const UNDO_WAIT_MS: u32 = 5000;

/// Why the focus says what it says: the first of these that holds, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Si sta seguendo una strada: la prossima svolta.
    Strada,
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
pub(crate) fn todo_row(todo: &Todo) -> Row {
    let mut row = Row { kind: RowKind::Todo, title: String::new(), due: String::new(), late: false };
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
    let mut row = Row { kind: RowKind::Reminder, title: String::new(), due: String::new(), late: false };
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
            hasher.write_bool(row.late);
        }
    }
}

pub fn focus(board: &Board, sys: &SystemSnapshot) -> Focus {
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
    };
    home::clock_words(now, false, &mut out.clock);
    const MONTHS: [&str; 12] = ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic"];
    let month = MONTHS.get(sys.month.wrapping_sub(1) as usize).copied().unwrap_or("");
    let giorno = sys.weekday_it();
    let iniziale = giorno.chars().next().map_or(' ', |c| c.to_ascii_uppercase());
    let _ = write!(out.date, "{}{} {} {}", iniziale, giorno.get(1..).unwrap_or(""), sys.day, month);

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
        let _ = out.title.push_str(if none_today { "Nessun impegno oggi" } else { "Nessun altro impegno oggi" });
        italiano::prossimo(text(FIELD_NEXT_EVENT), &mut out.detail);
    }
    if let Some(event) = shown {
        home::plain(event.title, &mut out.title);
    }

    // In cammino la prossima cosa è la svolta: la strada intera sta nel Navigatore.
    if !board.nav().is_empty() {
        let mut parti = board.nav().split('\u{1f}');
        let (distanza, svolta) = (parti.next().unwrap_or(""), parti.next().unwrap_or(""));
        let meta = parti.nth(2).unwrap_or("");
        out.rule = Rule::Strada;
        out.big = Big::None;
        out.peak = true;
        shown = None;
        out.title.clear();
        out.detail.clear();
        home::plain(if svolta.is_empty() { meta } else { svolta }, &mut out.title);
        home::plain(distanza, &mut out.detail);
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
    let reminder = reminder_row(text(FIELD_NEXT_REMINDER), sys).map(|(row, _)| row);
    let (late_reminder, reminder) = if reminder.as_ref().is_some_and(|row| row.late) { (reminder, None) } else { (None, reminder) };
    let late_todo = board.todos().iter().position(|todo| starts_with(&todo.due, "overdue")).filter(|_| late_reminder.is_none());
    let late = late_reminder.or_else(|| late_todo.map(|at| todo_row(&board.todos()[at])));
    let quanti = if late.is_some() { 1 } else { 2 };
    let following = home::coming(board, now).filter(|event| Some(*event) != shown && event.start > now).take(quanti).map(|event| {
        let mut row = Row { kind: RowKind::Event, title: String::new(), due: String::new(), late: false };
        home::plain(event.title, &mut row.title);
        home::clock_words(event.start, false, &mut row.due);
        row
    });
    // Only the one at the top is marked as late: one thing at full brightness.
    let others = board.todos().iter().enumerate().filter(|(at, _)| late_todo != Some(*at)).map(|(_, todo)| Row { late: false, ..todo_row(todo) });
    out.rows = late.into_iter().chain(following).chain(reminder).chain(others).take(ROWS).collect();
    out
}

/// Where the things that move are at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moves<'a> {
    pub clock: ClockFrame,
    /// What the clock showed before the minute changed.
    pub clock_was: &'a str,
    /// How far in the line about what is going on now has come, 0 to 1.
    pub live: f32,
    /// The listening mark's three bars, while speech is heard.
    pub bars: Option<[u8; 3]>,
    /// Dove sta il rullo dell'elenco aperto.
    pub elenco: f32,
    /// Di quanti punti tutta la pagina sta cedendo a uno scatto a vuoto.
    pub cede: f32,
    /// Da che voce in poi l'elenco è ancora più in basso, e di quanto: ne è appena stata tolta una.
    pub vuoto: (u8, f32),
    /// Di quanti punti le frasi in diretta sono ancora lontane dal loro posto.
    pub voci: f32,
    /// Quanto è arrivata la pagina che ha preso il posto di un'altra, e da che parte: -1 dall'alto, 1 dal basso.
    pub pagina: (f32, f32),
}

impl Moves<'_> {
    /// Nothing moving: everything where it rests.
    pub const REST: Self = Self { clock: ClockFrame::Rest, clock_was: "", live: 1.0, bars: None, elenco: 0.0, cede: 0.0, vuoto: (0, 0.0), voci: 0.0, pagina: (1.0, 1.0) };
}

/// Cosa c'è accanto all'ora (`SystemSnapshot::accanto`).
pub const IL_MESE: u8 = 0;
pub const GLI_IMPEGNI: u8 = 1;
/// Dove comincia, e dove finisce la colonna dell'ora quando accanto c'è qualcosa.
const ACCANTO_X: f32 = 350.0;
const COLONNA: f32 = 326.0;
/// La data, il titolo della prossima cosa e quando è.
const RIGA_H: f32 = 18.0;

/// La Home. In alto il giorno e il tempo che fa, in mezzo l'ora, in basso la prossima cosa.
pub fn draw<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, home: &Focus, sys: &SystemSnapshot, moves: &Moves<'_>) {
    let sola = sys.accanto > GLI_IMPEGNI;
    let (fino, alta, mezzo) = if sola { (RIGHT, 128.0, 111.0) } else { (COLONNA, 104.0, 104.0) };
    // Con le cifre più larghe l'ora si abbassa quanto basta, e resta a metà.
    let h = libm::floorf(f32::min(alta, (fino - LEFT) / grande::larga(&home.clock, standby::cifre(), 1.0).max(0.01)));
    standby::ora(painter, moves.clock, moves.clock_was, &home.clock, LEFT - h * 0.03, mezzo + h * 0.5, h, PIENA);
    sopra_l_ora(painter, home, moves, fino);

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
            let _ = write!(quando, "alle {time}");
        }
        _ => {
            let _ = quando.push_str(&home.detail);
        }
    }
    let luce = if home.peak { PIENA } else { MEDIA };
    if sola {
        // Una riga sola, da un lato all'altro: a sinistra cosa, a destra quando.
        let largo = standby::riga(painter, &quando, RIGHT, 206.0, PICCOLA, 200.0, MEDIA, TextAlign::Right);
        standby::riga(painter, &home.title, LEFT, 206.0, RIGA_H, RIGHT - LEFT - largo - 20.0, luce, TextAlign::Left);
        return;
    }
    if quando.is_empty() {
        standby::riga(painter, &home.title, LEFT, 200.0, RIGA_H, fino - LEFT, luce, TextAlign::Left);
    } else {
        standby::riga(painter, &home.title, LEFT, 184.0, RIGA_H, fino - LEFT, luce, TextAlign::Left);
        standby::riga(painter, &quando, LEFT, 207.0, PICCOLA - 1.0, fino - LEFT, MEDIA, TextAlign::Left);
    }
    if sys.accanto == IL_MESE {
        mese(painter, sys);
    } else {
        accanto(painter, home);
    }
}

/// La riga sopra l'ora: il giorno, il tempo che fa, quello che sta succedendo e le eccezioni.
fn sopra_l_ora<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, home: &Focus, moves: &Moves<'_>, fino: f32) {
    const BASE: f32 = 34.0;
    let segno_y = BASE - 9.0;
    let mut x = LEFT + standby::riga(painter, &home.date, LEFT, BASE, RIGA_H, 130.0, PIENA, TextAlign::Left) + 16.0;
    if let Some(sky) = home.sky {
        stroke::draw_glyph_stroked(painter, sky, x + 11.0, segno_y, 22.0, 2.2, MEDIA);
        let mut gradi = String::<12>::new();
        let _ = write!(gradi, "{}\u{b0}", home.degrees);
        x += 28.0 + standby::riga(painter, &gradi, x + 28.0, BASE, RIGA_H, 60.0, MEDIA, TextAlign::Left) + 14.0;
    }
    // Da destra le eccezioni: batteria bassa, telefono lontano, ascolto in pausa. Se tutto va bene, niente.
    let mut destra = fino;
    for chip in &home.chips {
        let serve = grande::larga(&chip.words, grande::Cifre::Alte, PICCOLA) + if chip.words.is_empty() { 20.0 } else { 26.0 };
        if destra - serve < x {
            break;
        }
        standby::riga(painter, &chip.words, destra, BASE - 1.0, PICCOLA, 80.0, MEDIA, TextAlign::Right);
        stroke::draw_glyph_stroked(painter, chip.icon, destra - serve + 10.0, segno_y, 20.0, 2.2, MEDIA);
        destra -= serve + 10.0;
    }
    if destra - 20.0 >= x {
        match (moves.bars, home.listening) {
            (Some(bars), _) => {
                ListeningMark::draw(painter, bars, destra - 10.0, segno_y, MEDIA);
                destra -= 30.0;
            }
            (None, Some(registra)) => {
                stroke::draw_glyph_stroked(painter, Glyph::Mic, destra - 10.0, segno_y, 20.0, 2.2, if registra { PIENA } else { LIEVE });
                destra -= 30.0;
            }
            (None, None) => {}
        }
    }
    // Il timer, o le notifiche nuove: una cosa per volta, se c'è posto.
    if let Some(line) = home.live.first().filter(|_| destra - x >= 52.0) {
        let entra = 1.0 - moves.live.clamp(0.0, 1.0);
        painter.with_layer(VisualProps::IDENTITY.with_offset(entra * 3.0 * motion::TRAVEL_PX, 0.0).with_opacity(1.0 - entra), |painter| {
            stroke::draw_glyph_stroked(painter, line.icon, x + 10.0, segno_y, 20.0, 2.2, PIENA);
            standby::riga_col_numero(painter, &line.words, x + 26.0, BASE - 1.0, PICCOLA, destra - x - 26.0, PIENA);
        });
    }
}

const MESI: [&str; 12] =
    ["Gennaio", "Febbraio", "Marzo", "Aprile", "Maggio", "Giugno", "Luglio", "Agosto", "Settembre", "Ottobre", "Novembre", "Dicembre"];

/// Quanti giorni ha il mese.
fn giorni(anno: u16, mese: u8) -> u8 {
    match mese {
        2 if anno % 4 == 0 && (anno % 100 != 0 || anno % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Il mese, come il calendario di Apple: il nome, le iniziali dei giorni dal lunedì, e oggi dentro un cerchio pieno.
/// Occupa la destra della lente. Finché l'ora non si sa non c'è.
pub(crate) fn mese<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, sys: &SystemSnapshot) {
    const COLONNE: f32 = 24.5;
    const H: f32 = 13.0;
    let Some(nome) = MESI.get(usize::from(sys.month).wrapping_sub(1)).filter(|_| (1..=7).contains(&sys.weekday) && (1..=31).contains(&sys.day)) else {
        return;
    };
    let centro = |colonna: u8| ACCANTO_X + 12.5 + f32::from(colonna) * COLONNE;
    standby::riga(painter, nome, ACCANTO_X + 6.0, 34.0, RIGA_H, RIGHT - ACCANTO_X - 6.0, PIENA, TextAlign::Left);
    for (n, iniziale) in ["L", "M", "M", "G", "V", "S", "D"].into_iter().enumerate() {
        painter.draw_big(iniziale, centro(n as u8), 59.0, 12.0, grande::Cifre::Alte, LIEVE, 255, TextAlign::Center);
    }
    // In che colonna cade il primo.
    let primo = (i32::from(sys.weekday) - i32::from(sys.day)).rem_euclid(7) as u8;
    for giorno in 1..=giorni(sys.year, sys.month) {
        let posto = primo + giorno - 1;
        let (x, y) = (centro(posto % 7), 82.0 + f32::from(posto / 7) * 24.0);
        let oggi = giorno == sys.day;
        if oggi {
            painter.fill_circle(x, y, 11.5, PIENA, 255);
        }
        let mut numero = String::<3>::new();
        let _ = write!(numero, "{giorno}");
        let luce = if oggi { 0 } else if posto % 7 >= 5 { LIEVE } else { MEDIA };
        painter.draw_big(&numero, x, y + H * 0.5, H, grande::Cifre::Alte, luce, 255, TextAlign::Center);
    }
}

/// Quello che resta della giornata, accanto all'ora: cosa, e sotto quando.
fn accanto<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, home: &Focus) {
    let largo = RIGHT - ACCANTO_X;
    if home.rows.is_empty() {
        standby::riga(painter, "Niente da fare", ACCANTO_X, 34.0, PICCOLA, largo, LIEVE, TextAlign::Left);
        return;
    }
    for (n, row) in home.rows.iter().enumerate() {
        let base = 34.0 + n as f32 * 50.0;
        standby::riga(painter, &row.title, ACCANTO_X, base, PICCOLA, largo, if row.late { PIENA } else { MEDIA }, TextAlign::Left);
        let sotto = if row.due.is_empty() { "da fare" } else { &row.due };
        standby::riga(painter, sotto, ACCANTO_X, base + 21.0, 13.0, largo, LIEVE, TextAlign::Left);
    }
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

/// Ticking off a to-do on a made page: for [`UNDO_MS`] another press has it back. Only after that is the phone told, and
/// what it is told is where the to-do is in the list as the list is then, found again by what it says.
#[derive(Debug, Clone, Default)]
pub struct TickOff {
    ticked: Option<TickedOff>,
}

impl TickOff {
    pub const fn new() -> Self {
        Self { ticked: None }
    }

    pub const fn ticked(&self) -> Option<&TickedOff> {
        self.ticked.as_ref()
    }

    /// The to-do at `at` in the phone's list, ticked off from a made page.
    pub(crate) fn tick_at(&mut self, at: u8, todos: &[Todo]) {
        self.ticked = todos.get(at as usize).map(|todo| TickedOff { title: todo.title.clone(), index: at, ms: 0 });
    }

    /// Go on by `dt_s`. True once the to-do that was ticked off can no longer be had back:
    /// [`Self::settle`] then says what to do about it.
    pub fn tick(&mut self, dt_s: f32) -> bool {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return false;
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

    /// For the state hash.
    pub fn mark(&self, hasher: &mut io_local_ui::StateHasher) {
        hasher.write_bool(self.ticked.is_some());
    }
}

/// Quello che si muove: la cifra che cambia al minuto, la riga di quello che sta succedendo che entra, il segno
/// dell'ascolto, il rullo dell'elenco aperto e la pagina che arriva.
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
    live: Run,
    lines: u8,
    listen: ListeningMark,
    settle: Settle,
    elenco: Glide,
    /// Una pagina intera che cede a uno scatto a vuoto, in altezze di lente.
    cede: Glide,
    /// Il posto lasciato da una voce tolta, che si chiude da 1 a 0.
    vuoto: Glide,
    vuoto_da: u8,
    /// In diretta: di quanti punti le frasi sono ancora lontane dal loro posto (sotto zero, più in alto).
    voci: Glide,
    /// Quale pagina è davanti: cambiandola il rullo non corre, parte già al suo posto, ed è la pagina che arriva.
    quale: Option<u8>,
    pagina: Run,
    da_sotto: bool,
}

impl HomeMotion {
    pub const fn new() -> Self {
        Self {
            now: 0,
            part_ms: 0.0,
            clock: ClockMotion::Rest,
            shown: String::new(),
            was: String::new(),
            live: Run::REST,
            lines: u8::MAX,
            listen: ListeningMark::new(),
            settle: Settle::new(),
            elenco: Glide::at(0.0),
            cede: Glide::at(0.0),
            vuoto: Glide::at(0.0),
            vuoto_da: 0,
            voci: Glide::at(0.0),
            quale: None,
            pagina: Run::REST,
            da_sotto: true,
        }
    }

    /// The dashboard has come up on a display that was off or showing something else: it is whole in its first picture.
    pub fn wake(&mut self) {
        self.clock = ClockMotion::Rest;
        self.shown.clear();
        self.lines = u8::MAX;
    }

    /// Go on by `dt_s`, with what the Home shows now (none when it is not in front) and how loud the speech heard is
    /// (0 for none).
    pub fn tick(&mut self, dt_s: f32, home: Option<&Focus>, speech: u8, policy: MotionPolicy) {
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
            // Another line comes in; not the ones there as the display comes on.
            let lines = home.live.len() as u8;
            if lines > self.lines {
                self.live = Run::begin(now, motion::ms::IN, policy);
            }
            self.lines = lines;
        } else {
            self.shown.clear();
            self.lines = u8::MAX;
        }
        if speech > 0 {
            self.listen.heard(now, speech);
        }
        let moving = self.moving();
        self.settle.wants(moving);
    }

    /// Uno scatto dove non c'è altro: quello che è davanti cede un poco e torna. Un rullo di un ottavo di voce, una
    /// pagina intera di otto punti.
    pub fn tira(&mut self, avanti: bool, pagina_intera: bool, policy: MotionPolicy) {
        let quanto = if pagina_intera { 0.036 } else { 0.12 };
        let chi = if pagina_intera { &mut self.cede } else { &mut self.elenco };
        chi.tira(self.now, if avanti { quanto } else { -quanto }, policy);
        self.settle.wants(true);
    }

    /// La voce `da` dell'elenco non c'è più: quelle dopo salgono a prendere il suo posto, invece di trovarcisi.
    pub fn togli(&mut self, da: u8, policy: MotionPolicy) {
        self.vuoto_da = da;
        self.vuoto.snap(self.vuoto.value(self.now) + 1.0);
        self.vuoto.set(self.now, 0.0, policy);
        self.settle.wants(true);
    }

    /// In diretta è arrivata una frase, o si va avanti e indietro nel tempo: le frasi partono da `punti` più in basso (più in
    /// alto, sotto zero) e vanno al loro posto.
    pub fn spinge(&mut self, punti: f32, policy: MotionPolicy) {
        let da = (self.voci.value(self.now) + punti).clamp(-220.0, 220.0);
        self.voci.snap(da);
        self.voci.set(self.now, 0.0, policy);
        self.settle.wants(true);
    }

    /// Le voci sopra quella scelta sono cambiate di numero: lei resta dov'è, senza correre.
    pub fn sposta(&mut self, quante: f32) {
        self.elenco.snap(self.elenco.value(self.now) + quante);
    }

    /// Quale pagina è davanti, e dove deve andare il suo rullo. La pagina 0 è la Home: ci si torna dall'alto.
    pub fn gira(&mut self, quale: u8, elenco: f32, policy: MotionPolicy) {
        let now = self.now;
        if self.quale != Some(quale) {
            // La prima è già arrivata con l'app.
            if let Some(prima) = self.quale {
                self.pagina = Run::begin(now, motion::ms::IN, policy);
                self.da_sotto = quale > prima;
            }
            self.quale = Some(quale);
            self.elenco.snap(elenco);
            self.voci.snap(0.0);
        } else if self.elenco.target() != elenco {
            self.elenco.set(now, elenco, policy);
        }
        let moving = self.moving();
        self.settle.wants(moving);
    }

    /// Whether anything is on its way: frames are wanted one after another only while it is.
    pub fn moving(&self) -> bool {
        let now = self.now;
        self.pagina.wants_frame(now)
            || self.elenco.wants_frame(now)
            || self.vuoto.wants_frame(now)
            || self.voci.wants_frame(now)
            || self.cede.wants_frame(now)
            || self.clock.wants_frame(now)
            || self.live.wants_frame(now)
    }

    /// Whether frames are wanted: something moves, or has stopped and is not yet drawn at rest.
    pub fn wants_frames(&self) -> bool {
        self.settle.owed() || self.moving()
    }

    /// A frame has been drawn with [`Self::frame`].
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
            live: if self.live.wants_frame(now) { self.live.eased(now) } else { 1.0 },
            bars: self.bars(policy),
            elenco: self.elenco.value(now),
            cede: self.cede.value(now) * 220.0,
            vuoto: (self.vuoto_da, self.vuoto.value(now)),
            voci: self.voci.value(now),
            pagina: (if self.pagina.wants_frame(now) { self.pagina.eased(now) } else { 1.0 }, if self.da_sotto { 1.0 } else { -1.0 }),
        }
    }
}

impl Default for HomeMotion {
    fn default() -> Self {
        Self::new()
    }
}
