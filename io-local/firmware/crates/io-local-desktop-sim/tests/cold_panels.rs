//! Panels that do not answer at the start, as after the batteries were cut off: the shell runs on
//! in the dark, they are tried again, and the picture comes when they answer.
//!
//! The loop here is the firmware's display task with the hardware taken out: the same calls to
//! the shell and to `PanelStart`, in the same order.

use io_local_app_dashboard as dashboard;
use io_local_app_sdk::AppId;
use io_local_desktop_sim::{IoLocalAppSet, SoftBackend, render_mono};
use io_local_display::start::{After, PanelStart};
use io_local_shell::{IoLocalShell, PowerState, ShellInput};
use std::sync::Mutex;

/// The dashboard's board is one for the whole program.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// How long a try holds the processor.
const TRY_MS: u64 = 480;

/// Two panels on the same supplies, each answering from its own try on.
struct Panels {
    left_from: u32,
    right_from: u32,
    tries: Vec<u64>,
}

impl Panels {
    fn start(&mut self, now_ms: u64) -> bool {
        self.tries.push(now_ms);
        let n = self.tries.len() as u32;
        n >= self.left_from && n >= self.right_from
    }
}

struct Glasses {
    shell: IoLocalShell,
    apps: IoLocalAppSet,
    panels: Panels,
    start: PanelStart,
    now_ms: u64,
    pictures: u32,
    loops: u32,
}

impl Glasses {
    fn new(left_from: u32, right_from: u32) -> Self {
        dashboard::reset();
        let mut apps = IoLocalAppSet::new();
        let mut shell = IoLocalShell::new_active(&mut apps);
        shell.set_home(AppId::Dashboard, &mut apps);
        let panels = Panels { left_from, right_from, tries: Vec::new() };
        let mut g = Self { shell, apps, panels, start: PanelStart::new(), now_ms: 500, pictures: 0, loops: 0 };
        g.try_panels();
        g
    }

    fn try_panels(&mut self) -> After {
        let answered = self.panels.start(self.now_ms);
        self.now_ms += TRY_MS;
        self.start.tried(self.now_ms, answered)
    }

    /// Run until `until_ms`, with the inputs given, each at its time.
    fn run(&mut self, until_ms: u64, inputs: &[(u64, ShellInput)]) {
        let mut inputs = inputs.iter().copied().peekable();
        while self.now_ms < until_ms {
            self.loops += 1;
            self.shell.set_now_ms(self.now_ms as u32);
            while let Some((_, input)) = inputs.next_if(|(at, _)| *at <= self.now_ms) {
                self.shell.handle_input(input, &mut self.apps);
            }
            self.shell.tick(0.02, &mut self.apps);
            let _ = self.shell.drain_outbound();
            if self.start.due(self.now_ms, self.shell.should_power_display()) {
                match self.try_panels() {
                    After::FirstPicture => self.shell.wake_to_active(&mut self.apps),
                    After::Rest => self.shell.sleep_immediate(),
                    After::Back | After::Soon => {}
                }
            }
            if self.shell.should_power_display() && self.start.up() {
                self.pictures += 1;
                self.now_ms += 20;
                continue;
            }
            // Dark: until the next input or the next try.
            let next_input = inputs.peek().map_or(until_ms, |(at, _)| *at);
            let next_try = if self.start.up() { until_ms } else { self.now_ms + self.start.wait_ms(self.now_ms).max(20) };
            self.now_ms = next_input.min(next_try).min(until_ms).max(self.now_ms + 1);
        }
    }

    fn lit(&mut self) -> usize {
        let mut soft = SoftBackend::new();
        render_mono(&mut self.shell, &mut self.apps, &mut soft);
        soft.non_zero_pixels()
    }
}

#[test]
fn panels_that_answer_late_get_their_picture() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    for n in 1..=7 {
        let mut g = Glasses::new(n, n);
        g.run(60_000, &[]);
        assert_eq!(g.panels.tries.len() as u32, n, "no try after they answered");
        assert!(g.start.up() && g.pictures > 0, "{n}");
        assert_eq!(g.start.tries(), n);
    }
    // Four tries fail: the fifth is about five seconds after the first, and the picture is there.
    let mut g = Glasses::new(5, 5);
    g.run(8_000, &[]);
    assert_eq!(g.shell.power_state(), PowerState::Active);
    assert!(g.lit() > 500);
}

#[test]
fn a_late_answer_with_nobody_asking_shows_the_home_screen_once() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    // Past the quick tries: the shell rests by then, and is woken by the answer.
    let mut g = Glasses::new(8, 8);
    g.run(200_000, &[]);
    assert!(g.start.up());
    assert!(g.pictures > 0);
    assert_eq!(g.shell.power_state(), PowerState::Off, "and then it goes to sleep as always");
}

#[test]
fn one_panel_late_is_waited_for() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    for (left, right) in [(1, 4), (4, 1)] {
        let mut g = Glasses::new(left, right);
        g.run(3_000, &[]);
        assert_eq!(g.pictures, 0, "never one eye alone");
        g.run(20_000, &[]);
        assert!(g.start.up() && g.pictures > 0);
        assert_eq!(g.panels.tries.len(), 4);
    }
}

#[test]
fn panels_that_never_answer_cost_little() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut g = Glasses::new(u32::MAX, u32::MAX);
    g.run(60_000, &[]);
    assert!(g.panels.tries.len() <= 7, "{:?}", g.panels.tries);
    // At most one try in any second and a half after the first two: the rest has the processor.
    assert!(g.panels.tries.windows(2).skip(1).all(|w| w[1] - w[0] >= TRY_MS + 600));
    let (tries, loops) = (g.panels.tries.len(), g.loops);
    g.run(24 * 3_600_000, &[]);
    let day = g.panels.tries.len() - tries;
    assert!((270..=300).contains(&day), "one in five minutes: {day}");
    assert!(g.loops - loops < 2 * day as u32 + 10, "asleep in between");
    assert_eq!(g.pictures, 0);
}

#[test]
fn a_press_brings_the_next_try_forward() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut g = Glasses::new(9, 9);
    // Quick tries over by 20 s, the slow ones far apart; two presses a minute apart.
    g.run(20_000, &[]);
    let before = g.panels.tries.len();
    g.run(25_000, &[(21_000, ShellInput::CrownShortPress)]);
    assert_eq!(g.panels.tries.len(), before + 1, "tried at the press");
    assert!((21_000..21_100).contains(g.panels.tries.last().unwrap()));
    // Hammering the crown does not make a try each time.
    let presses: Vec<_> = (0..20).map(|i| (25_000 + i * 100, ShellInput::CrownShortPress)).collect();
    let before = g.panels.tries.len();
    g.run(27_000, &presses);
    assert!(g.panels.tries.len() - before <= 1);
    g.run(40_000, &[(30_000, ShellInput::CrownShortPress), (35_000, ShellInput::CrownShortPress)]);
    assert!(g.start.up() && g.pictures > 0);
}

#[test]
fn panels_lost_later_are_tried_again() {
    let mut start = PanelStart::new();
    assert_eq!(start.tried(1_000, true), After::FirstPicture);
    assert!(!start.due(5_000, true));
    // A wake fails.
    assert_eq!(start.tried(9_000, false), After::Soon);
    assert!(!start.due(9_100, true));
    assert!(start.due(9_300, true));
    assert_eq!(start.tried(9_800, true), After::Back);
    assert_eq!(start.tries(), 2);
}
