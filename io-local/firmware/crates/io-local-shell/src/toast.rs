//! Top-layer Notification Toast Overlay (`0x15` channel).
//!
//! io-local intentionally has **no Notification Center**: an incoming message comes down from the
//! top edge with [`SpringPreset::Sheet`] on [`depth::ELEVATED`], takes the whole lens, and goes
//! back up after `ttl_ms` (default `4.5 s`): who it is from, small, and what it says as large as
//! it fits.

use heapless::String;
use io_local_anim::{Spring1D, SpringPreset, clamp01};
use io_local_protocol::notify::NotificationToast;
use io_local_protocol::notify::NotifyAppKind;

use crate::power::notify_kind_icon;
use io_local_ui::stroke::{self, Glyph, tier};
use io_local_ui::{
    RectF, RenderBackend, StateHasher, StereoPainter, VIEWPORT_H, VIEWPORT_W, VisualProps, depth, luma, standby,
};

/// Resting off-screen top Y coordinate (`-58.0 px`).
pub const TOAST_HIDDEN_Y: f32 = -58.0;

/// Visible settled top Y coordinate (`6.0 px`).
pub const TOAST_VISIBLE_Y: f32 = 6.0;

/// Default toast display lifetime when `ttl_ms == 0` (`4.5 s`).
pub const DEFAULT_TOAST_TTL_S: f32 = 4.5;

/// A banner of the glasses' own for a card, a task or a reminder: `title` over all of its
/// `words`, shown for `ttl_ms`. A newer one takes the place of the one showing.
pub fn own_card_toast(title: &str, words: &str, ttl_ms: u16) -> NotificationToast {
    let mut sender = String::new();
    for ch in title.chars() {
        if sender.push(ch).is_err() {
            break;
        }
    }
    let mut preview = String::new();
    for ch in words.chars().filter(|ch| !ch.is_control()) {
        if preview.push(ch).is_err() {
            break;
        }
    }
    NotificationToast {
        id: io_local_app_sdk::OWN_TOAST_ID,
        app: io_local_protocol::notify::NotifyAppKind::Generic,
        ttl_ms,
        sender,
        preview,
        icon_16x16: None,
    }
}

/// Logical pixel pitch for each 1-bit pixel of a 16×16 monochrome app icon (`16 × 2.25 = 36 px`).
pub const TOAST_ICON_PIXEL_PITCH: f32 = 2.25;
/// Dove sta il segno di chi scrive, uguale alla pagina delle notifiche.
const SEGNO: (f32, f32, f32) = (standby::LEFT + 17.0, 36.0, 38.0);

/// Side length (in source pixels) of an incoming 1-bit monochrome app icon bitmap.
const TOAST_ICON_GRID: usize = 16;

/// Where a banner is from, to say so in a word and an icon: its icon, its label, and its
/// message without any name the label already gives.
pub fn toast_source(toast: &NotificationToast) -> (Glyph, &str, &str) {
    let (sender, words) = (toast.sender.as_str(), toast.preview.as_str());
    if toast.id == io_local_app_sdk::OWN_TOAST_ID {
        // The glasses' own: a card, which is Claude's when it says so, a reminder, a to-do, a timer.
        if let Some(answer) = words.strip_prefix("Claude: ") {
            return (Glyph::Spark, "IA", answer);
        }
        let icon = match sender {
            "Promemoria" => Glyph::Bell,
            "Da fare" => Glyph::Todo,
            timer if timer.starts_with("Timer") => Glyph::Timer,
            _ => Glyph::Spark,
        };
        return (icon, sender, words);
    }
    (Glyph::Bell, sender, words)
}

/// Top-layer notification banner overlay with spring drop-in and automatic TTL dismissal.
#[derive(Debug, Clone)]
pub struct ToastOverlay {
    active: Option<NotificationToast>,
    /// True while the toast is being presented (false once sliding out or empty).
    presenting: bool,
    /// Vertical spring driving `TOAST_HIDDEN_Y (-58.0) <-> TOAST_VISIBLE_Y (6.0)`.
    y_spring: Spring1D,
    /// Remaining display time in seconds while `presenting == true`.
    remaining_s: f32,
    /// Initial TTL in seconds (used to draw subtle remaining-time hairline).
    total_ttl_s: f32,
    /// ID of the most recently nod-acknowledged toast (useful for telemetry/tests).
    last_acknowledged_id: Option<u32>,
}

impl Default for ToastOverlay {
    fn default() -> Self {
        Self::new()
    }
}

impl ToastOverlay {
    /// Construct an empty, hidden [`ToastOverlay`].
    pub const fn new() -> Self {
        Self {
            active: None,
            presenting: false,
            y_spring: Spring1D::new(TOAST_HIDDEN_Y, SpringPreset::Sheet),
            remaining_s: 0.0,
            total_ttl_s: DEFAULT_TOAST_TTL_S,
            last_acknowledged_id: None,
        }
    }

    /// Pop down a new [`NotificationToast`] from the top edge (`-58 px -> 6 px`).
    pub fn show(&mut self, toast: NotificationToast) {
        let ttl_s = if toast.ttl_ms == 0 {
            DEFAULT_TOAST_TTL_S
        } else {
            (toast.ttl_ms as f32) * 0.001
        };
        let was_hidden = !self.is_visible();
        self.active = Some(toast);
        self.presenting = true;
        self.total_ttl_s = ttl_s;
        self.remaining_s = ttl_s;
        if was_hidden {
            self.y_spring.snap(TOAST_HIDDEN_Y);
        }
        self.y_spring.set_target(TOAST_VISIBLE_Y);
    }

    /// Dismiss the currently displayed toast if its `id` matches.
    pub fn dismiss_by_id(&mut self, id: u32) -> bool {
        if let Some(ref cur) = self.active
            && cur.id == id
        {
            self.start_hide();
            return true;
        }
        false
    }

    /// Acknowledge and smoothly dismiss the visible toast (triggered by `NodConfirm`).
    ///
    /// Returns the acknowledged toast ID if a banner was actively presenting.
    pub fn acknowledge(&mut self) -> Option<u32> {
        if !self.presenting {
            return None;
        }
        let id = self.active.as_ref().map(|t| t.id);
        self.last_acknowledged_id = id;
        self.start_hide();
        id
    }

    /// Begin smoothly sliding the active toast out (`6.0 -> -58.0`).
    pub fn start_hide(&mut self) {
        self.presenting = false;
        self.remaining_s = 0.0;
        if self.y_spring.value() <= TOAST_HIDDEN_Y + 0.5 {
            self.y_spring.snap(TOAST_HIDDEN_Y);
            self.active = None;
        } else {
            self.y_spring.set_target(TOAST_HIDDEN_Y);
        }
    }

    /// Immediately clear and hide any toast with zero animation (`ShakeSleep` / hard power cut).
    pub fn clear_immediate(&mut self) {
        self.active = None;
        self.presenting = false;
        self.remaining_s = 0.0;
        self.y_spring.snap(TOAST_HIDDEN_Y);
    }

    /// Be where it is going at once, with no slide: for when motion is reduced (the wearer's
    /// choice, walking, a low battery). The banner still shows for its time.
    pub fn settle_now(&mut self) {
        if self.active.is_none() {
            return;
        }
        self.y_spring.snap(self.y_spring.target());
        if !self.presenting {
            self.active = None;
        }
    }

    /// Advance the toast TTL timer and vertical spring by `dt_s` seconds.
    pub fn tick(&mut self, dt_s: f32) {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        if self.presenting {
            self.remaining_s -= dt_s;
            if self.remaining_s <= 0.0 {
                self.start_hide();
            }
        }
        self.y_spring.step(dt_s);
        if !self.presenting && self.y_spring.value() <= TOAST_HIDDEN_Y + 0.5 {
            self.y_spring.snap(TOAST_HIDDEN_Y);
            self.active = None;
        } else if self.y_spring.is_settled(Spring1D::DEFAULT_EPS) {
            self.y_spring.snap(self.y_spring.target());
            if !self.presenting {
                self.active = None;
            }
        }
    }

    /// Returns `true` if a toast is actively presenting and eligible for `NodConfirm` dismissal.
    #[inline]
    pub const fn is_presenting(&self) -> bool {
        self.presenting && self.active.is_some()
    }

    /// Returns `true` while the toast is visible on screen (presenting OR sliding out).
    ///
    /// Includes frame 0 right after [`Self::show`] (when `presenting == true` even while
    /// `y_spring` is still at [`TOAST_HIDDEN_Y`]) so inbound notifications reliably wake the
    /// display from `PowerState::Off`.
    #[inline]
    pub fn is_visible(&self) -> bool {
        self.active.is_some()
            && (self.presenting || self.y_spring.value() > TOAST_HIDDEN_Y + 0.5)
    }

    /// Remaining presentation lifetime in seconds while presenting (`0.0` once hiding or idle).
    #[inline]
    pub const fn remaining_s(&self) -> f32 {
        self.remaining_s
    }

    /// Whether it is on its way in or out. While it is being read nothing moves, and nothing is drawn again.
    #[inline]
    pub fn is_animating(&self) -> bool {
        self.is_visible() && !self.y_spring.is_settled(Spring1D::DEFAULT_EPS)
    }

    /// Current vertical top coordinate `y` (`-58.0..=6.0`).
    #[inline]
    pub const fn current_y(&self) -> f32 {
        self.y_spring.value()
    }

    /// Normalized visibility in `[0.0, 1.0]` (`0.0` at `-58 px`, `1.0` at `6 px`).
    #[inline]
    pub fn visibility_01(&self) -> f32 {
        clamp01((self.y_spring.value() - TOAST_HIDDEN_Y) / (TOAST_VISIBLE_Y - TOAST_HIDDEN_Y))
    }

    /// Borrow the active toast payload, if any.
    #[inline]
    pub const fn active_toast(&self) -> Option<&NotificationToast> {
        self.active.as_ref()
    }

    /// ID of the most recently acknowledged toast, if any.
    #[inline]
    pub const fn last_acknowledged_id(&self) -> Option<u32> {
        self.last_acknowledged_id
    }

    /// Contribute toast state into [`StateHasher`] for power-saving dirty tracking.
    pub fn state_hash(&self, h: &mut StateHasher) {
        h.write_bool(self.is_visible());
        h.write_bool(self.presenting);
        if let Some(ref t) = self.active {
            h.write_u32(t.id);
            h.write_u8(t.app.to_u8());
            h.write_str(t.sender.as_str());
            h.write_str(t.preview.as_str());
            if let Some(ref bits) = t.icon_16x16 {
                h.write_bool(true);
                h.write_bytes(bits);
            } else {
                h.write_bool(false);
            }
        } else {
            h.write_u32(0);
        }
        h.write_f32_quantized(self.y_spring.value(), 0.25);
    }

    /// How far down from the top the message covers the page now, with black nothing shows through.
    pub fn covers(&self) -> f32 {
        if self.active.is_some() { VIEWPORT_H * self.visibility_01() } else { 0.0 }
    }

    /// Il messaggio scende dall'alto e prende tutta la lente: una cosa per volta, grande.
    pub fn render<B: RenderBackend>(&self, painter: &mut StereoPainter<'_, B>) {
        let Some(ref toast) = self.active else {
            return;
        };
        let bottom = self.covers();
        if bottom < 1.0 {
            return;
        }
        let (icon, label, words) = toast_source(toast);
        painter.fill_rect(RectF::from_min_max(-40.0, -40.0, VIEWPORT_W + 40.0, bottom), 0.0, luma::BG, 255);
        let layer = VisualProps::IDENTITY.with_depth(depth::ELEVATED).with_offset(0.0, bottom - VIEWPORT_H);
        painter.with_layer(layer, |p| {
            let (x, y, largo) = SEGNO;
            // Where it is from: the app's own picture if the phone sent one, else an icon.
            if let Some(ref bits) = toast.icon_16x16
                && bits.iter().any(|&b| b != 0)
            {
                draw_bitmap_icon_16x16(p, bits, x, y, TOAST_ICON_PIXEL_PITCH, tier::PEAK, 255);
            } else if toast.id != io_local_app_sdk::OWN_TOAST_ID && toast.app != NotifyAppKind::Generic {
                // An app the glasses know by sight keeps its own mark.
                p.draw_icon(notify_kind_icon(toast.app), x, y, largo, 0.0, tier::PEAK, 255);
            } else {
                stroke::draw_glyph_stroked(p, icon, x, y, largo, 3.4, tier::PEAK);
            }
            standby::messaggio(p, label, "", words);
        });
    }
}

/// Render a 16×16 1-bit row-major MSB-first monochrome app icon bitmap centered at `(cx, cy)`
/// using merged horizontal `fill_rect` runs (zero texture/atlas overhead).
fn draw_bitmap_icon_16x16<B: RenderBackend>(
    painter: &mut StereoPainter<'_, B>,
    bits: &[u8; 32],
    cx: f32,
    cy: f32,
    pitch: f32,
    luma_val: u8,
    alpha: u8,
) {
    let side = (TOAST_ICON_GRID as f32) * pitch;
    let origin_x = cx - side * 0.5;
    let origin_y = cy - side * 0.5;

    for y in 0..TOAST_ICON_GRID {
        let row_bits = u16::from_be_bytes([bits[y * 2], bits[y * 2 + 1]]);
        if row_bits == 0 {
            continue;
        }
        let ry = origin_y + (y as f32) * pitch;
        let mut x = 0usize;
        while x < TOAST_ICON_GRID {
            while x < TOAST_ICON_GRID && (row_bits & (0x8000u16 >> x)) == 0 {
                x += 1;
            }
            if x >= TOAST_ICON_GRID {
                break;
            }
            let x0 = x;
            while x < TOAST_ICON_GRID && (row_bits & (0x8000u16 >> x)) != 0 {
                x += 1;
            }
            let run_rect = RectF::new(
                origin_x + (x0 as f32) * pitch,
                ry,
                ((x - x0) as f32) * pitch,
                pitch,
            );
            painter.fill_rect(run_rect, 0.0, luma_val, alpha);
        }
    }
}
