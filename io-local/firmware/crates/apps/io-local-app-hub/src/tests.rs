//! The app menu: what it lists, how the head and the crown choose, what opens an item, and
//! what is drawn. The numbers of the head model itself are tested in `io_local_app_sdk::tilt`.

use super::menu::{DWELL_FILL_S, DWELL_SETTLE_S, IDLE_HOME_S};
use super::*;
use io_local_icons::Icon;
use io_local_ui::{RectF, Tilt25D};

const DT: f32 = 1.0 / 60.0;

const DASH: MenuTarget = MenuTarget::App(AppId::Dashboard);
const TODOS: MenuTarget = MenuTarget::View(DashboardView::Todos);
const LIVE: MenuTarget = MenuTarget::View(DashboardView::Live);
const AGENTS: MenuTarget = MenuTarget::View(DashboardView::Agents);
const DAY: MenuTarget = MenuTarget::View(DashboardView::Day);
const NAV: MenuTarget = MenuTarget::App(AppId::Nav);
const READER: MenuTarget = MenuTarget::App(AppId::Reader);
const SETTINGS: MenuTarget = MenuTarget::App(AppId::Settings);
const APPS: MenuTarget = MenuTarget::App(AppId::Hosted);
const ORDER: [MenuTarget; 9] = [DASH, TODOS, LIVE, AGENTS, DAY, NAV, READER, APPS, SETTINGS];

#[derive(Debug, Clone, PartialEq)]
enum Cmd {
    Line { x0: f32, y0: f32, x1: f32, y1: f32, w: f32, luma: u8 },
    Polyline { n: usize, w: f32, luma: u8 },
    Arc { cx: f32, cy: f32, r: f32, sweep: f32, w: f32, luma: u8 },
    Circle { cx: f32, cy: f32, r: f32, w: f32, luma: u8 },
    Dot { cx: f32, cy: f32, r: f32, luma: u8 },
    Poly { pts: Vec<(f32, f32)>, luma: u8 },
    Text { text: std::string::String, x: f32, y: f32, px: u8, luma: u8 },
    FilledRect,
    BitmapIcon,
}

#[derive(Default)]
struct Recorder {
    cmds: Vec<Cmd>,
}

impl Recorder {
    fn text(&self, needle: &str) -> Option<(f32, f32, u8, u8)> {
        self.cmds.iter().find_map(|cmd| match cmd {
            Cmd::Text { text, x, y, px, luma } if text == needle => Some((*x, *y, *px, *luma)),
            _ => None,
        })
    }

    fn has_text_starting(&self, start: &str) -> bool {
        self.cmds.iter().any(|cmd| matches!(cmd, Cmd::Text { text, .. } if text.starts_with(start)))
    }

    /// Quarter arcs of radius 5 at peak brightness: the corners of the brackets.
    fn bracket_corners(&self) -> Vec<(f32, f32)> {
        self.cmds
            .iter()
            .filter_map(|cmd| match cmd {
                Cmd::Arc { cx, cy, r, sweep, luma: 255, .. } if *r == 5.0 && (*sweep - core::f32::consts::FRAC_PI_2).abs() < 1e-3 => {
                    Some((*cx, *cy))
                }
                _ => None,
            })
            .collect()
    }

    fn caret_x(&self) -> Option<f32> {
        self.cmds.iter().find_map(|cmd| match cmd {
            Cmd::Poly { pts, .. } if pts.len() == 3 => Some(pts[2].0),
            _ => None,
        })
    }
}

impl RenderBackend for Recorder {
    fn clear(&mut self, _luma: u8) {}
    fn set_eye(&mut self, _eye_sign: f32, _parallax_scale: f32) {}
    fn set_depth(&mut self, _depth_px: f32) {}
    fn set_clip(&mut self, _clip: Option<RectF>) {}
    fn set_tilt(&mut self, _tilt: Tilt25D) {}
    fn fill_rect(&mut self, _r: RectF, _radius: f32, _luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::FilledRect);
    }
    fn stroke_rect(&mut self, _r: RectF, _radius: f32, _stroke_w: f32, _luma: u8, _alpha: u8) {}
    fn fill_linear_grad_rect(&mut self, _r: RectF, _radius: f32, _p0: (f32, f32), _p1: (f32, f32), _l0: u8, _l1: u8, _a0: u8, _a1: u8) {
        self.cmds.push(Cmd::FilledRect);
    }
    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Dot { cx, cy, r, luma });
    }
    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, w: f32, luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Circle { cx, cy, r, w, luma });
    }
    fn stroke_arc(&mut self, cx: f32, cy: f32, r: f32, _start: f32, sweep: f32, w: f32, luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Arc { cx, cy, r, sweep, w, luma });
    }
    fn stroke_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, _round: bool, luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Line { x0, y0, x1, y1, w, luma });
    }
    fn fill_poly(&mut self, pts: &[(f32, f32)], luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Poly { pts: pts.to_vec(), luma });
    }
    fn stroke_polyline(&mut self, pts: &[(f32, f32)], w: f32, _closed: bool, luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Polyline { n: pts.len(), w, luma });
    }
    fn draw_icon(&mut self, _icon: Icon, _cx: f32, _cy: f32, _size: f32, _rot: f32, _luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::BitmapIcon);
    }
    fn draw_text(&mut self, text: &str, x: f32, y: f32, px: u8, luma: u8, _alpha: u8, _align: TextAlign) {
        self.cmds.push(Cmd::Text { text: text.into(), x, y, px, luma });
    }
    fn draw_text_sweep(&mut self, _t: &str, _x: f32, _y: f32, _px: u8, _p: f32, _f: f32, _b: u8, _d: u8, _a: u8, _al: TextAlign) {}
    fn measure_text(&self, text: &str, px: u8) -> (f32, f32) {
        (text.chars().count() as f32 * px as f32 * 0.55, px as f32)
    }
    fn apply_radial_dim(&mut self, _cx: f32, _cy: f32, _r: f32, _f: f32, _a: u8) {}
    fn apply_edge_fade(&mut self, _l: f32, _r: f32, _t: f32, _b: f32) {}
}

struct Rig {
    hub: HubApp,
    sys: SystemSnapshot,
    anim: DefaultAnimBank,
    cmds: ShellCmdQueue,
    /// The head's yaw as the sensor gives it: growing to the LEFT.
    yaw: f32,
}

impl Rig {
    fn new() -> Self {
        let mut rig = Self { hub: HubApp::new(), sys: SystemSnapshot::default(), anim: DefaultAnimBank::new(), cmds: ShellCmdQueue::new(), yaw: 30.0 };
        rig.hub.on_enter(&rig.sys);
        rig.read(0.0);
        rig
    }

    fn with_dwell() -> Self {
        let mut rig = Self::new();
        rig.sys.dwell_open = true;
        rig
    }

    fn input(&mut self, input: AppInput) {
        self.hub.on_input(input, &self.sys, &mut self.anim, &mut self.cmds);
    }

    fn read(&mut self, right_dps: f32) {
        self.input(AppInput::ImuMotion { yaw_deg: self.yaw, pitch_deg: 0.0, roll_deg: 0.0, yaw_rate_dps: -right_dps, pitch_rate_dps: 0.0, dt_s: DT });
    }

    fn tick(&mut self) {
        self.hub.tick(DT, &self.sys, &mut self.anim, &mut self.cmds);
    }

    /// Turn the head `deg` to the right (left if negative) at `dps`, a frame at a time.
    fn turn(&mut self, deg: f32, dps: f32) {
        let frames = (deg.abs() / dps / DT).ceil().max(1.0) as usize;
        for _ in 0..frames {
            self.yaw -= deg / frames as f32;
            self.read(dps * deg.signum());
            self.tick();
        }
    }

    /// Hold the head still (the sensor says nothing) for `s` seconds.
    fn rest(&mut self, s: f32) {
        for _ in 0..(s / DT).round() as usize {
            self.tick();
        }
    }

    fn opened(&self) -> Option<MenuTarget> {
        self.cmds.iter().find_map(|cmd| match cmd {
            ShellCmd::OpenApp { app, .. } => Some(MenuTarget::App(*app)),
            ShellCmd::OpenDashboard(view) => Some(MenuTarget::View(*view)),
            _ => None,
        })
    }

    fn at(&self) -> MenuTarget {
        self.hub.focused()
    }

    fn went_home(&self) -> usize {
        self.cmds.iter().filter(|cmd| matches!(cmd, ShellCmd::CloseApp)).count()
    }

    fn draw(&mut self) -> Recorder {
        let mut backend = Recorder::default();
        let mut hits = HitTable::<32>::new();
        let mut painter = StereoPainter::new(&mut backend);
        self.hub.render(&mut painter, &self.sys, &mut self.anim, &mut hits);
        backend
    }

    fn hash(&self) -> u64 {
        let mut hasher = StateHasher::new();
        self.hub.state_hash(&mut hasher);
        hasher.finish()
    }
}

// ---------------------------------------------------------------------------------------
// What the menu lists
// ---------------------------------------------------------------------------------------

#[test]
fn the_one_menu_lists_home_the_dashboards_views_the_apps_and_settings_last() {
    let targets: Vec<MenuTarget> = MENU_ITEMS.iter().map(|item| item.target).collect();
    assert_eq!(targets, ORDER);
    let labels: Vec<&str> = MENU_ITEMS.iter().map(|item| item.label).collect();
    assert_eq!(labels, ["Home", "Da fare", "Dal vivo", "Agenti", "Giornata", "Navigatore", "Testi", "App", "Impostazioni"]);
    // No speaker, no Music; and the menu does not list itself.
    assert!(!targets.contains(&MenuTarget::App(AppId::Music)));
    assert!(!targets.contains(&MenuTarget::App(AppId::Hub)));
    // It always opens on the first item, the way home.
    assert_eq!(Rig::new().at(), DASH);
}

// ---------------------------------------------------------------------------------------
// Steps of the crown (and of a ring, later)
// ---------------------------------------------------------------------------------------

/// Was `crown_cycles_through_clock_and_all_three_apps_both_directions`.
#[test]
fn crown_steps_walk_the_row_both_ways_and_come_round_its_ends() {
    let mut rig = Rig::new();
    let mut seen = vec![rig.at()];
    for _ in 0..9 {
        rig.input(AppInput::CrownRotate(1));
        seen.push(rig.at());
    }
    assert_eq!(seen[..9], ORDER);
    assert_eq!(seen[9], DASH, "round the end to the start");
    // One step back from the first item is Settings: press, one step back, press.
    rig.input(AppInput::CrownRotate(-1));
    assert_eq!(rig.at(), SETTINGS);
    rig.input(AppInput::CrownRotate(-3));
    assert_eq!(rig.at(), NAV);
    rig.input(AppInput::CrownRotate(0));
    assert_eq!(rig.at(), NAV);
}

/// Was `confirm_launches_all_three_apps_and_recenters_clock`. A nod opened things then; it
/// does not now.
#[test]
fn a_press_or_a_tap_opens_what_is_chosen_and_a_nod_does_not() {
    for (steps, target) in ORDER.iter().enumerate() {
        for input in [AppInput::CrownPress, AppInput::TempleTap] {
            let mut rig = Rig::new();
            rig.input(AppInput::CrownRotate(steps as i16));
            rig.input(AppInput::NodConfirm);
            assert_eq!(rig.opened(), None, "a nod opens nothing");
            rig.input(input);
            assert_eq!(rig.opened(), Some(*target));
            assert_eq!(rig.cmds.len(), 1);
        }
    }
    assert!(!HubApp::new().capabilities().allow_nod_confirm);
}

#[test]
fn the_dashboards_views_are_opened_through_the_dashboard_app() {
    let mut rig = Rig::new();
    rig.input(AppInput::CrownRotate(4));
    rig.input(AppInput::CrownPress);
    assert!(matches!(rig.cmds[0], ShellCmd::OpenDashboard(DashboardView::Day)));
    let mut rig = Rig::new();
    rig.input(AppInput::CrownPress);
    assert!(matches!(rig.cmds[0], ShellCmd::OpenApp { app: AppId::Dashboard, .. }));
}

#[test]
fn a_step_makes_the_head_the_middle_of_the_new_item() {
    let mut rig = Rig::new();
    rig.turn(3.5, 20.0); // half way to To-dos, not yet chosen
    assert_eq!(rig.at(), DASH);
    rig.input(AppInput::CrownRotate(1));
    assert_eq!(rig.at(), TODOS);
    assert_eq!(rig.hub.menu().position(), 1.0);
    // The rest of the old way to To-dos no longer counts toward Live.
    rig.turn(3.5, 20.0);
    assert_eq!(rig.at(), TODOS);
    rig.turn(1.0, 20.0);
    assert_eq!(rig.at(), LIVE);
}

// ---------------------------------------------------------------------------------------
// The head
// ---------------------------------------------------------------------------------------

/// Was `imu_spatial_pan_and_magnetic_focus_snap`: the camera over a canvas with magnets is
/// gone; seven degrees an item with hysteresis is what chooses now.
#[test]
fn turning_the_head_chooses_with_hysteresis_seven_degrees_an_item() {
    let mut rig = Rig::new();
    rig.turn(1.4, 10.0);
    assert_eq!(rig.hub.menu().position(), 0.0, "inside the dead zone nothing moves");
    rig.turn(2.7, 10.0); // 4.1 degrees: 59 %
    assert_eq!(rig.at(), DASH);
    rig.turn(0.2, 10.0); // 4.3 degrees: 61 %
    assert_eq!(rig.at(), TODOS);
    rig.turn(-1.4, 10.0); // back to 2.9: still To-dos
    assert_eq!(rig.at(), TODOS);
    rig.turn(-0.2, 10.0); // 2.7: 39 %
    assert_eq!(rig.at(), DASH);
    // The head does not come round the end as steps do.
    rig.turn(-14.0, 10.0);
    assert_eq!(rig.at(), DASH);
    assert_eq!(rig.opened(), None, "turning the head opens nothing");
}

/// The row is 49 degrees long: the head moves the choice two items at most from where it
/// last rested, and after 0.6 s of rest that place is the new middle.
#[test]
fn the_head_reaches_two_items_from_where_it_rested_and_no_further() {
    let mut rig = Rig::new();
    rig.turn(40.0, 30.0);
    assert_eq!(rig.at(), LIVE);
    rig.rest(0.8);
    assert_eq!(rig.hub.menu().position(), 2.0);
    rig.turn(40.0, 30.0);
    assert_eq!(rig.at(), DAY);
    rig.rest(0.8);
    rig.turn(-8.0, 30.0);
    assert_eq!(rig.at(), AGENTS);
}

/// Was `hub_virtual_screen_wall_reanchoring_moves_back_immediately`.
#[test]
fn past_the_reach_turning_back_answers_at_once() {
    let mut rig = Rig::new();
    rig.turn(40.0, 30.0);
    assert_eq!(rig.at(), LIVE);
    rig.turn(-4.5, 30.0);
    assert_eq!(rig.at(), TODOS);
}

#[test]
fn a_fast_turn_holds_the_choice_until_the_head_slows() {
    let mut rig = Rig::new();
    rig.turn(7.0, 120.0);
    assert_eq!(rig.at(), DASH);
    rig.rest(0.2);
    assert_eq!(rig.at(), TODOS);
}

#[test]
fn walking_holds_the_choice_but_the_crown_still_steps() {
    let mut rig = Rig::new();
    for i in 0..240 {
        let bob = 40.0 * (core::f32::consts::TAU * 2.0 * i as f32 * DT).sin();
        if i >= 120 {
            rig.yaw -= 0.1;
        }
        rig.input(AppInput::ImuMotion { yaw_deg: rig.yaw, pitch_deg: 0.0, roll_deg: 0.0, yaw_rate_dps: -6.0, pitch_rate_dps: bob, dt_s: DT });
        rig.tick();
    }
    assert!(rig.hub.menu().walking());
    assert_eq!(rig.at(), DASH);
    assert!(rig.draw().has_text_starting("Cammini"));
    rig.input(AppInput::CrownRotate(1));
    assert_eq!(rig.at(), TODOS);
}

#[test]
fn under_a_banner_the_head_moves_nothing_and_is_zeroed_again_after() {
    let mut rig = Rig::new();
    rig.sys.hold_still = true;
    rig.turn(10.0, 20.0);
    assert_eq!(rig.at(), DASH);
    rig.sys.hold_still = false;
    rig.read(0.0);
    assert_eq!(rig.hub.menu().position(), 0.0);
    rig.turn(4.5, 20.0);
    assert_eq!(rig.at(), TODOS);
}

/// Was `crown_hold_pose_wraps_yaw_across_180_deg_without_camera_jump`.
#[test]
fn yaw_wraps_across_the_seam_without_a_jump() {
    let mut rig = Rig::new();
    rig.yaw = -178.0;
    rig.hub.on_enter(&rig.sys);
    rig.read(0.0);
    for _ in 0..18 {
        rig.yaw -= 0.25; // to the right, over -180 to +177.5
        let yaw = if rig.yaw < -180.0 { rig.yaw + 360.0 } else { rig.yaw };
        rig.input(AppInput::ImuMotion { yaw_deg: yaw, pitch_deg: 0.0, roll_deg: 0.0, yaw_rate_dps: -15.0, pitch_rate_dps: 0.0, dt_s: DT });
        rig.tick();
    }
    assert_eq!(rig.at(), TODOS);
    assert!(rig.hub.menu().position() < 1.0, "4.5 degrees, not 355");
}

// ---------------------------------------------------------------------------------------
// Hold to open
// ---------------------------------------------------------------------------------------

#[test]
fn resting_on_an_item_opens_nothing_unless_hold_to_open_is_switched_on() {
    assert!(!SystemSnapshot::default().dwell_open, "off by default");
    let mut rig = Rig::new();
    rig.turn(7.0, 20.0);
    rig.rest(3.0);
    assert_eq!(rig.opened(), None);
    assert_eq!(rig.hub.menu().ring(), None);
    assert!(!rig.draw().has_text_starting("Opening"));
}

#[test]
fn with_hold_to_open_the_ring_starts_after_the_settle_and_opens_when_full() {
    let mut rig = Rig::with_dwell();
    rig.turn(7.0, 20.0);
    rig.read(0.0); // the head has stopped, and the sensor says so
    assert_eq!(rig.at(), TODOS);
    rig.rest(DWELL_SETTLE_S - 0.05);
    assert_eq!(rig.hub.menu().ring(), None, "settling: no ring yet");
    rig.rest(0.05 + DWELL_FILL_S * 0.5);
    let half = rig.hub.menu().ring().expect("the ring is filling");
    assert!((half - 0.5).abs() < 0.05, "half full, was {half}");
    assert!(rig.hub.capabilities().continuous_render);
    let frame = rig.draw();
    assert!(frame.has_text_starting("Apro Da fare"));
    assert!(frame.bracket_corners().is_empty(), "the ring stands in for the brackets");
    assert!(frame.cmds.iter().any(|cmd| matches!(cmd, Cmd::Arc { r, w, luma: 255, .. } if *r == 48.0 && *w == 4.0)));
    assert_eq!(rig.opened(), None);
    rig.rest(DWELL_FILL_S * 0.5 + 0.05);
    assert_eq!(rig.opened(), Some(TODOS));
    // Once, not once a frame.
    rig.rest(1.0);
    assert_eq!(rig.cmds.len(), 1);
}

#[test]
fn the_item_the_menu_opens_on_never_opens_by_itself() {
    let mut rig = Rig::with_dwell();
    rig.rest(5.0);
    assert_eq!(rig.opened(), None);
    assert_eq!(rig.hub.menu().ring(), None);
    assert!(!rig.hub.capabilities().continuous_render);
}

#[test]
fn a_two_degree_move_drops_the_ring() {
    let mut rig = Rig::with_dwell();
    rig.turn(7.0, 20.0);
    rig.rest(DWELL_SETTLE_S + 0.6);
    assert!(rig.hub.menu().ring().is_some());
    rig.turn(2.1, 10.0); // slow, but far enough; still on To-dos
    assert_eq!(rig.at(), TODOS);
    assert_eq!(rig.hub.menu().ring(), None);
    // It starts again from nothing where the head now rests.
    rig.rest(DWELL_SETTLE_S + DWELL_FILL_S - 0.3);
    assert_eq!(rig.opened(), None);
    rig.rest(0.5);
    assert_eq!(rig.opened(), Some(TODOS));
}

#[test]
fn turning_faster_than_fifteen_degrees_a_second_drops_the_ring() {
    let mut rig = Rig::with_dwell();
    rig.turn(7.0, 20.0);
    rig.rest(DWELL_SETTLE_S + 0.6);
    assert!(rig.hub.menu().ring().is_some());
    rig.turn(0.5, 30.0); // a twitch: far less than two degrees, but quick
    assert_eq!(rig.hub.menu().ring(), None);
    // A slower drift of the same size leaves it alone.
    rig.rest(DWELL_SETTLE_S + 0.3);
    let before = rig.hub.menu().ring().expect("filling again");
    rig.turn(-0.5, 5.0);
    assert!(rig.hub.menu().ring().expect("still filling") > before);
}

#[test]
fn walking_and_steps_drop_the_ring() {
    let mut rig = Rig::with_dwell();
    rig.turn(7.0, 20.0);
    rig.rest(DWELL_SETTLE_S + 0.6);
    assert!(rig.hub.menu().ring().is_some());
    rig.input(AppInput::CrownRotate(1));
    assert_eq!(rig.hub.menu().ring(), None);
    rig.rest(DWELL_SETTLE_S + 0.3);
    assert!(rig.hub.menu().ring().is_some());
    for i in 0..180 {
        let bob = 40.0 * (core::f32::consts::TAU * 2.0 * i as f32 * DT).sin();
        rig.input(AppInput::ImuMotion { yaw_deg: rig.yaw, pitch_deg: 0.0, roll_deg: 0.0, yaw_rate_dps: 0.0, pitch_rate_dps: bob, dt_s: DT });
        rig.tick();
    }
    assert!(rig.hub.menu().walking());
    assert_eq!(rig.hub.menu().ring(), None);
    assert_eq!(rig.opened(), None);
}

// ---------------------------------------------------------------------------------------
// Left alone
// ---------------------------------------------------------------------------------------

#[test]
fn eight_seconds_with_nothing_done_goes_home_once() {
    let mut rig = Rig::new();
    rig.rest(IDLE_HOME_S - 0.1);
    assert_eq!(rig.went_home(), 0);
    rig.rest(0.2);
    assert_eq!(rig.went_home(), 1);
    rig.rest(20.0);
    assert_eq!(rig.went_home(), 1);
}

#[test]
fn a_step_or_a_choice_made_with_the_head_starts_the_eight_seconds_again() {
    let mut rig = Rig::new();
    rig.rest(6.0);
    rig.input(AppInput::CrownRotate(1));
    rig.rest(6.0);
    assert_eq!(rig.went_home(), 0);
    rig.turn(-7.0, 20.0); // back to the first item by head
    assert_eq!(rig.at(), DASH);
    rig.rest(6.0);
    assert_eq!(rig.went_home(), 0);
    // Movement of the head that chooses nothing does not count as something done.
    rig.turn(1.0, 5.0);
    rig.rest(2.2);
    assert_eq!(rig.went_home(), 1);
}

// ---------------------------------------------------------------------------------------
// Power and the picture
// ---------------------------------------------------------------------------------------

/// Was `capabilities_idle_power_saving_and_active_transition`.
#[test]
fn nothing_is_redrawn_while_the_menu_rests() {
    let mut rig = Rig::new();
    let caps = rig.hub.capabilities();
    assert!(caps.uses_imu_spatial && !caps.imu_pointer && !caps.continuous_render);
    rig.input(AppInput::CrownRotate(1));
    assert!(rig.hub.capabilities().continuous_render, "the row eases to the new item");
    rig.rest(0.6);
    assert!(!rig.hub.capabilities().continuous_render);
    assert_eq!(rig.hub.item_x(1), VIEWPORT_CX);
}

/// Was `state_hash_is_stable_when_idle_and_sensitive_to_visible_changes`.
#[test]
fn the_state_hash_is_still_at_rest_and_moves_with_what_is_seen() {
    let mut rig = Rig::new();
    let at_rest = rig.hash();
    rig.rest(1.0);
    assert_eq!(rig.hash(), at_rest);
    rig.turn(1.0, 5.0); // inside the dead zone
    assert_eq!(rig.hash(), at_rest);
    rig.turn(2.0, 5.0); // the row and the caret move
    let mid = rig.hash();
    assert_ne!(mid, at_rest);
    rig.input(AppInput::CrownRotate(1));
    assert_ne!(rig.hash(), mid);
}

/// Was `on_enter_resets_focus_to_center_clock_and_targets_origin`.
#[test]
fn coming_back_to_the_menu_starts_it_again_on_the_first_item() {
    let mut rig = Rig::new();
    rig.input(AppInput::CrownRotate(2));
    rig.rest(0.5);
    rig.hub.on_exit();
    rig.hub.on_enter(&rig.sys);
    assert_eq!(rig.at(), DASH);
    assert_eq!(rig.hub.item_x(0), VIEWPORT_CX);
    assert!(rig.hub.focus(SETTINGS));
    assert_eq!(rig.at(), SETTINGS);
    assert!(!rig.hub.focus(MenuTarget::App(AppId::Music)));
}

/// Was `render_decardified_center_clock_and_focused_app_with_mock_backend`.
#[test]
fn at_rest_the_chosen_item_is_centred_in_brackets_with_its_neighbours_dimmer() {
    let mut rig = Rig::new();
    rig.input(AppInput::CrownRotate(5));
    rig.rest(0.8);
    let frame = rig.draw();

    // The chosen item: centre, 22 px, peak; brackets 148 x 140 round it.
    assert_eq!(frame.text("Navigatore"), Some((270.0, 132.0, 22, 255)));
    let mut corners = frame.bracket_corners();
    corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(corners, [(201.0, 23.0), (201.0, 153.0), (339.0, 23.0), (339.0, 153.0)]);

    // Its neighbours: 150 px either side, 19 px, the quiet tier.
    assert_eq!(frame.text("Giornata"), Some((120.0, 132.0, 19, 119)));
    assert_eq!(frame.text("Testi"), Some((420.0, 132.0, 19, 119)));
    // Those beyond the key column are only a trace at the edge, and the rest are not drawn.
    assert_eq!(frame.text("App"), Some((570.0, 132.0, 19, 68)));
    assert_eq!(frame.text("Agenti"), Some((-30.0, 132.0, 19, 68)));
    assert_eq!(frame.text("Dal vivo"), None);

    // The rail: a rule, one stop an item (a ring for the chosen one), the caret on that stop.
    assert!(frame.cmds.contains(&Cmd::Line { x0: 58.0, y0: 186.0, x1: 482.0, y1: 186.0, w: 2.0, luma: 68 }));
    let stops: Vec<f32> = frame.cmds.iter().filter_map(|cmd| match cmd {
        Cmd::Dot { cx, cy, r, luma: 119 } if *cy == 186.0 && *r == 3.5 => Some(*cx),
        _ => None,
    }).collect();
    assert_eq!(stops, [58.0, 111.0, 164.0, 217.0, 270.0, 376.0, 429.0, 482.0]);
    assert!(frame.cmds.contains(&Cmd::Circle { cx: 323.0, cy: 186.0, r: 6.0, w: 2.0, luma: 255 }));
    assert_eq!(frame.caret_x(), Some(323.0));
    assert_eq!(frame.text("Premi: apri  \u{b7}  due volte: Claude").map(|t| (t.2, t.3)), Some((16, 187)));
}

#[test]
fn the_menu_opens_with_the_first_item_centred_and_the_caret_on_the_first_stop() {
    let mut rig = Rig::new();
    let frame = rig.draw();
    assert_eq!(frame.text("Home"), Some((270.0, 132.0, 22, 255)));
    assert_eq!(frame.text("Da fare"), Some((420.0, 132.0, 19, 119)));
    assert_eq!(frame.caret_x(), Some(58.0));
}

#[test]
fn mid_tilt_the_caret_is_between_two_stops_and_the_row_has_moved_with_the_head() {
    let mut rig = Rig::new();
    rig.input(AppInput::CrownRotate(5));
    rig.rest(0.8);
    rig.turn(3.85, 10.0); // 55 % of the way to Reader
    // The row follows the head smoothed, a moment behind it.
    rig.rest(0.3);
    assert_eq!(rig.at(), NAV);
    let frame = rig.draw();
    let caret = frame.caret_x().unwrap();
    assert!(caret > 342.0 && caret < 364.0, "between the stops at 323 and 376: {caret}");
    let (x, ..) = frame.text("Navigatore").unwrap();
    assert!(x < 200.0, "the row has gone left under the head: {x}");
    // The brackets stay with the chosen item.
    assert!(frame.bracket_corners().iter().all(|(cx, _)| (cx - x).abs() < 75.0));
    // And Apps has come into view.
    assert!(frame.text("App").unwrap().0 < 500.0);
}

/// Nothing the panel cannot show well: no filled boxes, no bitmaps, no stroke under 2 px, and
/// text at 16, 19 or 22 px only. Checked on every item, mid-tilt and with the ring.
#[test]
fn the_picture_keeps_to_the_panels_rules() {
    let mut rig = Rig::with_dwell();
    let mut frames = Vec::new();
    for _ in 0..MENU_ITEMS.len() {
        frames.push(rig.draw());
        rig.input(AppInput::CrownRotate(1));
        rig.rest(0.3);
    }
    rig.turn(3.0, 10.0);
    frames.push(rig.draw());
    rig.turn(4.0, 10.0);
    rig.rest(1.0);
    frames.push(rig.draw());
    for frame in &frames {
        for cmd in &frame.cmds {
            match cmd {
                Cmd::FilledRect | Cmd::BitmapIcon => panic!("{cmd:?}"),
                Cmd::Line { w, .. } | Cmd::Polyline { w, .. } | Cmd::Arc { w, .. } | Cmd::Circle { w, .. } => {
                    assert!(*w >= 2.0, "{cmd:?}");
                }
                Cmd::Text { px, luma, .. } => {
                    assert!([16, 19, 22].contains(px), "{cmd:?}");
                    assert!(*px > 16 || *luma >= 187, "captions are never dimmer than text: {cmd:?}");
                }
                Cmd::Dot { .. } | Cmd::Poly { .. } => {}
            }
        }
    }
}

#[test]
fn the_brackets_glide_to_the_item_chosen_and_the_caret_does_not_shake_with_the_head() {
    let mut rig = Rig::new();
    rig.input(AppInput::CrownRotate(5));
    rig.rest(0.8);
    let bracket_x = |rig: &mut Rig| -> f32 {
        let corners = rig.draw().bracket_corners();
        corners.iter().map(|(x, _)| *x).sum::<f32>() / corners.len() as f32
    };
    assert_eq!(bracket_x(&mut rig), 270.0);

    // One step of the crown: the brackets set off from where they were, pass between the two
    // items, and are on the new one, in the middle, when everything has settled.
    rig.input(AppInput::CrownRotate(1));
    let mut cmds = ShellCmdQueue::new();
    let mut seen = Vec::new();
    for _ in 0..12 {
        rig.hub.tick(1.0 / 60.0, &rig.sys, &mut rig.anim, &mut cmds);
        assert!(rig.hub.capabilities().continuous_render);
        // Against the row, in items: from Navigation (5) towards Reader (6).
        let (reader_x, ..) = rig.draw().text("Testi").unwrap();
        seen.push(6.0 + (bracket_x(&mut rig) - reader_x) / 150.0);
    }
    assert!(seen[0] > 5.0 && seen[0] < 5.5, "{seen:?}");
    assert!(seen.windows(2).all(|pair| pair[1] >= pair[0]), "{seen:?}");
    assert_eq!(seen[11], 6.0, "{seen:?}");
    rig.rest(0.8);
    assert_eq!(bracket_x(&mut rig), 270.0);
    assert!(!rig.hub.capabilities().continuous_render);

    // The head turning steadily, as the sensor reports it: nothing for a frame or two, then a
    // step of a tenth to three tenths of a degree at once. Unsmoothed the caret would stand
    // still and then jump up to 2.6 px; smoothed it moves every frame, by about as much.
    let mut last = rig.draw().caret_x().unwrap();
    let (mut wait, mut owed, mut steps) = (0u32, 0.0f32, Vec::new());
    for n in 0u32..66 {
        owed += 6.0 / 60.0;
        if wait == 0 {
            // Yaw grows to the left: turning right takes it down.
            rig.yaw -= owed;
            owed = 0.0;
            wait = (n.wrapping_mul(2_654_435_761) >> 16) % 3;
            rig.read(6.0);
        } else {
            wait -= 1;
        }
        rig.hub.tick(1.0 / 60.0, &rig.sys, &mut rig.anim, &mut cmds);
        let caret = rig.draw().caret_x().unwrap();
        steps.push(caret - last);
        last = caret;
    }
    // Once it is under way (past the slack round the item, and up to speed): never still,
    // never a jump, and one frame's step much like the next. Unsmoothed, the steps here
    // would be 0, 1.4, 2.9 or 4.3 px.
    let steady = &steps[28..56];
    let (least, most) = steady.iter().fold((f32::MAX, 0.0f32), |(least, most), step| (least.min(*step), most.max(*step)));
    assert!(least > 1.0 && most < 1.9, "the caret's steps, px a frame: {least} to {most}: {steps:?}");
    assert!(steady.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.35), "{steps:?}");
    rig.rest(0.8);

    // With motion reduced the brackets are on the new item at once.
    rig.sys.motion = io_local_ui::motion::MotionPolicy::Reduced;
    rig.rest(0.5);
    rig.input(AppInput::CrownRotate(-1));
    rig.hub.tick(1.0 / 60.0, &rig.sys, &mut rig.anim, &mut cmds);
    let (chosen_x, ..) = rig.draw().text(MENU_ITEMS[rig.hub.selected_index()].label).unwrap();
    assert!((bracket_x(&mut rig) - chosen_x).abs() < 0.01);
}

#[test]
fn la_fila_segue_l_ordine_scelto_sul_telefono() {
    use io_local_protocol::system::OrdineMenu;
    let mut hub = HubApp::new();
    let mut sys = SystemSnapshot::default();
    sys.menu = OrdineMenu::new(&[9, 6, 10]);
    hub.on_enter(&sys);
    let mut visti = std::vec::Vec::new();
    for _ in 0..5 {
        visti.push(hub.focused());
        hub.on_input(AppInput::CrownRotate(1), &sys, &mut DefaultAnimBank::new(), &mut ShellCmdQueue::new());
    }
    assert_eq!(
        visti,
        [
            MenuTarget::App(AppId::Dashboard),
            MenuTarget::View(DashboardView::Claude),
            MenuTarget::App(AppId::Reader),
            MenuTarget::View(DashboardView::Traduci),
            MenuTarget::App(AppId::Settings)
        ]
    );
    assert!(!hub.focus(MenuTarget::App(AppId::Nav)), "tolta dalla fila non c'è più");
}
