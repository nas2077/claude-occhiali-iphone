//! Keeps the glasses reachable: the glasses' side of `io_local_bt::radio_watch`, which decides,
//! and of the controller's sleep between its events. Part of the Bluetooth task ([`Care::turn`],
//! at each of its turns). It has no timer: when it wants to look again it says when, and the
//! watchdog task's beat, which goes on anyway, wakes the Bluetooth task then ([`beat`]).

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use io_local_bt::black_box::What;
use io_local_bt::radio_watch::{Do, SILENT, Seen, Watch, lost_to_sleep, may_restart};
use io_local_bt::{BleAppEvent, BtController, hci};
use io_local_hal::{log_println, time};

use crate::{black_box, charge_feed, deep, pace, rest, saved};

/// Open and not a word from the controller for this long: it is asked whether it is there.
const QUIET_MS: u32 = 60_000;
/// Between askings while it owes an answer.
const OWED_MS: u32 = 2_000;

/// When the Bluetooth task is to look again, in ms since the start; 0: not of itself.
static LOOK_AT_MS: AtomicU32 = AtomicU32::new(0);
/// When the radio was last known to be good, in ms since the start; 0: not yet.
static GOOD_AT_MS: AtomicU32 = AtomicU32::new(0);

/// How long ago the radio was last good: a link there, or advertising that the controller itself
/// confirmed and a controller that answers what it is asked, once a minute when all is quiet.
pub fn good_ms_ago() -> Option<u32> {
    let at = GOOD_AT_MS.load(Relaxed);
    (at != 0).then(|| (time::now_ms() as u32).saturating_sub(at))
}

/// The watchdog task's beat, twice a second.
pub fn beat() {
    let at = LOOK_AT_MS.load(Relaxed);
    if at != 0 && (time::now_ms() as u32).wrapping_sub(at) as i32 >= 0 {
        LOOK_AT_MS.store(0, Relaxed);
        deep::nudge_link();
    }
}

fn sooner(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    match (a, b) {
        (Some(a), Some(b)) => Some(if (a.wrapping_sub(b) as i32) < 0 { a } else { b }),
        (a, b) => a.or(b),
    }
}

pub struct Care {
    watch: Watch,
    /// The controller may have been asleep when the packet now being handled came.
    was_asleep: bool,
    said_asleep: bool,
    said_silent: bool,
    heard: u32,
    heard_ms: u32,
}

impl Care {
    pub const fn new() -> Self {
        Self { watch: Watch::new(), was_asleep: false, said_asleep: false, said_silent: false, heard: 0, heard_ms: 0 }
    }

    pub fn before_packet(&mut self, bt: &BtController) {
        self.was_asleep = bt.may_be_asleep();
    }

    /// The link came or went.
    pub fn event(&mut self, ev: &BleAppEvent) {
        match *ev {
            BleAppEvent::Connected { .. } => {
                black_box::note(What::LinkUp, 0);
                black_box::phone_came();
            }
            BleAppEvent::Disconnected { reason, .. } => {
                black_box::note(What::LinkLost, reason);
                if self.was_asleep && lost_to_sleep(reason) && pace::radio_sleep_gave_up("the link was lost", reason) {
                    self.watch.lost_asleep(time::now_ms() as u32);
                }
            }
            _ => {}
        }
    }

    /// Each turn of the Bluetooth task: the controller's sleep, then whether the glasses can be
    /// reached. Returns whether advertising or the controller was set up afresh.
    pub async fn turn(&mut self, bt: &mut BtController) -> bool {
        let now = time::now_ms() as u32;
        let updating = crate::FAST_OTA_ACTIVE.load(Relaxed);
        let away = deep::link_off_wanted() || bt.link_off();
        let silence = hci::silence();

        if silence >= 2 && bt.may_be_asleep() && pace::radio_sleep_gave_up("the controller did not answer twice", 0) {
            self.watch.lost_asleep(now);
        }
        let quiet_link = bt.connection_handle().is_some() || bt.link_off();
        let sleep = pace::radio_sleep_wanted(quiet_link) && !bt.sleep_refused() && !updating;
        if sleep != bt.controller_sleeps() || bt.sleep_owed() {
            bt.ask_controller_sleep(sleep).await;
        }
        if bt.controller_sleeps() != self.said_asleep {
            self.said_asleep = !self.said_asleep;
            black_box::note(if self.said_asleep { What::SleepOn } else { What::SleepOff }, 0);
        }

        // Nothing from it for a while, open: a controller that has stopped looks just like one
        // with nothing to say. At rest this waits until the glasses are opened.
        let heard = hci::rx_packets();
        if heard != self.heard {
            (self.heard, self.heard_ms) = (heard, now);
        }
        let resting = rest::resting();
        let mut look = None;
        if !resting && !away && !updating && !bt.may_be_asleep() && bt.can_advertise() {
            if now.wrapping_sub(self.heard_ms) >= QUIET_MS {
                bt.probe().await;
            } else {
                look = Some(self.heard_ms.wrapping_add(QUIET_MS));
            }
        }
        if bt.sleep_owed() || sleep != bt.controller_sleeps() {
            look = sooner(look, Some(now.wrapping_add(OWED_MS)));
        }
        if bt.link_off() && !deep::link_off_wanted() {
            // Brought back right after this: see that it was.
            look = sooner(look, Some(now.wrapping_add(OWED_MS)));
        }

        let silence = hci::silence();
        if silence >= SILENT && !self.said_silent {
            self.said_silent = true;
            black_box::note(What::Silent, silence.min(255) as u8);
            log_println!("[BT] watch: the controller has not answered {} times running", silence);
        } else if silence == 0 {
            self.said_silent = false;
        }

        let seen = Seen {
            now_ms: now,
            connected: bt.connection_handle().is_some(),
            advertising: bt.advertising_confirmed(),
            silence,
            hands_off: away || updating || !bt.can_advertise(),
            resting,
            display_on: crate::SCREEN_ACTIVE_ATOMIC.load(Relaxed),
        };
        if seen.silence == 0 && (seen.connected || seen.advertising) {
            GOOD_AT_MS.store(if seen.connected { now } else { self.heard_ms }.max(1), Relaxed);
        }
        let mut afresh = false;
        match self.watch.step(&seen) {
            Do::Nothing => {}
            Do::Good => black_box::set_radio_restarts(0),
            Do::Advertise => {
                let done = bt.advertise_afresh().await;
                log_println!("[BT] watch: no link and no advertising: advertising set up afresh: {}", if done { "running" } else { "NOT running" });
                black_box::note(What::AdvertisedAfresh, done as u8);
                afresh = true;
            }
            Do::StartAfresh => {
                log_println!("[BT] watch: starting the controller afresh (link {}, silent {} times)", seen.connected as u8, silence);
                let (done, lost) = bt.restart_host().await;
                log_println!("[BT] watch: the controller {}", if done { "answers and advertises" } else { "did NOT come back" });
                black_box::note(What::ControllerAfresh, done as u8);
                if lost.is_some() {
                    black_box::note(What::LinkLost, 0xFF);
                    crate::post_os_event(crate::OsEvent::BleConnected(false));
                }
                afresh = true;
            }
            Do::Restart => self.restart(&seen),
        }
        look = sooner(look, self.watch.next_ms());
        // Looked at again within this turn's own time: whatever is due was just seen to.
        let soonest = (time::now_ms() as u32).wrapping_add(400);
        LOOK_AT_MS.store(look.map_or(0, |at| if (at.wrapping_sub(soonest) as i32) < 0 { soonest } else { at }.max(1)), Relaxed);
        afresh
    }

    /// The last resort: the glasses restart, as after an update. Not when that would start the
    /// maker's firmware (a new build not yet kept), and twice at most
    /// until a phone has stayed for a minute.
    fn restart(&mut self, seen: &Seen) {
        let restarts = black_box::radio_restarts();
        let armed = io_local_boot::boot_latch_armed() == Some(true);
        if !may_restart(armed, restarts) {
            let why = if armed { "it was done twice without a phone staying" } else { "it would not start io-local again" };
            log_println!("[BT] watch: the radio needs a restart of the glasses; not done: {}", why);
            black_box::note(What::RestartRefused, 1 + armed as u8);
            self.watch.refused(seen);
            return;
        }
        black_box::set_radio_restarts(restarts + 1);
        black_box::note(What::RadioRestart, restarts + 1);
        log_println!("[BT] watch: restarting the glasses for the radio (time {} in a row)", restarts + 1);
        saved::flush("a restart for the radio");
        charge_feed::poke();
        io_local_boot::soc_reset(false);
    }
}
