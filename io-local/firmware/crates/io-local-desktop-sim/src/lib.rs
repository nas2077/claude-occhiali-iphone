//! Host PC software [`io_local_ui::RenderBackend`] rasterizer, full 5-app [`IoLocalAppSet`],
//! deterministic 15-screen waveguide PNG & animation filmstrip dumper, live interactive 60 fps
//! browser simulator (`--serve`), and end-to-end OS integration & regression tests for
//! **io-local**.

pub mod app_set;
pub mod live_server;
pub mod mic_reference;
pub mod png_out;
pub mod scenes;
pub mod soft_backend;

#[cfg(test)]
mod tests;

pub use app_set::IoLocalAppSet;
pub use live_server::{
    DEFAULT_LIVE_PORT, HttpResponse, LiveSimulator, load_live_backend, serve_live_simulator,
};
pub use scenes::{FRAME_DT_S, SceneReport, dump_all_scenes, render_mono, warmup_frames};
pub use soft_backend::{CANVAS_H, CANVAS_W, LoadedFont, SoftBackend};
