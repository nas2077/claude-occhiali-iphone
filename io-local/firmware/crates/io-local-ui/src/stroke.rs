//! The drawing kit of the dashboard: four brightness tiers, numerals drawn from lines and arcs
//! at any height, and a small set of icons on a 24-unit grid.
//!
//! Every shape is first a list of [`Stroke`]s in its own units (a numeral in fractions of its
//! height, an icon in grid units), so the geometry can be checked without a display, and is
//! then drawn by [`draw_numerals`] and [`draw_glyph`]. Angles are degrees, measured as the
//! display measures them: 0 to the right, 90 down.

use crate::backend::{RectF, RenderBackend, StereoPainter, TextAlign};

/// The four brightness tiers, of the display's sixteen levels.
pub mod tier {
    use crate::backend::luma;
    /// 15 of 15: now, selected, the one thing.
    pub const PEAK: u8 = luma::BRIGHT;
    /// 11 of 15: everything that is read.
    pub const TEXT: u8 = luma::TEXT;
    /// 7 of 15: labels, units, later, not selected.
    pub const QUIET: u8 = luma::DIM;
    /// 4 of 15: rules and ticks only, never words.
    pub const TRACE: u8 = luma::SUBTLE;
}

/// The thinnest line drawn, in pixels.
pub const MIN_STROKE: f32 = 2.0;

/// One piece of a shape, in the shape's own units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stroke<'a> {
    /// A line through these points.
    Line(&'a [(f32, f32)]),
    /// Part of a circle, from one angle round to another.
    Arc { c: (f32, f32), r: f32, from: f32, to: f32 },
    /// A filled dot.
    Dot { c: (f32, f32), r: f32 },
    /// A dot as wide as the stroke it is drawn with (the colon, the full stop).
    Point { c: (f32, f32) },
    /// The outline of a box with rounded corners.
    Round { min: (f32, f32), max: (f32, f32), r: f32 },
}

/// The stroke for a numeral `height` pixels tall: a sixteenth of it, and never under 2 px.
pub fn numeral_stroke(height: f32) -> f32 {
    (height / 16.0).max(MIN_STROKE)
}

/// The space between two numerals, as a part of their height.
pub const NUMERAL_GAP: f32 = 0.2;

/// How wide `ch` is, as a part of the height. A character with no shape is as wide as a space.
pub fn numeral_advance(ch: char) -> f32 {
    match ch {
        '1' => 0.36,
        ':' | '.' => 0.14,
        '-' => 0.4,
        '0' | '2'..='9' => 0.58,
        _ => 0.3,
    }
}

/// How wide `text` is drawn `height` tall.
pub fn numerals_width(text: &str, height: f32) -> f32 {
    let count = text.chars().count();
    let wide: f32 = text.chars().map(numeral_advance).sum();
    (wide + NUMERAL_GAP * count.saturating_sub(1) as f32) * height
}

/// The strokes of one numeral, in parts of its height: across from 0 to [`numeral_advance`],
/// down from 0 to 1.
pub fn numeral_strokes(ch: char, emit: &mut dyn FnMut(Stroke<'_>)) {
    let arc = |c: (f32, f32), r: f32, from: f32, to: f32| Stroke::Arc { c, r, from, to };
    match ch {
        '0' => {
            emit(arc((0.29, 0.29), 0.29, 180.0, 360.0));
            emit(arc((0.29, 0.71), 0.29, 0.0, 180.0));
            emit(Stroke::Line(&[(0.0, 0.29), (0.0, 0.71)]));
            emit(Stroke::Line(&[(0.58, 0.29), (0.58, 0.71)]));
        }
        '1' => emit(Stroke::Line(&[(0.04, 0.2), (0.26, 0.0), (0.26, 1.0)])),
        '2' => {
            emit(arc((0.29, 0.29), 0.29, 195.0, 395.0));
            emit(Stroke::Line(&[(0.5275, 0.456), (0.0, 1.0), (0.58, 1.0)]));
        }
        '3' => {
            emit(arc((0.29, 0.26), 0.26, 205.0, 450.0));
            emit(arc((0.29, 0.76), 0.24, 270.0, 515.0));
        }
        '4' => emit(Stroke::Line(&[(0.46, 1.0), (0.46, 0.0), (0.0, 0.7), (0.58, 0.7)])),
        '5' => {
            emit(Stroke::Line(&[(0.52, 0.0), (0.1, 0.0), (0.0626, 0.4596)]));
            emit(arc((0.27, 0.69), 0.31, 228.0, 490.0));
        }
        '6' => {
            emit(Stroke::Line(&[(0.44, 0.0), (0.0175, 0.611)]));
            emit(arc((0.29, 0.71), 0.29, 0.0, 360.0));
        }
        '7' => emit(Stroke::Line(&[(0.0, 0.0), (0.58, 0.0), (0.2, 1.0)])),
        '8' => {
            emit(arc((0.29, 0.25), 0.25, 0.0, 360.0));
            emit(arc((0.29, 0.74), 0.26, 0.0, 360.0));
        }
        '9' => {
            emit(Stroke::Line(&[(0.14, 1.0), (0.5625, 0.389)]));
            emit(arc((0.29, 0.29), 0.29, 0.0, 360.0));
        }
        ':' => {
            emit(Stroke::Point { c: (0.07, 0.3) });
            emit(Stroke::Point { c: (0.07, 0.72) });
        }
        '.' => emit(Stroke::Point { c: (0.07, 0.96) }),
        '-' => emit(Stroke::Line(&[(0.04, 0.52), (0.36, 0.52)])),
        _ => {}
    }
}

/// The icons the dashboard and the banner use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Glyph {
    Sun,
    /// A clear night.
    Moon,
    /// Sun behind a cloud.
    Partly,
    Cloud,
    Rain,
    Snow,
    Calendar,
    Timer,
    Bell,
    Mic,
    Pause,
    Battery,
    /// The phone is not connected.
    LinkLost,
    Todo,
    /// An answer: a six-rayed spark.
    Spark,
    ChevLeft,
    ChevRight,
}

impl Glyph {
    pub const ALL: [Self; 17] = [
        Self::Sun,
        Self::Moon,
        Self::Partly,
        Self::Cloud,
        Self::Rain,
        Self::Snow,
        Self::Calendar,
        Self::Timer,
        Self::Bell,
        Self::Mic,
        Self::Pause,
        Self::Battery,
        Self::LinkLost,
        Self::Todo,
        Self::Spark,
        Self::ChevLeft,
        Self::ChevRight,
    ];
}

/// Un logo pieno, accanto ai segni fatti di linee, sembra grande uguale a questa parte della loro misura.
pub(crate) const MARCHIO: f32 = 0.88;

/// The side of the grid icons are drawn on.
pub const GLYPH_GRID: f32 = 24.0;

fn cloud(dx: f32, dy: f32, s: f32, emit: &mut dyn FnMut(Stroke<'_>)) {
    let q = |u: f32, v: f32| (12.0 + (u - 12.0) * s + dx, 12.0 + (v - 12.0) * s + dy);
    emit(Stroke::Arc { c: q(8.0, 14.0), r: 4.0 * s, from: 90.0, to: 270.0 });
    emit(Stroke::Arc { c: q(12.5, 10.5), r: 5.0 * s, from: 195.0, to: 345.0 });
    emit(Stroke::Arc { c: q(17.0, 14.0), r: 4.0 * s, from: 285.0, to: 450.0 });
    emit(Stroke::Line(&[q(8.0, 18.0), q(17.0, 18.0)]));
}

/// A ray of a sun or a spark about `c`: from `near` to `far` out, at `degrees`.
fn ray(c: (f32, f32), near: f32, far: f32, degrees: f32, emit: &mut dyn FnMut(Stroke<'_>)) {
    let (sin, cos) = (libm::sinf(degrees.to_radians()), libm::cosf(degrees.to_radians()));
    emit(Stroke::Line(&[(c.0 + near * cos, c.1 + near * sin), (c.0 + far * cos, c.1 + far * sin)]));
}

/// The strokes of an icon, on a grid from 0 to [`GLYPH_GRID`] each way.
pub fn glyph_strokes(glyph: Glyph, emit: &mut dyn FnMut(Stroke<'_>)) {
    let arc = |c: (f32, f32), r: f32, from: f32, to: f32| Stroke::Arc { c, r, from, to };
    match glyph {
        Glyph::Sun => {
            emit(arc((12.0, 12.0), 4.2, 0.0, 360.0));
            for step in 0..8 {
                ray((12.0, 12.0), 7.4, 10.0, step as f32 * 45.0, emit);
            }
        }
        Glyph::Moon => {
            // A crescent: the outside of one circle and the inside of another, meeting at two points.
            emit(arc((11.0, 13.0), 8.0, 13.7, 256.3));
            emit(arc((15.0, 9.0), 7.0, 57.4, 212.6));
        }
        Glyph::Cloud => cloud(0.0, -1.5, 1.0, emit),
        Glyph::Partly => {
            emit(arc((8.5, 8.5), 3.4, 150.0, 330.0));
            for degrees in [180.0, 225.0, 270.0, 315.0] {
                ray((8.5, 8.5), 5.6, 7.6, degrees, emit);
            }
            cloud(1.5, 1.5, 0.9, emit);
        }
        Glyph::Rain => {
            cloud(0.0, -4.0, 1.0, emit);
            for u in [8.5, 12.5, 16.5] {
                emit(Stroke::Line(&[(u, 17.5), (u - 1.6, 21.5)]));
            }
        }
        Glyph::Snow => {
            cloud(0.0, -4.0, 1.0, emit);
            for u in [8.0, 12.5, 17.0] {
                emit(Stroke::Dot { c: (u, 19.5), r: 1.2 });
            }
        }
        Glyph::Calendar => {
            emit(Stroke::Round { min: (3.5, 5.5), max: (20.5, 20.5), r: 2.5 });
            emit(Stroke::Line(&[(3.5, 10.5), (20.5, 10.5)]));
            emit(Stroke::Line(&[(8.0, 3.0), (8.0, 7.0)]));
            emit(Stroke::Line(&[(16.0, 3.0), (16.0, 7.0)]));
        }
        Glyph::Timer => {
            emit(arc((12.0, 13.5), 7.5, 0.0, 360.0));
            emit(Stroke::Line(&[(12.0, 9.0), (12.0, 13.5), (15.0, 15.5)]));
            emit(Stroke::Line(&[(9.5, 3.0), (14.5, 3.0)]));
        }
        Glyph::Bell => {
            emit(arc((12.0, 10.5), 5.5, 180.0, 360.0));
            emit(Stroke::Line(&[(6.5, 10.5), (6.5, 15.0), (4.5, 18.0), (19.5, 18.0), (17.5, 15.0), (17.5, 10.5)]));
            emit(arc((12.0, 19.5), 2.0, 20.0, 160.0));
            emit(Stroke::Line(&[(12.0, 3.0), (12.0, 5.0)]));
        }
        Glyph::Mic => {
            emit(arc((12.0, 7.0), 3.0, 180.0, 360.0));
            emit(arc((12.0, 12.0), 3.0, 0.0, 180.0));
            emit(Stroke::Line(&[(9.0, 7.0), (9.0, 12.0)]));
            emit(Stroke::Line(&[(15.0, 7.0), (15.0, 12.0)]));
            emit(arc((12.0, 12.0), 6.5, 0.0, 180.0));
            emit(Stroke::Line(&[(12.0, 18.5), (12.0, 21.5)]));
            emit(Stroke::Line(&[(8.5, 21.5), (15.5, 21.5)]));
        }
        Glyph::Pause => {
            emit(Stroke::Line(&[(8.5, 5.5), (8.5, 18.5)]));
            emit(Stroke::Line(&[(15.5, 5.5), (15.5, 18.5)]));
        }
        Glyph::Battery => {
            emit(Stroke::Round { min: (2.5, 7.0), max: (19.0, 17.0), r: 2.0 });
            emit(Stroke::Line(&[(22.0, 10.5), (22.0, 13.5)]));
            emit(Stroke::Line(&[(6.0, 10.5), (6.0, 13.5)]));
        }
        Glyph::LinkLost => {
            emit(arc((7.5, 12.0), 4.0, 90.0, 270.0));
            emit(arc((16.5, 12.0), 4.0, 270.0, 450.0));
            emit(Stroke::Line(&[(7.5, 8.0), (9.5, 8.0)]));
            emit(Stroke::Line(&[(7.5, 16.0), (9.5, 16.0)]));
            emit(Stroke::Line(&[(14.5, 8.0), (16.5, 8.0)]));
            emit(Stroke::Line(&[(14.5, 16.0), (16.5, 16.0)]));
            emit(Stroke::Line(&[(4.0, 21.0), (20.0, 3.0)]));
        }
        Glyph::Todo => {
            emit(arc((12.0, 12.0), 8.5, 0.0, 360.0));
            emit(Stroke::Line(&[(8.0, 12.3), (11.0, 15.2), (16.2, 9.0)]));
        }
        Glyph::Spark => {
            for step in 0..6 {
                ray((12.0, 12.0), 3.0, 9.5, step as f32 * 60.0 + 30.0, emit);
            }
        }
        Glyph::ChevLeft => emit(Stroke::Line(&[(14.5, 5.5), (8.0, 12.0), (14.5, 18.5)])),
        Glyph::ChevRight => emit(Stroke::Line(&[(9.5, 5.5), (16.0, 12.0), (9.5, 18.5)])),
    }
}

/// Draw one stroke: its units times `scale`, from `origin`, `width` pixels wide.
fn draw_stroke<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, stroke: Stroke<'_>, origin: (f32, f32), scale: f32, width: f32, tone: u8) {
    let at = |p: (f32, f32)| (origin.0 + p.0 * scale, origin.1 + p.1 * scale);
    match stroke {
        Stroke::Line(points) => {
            // Each piece has round ends, so the corners between them are round too.
            for pair in points.windows(2) {
                let (from, to) = (at(pair[0]), at(pair[1]));
                painter.stroke_line(from.0, from.1, to.0, to.1, width, true, tone, 255);
            }
        }
        Stroke::Arc { c, r, from, to } => {
            let c = at(c);
            if to - from >= 360.0 {
                painter.stroke_circle(c.0, c.1, r * scale, width, tone, 255);
            } else {
                painter.stroke_arc(c.0, c.1, r * scale, from.to_radians(), (to - from).to_radians(), width, tone, 255);
            }
        }
        Stroke::Dot { c, r } => {
            let c = at(c);
            painter.fill_circle(c.0, c.1, r * scale, tone, 255);
        }
        Stroke::Point { c } => {
            let c = at(c);
            painter.fill_circle(c.0, c.1, width * 0.62, tone, 255);
        }
        Stroke::Round { min, max, r } => {
            let (min, max) = (at(min), at(max));
            painter.stroke_rect(RectF::from_min_max(min.0, min.1, max.0, max.1), r * scale, width, tone, 255);
        }
    }
}

/// Draw `text` in stroke numerals `height` pixels tall with strokes `stroke` wide, its top at
/// `y`, and its left, middle or right at `x`. Returns how wide it is.
#[allow(clippy::too_many_arguments)]
pub fn draw_numerals<B: RenderBackend>(
    painter: &mut StereoPainter<'_, B>,
    text: &str,
    x: f32,
    y: f32,
    height: f32,
    stroke: f32,
    tone: u8,
    align: TextAlign,
) -> f32 {
    let wide = numerals_width(text, height);
    let mut left = match align {
        TextAlign::Left => x,
        TextAlign::Center => x - wide * 0.5,
        TextAlign::Right => x - wide,
    };
    for ch in text.chars() {
        numeral_strokes(ch, &mut |piece| draw_stroke(painter, piece, (left, y), height, stroke, tone));
        left += (numeral_advance(ch) + NUMERAL_GAP) * height;
    }
    wide
}

/// The small ring after a temperature: `x` is where the numerals end, `y` their top.
pub fn draw_degree<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, x: f32, y: f32, height: f32, stroke: f32, tone: u8) {
    painter.stroke_circle(x + 0.1 * height, y + 0.1 * height, 0.09 * height, (stroke * 0.8).max(1.5), tone, 255);
}

/// Draw an icon `size` pixels across, centred on (`cx`, `cy`). Its strokes are a twelfth of
/// its size and never under 2 px.
pub fn draw_glyph<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, glyph: Glyph, cx: f32, cy: f32, size: f32, tone: u8) {
    let scale = size / GLYPH_GRID;
    draw_glyph_stroked(painter, glyph, cx, cy, size, (2.0 * scale).max(MIN_STROKE), tone);
}

/// [`draw_glyph`] with strokes of a chosen width.
pub fn draw_glyph_stroked<B: RenderBackend>(painter: &mut StereoPainter<'_, B>, glyph: Glyph, cx: f32, cy: f32, size: f32, stroke: f32, tone: u8) {
    // Una risposta porta il logo di chi l'ha data.
    if glyph == Glyph::Spark {
        return crate::standby::marchio(painter, cx, cy, size * MARCHIO, tone, 255);
    }
    let scale = size / GLYPH_GRID;
    let origin = (cx - size * 0.5, cy - size * 0.5);
    glyph_strokes(glyph, &mut |piece| draw_stroke(painter, piece, origin, scale, stroke, tone));
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    /// The box round every stroke of a shape, with the line itself taken as having no width.
    fn bounds(strokes: &dyn Fn(&mut dyn FnMut(Stroke<'_>))) -> (f32, f32, f32, f32, usize) {
        let mut seen = (f32::MAX, f32::MAX, f32::MIN, f32::MIN, 0usize);
        let mut add = |p: (f32, f32)| {
            seen.0 = seen.0.min(p.0);
            seen.1 = seen.1.min(p.1);
            seen.2 = seen.2.max(p.0);
            seen.3 = seen.3.max(p.1);
        };
        let mut count = 0;
        strokes(&mut |piece| {
            count += 1;
            match piece {
                Stroke::Line(points) => {
                    assert!(points.len() >= 2);
                    points.iter().for_each(|p| add(*p));
                }
                Stroke::Arc { c, r, from, to } => {
                    assert!(r > 0.0 && to > from && to - from <= 360.0, "{piece:?}");
                    let steps = 72;
                    for step in 0..=steps {
                        let angle = (from + (to - from) * step as f32 / steps as f32).to_radians();
                        add((c.0 + r * angle.cos(), c.1 + r * angle.sin()));
                    }
                }
                Stroke::Dot { c, r } => {
                    add((c.0 - r, c.1 - r));
                    add((c.0 + r, c.1 + r));
                }
                Stroke::Point { c } => add(c),
                Stroke::Round { min, max, r } => {
                    assert!(r >= 0.0 && max.0 - min.0 >= 2.0 * r && max.1 - min.1 >= 2.0 * r);
                    add(min);
                    add(max);
                }
            }
        });
        seen.4 = count;
        seen
    }

    #[test]
    fn every_numeral_stays_inside_its_own_box() {
        for ch in "0123456789:.-".chars() {
            let (x0, y0, x1, y1, count) = bounds(&|emit| numeral_strokes(ch, emit));
            assert!(count > 0, "{ch} has no shape");
            let wide = numeral_advance(ch);
            let slack = 0.012;
            assert!(x0 >= -slack && x1 <= wide + slack, "{ch}: {x0}..{x1} of {wide}");
            assert!(y0 >= -slack && y1 <= 1.0 + slack, "{ch}: {y0}..{y1}");
        }
        // The digits stand on the same line and reach the same height, so a clock does not dance.
        for ch in "023456789".chars() {
            let (_, y0, _, y1, _) = bounds(&|emit| numeral_strokes(ch, emit));
            assert!(y0 < 0.02 && y1 > 0.98, "{ch}: {y0}..{y1}");
        }
        // And a character with no shape draws nothing and is as wide as a space.
        assert_eq!(bounds(&|emit| numeral_strokes('x', emit)).4, 0);
        assert_eq!(numeral_advance('x'), numeral_advance(' '));
    }

    #[test]
    fn numerals_are_as_wide_as_their_parts_and_never_thinner_than_two_pixels() {
        assert_eq!(numerals_width("", 76.0), 0.0);
        let one = numerals_width("8", 100.0);
        assert!((one - 58.0).abs() < 1e-3);
        // "9:41": 0.58 + 0.14 + 0.58 + 0.36 and three gaps of 0.2.
        assert!((numerals_width("9:41", 100.0) - 226.0).abs() < 1e-3);
        assert!((numerals_width("9:41", 50.0) - 113.0).abs() < 1e-3);
        assert_eq!(numeral_stroke(80.0), 5.0);
        assert_eq!(numeral_stroke(22.0), MIN_STROKE);
    }

    #[test]
    fn every_icon_stays_on_its_grid() {
        for glyph in Glyph::ALL {
            let (x0, y0, x1, y1, count) = bounds(&|emit| glyph_strokes(glyph, emit));
            assert!(count > 0, "{glyph:?} has no shape");
            // Half a unit is kept clear all round, for the width of the stroke itself.
            assert!(x0 >= 0.5 && y0 >= 0.5 && x1 <= 23.5 && y1 <= 23.5, "{glyph:?}: {x0},{y0}..{x1},{y1}");
            // Not a speck in a corner either: each fills at least half the grid one way.
            assert!((x1 - x0).max(y1 - y0) >= 12.0, "{glyph:?}");
        }
    }

    #[test]
    fn the_tiers_are_four_of_the_displays_sixteen_levels() {
        let level = |tone: u8| tone as u32 * 15 / 255;
        assert_eq!([level(tier::PEAK), level(tier::TEXT), level(tier::QUIET), level(tier::TRACE)], [15, 11, 7, 4]);
    }
}
