//! Whether the glasses can be reached, and what to do when they cannot.
//!
//! The Bluetooth task asks this at every turn. It names no command and has no timer: it is told
//! how things stand and says what to do next and when it wants to be asked again; the asking is
//! done from the sensors task's own rounds, so resting glasses are not woken for it.
//!
//! In order, each step only when the one before did not help:
//! 1. Neither a link nor advertising the controller has confirmed: set advertising up afresh,
//!    [`TRIES`] times.
//! 2. That failed, or the controller has not said a word [`SILENT`] times running: start the
//!    controller afresh with the commands of every start ([`crate::BtController::restart_host`]).
//! 3. That did not help twice: restart the glasses. Whoever does it refuses when a restart would
//!    start the maker's firmware or has been done [`MOST_RESTARTS`] times without a link since;
//!    then it begins again at 1, a minute later (ten while resting).
//!
//! A link lost with the controller asleep is a case of its own: the controller may say it
//! advertises and not be on the air, which cannot be seen from here. If no phone has come after
//! [`UNHEARD_MS`] step 2 is taken once, and if none has long after that and the glasses have been
//! open for a while, step 3, once.

/// Times running the controller has said nothing before it counts as gone.
pub const SILENT: u32 = 3;
/// Given to whatever is already under way (a change of pace, a packet to be handled).
const GRACE_MS: u32 = 2_000;
const TRIES: u8 = 3;
const FRESH_STARTS: u8 = 2;
/// No phone after a link lost with the controller asleep: when it is started afresh, and when
/// the glasses are restarted if that brought none, both from the loss.
pub const UNHEARD_MS: u32 = 60_000;
pub const UNHEARD_RESTART_MS: u32 = 180_000;
/// Open for at least this long before that restart: the phone gets its chance first.
const OPEN_FIRST_MS: u32 = 60_000;
/// A link that has lasted this long is a good one.
pub const GOOD_MS: u32 = 60_000;
/// How long a restart waits for the display to go dark.
const DISPLAY_MS: u32 = 60_000;
/// Restarts for the radio's sake in a row, with no good link in between.
pub const MOST_RESTARTS: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    Nothing,
    /// Stop advertising, set it up, start it, all confirmed.
    Advertise,
    /// The controller afresh, from its reset command on.
    StartAfresh,
    /// The glasses, if that is safe.
    Restart,
    /// The link has been good for a while: earlier restarts no longer count.
    Good,
}

/// How things stand.
#[derive(Debug, Clone, Copy, Default)]
pub struct Seen {
    pub now_ms: u32,
    pub connected: bool,
    /// Advertising, as the controller has confirmed.
    pub advertising: bool,
    /// `hci::silence()`.
    pub silence: u32,
    /// Not to be touched: the link is put away on purpose, or an update is running.
    pub hands_off: bool,
    /// Resting (folded, or lying still).
    pub resting: bool,
    pub display_on: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Watch {
    /// When it was last to be looked at again.
    next_ms: Option<u32>,
    /// Neither link nor advertising, or no word, and what has been tried.
    bad: bool,
    tries: u8,
    fresh: u8,
    connected_ms: Option<u32>,
    good_said: bool,
    /// The last link was lost with the controller asleep: when, and what has been done.
    lost_ms: Option<u32>,
    lost_fresh: bool,
    lost_restart: bool,
    open_ms: Option<u32>,
    restart_ms: Option<u32>,
}

const fn past(now: u32, then: u32) -> bool {
    now.wrapping_sub(then) as i32 >= 0
}

impl Watch {
    pub const fn new() -> Self {
        Self {
            next_ms: None,
            bad: false,
            tries: 0,
            fresh: 0,
            connected_ms: None,
            good_said: false,
            lost_ms: None,
            lost_fresh: false,
            lost_restart: false,
            open_ms: None,
            restart_ms: None,
        }
    }

    /// When [`Self::step`] wants to be called again though nothing has happened; `None`: not
    /// before something does.
    pub const fn next_ms(&self) -> Option<u32> {
        self.next_ms
    }

    /// A link was lost, or a packet not taken, with the controller allowed to sleep.
    pub fn lost_asleep(&mut self, now_ms: u32) {
        self.lost_ms = Some(now_ms);
        self.lost_fresh = false;
        self.lost_restart = false;
    }

    /// The restart asked for was refused: begin again, not soon.
    pub fn refused(&mut self, seen: &Seen) {
        self.restart_ms = None;
        self.tries = 0;
        self.fresh = 0;
        self.next_ms = Some(seen.now_ms.wrapping_add(if seen.resting { 600_000 } else { 60_000 }));
    }

    pub fn step(&mut self, seen: &Seen) -> Do {
        let now = seen.now_ms;
        if seen.resting {
            self.open_ms = None;
        } else if self.open_ms.is_none() {
            self.open_ms = Some(now);
        }
        if seen.connected {
            self.connected_ms.get_or_insert(now);
        } else {
            self.connected_ms = None;
            self.good_said = false;
        }
        if seen.hands_off {
            let (lost_ms, open_ms) = (self.lost_ms, self.open_ms);
            *self = Self { lost_ms, open_ms, lost_fresh: self.lost_fresh, lost_restart: self.lost_restart, ..Self::new() };
            return Do::Nothing;
        }

        let gone = seen.silence >= SILENT;
        if (seen.connected || seen.advertising) && !gone {
            if self.bad {
                (self.bad, self.tries, self.fresh, self.restart_ms) = (false, 0, 0, None);
            }
            return self.reachable(seen);
        }
        if !self.bad {
            self.bad = true;
            self.next_ms = Some(if gone { now } else { now.wrapping_add(GRACE_MS) });
        }
        // Silence is not waited out.
        if gone && self.tries < TRIES {
            self.tries = TRIES;
            self.next_ms = Some(now);
        }
        if self.next_ms.is_some_and(|at| !past(now, at)) {
            return Do::Nothing;
        }
        if self.tries < TRIES {
            self.tries += 1;
            self.next_ms = Some(now.wrapping_add(1_000 << self.tries));
            return Do::Advertise;
        }
        if self.fresh < FRESH_STARTS {
            self.fresh += 1;
            self.next_ms = Some(now.wrapping_add(GRACE_MS));
            return Do::StartAfresh;
        }
        self.restart(seen)
    }

    /// There is a link, or the controller says it advertises.
    fn reachable(&mut self, seen: &Seen) -> Do {
        let now = seen.now_ms;
        self.next_ms = None;
        if let Some(since) = self.connected_ms {
            if self.good_said {
                return Do::Nothing;
            }
            if now.wrapping_sub(since) >= GOOD_MS {
                self.good_said = true;
                self.lost_ms = None;
                return Do::Good;
            }
            // Only worth a look of its own if something is waiting for a good link.
            if self.lost_ms.is_some() {
                self.next_ms = Some(since.wrapping_add(GOOD_MS));
            }
            return Do::Nothing;
        }
        let Some(lost) = self.lost_ms else { return Do::Nothing };
        let since = now.wrapping_sub(lost);
        if !self.lost_fresh {
            if since >= UNHEARD_MS {
                self.lost_fresh = true;
                self.next_ms = Some(now.wrapping_add(GRACE_MS));
                return Do::StartAfresh;
            }
            self.next_ms = Some(lost.wrapping_add(UNHEARD_MS));
        } else if !self.lost_restart
            && let Some(open) = self.open_ms
        {
            let mut at = lost.wrapping_add(UNHEARD_RESTART_MS);
            if !past(at, open.wrapping_add(OPEN_FIRST_MS)) {
                at = open.wrapping_add(OPEN_FIRST_MS);
            }
            if past(now, at) {
                let act = self.restart(seen);
                self.lost_restart = act == Do::Restart;
                return act;
            }
            self.next_ms = Some(at);
        }
        Do::Nothing
    }

    fn restart(&mut self, seen: &Seen) -> Do {
        let now = seen.now_ms;
        let since = *self.restart_ms.get_or_insert(now);
        if seen.display_on && now.wrapping_sub(since) < DISPLAY_MS {
            self.next_ms = Some(now.wrapping_add(GRACE_MS));
            return Do::Nothing;
        }
        // Whoever restarts the glasses does not come back; whoever may not says so (`refused`).
        self.next_ms = Some(now.wrapping_add(DISPLAY_MS));
        Do::Restart
    }
}

/// Whether the glasses may be restarted for the radio's sake. `latch_armed`: the boot switcher
/// starts this firmware again (it does not in the first minute, nor in the simulator).
pub const fn may_restart(latch_armed: bool, restarts: u8) -> bool {
    latch_armed && restarts < MOST_RESTARTS
}

/// The controller may sleep only while the glasses rest folded with a phone connected. Not while
/// they only advertise: whether a sleeping controller is still heard cannot be known here.
pub const fn sleep_allowed(wanted: bool, folded: bool, connected: bool, gave_up: bool) -> bool {
    wanted && folded && connected && !gave_up
}

/// Whether the way a link ended speaks against the controller's sleep. The other end hanging up
/// (0x13 to 0x15) and this one (0x16) do not; silence and everything unexplained do.
pub const fn lost_to_sleep(reason: u8) -> bool {
    !matches!(reason, 0x13..=0x16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(now_ms: u32) -> Seen {
        Seen { now_ms, ..Seen::default() }
    }

    /// Asks every half second, as the sensors task does, and notes what is to be done.
    fn run(watch: &mut Watch, from: u32, to: u32, mut seen: impl FnMut(u32) -> Seen) -> std::vec::Vec<(u32, Do)> {
        let mut did = std::vec::Vec::new();
        let mut now = from;
        while now <= to {
            if watch.next_ms().is_none_or(|next| past(now, next)) {
                let act = watch.step(&seen(now));
                if act != Do::Nothing {
                    did.push((now, act));
                }
            }
            now += 500;
        }
        did
    }

    #[test]
    fn a_good_link_and_confirmed_advertising_are_left_alone_and_cost_no_look() {
        let mut w = Watch::new();
        assert_eq!(w.step(&Seen { advertising: true, ..at(0) }), Do::Nothing);
        assert_eq!(w.next_ms(), None);
        assert_eq!(w.step(&Seen { connected: true, ..at(10) }), Do::Nothing);
        assert_eq!(w.next_ms(), None);
        assert_eq!(w.step(&Seen { connected: true, ..at(10 + GOOD_MS) }), Do::Good);
        assert_eq!(w.step(&Seen { connected: true, ..at(20 + GOOD_MS) }), Do::Nothing);
        // One or two silences are not three.
        assert_eq!(w.step(&Seen { connected: true, silence: 2, ..at(90_000) }), Do::Nothing);
    }

    #[test]
    fn advertising_that_does_not_come_back_is_tried_again_then_the_controller_then_a_restart() {
        let mut w = Watch::new();
        let did = run(&mut w, 1_000, 60_000, at);
        let what: std::vec::Vec<Do> = did.iter().map(|d| d.1).collect();
        assert_eq!(what, [Do::Advertise, Do::Advertise, Do::Advertise, Do::StartAfresh, Do::StartAfresh, Do::Restart]);
        // A few seconds to the first, half a minute to the last.
        assert_eq!(did[0].0, 3_000);
        assert!(did[5].0 < 30_000, "{did:?}");
    }

    #[test]
    fn what_helps_ends_it() {
        let mut w = Watch::new();
        let mut mended = false;
        for now in (0..20_000).step_by(500) {
            if w.step(&Seen { advertising: mended, ..at(now) }) == Do::Advertise {
                assert!(!mended);
                mended = true;
            }
        }
        assert!(mended);
        assert_eq!(w.next_ms(), None);
    }

    #[test]
    fn a_controller_without_a_word_is_started_afresh_at_once_link_or_not() {
        for connected in [false, true] {
            let mut w = Watch::new();
            let seen = |now| Seen { connected, silence: SILENT, ..at(now) };
            assert_eq!(w.step(&seen(1_000)), Do::StartAfresh);
            assert_eq!(w.step(&seen(1_500)), Do::Nothing);
            assert_eq!(w.step(&seen(3_000)), Do::StartAfresh);
            assert_eq!(w.step(&seen(5_000)), Do::Restart);
        }
    }

    #[test]
    fn a_refused_restart_begins_again_slowly_and_more_slowly_at_rest() {
        for (resting, pause) in [(false, 60_000), (true, 600_000)] {
            let mut w = Watch::new();
            let seen = |now| Seen { silence: SILENT, resting, ..at(now) };
            assert_eq!(w.step(&seen(0)), Do::StartAfresh);
            assert_eq!(w.step(&seen(2_000)), Do::StartAfresh);
            assert_eq!(w.step(&seen(4_000)), Do::Restart);
            w.refused(&seen(4_000));
            assert_eq!(w.next_ms(), Some(4_000 + pause));
            // Asked in between (a packet, a nudge): still nothing.
            assert_eq!(w.step(&Seen { silence: 0, ..seen(10_000) }), Do::Nothing);
            assert_eq!(w.step(&Seen { silence: 0, ..seen(4_000 + pause) }), Do::Advertise);
        }
    }

    #[test]
    fn restarts_do_not_loop() {
        // Each restart finds the latch spent for a minute, and the count survives it.
        let mut restarts = 0u8;
        let mut done = 0;
        for _ in 0..10 {
            let mut w = Watch::new();
            let mut now = 0;
            while now < 3_600_000 {
                let seen = Seen { silence: SILENT, ..at(now) };
                if w.step(&seen) == Do::Restart {
                    if may_restart(now >= 60_000, restarts) {
                        assert!(now >= 60_000);
                        restarts += 1;
                        done += 1;
                        break;
                    }
                    w.refused(&seen);
                }
                now += 500;
            }
        }
        assert_eq!(done, MOST_RESTARTS as u32);
        assert!(!may_restart(false, 0));
        assert!(may_restart(true, MOST_RESTARTS - 1));
    }

    #[test]
    fn a_restart_waits_for_the_display_a_minute_at_most() {
        let mut w = Watch::new();
        let did = run(&mut w, 0, 100_000, |now| Seen { silence: SILENT, display_on: true, ..at(now) });
        let restart = did.iter().find(|d| d.1 == Do::Restart).expect("a restart").0;
        assert!((60_000..70_000).contains(&restart), "{restart}");
        let mut w = Watch::new();
        let did = run(&mut w, 0, 100_000, |now| Seen { silence: SILENT, display_on: now < 20_000, ..at(now) });
        assert_eq!(did.iter().find(|d| d.1 == Do::Restart).expect("a restart").0, 20_000);
    }

    #[test]
    fn advertising_said_and_not_heard_after_a_loss_asleep() {
        let mut w = Watch::new();
        w.lost_asleep(10_000);
        let did = run(&mut w, 10_000, 1_000_000, |now| Seen { advertising: true, ..at(now) });
        assert_eq!(did, [(70_000, Do::StartAfresh), (190_000, Do::Restart)]);
        // Folded: the controller afresh, but no restart before they have been open a minute.
        let mut w = Watch::new();
        w.lost_asleep(10_000);
        let did = run(&mut w, 10_000, 1_000_000, |now| Seen { advertising: true, resting: now < 400_000, ..at(now) });
        assert_eq!(did, [(70_000, Do::StartAfresh), (460_000, Do::Restart)]);
    }

    #[test]
    fn a_phone_that_comes_back_for_a_minute_ends_the_doubt() {
        let mut w = Watch::new();
        w.lost_asleep(0);
        let did = run(&mut w, 0, 900_000, |now| Seen { advertising: now < 5_000, connected: now >= 5_000, ..at(now) });
        assert_eq!(did.iter().map(|d| d.1).collect::<std::vec::Vec<_>>(), [Do::Good]);
        // It was good, and is lost again some other way: nothing is owed.
        let did = run(&mut w, 900_500, 2_000_000, |now| Seen { advertising: true, ..at(now) });
        assert_eq!(did, []);
    }

    #[test]
    fn a_link_put_away_or_an_update_is_not_touched() {
        let mut w = Watch::new();
        w.lost_asleep(0);
        for now in (0..600_000).step_by(5_000) {
            assert_eq!(w.step(&Seen { hands_off: true, silence: SILENT, ..at(now) }), Do::Nothing);
            assert_eq!(w.next_ms(), None);
        }
        // Brought back and not advertising: seen to within a few seconds.
        assert_eq!(w.step(&at(600_000)), Do::Nothing);
        assert_eq!(w.step(&at(602_000)), Do::Advertise);
    }

    #[test]
    fn the_clock_may_wrap() {
        let mut w = Watch::new();
        let from = u32::MAX - 1_000;
        assert_eq!(w.step(&at(from)), Do::Nothing);
        assert_eq!(w.step(&at(from.wrapping_add(500))), Do::Nothing);
        assert_eq!(w.step(&at(from.wrapping_add(2_000))), Do::Advertise);
    }

    #[test]
    fn the_controller_sleeps_only_folded_with_a_phone_and_never_after_a_failure() {
        assert!(sleep_allowed(true, true, true, false));
        assert!(!sleep_allowed(true, false, true, false));
        assert!(!sleep_allowed(true, true, false, false));
        assert!(!sleep_allowed(true, true, true, true));
        assert!(!sleep_allowed(false, true, true, false));
        for reason in [0x08, 0x22, 0x3D, 0x3E, 0x1F] {
            assert!(lost_to_sleep(reason));
        }
        for reason in [0x13, 0x14, 0x15, 0x16] {
            assert!(!lost_to_sleep(reason));
        }
    }
}
