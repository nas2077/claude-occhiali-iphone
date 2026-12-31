//! Il menu delle app: cosa c'è, come si sceglie, cosa si apre, cosa si disegna.

use super::*;
use io_local_icons::Icon;
use io_local_ui::grande::{self, Cifre};
use io_local_ui::standby::{LEFT, MID_Y, PASSO};
use io_local_ui::{RectF, TextAlign, Tilt25D};

const DT: f32 = 1.0 / 60.0;

const SETTINGS: MenuTarget = MenuTarget::App(AppId::Settings);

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
    /// A big condensed writing: its left end, its baseline and the height of its capitals.
    Big { text: std::string::String, x: f32, base: f32, h: f32, luma: u8 },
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

    /// The boxes of the big writings: text, left, top, right, baseline.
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
    fn draw_big(&mut self, text: &str, x: f32, base: f32, h: f32, _cifre: Cifre, luma: u8, _alpha: u8) {
        self.cmds.push(Cmd::Big { text: text.into(), x, base, h, luma });
    }
}

struct Rig {
    hub: HubApp,
    sys: SystemSnapshot,
    anim: DefaultAnimBank,
    cmds: ShellCmdQueue,
}

impl Rig {
    fn new() -> Self {
        let mut rig = Self { hub: HubApp::new(), sys: SystemSnapshot::default(), anim: DefaultAnimBank::new(), cmds: ShellCmdQueue::new() };
        rig.hub.on_enter(&rig.sys);
        rig
    }

    fn input(&mut self, input: AppInput) {
        self.hub.on_input(input, &self.sys, &mut self.anim, &mut self.cmds);
    }

    fn tick(&mut self) {
        self.hub.tick(DT, &self.sys, &mut self.anim, &mut self.cmds);
    }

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

#[test]
fn le_app_ci_sono_tutte_e_la_home_non_e_una_di_loro() {
    let nomi: Vec<&str> = MENU_ITEMS.iter().map(|item| item.label).collect();
    assert_eq!(nomi, ["Teleprompter", "Navigatore", "Life Log", "Calendario", "Da fare", "Notifiche", "Traduci", "Le mie app", "Impostazioni"]);
    assert!(MENU_ITEMS.iter().all(|item| item.target != MenuTarget::App(AppId::Dashboard)));
    for (n, item) in MENU_ITEMS.iter().enumerate() {
        let mut rig = Rig::new();
        rig.input(AppInput::CrownRotate(n as i16));
        assert_eq!(rig.at(), item.target);
        rig.input(if n % 2 == 0 { AppInput::CrownPress } else { AppInput::TempleTap });
        assert_eq!(rig.opened(), Some(item.target));
    }
}

#[test]
fn la_testa_e_il_tempo_non_muovono_e_non_aprono_niente() {
    let mut rig = Rig::new();
    assert!(!rig.hub.capabilities().uses_imu_spatial && !rig.hub.capabilities().imu_pointer);
    rig.input(AppInput::CrownRotate(2));
    rig.rest(1.0);
    let (prima, dove) = (rig.hash(), rig.at());
    for n in 0..1200 {
        let g = (n as f32 * 0.13).sin() * 40.0;
        rig.input(AppInput::ImuMotion { yaw_deg: g, pitch_deg: g, roll_deg: g, yaw_rate_dps: g * 4.0, pitch_rate_dps: g * 4.0, dt_s: DT });
        rig.input(AppInput::NodConfirm);
        rig.tick();
        assert!(rig.hash() == prima && !rig.hub.capabilities().continuous_render);
    }
    assert!(rig.at() == dove && rig.cmds.is_empty(), "venti secondi fermi: resta aperto dov'è");
}

#[test]
fn riaperto_ricomincia_dalla_prima_voce() {
    let mut rig = Rig::new();
    rig.input(AppInput::CrownRotate(3));
    rig.rest(0.5);
    rig.hub.on_enter(&rig.sys);
    assert!(rig.hub.selected_index() == 0 && rig.hub.item_y(0) == MID_Y && !rig.hub.capabilities().continuous_render);
}

/// Cinque righe della stessa misura: quella scelta è accesa, niente cresce, niente si tocca, niente esce dalla lente.
#[test]
fn cinque_righe_uguali_e_quella_scelta_e_accesa() {
    for n in 0..MENU_ITEMS.len() {
        let mut rig = Rig::new();
        rig.input(AppInput::CrownRotate(n as i16));
        rig.rest(1.0);
        let boxes = rig.draw().boxes();
        assert_eq!(boxes.len(), 5, "{boxes:?}");
        for (i, (text, left, top, right, base)) in boxes.iter().enumerate() {
            assert!(*left >= LEFT && *right <= 522.0 && *top >= 1.0 && *base <= 219.0, "{text}: {left} {top} {right} {base}");
            for (other, _, t, _, b) in &boxes[i + 1..] {
                assert!(base < t || b < top, "{text} su {other}");
            }
        }
        let frame = rig.draw();
        let (_, base, h, luma) = frame.text(MENU_ITEMS[n].label).unwrap();
        assert!(luma == 255 && (base - h * 0.5 - MID_Y).abs() < 0.5);
        let altre: Vec<u8> = frame.cmds.iter().filter_map(|cmd| match cmd { Cmd::Big { luma, .. } if *luma != 255 => Some(*luma), _ => None }).collect();
        assert!(altre.len() == 4 && altre.iter().all(|l| (90..140).contains(l)), "{altre:?}");
        assert!(frame.cmds.iter().all(|cmd| !matches!(cmd, Cmd::FilledRect | Cmd::BitmapIcon | Cmd::Text { .. })));
        assert!(PASSO > h * 1.5);
    }
}

/// Mentre scorre ogni parola resta della misura intera di quando è ferma: solo così le lettere si copiano già pronte.
#[test]
fn scorrendo_le_parole_non_cambiano_misura() {
    let mut rig = Rig::new();
    for n in 0..120 {
        if n % 3 == 0 {
            rig.input(AppInput::CrownRotate(1));
        }
        rig.tick();
        for cmd in rig.draw().cmds {
            if let Cmd::Big { h, text, .. } = cmd {
                assert!(h == io_local_ui::standby::NORMALE, "{text} alta {h}");
            }
        }
    }
}

#[test]
fn la_fila_segue_l_ordine_scelto_sul_telefono() {
    use io_local_protocol::system::OrdineMenu;
    let nomi = |chieste: &[u8]| {
        let mut hub = HubApp::new();
        let sys = SystemSnapshot { menu: OrdineMenu::new(chieste), ..SystemSnapshot::default() };
        hub.on_enter(&sys);
        hub.items.iter().map(|item| item.label).collect::<Vec<_>>()
    };
    assert_eq!(nomi(&[6, 10, 5]), ["Teleprompter", "Traduci", "Navigatore", "Impostazioni"]);
    // Le voci che non ci sono più si saltano, da qualunque app arrivino.
    assert_eq!(nomi(&[0, 3, 1, 9, 8]), ["Da fare", "Impostazioni"]);
    assert_eq!(nomi(&[]).len(), MENU_ITEMS.len());
    let mut tutte: Vec<&str> = (0..=12).filter_map(|n| voce(n).map(|item| item.label)).collect();
    tutte.sort();
    let mut attese: Vec<&str> = MENU_ITEMS.iter().map(|item| item.label).collect();
    attese.sort();
    assert_eq!(tutte, attese);
}

/// Quanto si muove il rullo a ogni fotogramma, in voci, facendo uno scatto ogni `ogni` ms.
fn scatti(rig: &mut Rig, quanti: i32, ogni: u32, prima_volta_dt: f32) -> Vec<f32> {
    let mut mosse = Vec::new();
    let mut dove = rig.hub.rullo.dove();
    for n in 0..quanti {
        rig.input(AppInput::CrownRotate(1));
        let mut passati = 0.0;
        while passati < ogni as f32 / 1000.0 - 0.001 {
            let dt = if n == 0 && passati == 0.0 { prima_volta_dt } else { DT };
            rig.hub.tick(dt, &rig.sys, &mut rig.anim, &mut rig.cmds);
            passati += DT;
            mosse.push(rig.hub.rullo.dove() - dove);
            dove = rig.hub.rullo.dove();
        }
    }
    mosse
}

/// I primi tre scatti saltavano: gli occhiali dormono finché non cambia niente, e tutto quel tempo finiva nel primo
/// fotogramma, che portava il rullo già all'arrivo.
#[test]
fn ogni_scatto_si_muove_anche_il_primo_dopo_che_gli_occhiali_dormivano() {
    for sonno in [0.016, 0.04, 0.12, 0.3, 0.5] {
        for ogni in [16, 40, 120, 300, 700] {
            let mut rig = Rig::new();
            // Camminando, o con poca batteria, il sistema toglie i suoi movimenti: il rullo sotto le dita resta vivo.
            rig.sys.motion = io_local_ui::motion::MotionPolicy::Reduced;
            let mosse = scatti(&mut rig, 6, ogni, sonno);
            assert!(mosse[0] > 0.005 && mosse[0] < 0.2, "il primo, dopo {sonno} s, ogni {ogni} ms: {mosse:?}");
            assert!(mosse.iter().all(|m| *m < 0.6), "un salto, dopo {sonno} s, ogni {ogni} ms: {mosse:?}");
            // Sotto una raffica non si ferma mai a metà.
            let arrivo = 6.0 - 0.01;
            let mut dove = 0.0;
            if ogni < 300 {
                for m in &mosse {
                    dove += m;
                    assert!(*m > 0.0 || dove > arrivo, "fermo a {dove}: {mosse:?}");
                }
            }
            rig.rest(0.8);
            assert_eq!(rig.hub.item_y(6), MID_Y);
        }
    }
}

#[test]
fn oltre_la_fine_il_rullo_va_avanti_e_non_torna_indietro_per_tutta_la_fila() {
    let mut rig = Rig::new();
    rig.input(AppInput::CrownRotate(-1));
    assert_eq!(rig.at(), SETTINGS);
    let mut prima = rig.hub.rullo.dove();
    for _ in 0..60 {
        rig.tick();
        let dove = rig.hub.rullo.dove();
        assert!(dove <= prima && dove >= -1.0, "{dove}");
        prima = dove;
    }
    assert_eq!(rig.hub.item_y(8), MID_Y);
    // Con tre voci la fila non fa il tondo.
    use io_local_protocol::system::OrdineMenu;
    rig.sys.menu = OrdineMenu::new(&[1, 2, 8]);
    rig.hub.on_enter(&rig.sys);
    rig.input(AppInput::CrownRotate(-1));
    rig.rest(1.0);
    assert_eq!((rig.hub.selected_index(), rig.hub.item_y(0)), (0, MID_Y));
    assert_eq!(rig.draw().boxes().len(), 3);
}
