//! Long-Press Exit Charge Ring overlay (`0.0 -> 1.0` over `0.85 s` with `EaseOutCubic` arc,
//! gentle `1.0 -> 0.92` screen scale-down, and elastic spring rebound on early release).

use io_local_anim::{EaseKind, Spring1D, SpringPreset, clamp, clamp01, lerp};
use io_local_icons::Icon;
use io_local_ui::{
    RectF, RenderBackend, StateHasher, StereoPainter, TextAlign, VIEWPORT_H, VIEWPORT_W,
    VisualProps, depth, draw_ring_gauge, luma, standby,
};

/// Hold duration required to trigger the long-press exit action (`0.85 s`).
pub const LONG_PRESS_DURATION_S: f32 = 0.85;

/// Minimum global screen scale factor at full charge (`0.92`).
pub const LONG_PRESS_MIN_SCREEN_SCALE: f32 = 0.92;

/// Contextual action preview displayed inside the Long-Press Exit Charge Ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LongPressTarget {
    /// End active phone handoff projection & return cleanly to Hub.
    EndHandoff,
    /// Exit active foreground application back to Hub.
    ExitToHub,
    /// Already on Hub (or Glance): enter `PowerState::Off` sleep.
    Sleep,
}

impl LongPressTarget {
    #[inline]
    pub const fn icon(self) -> Icon {
        match self {
            Self::EndHandoff => Icon::Handoff,
            Self::ExitToHub => Icon::AppHome,
            Self::Sleep => Icon::SleepMoon,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::EndHandoff => "Interrompi",
            Self::ExitToHub => "Home",
            Self::Sleep => "Spegni",
        }
    }
}

/// Stateful controller for the crown long-press exit charge ring & screen scale-down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LongPressCharge {
    holding: bool,
    hold_elapsed_s: f32,
    triggered_this_hold: bool,
    /// Smooth visual progress in `[0.0, 1.0]`: tracks `EaseOutCubic(raw)` while holding and
    /// spring-rebounds smoothly back to `0.0` if released before completion.
    rebound_spring: Spring1D,
    /// Guard against double-stepping when caller uses `CrownHoldProgress { dt_s }` plus `tick(dt_s)`.
    stepped_by_input: bool,
}

impl Default for LongPressCharge {
    fn default() -> Self {
        Self::new()
    }
}

impl LongPressCharge {
    /// Construct an idle, zero-charge [`LongPressCharge`].
    pub const fn new() -> Self {
        Self {
            holding: false,
            hold_elapsed_s: 0.0,
            triggered_this_hold: false,
            rebound_spring: Spring1D::new(0.0, SpringPreset::Bouncy),
            stepped_by_input: false,
        }
    }

    /// Begin holding the crown (`CrownLongPressStart`).
    pub fn begin_hold(&mut self) {
        if !self.holding {
            self.holding = true;
            self.hold_elapsed_s = 0.0;
            self.triggered_this_hold = false;
        }
    }

    /// Release the crown (`CrownLongPressEnd`); initiates spring rebound if released early.
    pub fn end_hold(&mut self) {
        if self.holding {
            self.holding = false;
            self.hold_elapsed_s = 0.0;
            self.rebound_spring.set_target(0.0);
        }
    }

    /// Feed incremental hold state (`CrownHoldProgress { holding, dt_s }`).
    ///
    /// Returns `true` on the exact step when charge reaches `1.0` (fires at most once per hold).
    pub fn update_hold_progress(&mut self, holding: bool, dt_s: f32) -> bool {
        if holding {
            if !self.holding {
                self.begin_hold();
            }
        } else if self.holding {
            self.end_hold();
        }
        self.stepped_by_input = true;
        self.step_internal(dt_s)
    }

    /// Advance hold charge or early-release spring rebound during `Shell::tick(dt_s)`.
    ///
    /// Returns `true` on the tick when charge crosses `1.0`.
    pub fn tick(&mut self, dt_s: f32) -> bool {
        if self.stepped_by_input {
            self.stepped_by_input = false;
            return false;
        }
        self.step_internal(dt_s)
    }

    fn step_internal(&mut self, dt_s: f32) -> bool {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return false;
        }
        if self.holding {
            if self.triggered_this_hold {
                // Already fired; let ring fade smoothly out while user releases.
                self.rebound_spring.set_target(0.0);
                self.rebound_spring.step(dt_s);
                return false;
            }
            self.hold_elapsed_s += dt_s;
            let raw = clamp01(self.hold_elapsed_s / LONG_PRESS_DURATION_S);
            let eased = EaseKind::EaseOutCubic.sample(raw);
            self.rebound_spring.snap(eased);

            if raw >= 1.0 {
                self.triggered_this_hold = true;
                self.rebound_spring.set_target(0.0);
                return true;
            }
            false
        } else {
            if !self.rebound_spring.is_settled(Spring1D::DEFAULT_EPS) {
                self.rebound_spring.step(dt_s);
                if self.rebound_spring.is_settled(Spring1D::DEFAULT_EPS) {
                    self.rebound_spring.snap(0.0);
                }
            }
            false
        }
    }

    /// Immediately cancel & reset the charge ring (used by `ShakeSleep` / hard power cut).
    pub fn cancel_immediate(&mut self) {
        self.holding = false;
        self.hold_elapsed_s = 0.0;
        self.triggered_this_hold = false;
        self.rebound_spring.snap(0.0);
        self.stepped_by_input = false;
    }

    /// Returns `true` while the crown is currently being held down.
    #[inline]
    pub const fn is_holding(&self) -> bool {
        self.holding
    }

    /// Raw linear charge progress in `[0.0, 1.0]` (`hold_elapsed_s / 0.85`).
    #[inline]
    pub fn raw_progress(&self) -> f32 {
        if self.holding {
            clamp01(self.hold_elapsed_s / LONG_PRESS_DURATION_S)
        } else {
            0.0
        }
    }

    /// Visual eased/rebounding progress (`EaseOutCubic` while charging, spring-damped on release).
    #[inline]
    pub fn display_progress(&self) -> f32 {
        clamp01(self.rebound_spring.value())
    }

    /// Global viewport scale factor gently scaling down `1.00 -> 0.92` while holding,
    /// rebounding smoothly back to `1.00` if released early!
    #[inline]
    pub fn screen_scale(&self) -> f32 {
        // Allow gentle spring overshoot slightly past 1.0 on bouncy rebound while clamping safely.
        let clamped_v = clamp(self.rebound_spring.value(), -0.15, 1.0);
        lerp(1.0, LONG_PRESS_MIN_SCREEN_SCALE, clamped_v)
    }

    /// L'anello copre tutta la lente: quello che sta sotto non si vede e non serve disegnarlo.
    #[inline]
    pub fn copre_tutto(&self) -> bool {
        self.display_progress() >= 0.5
    }

    /// Returns `true` while the charge ring or screen scale rebound is visibly active.
    #[inline]
    pub fn is_visible(&self) -> bool {
        self.display_progress() > 0.008
            || (self.holding && !self.triggered_this_hold)
            || self.is_animating()
    }

    /// Returns `true` while charging or spring-rebounding.
    #[inline]
    pub fn is_animating(&self) -> bool {
        (self.holding && !self.triggered_this_hold)
            || !self.rebound_spring.is_settled(Spring1D::DEFAULT_EPS)
    }

    /// Contribute charge-ring state to [`StateHasher`].
    pub fn state_hash(&self, h: &mut StateHasher) {
        h.write_bool(self.holding);
        h.write_f32_quantized(self.rebound_spring.value(), 0.005);
    }

    /// Render the crisp radial Long-Press Exit Charge Ring on [`depth::HOVER`].
    pub fn render<B: RenderBackend>(
        &self,
        painter: &mut StereoPainter<'_, B>,
        target: LongPressTarget,
    ) {
        let p = self.display_progress();
        if p <= 0.01 {
            return;
        }

        // Tutta la lente dice cosa succede se si continua a tenere: l'anello si chiude intorno al segno. Da metà in poi il
        // nero è pieno: chi disegna i comandi butta via la pagina che c'è sotto e ricomincia da qui (`Gpu25DRecorder`).
        let layer = VisualProps::IDENTITY.with_depth(depth::HOVER).with_opacity(clamp01(p * 2.0));
        painter.with_layer(layer, |pr| {
            pr.fill_rect(RectF::from_min_max(-40.0, -40.0, VIEWPORT_W + 40.0, VIEWPORT_H + 40.0), 0.0, luma::BG, 255);
            draw_ring_gauge(pr, 66.0, standby::MID_Y, 44.0, 6.0, p, luma::SUBTLE, luma::BRIGHT, 255);
            pr.draw_icon(target.icon(), 66.0, standby::MID_Y, 40.0, 0.0, luma::BRIGHT, 255);
            standby::riga(pr, target.label(), 134.0, standby::MID_Y + 42.0, 84.0, standby::RIGHT - 134.0, luma::BRIGHT, TextAlign::Left);
        });
    }
}
