//! Damped harmonic spring physics ([`SpringPreset`], [`Spring1D`], [`Spring2D`]).
//!
//! Solved exactly, as Core Animation does: where a spring is depends on time alone, never on how
//! many frames were drawn on the way. One step is clamped to 0.05 s, so that a wake from deep
//! sleep does not skip a movement whole.

const PI: f32 = core::f32::consts::PI;

/// Apple's springs, by the names SwiftUI gives them. Each is a duration and a bounce, as in
/// `Spring(duration:bounce:)`: `k = (2 pi / duration)^2`, `c = 4 pi (1 - bounce) / duration`, unit mass.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum SpringPreset {
    /// `.snappy`: 0.5 s, bounce 0.15.
    #[default]
    Snappy,
    /// `.smooth`: 0.5 s, no bounce.
    Gentle,
    /// `.bouncy`: 0.5 s, bounce 0.3.
    Bouncy,
    /// `.smooth` as well: for what must never go past its place.
    Critical,
    /// `.smooth(duration: 0.8)`, for what only breathes.
    Slow,
    /// `.interactiveSpring()`: 0.15 s, bounce 0.14. For what follows the crown.
    Interactive,
    /// The spring of iOS's own pages and sheets, measured on iOS: 0.344 s, no bounce.
    Sheet,
    /// Caller-supplied spring stiffness (`k`) and damping (`c`).
    Custom { stiffness: f32, damping: f32 },
}

impl SpringPreset {
    /// The spring SwiftUI makes of a duration (seconds) and a bounce (0 none, below 1).
    pub const fn apple(duration: f32, bounce: f32) -> (f32, f32) {
        let w = 2.0 * PI / duration;
        (w * w, 2.0 * w * (1.0 - bounce))
    }

    /// Return `(stiffness, damping)` for this preset.
    #[inline]
    pub const fn params(self) -> (f32, f32) {
        match self {
            SpringPreset::Snappy => Self::apple(0.5, 0.15),
            SpringPreset::Gentle | SpringPreset::Critical => Self::apple(0.5, 0.0),
            SpringPreset::Bouncy => Self::apple(0.5, 0.3),
            SpringPreset::Slow => Self::apple(0.8, 0.0),
            SpringPreset::Interactive => Self::apple(0.15, 0.14),
            SpringPreset::Sheet => Self::apple(0.344, 0.0),
            SpringPreset::Custom { stiffness, damping } => (stiffness, damping),
        }
    }

    /// Return stiffness `k` for this preset.
    #[inline]
    pub const fn stiffness(self) -> f32 {
        self.params().0
    }

    /// Return damping `c` for this preset.
    #[inline]
    pub const fn damping(self) -> f32 {
        self.params().1
    }

    /// Construct a critically damped [`SpringPreset::Custom`] for any positive `stiffness`
    /// (`damping = 2 * sqrt(stiffness)`).
    #[inline]
    pub fn critical_for(stiffness: f32) -> Self {
        let k = if stiffness.is_finite() && stiffness > 0.0 {
            stiffness
        } else {
            0.0
        };
        SpringPreset::Custom {
            stiffness: k,
            damping: 2.0 * libm::sqrtf(k),
        }
    }
}

/// Where a spring is `t` seconds on, and how fast it goes: `x` is how far it is from its place
/// now, `v` its speed. The exact solution, for any `k` and `c`.
pub fn after(x: f32, v: f32, k: f32, c: f32, t: f32) -> (f32, f32) {
    if !(k > 0.0) {
        // No spring, only a brake.
        if !(c > 0.0) {
            return (x + v * t, v);
        }
        let e = libm::expf(-c * t);
        return (x + v * (1.0 - e) / c, v * e);
    }
    let w = libm::sqrtf(k);
    let half = c * 0.5;
    let bend = half / w;
    if bend < 0.999 {
        let wd = w * libm::sqrtf(1.0 - bend * bend);
        let e = libm::expf(-half * t);
        let (sin, cos) = libm::sincosf(wd * t);
        let b = (v + half * x) / wd;
        let at = x * cos + b * sin;
        (e * at, e * (wd * (b * cos - x * sin) - half * at))
    } else if bend < 1.001 {
        let e = libm::expf(-w * t);
        let b = v + w * x;
        let at = x + b * t;
        (e * at, e * (b - w * at))
    } else {
        let s = w * libm::sqrtf(bend * bend - 1.0);
        // The slow root without taking two near numbers from each other.
        let fast = -(half + s);
        let slow = k / fast;
        let b = (v - slow * x) / (fast - slow);
        let a = x - b;
        let (ea, eb) = (libm::expf(slow * t), libm::expf(fast * t));
        (a * ea + b * eb, a * slow * ea + b * fast * eb)
    }
}

/// 1D unit-mass damped harmonic oscillator spring.
///
/// `a = -k * (x - target) - c * v`, solved exactly by [`after`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring1D {
    value: f32,
    velocity: f32,
    target: f32,
    stiffness: f32,
    damping: f32,
}

impl Default for Spring1D {
    #[inline]
    fn default() -> Self {
        Self::new(0.0, SpringPreset::Snappy)
    }
}

impl Spring1D {
    /// Maximum accepted delta-time per [`Self::step`] call (`50 ms` = 20 Hz floor).
    /// Larger spikes (e.g., wake from deep sleep) are clamped to prevent energy injection.
    pub const MAX_DT: f32 = 0.05;

    /// Recommended default settling tolerance for [`Self::is_settled`].
    pub const DEFAULT_EPS: f32 = 1e-3;

    /// Internal denormal snap threshold to prevent subnormal float stalls on Cortex-M55.
    const DENORMAL_SNAP_EPS: f32 = 1e-6;

    /// Create a new spring already resting at `initial` (`value == target == initial`, `velocity == 0`).
    #[inline]
    pub const fn new(initial: f32, preset: SpringPreset) -> Self {
        let (stiffness, damping) = preset.params();
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            stiffness,
            damping,
        }
    }

    /// Create a new spring starting at `initial` and moving toward `target`.
    #[inline]
    pub const fn with_target(initial: f32, target: f32, preset: SpringPreset) -> Self {
        let (stiffness, damping) = preset.params();
        Self {
            value: initial,
            velocity: 0.0,
            target,
            stiffness,
            damping,
        }
    }

    /// Create a new spring resting at `initial` with explicit `stiffness` and `damping`.
    #[inline]
    pub const fn from_params(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            stiffness,
            damping,
        }
    }

    /// Update the spring target position while preserving current value and velocity.
    ///
    /// Non-finite targets are ignored to protect simulation state.
    #[inline]
    pub fn set_target(&mut self, target: f32) {
        if target.is_finite() {
            self.target = target;
        }
    }

    /// Update spring stiffness and damping from a [`SpringPreset`] without disturbing motion.
    #[inline]
    pub fn set_preset(&mut self, preset: SpringPreset) {
        let (k, c) = preset.params();
        self.set_params(k, c);
    }

    /// Update explicit stiffness and damping parameters.
    #[inline]
    pub fn set_params(&mut self, stiffness: f32, damping: f32) {
        if stiffness.is_finite() && stiffness >= 0.0 {
            self.stiffness = stiffness;
        }
        if damping.is_finite() && damping >= 0.0 {
            self.damping = damping;
        }
    }

    /// Immediately snap the spring to `value`, setting `target = value` and `velocity = 0.0`.
    ///
    /// Non-finite values are ignored.
    #[inline]
    pub fn snap(&mut self, value: f32) {
        if value.is_finite() {
            self.value = value;
            self.target = value;
            self.velocity = 0.0;
        }
    }

    /// Inject an instantaneous velocity impulse `dv` (units per second).
    ///
    /// Non-finite impulses are ignored.
    #[inline]
    pub fn impulse(&mut self, dv: f32) {
        if dv.is_finite() {
            self.velocity += dv;
        }
    }

    /// Current simulated position value.
    #[inline]
    pub const fn value(&self) -> f32 {
        self.value
    }

    /// Current simulated velocity (units per second).
    #[inline]
    pub const fn velocity(&self) -> f32 {
        self.velocity
    }

    /// Current target equilibrium value.
    #[inline]
    pub const fn target(&self) -> f32 {
        self.target
    }

    /// Current spring stiffness `k`.
    #[inline]
    pub const fn stiffness(&self) -> f32 {
        self.stiffness
    }

    /// Current spring damping `c`.
    #[inline]
    pub const fn damping(&self) -> f32 {
        self.damping
    }

    /// Returns `true` when BOTH displacement `|value - target| <= eps`
    /// and velocity `|velocity| <= eps`.
    #[inline]
    pub fn is_settled(&self, eps: f32) -> bool {
        let tol = if eps.is_finite() && eps >= 0.0 {
            eps
        } else {
            0.0
        };
        libm::fabsf(self.value - self.target) <= tol && libm::fabsf(self.velocity) <= tol
    }

    /// Advance the spring simulation by `dt` seconds and return the updated value.
    ///
    /// - Non-finite or non-positive `dt` is a no-op.
    /// - `dt` is clamped to `<= 0.05` s.
    pub fn step(&mut self, dt: f32) -> f32 {
        if !self.value.is_finite() || !self.velocity.is_finite() || !self.target.is_finite() {
            let safe = if self.target.is_finite() {
                self.target
            } else {
                0.0
            };
            self.value = safe;
            self.target = safe;
            self.velocity = 0.0;
            return self.value;
        }

        if !dt.is_finite() || dt <= 0.0 {
            return self.value;
        }

        // Fast path: already resting exactly at target.
        if self.value == self.target && self.velocity == 0.0 {
            return self.value;
        }

        let k = if self.stiffness.is_finite() && self.stiffness > 0.0 {
            self.stiffness
        } else {
            0.0
        };
        let c = if self.damping.is_finite() && self.damping > 0.0 {
            self.damping
        } else {
            0.0
        };

        let dt_clamped = if dt > Self::MAX_DT { Self::MAX_DT } else { dt };
        let (away, velocity) = after(self.value - self.target, self.velocity, k, c, dt_clamped);
        self.value = self.target + away;
        self.velocity = velocity;

        // Recover gracefully if absurd user parameters overflowed float range.
        if !self.value.is_finite() || !self.velocity.is_finite() {
            self.value = self.target;
            self.velocity = 0.0;
            return self.value;
        }

        // Snap out of subnormal tail near equilibrium.
        if libm::fabsf(self.value - self.target) <= Self::DENORMAL_SNAP_EPS
            && libm::fabsf(self.velocity) <= Self::DENORMAL_SNAP_EPS
        {
            self.value = self.target;
            self.velocity = 0.0;
        }

        self.value
    }
}

/// 2D coupled-preset damped harmonic spring over independent `x` and `y` axes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Spring2D {
    pub x: Spring1D,
    pub y: Spring1D,
}

impl Spring2D {
    /// Create a new 2D spring resting at `(x, y)`.
    #[inline]
    pub const fn new(x: f32, y: f32, preset: SpringPreset) -> Self {
        Self {
            x: Spring1D::new(x, preset),
            y: Spring1D::new(y, preset),
        }
    }

    /// Create a new 2D spring starting at `(x, y)` and moving toward `(tx, ty)`.
    #[inline]
    pub const fn with_target(
        x: f32,
        y: f32,
        tx: f32,
        ty: f32,
        preset: SpringPreset,
    ) -> Self {
        Self {
            x: Spring1D::with_target(x, tx, preset),
            y: Spring1D::with_target(y, ty, preset),
        }
    }

    /// Update the 2D target position `(tx, ty)`.
    #[inline]
    pub fn set_target(&mut self, tx: f32, ty: f32) {
        self.x.set_target(tx);
        self.y.set_target(ty);
    }

    /// Update spring physics preset on both axes.
    #[inline]
    pub fn set_preset(&mut self, preset: SpringPreset) {
        self.x.set_preset(preset);
        self.y.set_preset(preset);
    }

    /// Immediately snap both axes to `(x, y)` with zero velocity.
    #[inline]
    pub fn snap(&mut self, x: f32, y: f32) {
        self.x.snap(x);
        self.y.snap(y);
    }

    /// Inject a 2D velocity impulse `(dvx, dvy)`.
    #[inline]
    pub fn impulse(&mut self, dvx: f32, dvy: f32) {
        self.x.impulse(dvx);
        self.y.impulse(dvy);
    }

    /// Current `(x, y)` position.
    #[inline]
    pub const fn value(&self) -> (f32, f32) {
        (self.x.value(), self.y.value())
    }

    /// Current `(vx, vy)` velocity.
    #[inline]
    pub const fn velocity(&self) -> (f32, f32) {
        (self.x.velocity(), self.y.velocity())
    }

    /// Current `(tx, ty)` target.
    #[inline]
    pub const fn target(&self) -> (f32, f32) {
        (self.x.target(), self.y.target())
    }

    /// Returns `true` only when both `x` and `y` axes are settled within `eps`.
    #[inline]
    pub fn is_settled(&self, eps: f32) -> bool {
        self.x.is_settled(eps) && self.y.is_settled(eps)
    }

    /// Advance both axes by `dt` seconds and return the updated `(x, y)` position.
    #[inline]
    pub fn step(&mut self, dt: f32) -> (f32, f32) {
        (self.x.step(dt), self.y.step(dt))
    }
}
