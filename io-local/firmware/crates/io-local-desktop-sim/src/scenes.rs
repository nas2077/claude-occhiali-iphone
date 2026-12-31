//! Far girare la shell e disegnare un fotogramma.

use io_local_icons::Icon;
use io_local_shell::IoLocalShell;
use io_local_ui::{RectF, RenderBackend, StereoPainter, TextAlign, Tilt25D};

use crate::{IoLocalAppSet, SoftBackend};

/// Un fotogramma a 60 al secondo.
pub const FRAME_DT_S: f32 = 1.0 / 60.0;

/// Lightweight zero-rasterization backend forwarding `measure_text` to [`SoftBackend`] so
/// intermediate 60 fps warmup frames advance every `AnimBank` spring, `HitTable`, and
/// `ReaderApp` line-wrapping state identically to full rendering in microseconds.
struct MeasureOnlyBackend<'a>(&'a SoftBackend);

impl RenderBackend for MeasureOnlyBackend<'_> {
    fn clear(&mut self, _luma: u8) {}
    fn set_eye(&mut self, _eye_sign: f32, _parallax_scale: f32) {}
    fn set_depth(&mut self, _depth_px: f32) {}
    fn set_clip(&mut self, _clip: Option<RectF>) {}
    fn set_tilt(&mut self, _tilt: Tilt25D) {}
    fn fill_rect(&mut self, _r: RectF, _radius: f32, _luma: u8, _alpha: u8) {}
    fn stroke_rect(&mut self, _r: RectF, _radius: f32, _stroke_w: f32, _luma: u8, _alpha: u8) {}
    fn fill_linear_grad_rect(
        &mut self,
        _r: RectF,
        _radius: f32,
        _p0: (f32, f32),
        _p1: (f32, f32),
        _luma0: u8,
        _luma1: u8,
        _alpha0: u8,
        _alpha1: u8,
    ) {
    }
    fn fill_circle(&mut self, _cx: f32, _cy: f32, _r: f32, _luma: u8, _alpha: u8) {}
    fn stroke_circle(
        &mut self,
        _cx: f32,
        _cy: f32,
        _r: f32,
        _stroke_w: f32,
        _luma: u8,
        _alpha: u8,
    ) {
    }
    fn stroke_arc(
        &mut self,
        _cx: f32,
        _cy: f32,
        _r: f32,
        _start_rad: f32,
        _sweep_rad: f32,
        _stroke_w: f32,
        _luma: u8,
        _alpha: u8,
    ) {
    }
    fn stroke_line(
        &mut self,
        _x0: f32,
        _y0: f32,
        _x1: f32,
        _y1: f32,
        _stroke_w: f32,
        _round_caps: bool,
        _luma: u8,
        _alpha: u8,
    ) {
    }
    fn fill_poly(&mut self, _pts: &[(f32, f32)], _luma: u8, _alpha: u8) {}
    fn stroke_polyline(
        &mut self,
        _pts: &[(f32, f32)],
        _stroke_w: f32,
        _closed: bool,
        _luma: u8,
        _alpha: u8,
    ) {
    }
    fn draw_icon(
        &mut self,
        _icon: Icon,
        _cx: f32,
        _cy: f32,
        _size: f32,
        _rot_rad: f32,
        _luma: u8,
        _alpha: u8,
    ) {
    }
    fn draw_text(
        &mut self,
        _text: &str,
        _x: f32,
        _y: f32,
        _size_px: u8,
        _luma: u8,
        _alpha: u8,
        _align: TextAlign,
    ) {
    }
    fn draw_text_sweep(
        &mut self,
        _text: &str,
        _x: f32,
        _y: f32,
        _size_px: u8,
        _progress_01: f32,
        _feather_px: f32,
        _bright_luma: u8,
        _dim_luma: u8,
        _alpha: u8,
        _align: TextAlign,
    ) {
    }
    fn measure_text(&self, text: &str, size_px: u8) -> (f32, f32) {
        self.0.measure_text(text, size_px)
    }
    fn apply_radial_dim(&mut self, _cx: f32, _cy: f32, _outer_r: f32, _inner_factor: f32, _alpha: u8) {}
    fn apply_edge_fade(&mut self, _left: f32, _right: f32, _top: f32, _bottom: f32) {}
}

/// Advance the full OS loop (`tick` + `render` through `MeasureOnlyBackend`) for `frames`
/// frames at `dt_s` so every `AnimBank` spring, layout wrap, and transition runs authentically.
pub fn warmup_frames(
    shell: &mut IoLocalShell,
    apps: &mut IoLocalAppSet,
    backend: &SoftBackend,
    frames: usize,
    dt_s: f32,
) {
    let mut noop = MeasureOnlyBackend(backend);
    for _ in 0..frames {
        shell.tick(dt_s, apps);
        if shell.needs_render(apps) {
            let mut painter = StereoPainter::new(&mut noop);
            shell.render(&mut painter, apps);
        }
    }
}

/// Render the current scene cleanly into `backend` (mono `eye_sign = 0.0`).
pub fn render_mono(shell: &mut IoLocalShell, apps: &mut IoLocalAppSet, backend: &mut SoftBackend) {
    let mut painter = StereoPainter::new(backend);
    shell.render_eye(&mut painter, 0.0, apps);
    shell.finish_frame(apps);
}
