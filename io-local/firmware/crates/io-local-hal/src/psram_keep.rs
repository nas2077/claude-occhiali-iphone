//! The setting "Extra memory": when the memory's clock (PLL1) is held for it without anyone
//! asking, what is checked first, and when it is let go. Nothing here touches the chip: the
//! firmware's `extra_memory.rs` gives how things stand and does what [`Keep::look`] says.
//!
//! Once in each start, and only when [`Conditions`] allow it, the registers are looked at, the clock
//! is taken and six words are tried ([`super::psram_trial::six_words`]). A register or a word
//! that is not as expected ends it until the next start. A read that never ends hangs the
//! glasses, and no watchdog helps; so before the first touch the saved setting is made
//! [`TRYING`], and a start that finds it so switches the setting off and tries nothing.

use crate::psram_trial::{Conditions, Step, Trial, Values, Why};

/// The saved setting, one byte.
pub const OFF: u8 = 0;
pub const ON: u8 = 1;
/// On, and the six words are being tried: found at a start, that never came to an end.
pub const TRYING: u8 = 2;
/// Off, switched off by a start that found [`TRYING`].
pub const CUT: u8 = 3;

/// Held no longer below this.
pub const DROP_BATTERY_PCT: u8 = 10;
/// Let go for the battery's sake, it is taken again from here: not at every change of a percent.
pub const RETAKE_BATTERY_PCT: u8 = 12;
/// Each check put off costs a few pages of the storage chip: so many in a start and no more.
pub const MOST_PUT_OFF: u8 = 5;

/// The two words of the controller that [`Values::set_up`] does not judge, as every reading on the
/// glasses had them (+0x00 and +0x404).
const AS_SEEN: (u32, u32) = (0x0070_1E14, 0x0301_0402);

/// Set up, and set up exactly as it was when all of the memory was tested. Anything else may
/// be a good configuration too, but not one that is known: nothing is held then, and nothing written.
pub fn as_tested(values: &Values) -> Result<(), Why> {
    values.set_up()?;
    match values.control {
        Some([Some(first), .., Some(last)]) if (first, last) == AS_SEEN => Ok(()),
        _ => Err(Why::NotSetUp),
    }
}

/// How things stand at one look.
#[derive(Debug, Clone, Copy)]
pub struct Around {
    /// Its latch is not looked at here, only when a check begins.
    pub now: Conditions,
    /// The batteries are too hot, too cold or empty.
    pub stop: bool,
}

impl Around {
    fn allows(&self, least_pct: u8) -> bool {
        !self.stop && !self.now.updating && !self.now.folded && self.now.battery_pct.is_some_and(|pct| pct >= least_pct)
    }
}

/// What the glasses are to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Nothing,
    /// Begin the check that comes once in each start.
    Check,
    /// Look at the registers again and take the clock.
    Take,
    /// Let the clock go. It is no longer counted as held.
    Drop,
}

#[derive(Debug, Clone, Copy)]
pub struct Keep {
    on: bool,
    held: bool,
    checking: bool,
    checked: bool,
    failed: Option<Why>,
    cut: bool,
    put_off: u8,
}

impl Default for Keep {
    fn default() -> Self {
        Self::new()
    }
}

impl Keep {
    pub const fn new() -> Self {
        Self { on: false, held: false, checking: false, checked: false, failed: None, cut: false, put_off: 0 }
    }

    /// At the start, from the saved setting (`None`: never saved; it comes on). Whether the
    /// last check was cut short: the setting is then off, [`CUT`] is to be saved and the wearer told.
    pub fn start(&mut self, saved: Option<u8>) -> bool {
        let cut_now = saved == Some(TRYING);
        self.cut = cut_now || saved == Some(CUT);
        self.on = !self.cut && saved != Some(OFF);
        cut_now
    }

    pub const fn on(&self) -> bool {
        self.on
    }

    /// The wearer switched it, or [`Self::cut_short`] did. What is to be saved.
    pub fn switched(&mut self, on: bool) -> u8 {
        self.on = on;
        self.cut &= !on;
        self.to_save()
    }

    pub const fn to_save(&self) -> u8 {
        match (self.on, self.cut) {
            (true, _) => ON,
            (false, true) => CUT,
            (false, false) => OFF,
        }
    }

    /// [`TRYING`] was found only when a check began: the storage chip could not be read at the start.
    pub fn cut_short(&mut self) {
        (self.on, self.cut, self.checking) = (false, true, false);
    }

    /// At every round of the sensors, and whenever something it depends on has changed.
    pub fn look(&mut self, around: &Around, trial: &Trial) -> Act {
        // Steps 1 and 5 of the trial need to see the clock go off.
        let aside = trial.going() == Some(Step::Read) || trial.parted();
        if self.held {
            if self.on && self.failed.is_none() && !aside && around.allows(DROP_BATTERY_PCT) {
                return Act::Nothing;
            }
            self.held = false;
            return Act::Drop;
        }
        if !self.on || self.failed.is_some() || self.checking || trial.going().is_some() {
            return Act::Nothing;
        }
        if self.checked {
            return if around.allows(RETAKE_BATTERY_PCT) { Act::Take } else { Act::Nothing };
        }
        let latch_later = Conditions { latch: Some(true), ..around.now };
        if around.stop || latch_later.against().is_some() {
            return Act::Nothing;
        }
        self.checking = true;
        Act::Check
    }

    /// The check, before anything is touched, and again right before the memory is: whether it
    /// may go on. What passes by itself (folded, a low battery) puts it off; a latch that is
    /// not set ends it until the next start.
    pub fn may_check(&mut self, now: &Conditions) -> Result<(), Why> {
        match now.against() {
            None if self.on && self.checking => Ok(()),
            Some(Why::Latch) => {
                self.fail(Why::Latch);
                Err(Why::Latch)
            }
            why => {
                self.checking = false;
                Err(why.unwrap_or(Why::NotHeld))
            }
        }
    }

    /// The registers were right: the clock is taken.
    pub fn take(&mut self) {
        self.held = true;
    }

    pub const fn held(&self) -> bool {
        self.held
    }

    /// The six words were given back as written.
    pub fn passed(&mut self) {
        (self.checking, self.checked) = (false, true);
    }

    /// Put off with nothing wrong, and the clock let go: the next [`Self::look`] begins again when
    /// it may. False once that has happened too often: it has then failed.
    pub fn put_off(&mut self) -> bool {
        (self.checking, self.held) = (false, false);
        self.put_off += 1;
        if self.put_off >= MOST_PUT_OFF {
            self.fail(Why::Busy);
        }
        self.failed.is_none()
    }

    /// Something was not as expected: no more until the next start.
    pub fn fail(&mut self, why: Why) {
        (self.failed, self.checking, self.checked, self.held) = (Some(why), false, false, false);
    }

    pub const fn checking(&self) -> bool {
        self.checking
    }

    /// Checked in this start, and its clock held.
    pub const fn ready(&self) -> bool {
        self.on && self.held && self.checked && self.failed.is_none()
    }

    /// For the settings list and the phone: 0 off, 1 ready, 2 not now (not checked yet, or let go
    /// for the time being), 3 switched off by itself, 16 and up not available, for [`Why`] number
    /// so many less 16. `OwnSettings.swift` has the words.
    pub const fn note(&self) -> u8 {
        match self.failed {
            _ if !self.on => if self.cut { 3 } else { 0 },
            Some(why) => 16 + why as u8,
            None if self.ready() => 1,
            None => 2,
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::psram_trial::{AON, CMU, CONTROLLER, LEAST_BATTERY_PCT, Outcome, PSC, QUIET_MS};

    const FINE: Around = Around {
        now: Conditions {
            since_start_ms: QUIET_MS,
            latch: Some(true),
            updating: false,
            folded: false,
            battery_pct: Some(80),
            warm: Some(false),
            kept: false,
        },
        stop: false,
    };

    fn with(change: impl FnOnce(&mut Around)) -> Around {
        let mut around = FINE;
        change(&mut around);
        around
    }

    /// As it comes, checked and held.
    fn ready() -> Keep {
        let mut keep = Keep::new();
        assert!(!keep.start(None));
        assert_eq!(keep.look(&FINE, &Trial::new()), Act::Check);
        assert_eq!(keep.may_check(&FINE.now), Ok(()));
        keep.take();
        assert!(!keep.ready(), "not before the six words");
        keep.passed();
        assert!(keep.ready() && keep.note() == 1);
        keep
    }

    #[test]
    fn it_comes_on_and_is_checked_once_in_a_start() {
        let mut keep = ready();
        let trial = Trial::new();
        assert_eq!((keep.on(), keep.to_save()), (true, ON));
        for _ in 0..3 {
            assert_eq!(keep.look(&FINE, &trial), Act::Nothing);
        }
        // Let go and taken again without another check.
        assert_eq!(keep.look(&with(|a| a.now.folded = true), &trial), Act::Drop);
        assert_eq!(keep.look(&FINE, &trial), Act::Take);
    }

    #[test]
    fn nothing_begins_before_every_condition_of_the_trial_holds() {
        let trial = Trial::new();
        for bad in [
            with(|a| a.now.since_start_ms = QUIET_MS - 1),
            with(|a| a.now.updating = true),
            with(|a| a.now.folded = true),
            with(|a| a.now.battery_pct = Some(LEAST_BATTERY_PCT - 1)),
            with(|a| a.now.battery_pct = None),
            with(|a| a.now.warm = Some(true)),
            with(|a| a.now.warm = None),
            with(|a| a.stop = true),
        ] {
            let mut keep = Keep::new();
            keep.start(Some(ON));
            assert_eq!(keep.look(&bad, &trial), Act::Nothing, "{bad:?}");
            assert_eq!((keep.note(), keep.held()), (2, false));
            // It passes by itself, and is only waited for.
            assert_eq!(keep.look(&FINE, &trial), Act::Check);
            // Begun once, not again while it goes on.
            assert_eq!(keep.look(&FINE, &trial), Act::Nothing);
        }
        // Folded between the marker and the touch: put off, and begun again when opened.
        let mut keep = Keep::new();
        keep.start(None);
        assert_eq!(keep.look(&FINE, &trial), Act::Check);
        keep.take();
        assert_eq!(keep.look(&with(|a| a.now.folded = true), &trial), Act::Drop);
        assert_eq!(keep.may_check(&with(|a| a.now.folded = true).now), Err(Why::Folded));
        // Put off with the clock still held, it is let go and all of it is made again; not for ever.
        for time in 1..=MOST_PUT_OFF {
            assert_eq!(keep.look(&FINE, &trial), Act::Check);
            keep.take();
            assert_eq!(keep.put_off(), time < MOST_PUT_OFF);
            assert!(!keep.held() && !keep.ready());
        }
        assert_eq!((keep.look(&FINE, &trial), keep.note()), (Act::Nothing, 16 + Why::Busy as u8));
    }

    #[test]
    fn a_latch_that_is_not_set_and_anything_unexpected_end_it_until_the_next_start() {
        let trial = Trial::new();
        for latch in [None, Some(false)] {
            let mut keep = Keep::new();
            keep.start(None);
            assert_eq!(keep.look(&with(|a| a.now.latch = latch), &trial), Act::Check);
            assert_eq!(keep.may_check(&with(|a| a.now.latch = latch).now), Err(Why::Latch));
            assert_eq!(keep.note(), 16 + Why::Latch as u8);
            assert_eq!(keep.look(&FINE, &trial), Act::Nothing);
        }
        for why in [Why::Unclocked, Why::NotSetUp, Why::PllOff, Why::Word, Why::NoMark] {
            let mut keep = ready();
            keep.fail(why);
            assert!(!keep.ready() && !keep.held());
            assert_eq!(keep.note(), 16 + why as u8);
            // Nor by switching it off and on.
            keep.switched(false);
            assert_eq!(keep.note(), 0);
            keep.switched(true);
            assert_eq!(keep.look(&FINE, &trial), Act::Nothing);
            assert_eq!(keep.note(), 16 + why as u8);
        }
    }

    #[test]
    fn a_check_that_never_ended_is_not_made_again_and_the_setting_goes_off() {
        // The saved byte, as the glasses keep it, over a hang and the starts after it.
        let trial = Trial::new();
        let mut keep = Keep::new();
        keep.start(None);
        assert_eq!(keep.look(&FINE, &trial), Act::Check);
        let saved = TRYING;
        // The hang. The next start:
        let mut keep = Keep::new();
        assert!(keep.start(Some(saved)), "the wearer is told");
        assert_eq!((keep.on(), keep.note(), keep.to_save()), (false, 3, CUT));
        assert_eq!(keep.look(&FINE, &trial), Act::Nothing);
        // And the one after that says nothing more, but the phone still knows why it is off.
        let saved = keep.to_save();
        let mut keep = Keep::new();
        assert!(!keep.start(Some(saved)));
        assert_eq!((keep.on(), keep.note()), (false, 3));
        assert_eq!(keep.look(&FINE, &trial), Act::Nothing);
        // Only the wearer brings it back.
        assert_eq!(keep.switched(true), ON);
        assert_eq!(keep.look(&FINE, &trial), Act::Check);
        assert_eq!(keep.switched(false), OFF);
        assert_eq!(keep.may_check(&FINE.now), Err(Why::NotHeld));
        // Found only as the check began.
        let mut keep = Keep::new();
        keep.start(None);
        keep.look(&FINE, &trial);
        keep.cut_short();
        assert_eq!((keep.switched(false), keep.note()), (CUT, 3));
        assert_eq!(keep.look(&FINE, &trial), Act::Nothing);
    }

    #[test]
    fn it_is_let_go_for_each_reason_and_taken_again_after() {
        let trial = Trial::new();
        for away in [
            with(|a| a.now.folded = true),
            with(|a| a.now.updating = true),
            with(|a| a.now.battery_pct = Some(DROP_BATTERY_PCT - 1)),
            with(|a| a.now.battery_pct = None),
            with(|a| a.stop = true),
        ] {
            let mut keep = ready();
            assert_eq!(keep.look(&away, &trial), Act::Drop, "{away:?}");
            assert!(!keep.ready() && !keep.held() && keep.note() == 2);
            assert_eq!(keep.look(&away, &trial), Act::Nothing);
            assert_eq!(keep.look(&FINE, &trial), Act::Take);
            keep.take();
            assert!(keep.ready());
        }
        // Between 10 and 12 percent it stays as it is, whichever that is. Warm alone changes nothing.
        let between = with(|a| (a.now.battery_pct, a.now.warm) = (Some(DROP_BATTERY_PCT), Some(true)));
        let mut keep = ready();
        assert_eq!(keep.look(&between, &trial), Act::Nothing);
        assert_eq!(keep.look(&with(|a| a.now.battery_pct = Some(5)), &trial), Act::Drop);
        assert_eq!(keep.look(&between, &trial), Act::Nothing);
    }

    #[test]
    fn off_nothing_is_ever_done() {
        let mut keep = Keep::new();
        keep.start(Some(OFF));
        for around in [FINE, with(|a| a.now.folded = true), with(|a| a.now.updating = true)] {
            assert_eq!(keep.look(&around, &Trial::new()), Act::Nothing);
        }
        assert_eq!((keep.note(), keep.to_save(), keep.ready()), (0, OFF, false));
        // Switched off while held, it is let go at the next look.
        let mut keep = ready();
        assert_eq!(keep.switched(false), OFF);
        assert!(!keep.ready());
        assert_eq!(keep.look(&FINE, &Trial::new()), Act::Drop);
        assert_eq!(keep.look(&FINE, &Trial::new()), Act::Nothing);
    }

    #[test]
    fn it_steps_aside_for_the_trial_where_the_clock_has_to_go_off() {
        let mut keep = ready();
        let mut trial = Trial::new();
        trial.ask(Step::Read, &FINE.now).unwrap();
        assert_eq!(keep.look(&FINE, &trial), Act::Drop);
        assert_eq!(keep.look(&FINE, &trial), Act::Nothing);
        trial.finish(Step::Read, Outcome::Passed);
        assert_eq!(keep.look(&FINE, &trial), Act::Take);
        keep.take();
        // Its own hold is no matter; a check does not begin beside a step.
        trial.ask(Step::Hold, &FINE.now).unwrap();
        assert_eq!(keep.look(&FINE, &trial), Act::Nothing);
        let mut fresh = Keep::new();
        fresh.start(None);
        assert_eq!(fresh.look(&FINE, &trial), Act::Nothing);
        trial.finish(Step::Hold, Outcome::Passed);
        // Step 5: held while the pattern is written, let go for the wait.
        trial.ask(Step::Retain, &Conditions { kept: true, ..FINE.now }).unwrap();
        assert_eq!(keep.look(&FINE, &trial), Act::Nothing);
        trial.part(Some(false));
        assert_eq!(keep.look(&FINE, &trial), Act::Drop);
        trial.part(Some(true));
        assert_eq!(keep.look(&FINE, &trial), Act::Nothing);
        trial.finish(Step::Retain, Outcome::Passed);
        assert_eq!(keep.look(&FINE, &trial), Act::Take);
    }

    #[test]
    fn only_the_configuration_that_was_tested_will_do() {
        let read = |addr: u32, change: Option<(u32, u32)>| match change {
            Some((at, word)) if at == addr => Some(word),
            _ => [
                (CMU + 0xE4, 0), (AON + 0x4C, 0x00E2_1DAF), (AON + 0x150, 0x2100), (AON + 0x184, 0xFFFF), (AON + 0x188, 0xDFFF),
                (AON + 0x1A8, 0x3190), (CMU + 0x180, 0xFFD8_07FF), (PSC + 0xD0, 0x2F0), (PSC + 0x17C, 0), (CONTROLLER, 0x0070_1E14),
                (CONTROLLER + 0x24, 0x0A), (CONTROLLER + 0xA4, 0x7D0), (CONTROLLER + 0xE8, 0), (CONTROLLER + 0x404, 0x0301_0402),
            ]
            .iter()
            .find(|(at, _)| *at == addr)
            .map(|(_, word)| *word),
        };
        let judged = |change| as_tested(&Values::read(|addr| read(addr, change)));
        assert_eq!(judged(None), Ok(()));
        // Plausible, but not what was tested.
        assert_eq!(judged(Some((CONTROLLER, 0x0070_1E15))), Err(Why::NotSetUp));
        assert_eq!(judged(Some((CONTROLLER + 0x404, 0x0301_0403))), Err(Why::NotSetUp));
        assert_eq!(judged(Some((CONTROLLER + 0xA4, 0x3E8))), Err(Why::NotSetUp));
        assert_eq!(judged(Some((AON + 0x188, 0xFFFF))), Err(Why::Unclocked));
    }
}
