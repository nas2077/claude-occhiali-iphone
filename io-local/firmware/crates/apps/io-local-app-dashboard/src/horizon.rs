//! The waking day as one line, with the meetings marked on it and a marker where now is. It
//! was the middle of the first resting dashboard; it is now on the page to its left, with
//! "Look around" on.

use core::fmt::Write;

use heapless::{String, Vec};
use io_local_app_sdk::SystemSnapshot;
use io_local_ui::stroke::tier;
use io_local_ui::{RenderBackend, StereoPainter, TextAlign};

use crate::board::*;
use crate::focus::SOON_MIN;
use crate::home;

/// The hours the day line spans.
pub const DAY_FROM_H: u16 = 7;
pub const DAY_TO_H: u16 = 21;

/// An event on the day line: where it starts and ends, 0 at the line's left to 1 at its right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub from: f32,
    pub to: f32,
    pub tone: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    pub marks: Vec<Mark, 8>,
    /// Where now is on the line, 0 to 1; none outside its hours.
    pub now: Option<f32>,
    /// The day is over: the whole line is as dim as the part of it that has gone by.
    pub over: bool,
}

pub fn day(board: &Board, sys: &SystemSnapshot) -> Day {
    let now = sys.hour as u16 * 60 + sys.minute as u16;
    let (from, to) = (DAY_FROM_H * 60, DAY_TO_H * 60);
    let along = |minute: u16| (minute.clamp(from, to) - from) as f32 / (to - from) as f32;
    let mut out = Day { marks: Vec::new(), now: (from..=to).contains(&now).then(|| along(now)), over: now > to };
    // The one that matters now is at full brightness: what is on, or what starts in minutes.
    let mut coming = home::coming(board, now);
    let hot = match coming.next() {
        Some(event) if event.start <= now => match coming.next() {
            Some(next) if next.start - now <= SOON_MIN => Some(next.start),
            _ => Some(event.start),
        },
        Some(event) if event.start - now <= SOON_MIN => Some(event.start),
        _ => None,
    };
    for event in home::events(board).filter(|event| event.end > from && event.start < to) {
        let tone = if hot == Some(event.start) && event.end > now {
            tier::PEAK
        } else if event.start > now {
            tier::TEXT
        } else {
            tier::TRACE
        };
        if tone == tier::PEAK && event.start < now {
            // The one that is on: what has gone of it is dim, what is left is bright.
            let _ = out.marks.push(Mark { from: along(event.start), to: along(now), tone: tier::TRACE });
            let _ = out.marks.push(Mark { from: along(now), to: along(event.end), tone });
            continue;
        }
        let _ = out.marks.push(Mark { from: along(event.start), to: along(event.end.max(event.start)), tone });
    }
    out
}

/// Draw the line from `left` to `right` with its middle at `y`: it takes 16 px above that
/// and 32 below, with the hours' numbers.
pub fn draw_day<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, day: &Day, left: f32, right: f32, y: f32) {
    let x = |part: f32| left + (right - left) * part;
    match day.now {
        Some(now) => {
            // Gone by, then still to come, with a gap for the marker.
            let at = x(now);
            if at - 5.0 > left {
                painter.stroke_line(left, y, at - 5.0, y, 2.0, true, tier::TRACE, 255);
            }
            if at + 5.0 < right {
                painter.stroke_line(at + 5.0, y, right, y, 2.0, true, tier::QUIET, 255);
            }
        }
        None => painter.stroke_line(left, y, right, y, 2.0, true, if day.over { tier::TRACE } else { tier::QUIET }, 255),
    }
    let hours = (DAY_TO_H - DAY_FROM_H) as f32;
    for hour in DAY_FROM_H..=DAY_TO_H {
        let part = (hour - DAY_FROM_H) as f32 / hours;
        let at = x(part);
        let big = hour % 3 == 0;
        let ahead = day.now.map_or(!day.over, |now| part > now);
        let tone = if big && ahead { tier::QUIET } else { tier::TRACE };
        painter.stroke_line(at, y + 5.0, at, y + if big { 11.0 } else { 8.0 }, 2.0, false, tone, 255);
        let clear = day.now.is_none_or(|now| (at - x(now)).abs() > 16.0);
        if big && hour != DAY_FROM_H && hour != DAY_TO_H && clear {
            let mut label = String::<4>::new();
            let _ = write!(label, "{}", if hour % 12 == 0 { 12 } else { hour % 12 });
            painter.draw_text(&label, at, y + 14.0 + 16.0 * 0.8, 16, tier::TEXT, 255, TextAlign::Center);
        }
    }
    for mark in &day.marks {
        let (from, to) = (x(mark.from) + 2.0, (x(mark.to) - 2.0).max(x(mark.from) + 2.0));
        painter.stroke_line(from, y - 6.0, to, y - 6.0, 4.0, true, mark.tone, 255);
    }
    if let Some(now) = day.now {
        painter.stroke_line(x(now), y - 16.0, x(now), y + 12.0, 3.0, true, tier::PEAK, 255);
    }
}
