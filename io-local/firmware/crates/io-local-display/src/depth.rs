//! How far each eye's picture is moved for each distance, as the factory measured it for this
//! pair of glasses.
//!
//! The factory sector has it at +0x325 as text: `Y`, then for near, middle and far the left
//! eye's pixels, the right eye's and the distance that gives in metres, then the level to start
//! with. Positive is to the right, as here. Stock (1.0.8.22: parsed at file offset 0x6bb098,
//! applied at 0x6c2070) moves the picture by the same total, part of it in memory and part with
//! the panel's own column register; here all of it is in memory, by where the scanout starts.

use crate::DistancePreset;

/// Where the text is in the factory sector, and how much of it can matter.
pub const FACTORY_DEPTH_OFF: u32 = 0x325;
pub const FACTORY_DEPTH_LEN: usize = 127;
/// Stock refuses more than this for either eye.
const MOST_PX: i32 = 16;

fn pixels(field: &str) -> Option<i8> {
    let px: i32 = field.trim().parse().ok()?;
    (-MOST_PX..=MOST_PX).contains(&px).then_some(px as i8)
}

/// Pixels to the right for the left and the right eye: near, middle, far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FactoryDepth([(i8, i8); 3]);

impl FactoryDepth {
    /// `None` unless all of it is there, within stock's limits, and nearer brings the two
    /// pictures nearer to each other.
    pub fn parse(text: &[u8]) -> Option<Self> {
        let end = text.iter().position(|&b| b == 0 || b == 0xFF).unwrap_or(text.len());
        let mut fields = core::str::from_utf8(&text[..end]).ok()?.split(',');
        if fields.next()? != "Y" {
            return None;
        }
        let mut levels = [(0, 0); 3];
        for level in &mut levels {
            *level = (pixels(fields.next()?)?, pixels(fields.next()?)?);
            // The distance is not used, but it must be there.
            if !fields.next()?.starts_with(|c: char| c.is_ascii_digit()) {
                return None;
            }
        }
        let apart = |(left, right): (i8, i8)| left as i16 - right as i16;
        (apart(levels[0]) > apart(levels[1]) && apart(levels[1]) > apart(levels[2])).then_some(Self(levels))
    }

    /// What to move the two eyes' pictures by; `None` for a distance the factory did not measure.
    pub const fn shifts(&self, distance: DistancePreset) -> Option<(i16, i16)> {
        let (left, right) = match distance {
            DistancePreset::Near => self.0[0],
            DistancePreset::Medium => self.0[1],
            DistancePreset::Far => self.0[2],
            DistancePreset::Custom(_) => return None,
        };
        Some((left as i16, right as i16))
    }
}

/// What to move the two eyes' pictures by: as the factory measured this pair when that is asked
/// for and there (`factory`), else the distance's own figure, the same for every pair.
pub fn shifts(factory: Option<FactoryDepth>, asked: bool, distance: DistancePreset) -> (i16, i16) {
    factory
        .filter(|_| asked)
        .and_then(|depth| depth.shifts(distance))
        .unwrap_or((distance.left_shift_px(), distance.right_shift_px()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_factory_text_is_read() {
        let mut text = [0u8; FACTORY_DEPTH_LEN];
        let said = b"Y,10,-8,1.447,-4,2,2.334,-16,14,5.813,2";
        text[..said.len()].copy_from_slice(said);
        let depth = FactoryDepth::parse(&text).unwrap();
        assert_eq!(depth.shifts(DistancePreset::Near), Some((10, -8)));
        assert_eq!(depth.shifts(DistancePreset::Medium), Some((-4, 2)));
        assert_eq!(depth.shifts(DistancePreset::Far), Some((-16, 14)));
        assert_eq!(depth.shifts(DistancePreset::Custom(6)), None);
    }

    #[test]
    fn the_factory_measure_is_used_only_when_asked_for_and_there() {
        let measured = FactoryDepth::parse(b"Y,10,-8,1.447,-4,2,2.334,-16,14,5.813,2");
        for distance in [DistancePreset::Near, DistancePreset::Medium, DistancePreset::Far] {
            let fixed = (distance.left_shift_px(), distance.right_shift_px());
            assert_eq!(shifts(measured, false, distance), fixed);
            assert_eq!(shifts(None, true, distance), fixed);
            assert_eq!(Some(shifts(measured, true, distance)), measured.unwrap().shifts(distance));
        }
    }

    #[test]
    fn anything_else_is_refused() {
        for text in [
            &b""[..],
            b"\xFF\xFF\xFF\xFF",
            b"N,10,-8,1.447,-4,2,2.334,-16,14,5.813,2",
            // Cut short, out of bounds, not numbers.
            b"Y,10,-8,1.447,-4,2,2.334,-16,14",
            b"Y,10,-8,1.447,-4,2,2.334,-17,14,5.813,2",
            b"Y,10,-8,1.447,x,2,2.334,-16,14,5.813,2",
            b"Y,10,-8,near,-4,2,2.334,-16,14,5.813,2",
            // Near farther out than far.
            b"Y,-16,14,1.447,-4,2,2.334,10,-8,5.813,2",
            b"Y,0,0,1.447,0,0,2.334,0,0,5.813,2",
        ] {
            assert_eq!(FactoryDepth::parse(text), None, "{text:?}");
        }
    }
}
