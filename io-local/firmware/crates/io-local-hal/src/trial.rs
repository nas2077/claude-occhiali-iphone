//! Whether a build may stay, and how the glasses remember that it may. Only rules and the shape of
//! two records: reading and writing the flash is `io_local_boot`'s.
//!
//! The boot switcher spends its latch each time it starts io-local, and then a start that is not
//! followed by a new latch is stock's. It looks at the latch's first word alone, so the rest of
//! that sector, which the flight recorder already uses, can also say which build has proved
//! itself. An update erases the whole sector: a new build finds nothing there and is on trial.

/// No build is judged sooner than this after its start.
pub const JUDGE_AFTER_MS: u64 = 60_000;
/// Without a phone, a new build is judged this long after its start by its picture and its radio.
pub const ALONE_AFTER_MS: u64 = 600_000;
/// The radio's last good word is believed for this long: it is asked once a minute.
pub const RADIO_FRESH_MS: u32 = 150_000;
/// Starts in a row that may end within the first minute before a proven build is on trial again.
/// This is the way out of a build that hangs at its start every time.
pub const SHORT_STARTS_MOST: u32 = 8;

/// An update whose phone has said nothing for this long is given up. Lens waits 12 s for an answer.
pub const UPDATE_SILENT_MS: u32 = 15_000;

/// Where in the latch's sector the two records are: the flight recorder's last two places.
pub const PROVEN_AT: u32 = 0x120;
pub const SETTLED_AT: u32 = 0x130;
const PROVEN: u32 = 0x4B45_4550; // "KEEP"
const SETTLED: u32 = 0x4D49_4E31; // "MIN1"
const BLANK: u32 = 0xFFFF_FFFF;

/// The record of a build that has proved itself, named by the checksum in its header. `starts`
/// counts this start too, when nothing says yet that it lasted a minute.
pub const fn proven_record(build: u32, starts: u32) -> [u32; 4] {
    [PROVEN, build, starts, BLANK]
}

/// The record that this start lasted its minute.
pub const fn settled_record(build: u32) -> [u32; 4] {
    [SETTLED, build, BLANK, BLANK]
}

/// What a start finds about the build it is starting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// New, or not known: stock is next unless it proves itself.
    OnTrial,
    /// Proven: io-local is next, with this in its record.
    Proven { starts: u32 },
    /// Proven, but it has not lasted a minute for too many starts: stock is next until it does.
    Doubted,
}

/// Read the two records found in the latch's sector for the build now running.
pub fn start(build: u32, proven: [u32; 4], settled: [u32; 4]) -> Start {
    if proven[0] != PROVEN || proven[1] != build {
        return Start::OnTrial;
    }
    let short = if settled[0] == SETTLED && settled[1] == build { 0 } else { proven[2] };
    if short >= SHORT_STARTS_MOST { Start::Doubted } else { Start::Proven { starts: short + 1 } }
}

/// How a new build stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    pub elapsed_ms: u64,
    /// A picture has been sent whole to both panels.
    pub picture_shown: bool,
    /// The panels answer and the picture can be drawn: nobody may have wanted one yet.
    pub picture_able: bool,
    /// A phone has proved to be a companion over the link.
    pub phone_came: bool,
    /// When the radio was last known to be connected, or advertising with its controller answering.
    pub radio_ms_ago: Option<u32>,
    /// Folded or laid down: the radio is not asked then.
    pub resting: bool,
    /// An update is coming in, or the batteries are empty: not now.
    pub busy: bool,
}

/// What becomes of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Wait,
    Keep,
    /// Back to stock: there is no picture.
    NoPicture,
    /// Back to stock: no phone can reach these glasses.
    NoRadio,
}

/// Judge a new build. A phone far away is not held against it if the radio can be reached.
pub fn judge(s: &Standing) -> Verdict {
    if s.busy || s.elapsed_ms < JUDGE_AFTER_MS {
        return Verdict::Wait;
    }
    if s.phone_came && s.picture_shown {
        return Verdict::Keep;
    }
    if s.elapsed_ms < ALONE_AFTER_MS {
        return Verdict::Wait;
    }
    if !s.picture_shown && !s.picture_able {
        return Verdict::NoPicture;
    }
    let radio = s.phone_came
        || match s.radio_ms_ago {
            Some(ago) => ago <= RADIO_FRESH_MS || s.resting,
            None => false,
        };
    if !radio {
        return Verdict::NoRadio;
    }
    if s.picture_shown { Verdict::Keep } else { Verdict::Wait }
}

/// Whether an update is to be given up: `heard_ms` is when its phone last said something.
pub const fn update_went_silent(now_ms: u32, heard_ms: u32) -> bool {
    let since = now_ms.wrapping_sub(heard_ms);
    since >= UPDATE_SILENT_MS && since < u32::MAX / 2
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: u32 = 0x7DB5_FA3D;
    const NONE: [u32; 4] = [BLANK; 4];

    fn good() -> Standing {
        Standing { elapsed_ms: 60_000, picture_shown: true, picture_able: true, phone_came: true, radio_ms_ago: Some(0), ..Standing::default() }
    }

    #[test]
    fn a_new_build_stays_after_a_minute_with_a_picture_and_a_phone() {
        assert_eq!(judge(&good()), Verdict::Keep);
        assert_eq!(judge(&Standing { elapsed_ms: 59_999, ..good() }), Verdict::Wait);
        assert_eq!(judge(&Standing { picture_shown: false, ..good() }), Verdict::Wait);
        assert_eq!(judge(&Standing { phone_came: false, ..good() }), Verdict::Wait);
        assert_eq!(judge(&Standing { busy: true, elapsed_ms: 3_600_000, picture_able: false, picture_shown: false, ..good() }), Verdict::Wait);
    }

    #[test]
    fn a_phone_left_at_home_does_not_send_the_glasses_back() {
        let alone = Standing { phone_came: false, elapsed_ms: 600_000, ..good() };
        assert_eq!(judge(&Standing { elapsed_ms: 599_999, ..alone }), Verdict::Wait);
        assert_eq!(judge(&alone), Verdict::Keep);
        assert_eq!(judge(&Standing { radio_ms_ago: Some(RADIO_FRESH_MS), ..alone }), Verdict::Keep);
        // Folded since: the radio was good when it was last asked.
        assert_eq!(judge(&Standing { radio_ms_ago: Some(500_000), resting: true, ..alone }), Verdict::Keep);
    }

    #[test]
    fn a_dead_radio_or_a_dead_display_goes_back() {
        let alone = Standing { phone_came: false, elapsed_ms: 600_000, ..good() };
        assert_eq!(judge(&Standing { radio_ms_ago: None, ..alone }), Verdict::NoRadio);
        assert_eq!(judge(&Standing { radio_ms_ago: None, resting: true, ..alone }), Verdict::NoRadio);
        assert_eq!(judge(&Standing { radio_ms_ago: Some(RADIO_FRESH_MS + 1), ..alone }), Verdict::NoRadio);
        for phone_came in [true, false] {
            assert_eq!(judge(&Standing { phone_came, picture_shown: false, picture_able: false, ..alone }), Verdict::NoPicture);
            // Folded since the start: nobody has wanted a picture, and that is no fault.
            assert_eq!(judge(&Standing { phone_came, picture_shown: false, ..alone }), Verdict::Wait);
        }
        // A phone that has been there is proof enough of the radio.
        assert_eq!(judge(&Standing { phone_came: true, radio_ms_ago: None, ..alone }), Verdict::Keep);
    }

    #[test]
    fn only_the_build_that_proved_itself_is_known_again() {
        assert_eq!(start(NEW, NONE, NONE), Start::OnTrial);
        assert_eq!(start(NEW, [0; 4], [0; 4]), Start::OnTrial);
        assert_eq!(start(NEW, proven_record(NEW, 0), NONE), Start::Proven { starts: 1 });
        assert_eq!(start(NEW ^ 1, proven_record(NEW, 0), settled_record(NEW)), Start::OnTrial);
    }

    #[test]
    fn short_starts_are_forgiven_up_to_a_number_and_a_whole_minute_begins_again() {
        let mut record = proven_record(NEW, 0);
        for n in 1..=SHORT_STARTS_MOST {
            assert_eq!(start(NEW, record, NONE), Start::Proven { starts: n });
            record = proven_record(NEW, n);
        }
        assert_eq!(start(NEW, record, NONE), Start::Doubted);
        assert_eq!(start(NEW, record, settled_record(NEW)), Start::Proven { starts: 1 });
        assert_eq!(start(NEW, record, settled_record(NEW ^ 1)), Start::Doubted);
    }

    #[test]
    fn an_update_is_given_up_after_fifteen_seconds_of_silence_even_as_the_clock_wraps() {
        assert!(!update_went_silent(14_999, 0) && update_went_silent(15_000, 0));
        assert!(update_went_silent(9_000, u32::MAX - 6_000));
        assert!(!update_went_silent(1_000, 1_005), "heard just after the look");
    }
}
