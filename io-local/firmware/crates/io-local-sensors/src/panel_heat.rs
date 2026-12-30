//! How hot the two display panels are, and what to do about it, as the stock firmware has it
//! (read out of Strix OS 1.0.8.22, `nuttx_ap.bin`).
//!
//! - Each panel reports its temperature in its register `0x5A` (read at 0x6bd558; stock looks
//!   once a minute, 0x6bae42), and only once its sensor has been switched on: registers
//!   `0x14 = 0xB2` and `0x3A = 0x01`, written at every power-on (0x6bd530). Register `0x17`,
//!   which the same minute's check also reads, is the right panel's mirror setting.
//! - Degrees = (register - factory offset) * 10 / 9 - 55. A register of 0 or 0xFF is no
//!   reading. Stock's own code has the fraction the other way up, * 9 / 10 (`iv654dsf_api.c`,
//!   0x6ba6dc: `add r1, r1, r1 lsl #3`, `sdiv r0, r1, #10`, `subs r0, #55`), but that cannot
//!   be what the factory calibrated to: on a real pair in a room both panels give exactly
//!   register - offset = 72, which is 25.0 degrees with * 10 / 9 (the offsets were plainly
//!   chosen for that) and an impossible 9.8 with stock's. So the factory's fraction is used.
//!   It also reads hotter than stock's above 25 degrees, so the limits act sooner, not later:
//!   stock's 80 would come at a register 150 over the offset, here at 122.
//! - The factory offsets are text, "left,right", 0x285 bytes into the factory record, which is
//!   0x2000 bytes at NOR 0xFF2000 and ends with the word 0x0135011B (`rn_fac_data_register_part`
//!   0x296110, the reader at 0x6bb7dc). The light sensor's coefficient is text at 0x439 (0x6b33e6).
//! - Stock warns at 80 and 85 degrees and switches the panel off at 100 (defaults at 0x290a10
//!   and 0x290a18); its own apps answer the warnings by lowering the brightness.
//!
//! Nothing here touches hardware: the firmware reads the register and the record and asks.

/// Where the factory record is in the NOR flash. It is only ever read.
pub const FACTORY_NOR_OFFSET: u32 = 0x00FF_2000;
/// The word that ends a valid record, and where it is.
pub const FACTORY_MAGIC: u32 = 0x0135_011B;
pub const FACTORY_MAGIC_AT: u32 = 0x1FFC;
/// The panel temperature offsets, as text.
pub const FACTORY_TEMP_OFFSETS_AT: u32 = 0x285;
pub const FACTORY_TEMP_OFFSETS_LEN: usize = 31;
/// The light sensor's coefficient, as text.
pub const FACTORY_LIGHT_COEFFICIENT_AT: u32 = 0x439;
pub const FACTORY_LIGHT_COEFFICIENT_LEN: usize = 32;

/// The panel register that holds its temperature, once the panel's sensor is on.
pub const PANEL_REG_TEMPERATURE: u8 = 0x5A;

/// Stock's figures, in degrees.
pub const WARN_C: i16 = 80;
pub const WARN_HIGH_C: i16 = 85;
pub const OFF_C: i16 = 100;
/// A warning ends only this many degrees under where it began.
pub const COOLING_C: i16 = 5;
/// How many readings running at or above [`OFF_C`] switch the panel off.
pub const OFF_READINGS: u8 = 2;
/// How long the panel then stays off.
pub const OFF_HOLD_MS: u64 = 5 * 60_000;
/// How often to look: once a minute as stock does, sooner once it is warm.
pub const LOOK_MS: u64 = 60_000;
pub const LOOK_WARM_MS: u64 = 10_000;

/// The two offsets out of the record's text ("12,-3"): left, then right. Stock takes each only
/// if it fits sixteen bits, and takes nothing if the text is empty or not two numbers.
pub fn parse_temp_offsets(text: &[u8]) -> Option<(i16, i16)> {
    let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
    let mut parts = text[..end].split(|&b| b == b',');
    let left = parse_i16(parts.next()?)?;
    let right = parse_i16(parts.next()?)?;
    parts.next().is_none().then_some((left, right))
}

fn parse_i16(text: &[u8]) -> Option<i16> {
    let (negative, digits) = match text.split_first() {
        Some((b'-', rest)) => (true, rest),
        _ => (false, text),
    };
    if digits.is_empty() || digits.len() > 5 {
        return None;
    }
    let mut value = 0i32;
    for &b in digits {
        if !b.is_ascii_digit() {
            return None;
        }
        value = value * 10 + (b - b'0') as i32;
    }
    i16::try_from(if negative { -value } else { value }).ok()
}

/// A panel's temperature in degrees from its register and its factory offset.
pub fn panel_temp_c(reg: u8, offset: i16) -> Option<i16> {
    if reg == 0 || reg == 0xFF {
        return None;
    }
    Some(((reg as i32 - offset as i32) * 10 / 9 - 55) as i16)
}

/// What the display is to do about its heat.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum PanelHeat {
    #[default]
    Cool,
    /// Stock's first warning: no brighter than half the chosen level.
    Warm,
    /// Stock's second warning: the floor.
    Hot,
    /// Stock's limit: off.
    Off,
}

impl PanelHeat {
    /// The brightest the display may be at this heat, around the level the owner chose.
    pub fn cap(self, chosen: u8) -> u8 {
        match self {
            PanelHeat::Cool => 255,
            PanelHeat::Warm => (chosen / 2).max(crate::ambient::AUTO_FLOOR.min(chosen)),
            PanelHeat::Hot | PanelHeat::Off => crate::ambient::AUTO_FLOOR.min(chosen),
        }
    }
}

/// Follows the panels' temperature from one reading to the next.
#[derive(Debug, Clone, Copy, Default)]
pub struct HeatWatch {
    heat: PanelHeat,
    over: u8,
}

impl HeatWatch {
    pub const fn new() -> Self {
        Self { heat: PanelHeat::Cool, over: 0 }
    }

    pub const fn heat(&self) -> PanelHeat {
        self.heat
    }

    /// Take one reading of both panels (the hotter one counts; `None` for a panel that gave
    /// none). With no reading at all nothing changes.
    pub fn step(&mut self, left_c: Option<i16>, right_c: Option<i16>) -> PanelHeat {
        let Some(hottest) = left_c.into_iter().chain(right_c).max() else {
            return self.heat;
        };
        if self.heat == PanelHeat::Off {
            // Left only by the firmware's own hold (`resume`), not by a reading.
            return self.heat;
        }
        self.over = if hottest >= OFF_C { self.over.saturating_add(1) } else { 0 };
        let rising = if self.over >= OFF_READINGS {
            PanelHeat::Off
        } else if hottest >= WARN_HIGH_C {
            PanelHeat::Hot
        } else if hottest >= WARN_C {
            PanelHeat::Warm
        } else {
            PanelHeat::Cool
        };
        // Cooling, a warning is given up only once the panel is well under where it began.
        let falling = if hottest >= WARN_HIGH_C - COOLING_C {
            PanelHeat::Hot
        } else if hottest >= WARN_C - COOLING_C {
            PanelHeat::Warm
        } else {
            PanelHeat::Cool
        };
        self.heat = if rising >= self.heat { rising } else { falling.min(self.heat).max(rising) };
        self.heat
    }

    /// The hold after switching off is over: start again from a second warning.
    pub fn resume(&mut self) {
        self.heat = PanelHeat::Hot;
        self.over = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offsets_are_read_from_their_text() {
        assert_eq!(parse_temp_offsets(b"12,-3\0\0\0"), Some((12, -3)));
        assert_eq!(parse_temp_offsets(b"0,0"), Some((0, 0)));
        assert_eq!(parse_temp_offsets(b"-32768,32767"), Some((-32768, 32767)));
        assert_eq!(parse_temp_offsets(b"\0\0\0"), None);
        assert_eq!(parse_temp_offsets(b"12"), None);
        assert_eq!(parse_temp_offsets(b"12,"), None);
        assert_eq!(parse_temp_offsets(b"1,2,3"), None);
        assert_eq!(parse_temp_offsets(b"40000,1"), None);
        assert_eq!(parse_temp_offsets(b"1.5,2"), None);
        assert_eq!(parse_temp_offsets(&[0xFF; 31]), None);
    }

    #[test]
    fn the_temperature_is_what_the_factory_calibrated_to() {
        // (register - offset) * 10 / 9 - 55. The glasses in a room: registers 0x61 and 0x58
        // with the factory's offsets 25 and 16 are both 25 degrees.
        assert_eq!(panel_temp_c(0x61, 25), Some(25));
        assert_eq!(panel_temp_c(0x58, 16), Some(25));
        assert_eq!(panel_temp_c(90, 0), Some(45));
        assert_eq!(panel_temp_c(121, 0), Some(79));
        assert_eq!(panel_temp_c(122, 0), Some(80));
        assert_eq!(panel_temp_c(140, 0), Some(100));
        assert_eq!(panel_temp_c(0, 0), None);
        assert_eq!(panel_temp_c(0xFF, 0), None);
    }

    #[test]
    fn warnings_come_at_stocks_figures_and_go_five_degrees_lower() {
        let mut watch = HeatWatch::new();
        assert_eq!(watch.step(Some(79), Some(60)), PanelHeat::Cool);
        assert_eq!(watch.step(Some(60), Some(80)), PanelHeat::Warm);
        assert_eq!(watch.step(Some(76), Some(76)), PanelHeat::Warm);
        assert_eq!(watch.step(Some(85), None), PanelHeat::Hot);
        assert_eq!(watch.step(Some(81), None), PanelHeat::Hot);
        assert_eq!(watch.step(Some(79), None), PanelHeat::Warm);
        assert_eq!(watch.step(Some(74), None), PanelHeat::Cool);
        // No reading: nothing changes.
        let mut watch = HeatWatch::new();
        watch.step(Some(90), None);
        assert_eq!(watch.step(None, None), PanelHeat::Hot);
    }

    #[test]
    fn the_panel_goes_off_only_after_two_readings_at_the_limit() {
        let mut watch = HeatWatch::new();
        assert_eq!(watch.step(Some(100), None), PanelHeat::Hot);
        assert_eq!(watch.step(Some(99), None), PanelHeat::Hot);
        assert_eq!(watch.step(Some(100), None), PanelHeat::Hot);
        assert_eq!(watch.step(None, Some(120)), PanelHeat::Off);
        // Off stays off whatever is read, until the hold is over.
        assert_eq!(watch.step(Some(30), Some(30)), PanelHeat::Off);
        watch.resume();
        assert_eq!(watch.step(Some(30), Some(30)), PanelHeat::Cool);
    }

    #[test]
    fn heat_only_ever_lowers_the_display() {
        for chosen in [0u8, 20, 40, 41, 100, 200, 255] {
            assert_eq!(PanelHeat::Cool.cap(chosen), 255);
            let warm = PanelHeat::Warm.cap(chosen);
            let hot = PanelHeat::Hot.cap(chosen);
            assert!(warm <= chosen && hot <= warm, "chosen {chosen}");
        }
        assert_eq!(PanelHeat::Warm.cap(200), 100);
        assert_eq!(PanelHeat::Hot.cap(200), 40);
    }
}
