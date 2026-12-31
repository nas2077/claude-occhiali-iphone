//! The settings list: that every tile of the grid it replaces has a row that still does what
//! the tile did, how the head and the crown move through it, and what is drawn.

use super::*;
use io_local_icons::Icon;
use io_local_ui::Tilt25D;
use io_local_ui::grande::{self, Cifre};
use io_local_ui::standby::{LEFT, LIEVE, MEDIA, MID_Y, PASSO, PIENA};

const DT: f32 = 1.0 / 60.0;

#[derive(Debug, Clone, PartialEq)]
enum Cmd {
    Stroke { w: f32 },
    Arc { cx: f32, cy: f32, r: f32, luma: u8 },
    Line { x0: f32, y0: f32, x1: f32, y1: f32, w: f32, luma: u8 },
    Poly { pts: Vec<(f32, f32)> },
    Text { text: std::string::String, x: f32, y: f32, px: u8, luma: u8 },
    /// A big condensed writing: its left end, its baseline and the height of its capitals.
    Big { text: std::string::String, x: f32, base: f32, h: f32, luma: u8 },
    Box { r: RectF, luma: u8 },
    Forbidden(&'static str),
}

#[derive(Default)]
struct Recorder {
    cmds: Vec<Cmd>,
}

impl Recorder {
    /// Left, baseline, capital height and light of the writing that says `needle`.
    fn text(&self, needle: &str) -> Option<(f32, f32, f32, u8)> {
        self.cmds.iter().find_map(|cmd| match cmd {
            Cmd::Big { text, x, base, h, luma } if text == needle => Some((*x, *base, *h, *luma)),
            _ => None,
        })
    }

    fn texts(&self) -> Vec<&str> {
        self.cmds
            .iter()
            .filter_map(|cmd| match cmd {
                Cmd::Big { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// The writings in the middle band of the lens, where the chosen row stands.
    fn middle(&self) -> Vec<(std::string::String, f32, f32, u8)> {
        self.cmds
            .iter()
            .filter_map(|cmd| match cmd {
                Cmd::Big { text, base, h, luma, .. } if base - h >= 55.0 && *base <= 175.0 => {
                    Some((text.clone(), *base, *h, *luma))
                }
                _ => None,
            })
            .collect()
    }

    /// The boxes of the writings: text, left, top, right, baseline.
    fn boxes(&self) -> Vec<(std::string::String, f32, f32, f32, f32)> {
        self.cmds
            .iter()
            .filter_map(|cmd| match cmd {
                Cmd::Big { text, x, base, h, .. } => {
                    Some((text.clone(), *x, base - h, x + grande::larga(text, Cifre::Alte, *h), *base))
                }
                _ => None,
            })
            .collect()
    }

    /// Of Roll Back's two answers, the one at full light and underlined.
    fn answer(&self) -> &'static str {
        let lit: Vec<&'static str> = ["Annulla", "Torna"].into_iter().filter(|word| self.text(word).is_some_and(|t| t.3 == PIENA)).collect();
        assert_eq!(lit.len(), 1, "one answer chosen: {:?}", self.cmds);
        let (x, base, ..) = self.text(lit[0]).unwrap();
        let other = if lit[0] == "Torna" { "Annulla" } else { "Torna" };
        assert_eq!(self.text(other).unwrap().3, LIEVE);
        let lines: Vec<RectF> = self.cmds.iter().filter_map(|cmd| match cmd {
            Cmd::Box { r, .. } => Some(*r),
            _ => None,
        }).collect();
        assert!(lines.len() == 1 && (lines[0].x - x).abs() < 4.0 && lines[0].y > base, "{lines:?}");
        lit[0]
    }
}

impl RenderBackend for Recorder {
    fn clear(&mut self, _luma: u8) {}
    fn set_eye(&mut self, _eye_sign: f32, _parallax_scale: f32) {}
    fn set_depth(&mut self, _depth_px: f32) {}
    fn set_clip(&mut self, _clip: Option<RectF>) {}
    fn set_tilt(&mut self, _tilt: Tilt25D) {}
    fn fill_rect(&mut self, r: RectF, _radius: f32, luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Box { r, luma });
    }
    fn stroke_rect(&mut self, _r: RectF, _radius: f32, _stroke_w: f32, _luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Forbidden("box"));
    }
    fn fill_linear_grad_rect(
        &mut self,
        _r: RectF,
        _radius: f32,
        _p0: (f32, f32),
        _p1: (f32, f32),
        _l0: u8,
        _l1: u8,
        _a0: u8,
        _a1: u8,
    ) {
        self.cmds.push(Cmd::Forbidden("filled box"));
    }
    fn fill_circle(&mut self, _cx: f32, _cy: f32, _r: f32, _luma: u8, _alpha: u8) {}
    fn stroke_circle(&mut self, _cx: f32, _cy: f32, _r: f32, w: f32, _luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Stroke { w });
    }
    fn stroke_arc(&mut self, cx: f32, cy: f32, r: f32, _start: f32, _sweep: f32, w: f32, luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Stroke { w });
        self.cmds.push(Cmd::Arc { cx, cy, r, luma });
    }
    fn stroke_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, _round: bool, luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Stroke { w });
        self.cmds.push(Cmd::Line { x0, y0, x1, y1, w, luma });
    }
    fn fill_poly(&mut self, pts: &[(f32, f32)], _luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Poly { pts: pts.to_vec() });
    }
    fn stroke_polyline(&mut self, _pts: &[(f32, f32)], w: f32, _closed: bool, _luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Stroke { w });
    }
    fn draw_icon(&mut self, _icon: Icon, _cx: f32, _cy: f32, _size: f32, _rot: f32, _luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Forbidden("bitmap icon"));
    }
    fn draw_text(&mut self, text: &str, x: f32, y: f32, px: u8, luma: u8, _alpha: u8, _align: TextAlign) {
        self.cmds.push(Cmd::Text { text: text.into(), x, y, px, luma });
    }
    fn draw_text_sweep(
        &mut self,
        _t: &str,
        _x: f32,
        _y: f32,
        _px: u8,
        _p: f32,
        _f: f32,
        _b: u8,
        _d: u8,
        _a: u8,
        _al: TextAlign,
    ) {
    }
    fn measure_text(&self, text: &str, px: u8) -> (f32, f32) {
        (text.chars().count() as f32 * px as f32 * 0.5, px as f32)
    }
    fn apply_radial_dim(&mut self, _cx: f32, _cy: f32, _r: f32, _f: f32, _a: u8) {}
    fn apply_edge_fade(&mut self, _l: f32, _r: f32, _t: f32, _b: f32) {}
    fn draw_big(&mut self, text: &str, x: f32, base: f32, h: f32, _cifre: Cifre, luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Big { text: text.into(), x, base, h, luma });
    }
}

struct Rig {
    app: SettingsApp,
    sys: SystemSnapshot,
    anim: DefaultAnimBank,
    cmds: ShellCmdQueue,
    /// The head's pitch as the sensor gives it: growing UPWARD.
    pitch: f32,
}

impl Rig {
    fn new() -> Self {
        let mut rig = Self {
            app: SettingsApp::new(),
            sys: SystemSnapshot::default(),
            anim: DefaultAnimBank::new(),
            cmds: ShellCmdQueue::new(),
            pitch: -5.0,
        };
        rig.app.on_enter(&rig.sys);
        rig.read(0.0);
        rig
    }

    fn on(row: SettingRow) -> Self {
        let mut rig = Self::new();
        rig.app.select_row(row);
        rig.rest(0.5);
        rig
    }

    fn input(&mut self, input: AppInput) {
        self.app.on_input(input, &self.sys, &mut self.anim, &mut self.cmds);
    }

    fn read(&mut self, down_dps: f32) {
        self.input(AppInput::ImuMotion {
            yaw_deg: 0.0,
            pitch_deg: self.pitch,
            roll_deg: 0.0,
            yaw_rate_dps: 0.0,
            pitch_rate_dps: -down_dps,
            dt_s: DT,
        });
    }

    fn tick(&mut self) {
        self.app.tick(DT, &self.sys, &mut self.anim, &mut self.cmds);
    }

    /// Pitch the head `deg` DOWN (up if negative) at `dps`.
    fn nod(&mut self, deg: f32, dps: f32) {
        let frames = (deg.abs() / dps / DT).ceil().max(1.0) as usize;
        for _ in 0..frames {
            self.pitch -= deg / frames as f32;
            self.read(dps * deg.signum());
            self.tick();
        }
    }

    fn rest(&mut self, s: f32) {
        for _ in 0..(s / DT).round() as usize {
            self.tick();
        }
    }

    /// Two steps a second: three degrees up and down.
    fn walk(&mut self, frames: core::ops::Range<usize>, mut each: impl FnMut(&Self)) {
        for i in frames {
            let w = core::f32::consts::TAU * 2.0;
            let t = i as f32 * DT;
            self.input(AppInput::ImuMotion {
                yaw_deg: 0.0,
                pitch_deg: -5.0 + 3.0 * libm::sinf(w * t),
                roll_deg: 0.0,
                yaw_rate_dps: 0.0,
                pitch_rate_dps: 3.0 * w * libm::cosf(w * t),
                dt_s: DT,
            });
            self.tick();
            each(self);
        }
    }

    /// The one setting asked for, taken off the queue.
    fn asked(&mut self) -> Option<SettingDelta> {
        let found = self.cmds.iter().find_map(|cmd| match cmd {
            ShellCmd::UpdateSetting(delta) => Some(*delta),
            _ => None,
        });
        assert!(self.cmds.len() <= 1, "one thing at a time: {:?}", self.cmds);
        self.cmds.clear();
        found
    }

    fn draw(&mut self) -> Recorder {
        let mut backend = Recorder::default();
        let mut hits = HitTable::<32>::new();
        let mut painter = StereoPainter::new(&mut backend);
        self.app.render(&mut painter, &self.sys, &mut self.anim, &mut hits);
        backend
    }

    fn hash(&self) -> u64 {
        let mut hasher = StateHasher::new();
        self.app.state_hash(&mut hasher);
        hasher.finish()
    }
}

// ---------------------------------------------------------------------------------------
// What there is
// ---------------------------------------------------------------------------------------

/// Poche e chiare, con gli stessi nomi dell'app sul telefono: solo la prima lettera è maiuscola, nei nomi e nei valori.
#[test]
fn le_righe_sono_poche_e_scritte_tutte_nello_stesso_modo() {
    let nomi: Vec<&str> = SettingRow::ALL.iter().map(|row| row.label()).collect();
    assert_eq!(
        nomi,
        [
            "Luce", "Distanza", "Accensione", "Numeri", "Movimento", "Verso", "Scatto", "Tocco", "Guardati intorno",
            "Apri quando mi fermo", "Memoria extra", "Informazioni", "Torna a RayNeo",
        ]
    );
    let app = SettingsApp::new();
    let mut sys = SystemSnapshot::default();
    for n in 0..3u8 {
        (sys.distance_preset, sys.cifre, sys.crown_level, sys.tap_sensitivity, sys.verso) = (n, n, n, n, n % 2);
        (sys.motion_full, sys.look_around, sys.dwell_open, sys.extra_memory) = (n == 0, n == 0, n == 0, n == 0);
        sys.wake_mode = [WakeMode::Off, WakeMode::HeadUp, WakeMode::HeadDown][n as usize];
        for row in SettingRow::ALL {
            let mut valore = String::<24>::new();
            app.value(row, &sys, &mut valore);
            for scritta in [row.label(), valore.as_str()] {
                let resto = scritta.chars().skip(1).collect::<std::string::String>().replace("RayNeo", "");
                let prima = scritta.chars().next().unwrap();
                assert!(prima.is_uppercase() || prima.is_ascii_digit(), "{scritta}");
                assert!(!resto.chars().any(char::is_uppercase), "{scritta}");
            }
        }
    }
}

/// Was `widget_id_roundtrip_for_all_rows` (there are no pointer targets any more).
#[test]
fn rows_and_their_indices_agree() {
    for (index, row) in SettingRow::ALL.iter().enumerate() {
        assert_eq!(row.index(), index);
        assert_eq!(SettingRow::from_index(index), Some(*row));
    }
    assert_eq!(SettingRow::from_index(SETTINGS_COUNT), None);
}

#[test]
fn a_press_flips_each_switch() {
    for (row, delta) in [
        (SettingRow::LookAround, SettingDelta::ToggleLookAround),
        (SettingRow::HoldToOpen, SettingDelta::ToggleDwellOpen),
        (SettingRow::Verso, SettingDelta::ToggleVerso),
        (SettingRow::Motion, SettingDelta::ToggleMotion),
        (SettingRow::ExtraMemory, SettingDelta::ToggleExtraMemory),
    ] {
        assert_eq!(row.kind(), RowKind::Switch);
        for input in [AppInput::CrownPress, AppInput::TempleTap] {
            let mut rig = Rig::on(row);
            rig.input(input);
            assert_eq!(rig.asked(), Some(delta), "{row:?}");
            assert!(!rig.app.is_editing());
        }
    }
}

#[test]
fn il_verso_e_i_numeri_si_vedono_e_si_cambiano() {
    let mut rig = Rig::on(SettingRow::Verso);
    let prima = rig.hash();
    assert!(rig.draw().text("Naturale").is_some());
    rig.sys.verso = 1;
    rig.tick();
    assert!(rig.draw().text("Inverso").is_some());
    assert_ne!(rig.hash(), prima, "si ridisegna");

    let mut rig = Rig::on(SettingRow::Cifre);
    assert!(rig.draw().text("Alti").is_some());
    rig.input(AppInput::CrownPress);
    rig.input(AppInput::CrownRotate(1));
    assert_eq!(rig.asked(), Some(SettingDelta::SetCifre(1)));
    rig.sys.cifre = 2;
    rig.tick();
    assert!(rig.draw().text("Tondi").is_some());
    rig.input(AppInput::CrownRotate(1));
    assert_eq!(rig.asked(), None, "già in fondo");
}

#[test]
fn the_extra_memory_row_says_when_there_is_none() {
    let mut rig = Rig::on(SettingRow::ExtraMemory);
    for (on, note, said) in [(true, 1, "Sì"), (true, 2, "Sì"), (true, 28, "Non c'è"), (false, 28, "No"), (false, 3, "No")] {
        (rig.sys.extra_memory, rig.sys.extra_memory_note) = (on, note);
        rig.tick();
        assert!(rig.draw().text(said).is_some(), "{on} {note}");
    }
}

/// Medium as it comes; opened with a press, the crown sets Light or Firm and stops at the ends.
#[test]
fn the_crown_row_sets_how_far_a_step_is() {
    let mut rig = Rig::on(SettingRow::CrownFeel);
    let before = (rig.draw(), rig.hash());
    assert!(before.0.text("Medio").is_some());
    rig.input(AppInput::CrownPress);
    assert!(rig.app.is_editing());
    rig.input(AppInput::CrownRotate(1));
    assert_eq!(rig.asked(), Some(SettingDelta::SetCrownLevel(2)));
    rig.sys.crown_level = 2;
    rig.tick();
    assert!(rig.draw().text("Duro").is_some());
    assert_ne!(rig.hash(), before.1);
    rig.input(AppInput::CrownRotate(1));
    assert_eq!(rig.asked(), None, "already at the end");
    rig.input(AppInput::CrownRotate(-5));
    assert_eq!(rig.asked(), Some(SettingDelta::SetCrownLevel(0)));
}

/// Was `crown_rotate_adjusts_hovered_brightness_and_parallax`: the value is opened with a
/// press where it used to be pointed at.
#[test]
fn an_open_value_is_changed_by_the_crown_brightness() {
    let mut rig = Rig::on(SettingRow::Brightness);
    rig.input(AppInput::CrownPress);
    assert!(rig.app.is_editing());
    assert_eq!(rig.asked(), None, "opening changes nothing yet");
    rig.input(AppInput::CrownRotate(2));
    assert_eq!(rig.asked(), Some(SettingDelta::SetBrightness(240)));
    assert_eq!(rig.app.selected_row(), SettingRow::Brightness, "the crown no longer moves rows");
    rig.sys.brightness = 250;
    rig.input(AppInput::CrownRotate(3));
    assert_eq!(rig.asked(), Some(SettingDelta::SetBrightness(255)));
    rig.sys.brightness = 255;
    rig.input(AppInput::CrownRotate(1));
    assert_eq!(rig.asked(), None, "already at the top");
    // A second press closes it, and the crown moves rows again.
    rig.input(AppInput::CrownPress);
    assert!(!rig.app.is_editing());
    rig.input(AppInput::CrownRotate(1));
    assert_eq!(rig.app.selected_row(), SettingRow::DistancePreset);
    assert_eq!(rig.asked(), None);

}

/// Was `crown_rotate_adjusts_discrete_and_toggle_settings`. The switches it turned with the
/// crown are flipped with a press now (`a_press_flips_each_switch`).
#[test]
fn an_open_value_is_changed_by_the_crown_focus_sensitivity_and_wake() {
    let mut rig = Rig::on(SettingRow::DistancePreset);
    rig.input(AppInput::CrownPress);
    rig.input(AppInput::CrownRotate(1));
    assert_eq!(rig.asked(), Some(SettingDelta::SetDistancePreset(2)));

    let mut rig = Rig::on(SettingRow::TapSensitivity);
    rig.input(AppInput::CrownPress);
    rig.input(AppInput::CrownRotate(-1));
    assert_eq!(rig.asked(), Some(SettingDelta::SetTapSensitivity(0)));

    let mut rig = Rig::on(SettingRow::WakeMode);
    rig.input(AppInput::CrownPress);
    rig.input(AppInput::CrownRotate(-1));
    assert_eq!(rig.asked(), Some(SettingDelta::SetWakeMode(WakeMode::Off)));
    rig.sys.wake_mode = WakeMode::Off;
    rig.input(AppInput::CrownRotate(-1));
    assert_eq!(rig.asked(), Some(SettingDelta::SetWakeMode(WakeMode::HeadDown)));

    // Turning the crown on Roll Back only moves on: it never arms or asks for it.
    let mut rig = Rig::on(SettingRow::StockRollback);
    rig.input(AppInput::CrownRotate(1));
    rig.input(AppInput::CrownRotate(-1));
    assert_eq!(rig.asked(), None);
    assert!(!rig.app.is_rollback_armed());
}

/// Was `rollback_requires_double_click`, then two presses.
#[test]
fn roll_back_is_done_only_by_choosing_it_and_pressing_again() {
    let mut rig = Rig::on(SettingRow::StockRollback);
    // A press opens two choices, with Cancel the one chosen: a second press does nothing.
    rig.input(AppInput::CrownPress);
    assert!(rig.app.is_rollback_armed() && !rig.app.is_rollback_chosen());
    assert_eq!(rig.asked(), None);
    rig.rest(0.5);
    assert_eq!(rig.draw().answer(), "Annulla");
    rig.input(AppInput::CrownPress);
    assert!(!rig.app.is_rollback_armed());
    assert_eq!(rig.asked(), None, "two presses in a row cancel");
    // So do any number of them.
    for _ in 0..6 {
        rig.input(AppInput::CrownPress);
        assert_eq!(rig.asked(), None);
    }
    assert!(!rig.app.is_rollback_armed());

    // Turning to "Roll back" asks for nothing either; turning back is Cancel again.
    rig.input(AppInput::CrownPress);
    rig.input(AppInput::CrownRotate(1));
    assert!(rig.app.is_rollback_chosen());
    assert_eq!(rig.app.selected_row(), SettingRow::StockRollback, "the crown moves the choice, not the row");
    rig.rest(0.5);
    assert_eq!(rig.draw().answer(), "Torna");
    assert_eq!(rig.asked(), None);
    rig.input(AppInput::CrownRotate(-1));
    assert!(rig.app.is_rollback_armed() && !rig.app.is_rollback_chosen());
    rig.input(AppInput::CrownPress);
    assert_eq!(rig.asked(), None);

    // Open, choose it, press: only that does it, once.
    rig.input(AppInput::CrownPress);
    rig.input(AppInput::CrownRotate(1));
    rig.input(AppInput::CrownPress);
    assert_eq!(rig.asked(), Some(SettingDelta::RequestStockRollback));
    assert!(!rig.app.is_rollback_armed());
    rig.input(AppInput::CrownPress);
    assert_eq!(rig.asked(), None, "the next press only opens the choices again");
    assert!(rig.app.is_rollback_armed() && !rig.app.is_rollback_chosen());
    rig.input(AppInput::CrownPress);
}

#[test]
fn roll_back_chosen_and_left_alone_or_left_behind_is_cancelled() {
    // Eight seconds with nothing done: the choices close, and a press then only opens them.
    let mut rig = Rig::on(SettingRow::StockRollback);
    rig.input(AppInput::CrownPress);
    rig.input(AppInput::CrownRotate(1));
    assert!(rig.app.capabilities().continuous_render, "the app is looked in on while they are open");
    rig.rest(ROLLBACK_IDLE_S - 0.5);
    assert!(rig.app.is_rollback_chosen());
    rig.rest(1.0);
    assert!(!rig.app.is_rollback_armed());
    rig.input(AppInput::CrownPress);
    assert_eq!(rig.asked(), None);
    assert!(rig.app.is_rollback_armed() && !rig.app.is_rollback_chosen());
    // Turning the crown starts the eight seconds again.
    rig.rest(ROLLBACK_IDLE_S - 1.0);
    rig.input(AppInput::CrownRotate(1));
    rig.rest(ROLLBACK_IDLE_S - 1.0);
    assert!(rig.app.is_rollback_chosen());

    // The head does not move the rows while they are open, and so cannot be what chooses.
    rig.nod(-12.0, 10.0);
    assert_eq!(rig.app.selected_row(), SettingRow::StockRollback);
    assert_eq!(rig.asked(), None);

    // Leaving the app, or coming into it, closes them.
    rig.app.on_exit();
    assert!(!rig.app.is_rollback_armed());
    rig.input(AppInput::CrownPress);
    rig.input(AppInput::CrownRotate(1));
    rig.app.on_enter(&rig.sys);
    assert!(!rig.app.is_rollback_armed());
    rig.input(AppInput::CrownPress);
    rig.input(AppInput::CrownPress);
    assert_eq!(rig.asked(), None);
}

#[test]
fn about_shows_batteries_then_the_link_and_its_summary() {
    let mut rig = Rig::on(SettingRow::AboutSystem);
    rig.sys.battery_left_pct = 82;
    rig.sys.battery_right_pct = 80;
    let frame = rig.draw();
    assert!(frame.text("Batterie 82% e 80%").is_some());
    rig.input(AppInput::CrownPress);
    assert!(rig.app.about_shows_ble());
    let frame = rig.draw();
    assert!(frame.text("Batterie 82% e 80%").is_none());
    assert!(frame.texts().iter().any(|text| *text == "Bussola da tarare"), "{:?}", frame.texts());
    assert_eq!(rig.asked(), None);
}

/// What the glasses say about the compass has to be there to be read, not cut away.
#[test]
fn about_says_how_the_compass_stands_and_follows_the_heading_only_while_it_is_chosen() {
    let mut rig = Rig::on(SettingRow::AboutSystem);
    rig.input(AppInput::CrownPress);
    let shows = |rig: &mut Rig, words: &str| {
        let frame = rig.draw();
        // On one line or on several, all of it.
        assert!(frame.texts().join(" ").contains(words), "{words:?} is not whole on the lens: {:?}", frame.texts());
    };
    rig.sys.compass_set_up = true;
    // Set up, and not being read just now (or no reading in the last seconds).
    shows(&mut rig, "Bussola tarata");
    rig.sys.compass_deg = Some(46);
    shows(&mut rig, "Bussola tarata, 46\u{b0}");
    rig.sys.compass_true = true;
    rig.sys.ble_connected = true;
    rig.sys.font_ready = true;
    shows(&mut rig, "46\u{b0} veri");
    // The longest it can be is kept whole in the line.
    rig.sys.ble_connected = false;
    rig.sys.compass_deg = Some(359);
    let mut longest = heapless::String::<80>::new();
    SettingsApp::format_about_summary(&rig.sys, &mut longest);
    assert_eq!(longest.as_str(), "Bussola tarata, 359\u{b0} veri");
}

// ---------------------------------------------------------------------------------------
// The head and the crown
// ---------------------------------------------------------------------------------------

/// Was `capabilities_enable_imu_pointer_matching_quick_panel`: the pointer is gone, the head's
/// pitch is followed in its place, and a nod confirms nothing.
#[test]
fn the_list_follows_the_head_without_a_pointer_or_a_nod() {
    let mut rig = Rig::new();
    let caps = rig.app.capabilities();
    assert!(!caps.imu_pointer);
    assert!(caps.uses_imu_spatial);
    assert!(!caps.continuous_render);
    assert!(!caps.allow_nod_confirm);
    rig.input(AppInput::NodConfirm);
    assert_eq!(rig.asked(), None);
    assert!(!rig.app.is_editing());
}

#[test]
fn pitching_down_moves_down_the_rows_four_degrees_a_row_with_hysteresis() {
    let mut rig = Rig::new();
    assert_eq!(rig.app.selected_row(), SettingRow::Brightness);
    rig.nod(0.9, 5.0);
    assert_eq!(rig.app.tilt().position(), 0.0, "inside the dead zone");
    rig.nod(1.4, 5.0); // 2.3 degrees: 57 %
    assert_eq!(rig.app.selected_index(), 0);
    rig.nod(0.2, 5.0); // 2.5 degrees: 62 %
    assert_eq!(rig.app.selected_index(), 1);
    rig.nod(-0.8, 5.0); // back to 1.7: 42 %, still the second row
    assert_eq!(rig.app.selected_index(), 1);
    rig.nod(-0.2, 5.0); // 1.5: 37 %
    assert_eq!(rig.app.selected_index(), 0);
    // Two rows down is eight degrees.
    rig.nod(6.5, 15.0);
    assert_eq!(rig.app.selected_index(), 2);
    assert_eq!(rig.asked(), None, "the head changes no setting");
}

/// Eleven rows are forty degrees: the head reaches two rows from where it last rested.
#[test]
fn the_head_reaches_two_rows_from_where_it_rested() {
    let mut rig = Rig::new();
    rig.nod(25.0, 30.0);
    assert_eq!(rig.app.selected_index(), 2);
    rig.rest(0.8);
    rig.nod(25.0, 30.0);
    assert_eq!(rig.app.selected_index(), 4);
    rig.nod(-2.5, 10.0); // turning back answers at once
    assert_eq!(rig.app.selected_index(), 3);
}

#[test]
fn crown_steps_move_the_rows_and_make_the_head_the_middle_of_the_new_one() {
    let mut rig = Rig::new();
    rig.nod(2.0, 5.0); // half way to the second row
    rig.input(AppInput::CrownRotate(2));
    assert_eq!(rig.app.selected_row(), SettingRow::WakeMode);
    assert_eq!(rig.app.tilt().position(), 2.0);
    rig.nod(2.0, 5.0);
    assert_eq!(rig.app.selected_row(), SettingRow::WakeMode, "a whole 60 % again from here");
    rig.input(AppInput::CrownRotate(-9));
    assert_eq!(rig.app.selected_index(), 0, "the list has ends");
    rig.input(AppInput::CrownRotate(40));
    assert_eq!(rig.app.selected_index(), SETTINGS_COUNT - 1);
}

#[test]
fn nothing_changes_or_opens_by_resting_on_a_row() {
    let mut rig = Rig::new();
    rig.sys.dwell_open = true; // "Apri quando mi fermo" is for the app menu only
    rig.nod(8.0, 10.0);
    rig.rest(10.0);
    assert_eq!(rig.asked(), None);
    assert!(!rig.app.is_editing());
    assert_eq!(rig.app.selected_row(), SettingRow::WakeMode);
}

#[test]
fn while_a_value_is_open_the_head_moves_nothing_and_starts_afresh_after() {
    let mut rig = Rig::on(SettingRow::DistancePreset);
    rig.input(AppInput::CrownPress);
    rig.nod(12.0, 15.0);
    assert_eq!(rig.app.selected_row(), SettingRow::DistancePreset);
    assert!(rig.app.is_editing());
    rig.input(AppInput::CrownPress);
    rig.read(0.0);
    assert_eq!(rig.app.selected_row(), SettingRow::DistancePreset, "no jump for the head having moved");
    rig.nod(2.6, 5.0);
    assert_eq!(rig.app.selected_row(), SettingRow::WakeMode);
}

/// Looking up to wake the display and the nod that confirms a banner are both pitch. Neither
/// runs through the list: a look up from the top row leaves it on the top row and takes the
/// list with it, and a quick nod (over 60 degrees a second) is not followed.
#[test]
fn a_look_up_or_a_quick_nod_does_not_run_through_the_list() {
    let mut rig = Rig::new();
    rig.nod(-19.0, 30.0); // the wake gesture's angle, upward
    assert_eq!(rig.app.selected_index(), 0);
    rig.nod(2.6, 5.0); // and from up there the list answers at once
    assert_eq!(rig.app.selected_index(), 1);

    let mut rig = Rig::on(SettingRow::WakeMode);
    rig.nod(9.0, 90.0); // down ...
    assert_eq!(rig.app.selected_row(), SettingRow::WakeMode);
    rig.nod(-9.0, 90.0); // ... and straight back up
    rig.rest(0.3);
    assert_eq!(rig.app.selected_row(), SettingRow::WakeMode);
}

#[test]
fn under_a_banner_the_head_moves_nothing() {
    let mut rig = Rig::new();
    rig.sys.hold_still = true;
    rig.nod(10.0, 10.0);
    assert_eq!(rig.app.selected_index(), 0);
    rig.sys.hold_still = false;
    rig.read(0.0);
    rig.nod(2.6, 5.0);
    assert_eq!(rig.app.selected_index(), 1);
}

#[test]
fn walking_holds_the_rows_but_the_crown_still_steps() {
    let mut rig = Rig::new();
    rig.walk(0..240, |_| {});
    assert!(rig.app.tilt().walking());
    let held = rig.app.selected_index();
    rig.walk(240..360, |rig| assert_eq!(rig.app.selected_index(), held));
    assert!(rig.draw().texts().iter().any(|text| text.starts_with("Cammini")));
    rig.input(AppInput::CrownRotate(1));
    assert_eq!(rig.app.selected_index(), held + 1);
}

// ---------------------------------------------------------------------------------------
// The picture
// ---------------------------------------------------------------------------------------

/// Was `render_populates_all_10_hit_targets_and_hover_halo`.
#[test]
fn the_chosen_row_is_big_in_the_middle_with_its_value_under_it() {
    let mut rig = Rig::on(SettingRow::DistancePreset);
    let frame = rig.draw();

    let (x, base, h, luma) = frame.text("Distanza").unwrap();
    let (vx, vbase, vh, vluma) = frame.text("2,5 m").unwrap();
    assert_eq!((luma, vluma), (PIENA, MEDIA));
    // Name and value together are centred, one under the other in one column.
    assert!(vbase - vh > base && (x - vx).abs() < 4.0, "{base} {vbase} {vh}");
    assert!(((base - h + vbase) * 0.5 - MID_Y).abs() < 6.0, "{base} {h} {vbase}");

    // The rows before and after wait above and below, small, dimmer, with no value.
    for (name, side) in [("Luce", -1.0), ("Accensione", 1.0)] {
        let (_, nbase, nh, nluma) = frame.text(name).unwrap();
        assert!((nbase - nh * 0.5 - (MID_Y + side * PASSO)).abs() < 0.5, "{name}: {nbase} {nh}");
        assert!(nh * 1.5 < h && nluma < MEDIA, "{name}: {nh} {nluma}");
    }
    // Nothing else: no further rows, hints, rail or count.
    assert_eq!(frame.texts().len(), 4, "{:?}", frame.texts());
}

#[test]
fn an_open_value_takes_the_lens_under_the_name_of_its_row() {
    let mut rig = Rig::on(SettingRow::DistancePreset);
    let shut = rig.draw().text("Distanza").unwrap();
    rig.input(AppInput::CrownPress);
    rig.tick();
    assert!(rig.app.capabilities().continuous_render, "it opens with a glide");
    rig.rest(0.8);
    assert!(!rig.app.capabilities().continuous_render);
    let frame = rig.draw();
    // The row's name steps up and back; the value is the big thing. The other rows are gone.
    let name = frame.text("Distanza").unwrap();
    let value = frame.text("2,5 m").unwrap();
    assert!(name.1 < shut.1 && name.2 < shut.2 && name.3 == MEDIA, "{name:?}");
    assert!(value.3 == PIENA && value.2 > name.2 * 2.0 && value.1 - value.2 > name.1, "{value:?}");
    assert_eq!(frame.texts().len(), 2, "{:?}", frame.texts());

    // What is measured has a bar under it, filled as far as it goes.
    for (row, part) in [(SettingRow::Brightness, 200.0 / 255.0)] {
        let mut rig = Rig::on(row);
        rig.sys.brightness = 200;
        rig.input(AppInput::CrownPress);
        rig.rest(0.8);
        let frame = rig.draw();
        let bars: Vec<RectF> = frame.cmds.iter().filter_map(|cmd| match cmd {
            Cmd::Box { r, .. } => Some(*r),
            _ => None,
        }).collect();
        assert_eq!(bars.len(), 2, "{bars:?}");
        assert!((bars[1].w - bars[0].w * part).abs() < 0.5, "{row:?}: {bars:?}");
        let value = frame.texts().last().map(|text| frame.text(text).unwrap()).unwrap();
        assert!(bars.iter().all(|bar| bar.y > value.1 && bar.bottom() <= 220.0), "{bars:?} {value:?}");
    }
}

#[test]
fn every_row_can_be_reached_and_comes_to_the_middle() {
    let mut rig = Rig::new();
    let mut seen = Vec::new();
    for index in 0..SETTINGS_COUNT {
        rig.rest(0.8);
        assert!(!rig.app.capabilities().continuous_render, "at rest on row {index}");
        let frame = rig.draw();
        let row = SettingRow::ALL[index];
        // A long name is on two lines: together they are the whole of it.
        let lines: Vec<_> = frame.middle().into_iter().filter(|line| line.3 == PIENA).collect();
        let said: Vec<&str> = lines.iter().map(|line| line.0.as_str()).collect();
        assert_eq!(said.join(" "), row.label());
        seen.push(row.label());
        rig.input(AppInput::CrownRotate(1));
        if index + 1 < SETTINGS_COUNT {
            assert!(rig.app.capabilities().continuous_render, "the move is eased");
        }
    }
    assert_eq!(seen.len(), SETTINGS_COUNT);
}

#[test]
fn the_state_hash_follows_what_is_seen() {
    let mut rig = Rig::new();
    let at_rest = rig.hash();
    rig.rest(1.0);
    assert_eq!(rig.hash(), at_rest);
    rig.nod(0.8, 5.0);
    assert_eq!(rig.hash(), at_rest, "inside the dead zone");
    rig.sys.brightness = 100;
    rig.tick();
    let dimmer = rig.hash();
    assert_ne!(dimmer, at_rest);
    rig.sys.dwell_open = true;
    rig.tick();
    assert_ne!(rig.hash(), dimmer);
    let before = rig.hash();
    rig.input(AppInput::CrownPress);
    assert_ne!(rig.hash(), before, "a value opened");
}

/// No bitmaps, no stroke under 2 px, words only as big condensed letters, and boxes only as
/// thin bars: on every row, and with a value or Roll Back's choices open. Everything written
/// is whole, on the lens and clear of the rest.
#[test]
fn the_picture_keeps_to_the_panels_rules() {
    let mut rig = Rig::new();
    let mut frames = Vec::new();
    for _ in 0..SETTINGS_COUNT {
        rig.rest(0.8);
        frames.push((rig.app.selected_row(), rig.draw()));
        rig.input(AppInput::CrownPress);
        rig.rest(0.8);
        frames.push((rig.app.selected_row(), rig.draw()));
        rig.input(AppInput::CrownPress);
        rig.cmds.clear();
        rig.input(AppInput::CrownRotate(1));
    }
    for (row, frame) in &frames {
        for cmd in &frame.cmds {
            match cmd {
                Cmd::Forbidden(what) => panic!("{what}"),
                Cmd::Text { .. } => panic!("{row:?}: {cmd:?}"),
                Cmd::Stroke { w } => assert!(*w >= 2.0, "{cmd:?}"),
                Cmd::Box { r, .. } => assert!(r.h <= 5.0, "{cmd:?}"),
                Cmd::Big { h, .. } => assert!(*h >= 19.0, "{cmd:?}"),
                _ => {}
            }
        }
        let boxes = frame.boxes();
        for (i, (text, left, top, right, base)) in boxes.iter().enumerate() {
            assert!(*left >= LEFT - 4.0 && *right <= 540.0 && *top >= 0.0 && *base <= 220.0, "{row:?} {text}: {left} {top} {right} {base}");
            for (other, l, t, r, b) in &boxes[i + 1..] {
                assert!(*right <= *l || *r <= *left || *base <= *t || *b <= *top, "{row:?}: {text} over {other}");
            }
        }
    }
}

/// Come nel menu: il primo scatto dopo che gli occhiali dormivano si muove come gli altri, e una raffica non si ferma.
#[test]
fn ogni_scatto_si_muove_anche_il_primo_e_camminando() {
    for sonno in [0.016, 0.12, 0.3, 0.5] {
        let mut rig = Rig::new();
        rig.sys.motion = io_local_ui::motion::MotionPolicy::Reduced;
        rig.input(AppInput::CrownRotate(1));
        rig.app.tick(sonno, &rig.sys, &mut rig.anim, &mut rig.cmds);
        let primo = rig.app.rullo.dove();
        assert!(primo > 0.005 && primo < 0.2, "dopo {sonno} s: {primo}");
        let mut dove = primo;
        for _ in 0..4 {
            rig.input(AppInput::CrownRotate(1));
            for _ in 0..3 {
                rig.tick();
                let ora = rig.app.rullo.dove();
                assert!(ora > dove && ora - dove < 0.6, "{dove} {ora}");
                dove = ora;
            }
        }
        rig.rest(0.8);
        assert_eq!(rig.app.rullo.dove(), 5.0);
        // Anche aprire un valore dopo un sonno si vede per strada.
        rig.app.select_row(SettingRow::Brightness);
        rig.rest(1.0);
        rig.input(AppInput::CrownPress);
        rig.app.tick(sonno, &rig.sys, &mut rig.anim, &mut rig.cmds);
        rig.tick();
        let aperta = rig.app.apre.value(rig.app.now);
        assert!(aperta < 0.4, "dopo {sonno} s: {aperta}");
    }
}
