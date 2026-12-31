//! Gli occhiali sul PC: le stesse app e la stessa shell, con un disegnatore a pixel ([`SoftBackend`]) al posto del chip.

pub mod app_set;
pub mod mic_reference;
pub mod png_out;
pub mod scenes;
pub mod soft_backend;

#[cfg(test)]
mod tests;

pub use app_set::IoLocalAppSet;
pub use scenes::{FRAME_DT_S, render_mono, warmup_frames};
pub use soft_backend::{CANVAS_H, CANVAS_W, LoadedFont, SoftBackend};
