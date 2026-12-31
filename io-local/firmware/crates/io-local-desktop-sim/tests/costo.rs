//! Quanto lavoro costa un fotogramma, pagina per pagina, col disegnatore del chip vero: tempo del PC, che serve solo a
//! confrontare due versioni. `COSTO=1 cargo test --release -p io-local-desktop-sim --test costo -- --nocapture`.

use io_local_app_dashboard as dashboard;
use io_local_app_sdk::AppId;
use io_local_desktop_sim::IoLocalAppSet;
use io_local_font::GlyphAtlas;
use io_local_gpu::cmdbuf::{CommandBuffer, StereoTrack, TessConfig};
use io_local_gpu::{GPU_CMD_WORDS, GPU_GRAD_SLOTS, GPU_L8_STRIDE, GPU_VIEWPORT_H, GPU_VIEWPORT_W, Gpu25DRecorder, SurfaceDesc, TargetFormat};
use io_local_gpu_backend::{Gc265Backend, GpuMaskTextures};
use io_local_shell::{IoLocalShell, ShellInput};
use io_local_ui::StereoPainter;
use std::time::Instant;

struct Banco {
    shell: IoLocalShell,
    apps: IoLocalAppSet,
    cmd_buf: Box<CommandBuffer<GPU_CMD_WORDS>>,
    ramps: [[u8; 256]; GPU_GRAD_SLOTS],
    atlas: Box<GlyphAtlas<512, 448, 512>>,
    masks: Box<GpuMaskTextures>,
    foglio: Box<io_local_gpu_backend::FoglioLettere>,
    stereo: StereoTrack,
    ms: u32,
}

impl Banco {
    fn new() -> Self {
        dashboard::reset();
        let mut apps = IoLocalAppSet::new();
        let mut shell = IoLocalShell::new_active(&mut apps);
        let sys = shell.system_mut();
        (sys.ble_connected, sys.hour, sys.minute, sys.year, sys.month, sys.day, sys.weekday) = (true, 11, 24, 2026, 10, 14, 3);
        shell.set_home(AppId::Dashboard, &mut apps);
        let mut stereo = StereoTrack::new();
        stereo.reset(true);
        Self {
            shell,
            apps,
            cmd_buf: Box::new(CommandBuffer::new()),
            ramps: [[0u8; 256]; GPU_GRAD_SLOTS],
            atlas: Box::new(GlyphAtlas::new()),
            masks: Box::new(GpuMaskTextures::new_populated()),
            foglio: Box::new(io_local_gpu_backend::FoglioLettere::new()),
            stereo,
            ms: 10_000,
        }
    }

    /// Un fotogramma intero, tutti e due gli occhi. Dà i nanosecondi.
    fn fotogramma(&mut self) -> f64 {
        self.ms += 16;
        self.shell.set_now_ms(self.ms);
        let da = Instant::now();
        self.shell.tick(0.016, &mut self.apps);
        let _ = self.shell.needs_render(&self.apps);
        let tess = TessConfig::for_dimensions(GPU_VIEWPORT_W as u16, GPU_VIEWPORT_H as u16);
        let target = SurfaceDesc { bus_addr: 0x2110_0000, width: GPU_VIEWPORT_W as u16, height: GPU_VIEWPORT_H as u16, stride: GPU_L8_STRIDE as u32, format: TargetFormat::L8 };
        let addrs: [u32; GPU_GRAD_SLOTS] = core::array::from_fn(|at| 0x2113_0000 + at as u32 * 0x100);
        for eye in [1.0, -1.0] {
            let mut rec = Gpu25DRecorder::new(&mut self.cmd_buf, &mut self.ramps, addrs, target, tess).with_stereo_track(&mut self.stereo);
            rec.begin_frame(0.0, 0.0);
            {
                let mut backend: Gc265Backend<'_, '_, [u8], 512, 448, 512> =
                    Gc265Backend::new(&mut rec, &mut self.atlas, 0x2114_0000, self.masks.radial.source_desc(0x2118_0000), self.masks.edge_fade.source_desc(0x2118_1000)).with_lettere(&mut self.foglio, 0x2119_0000);
                io_local_ui::RenderBackend::clear(&mut backend, 0);
                self.shell.render_eye(&mut StereoPainter::new(&mut backend), eye, &mut self.apps);
            }
            let _ = rec.finish_commands();
        }
        self.shell.finish_frame(&self.apps);
        let _ = self.shell.drain_outbound();
        da.elapsed().as_nanos() as f64
    }

    /// Il fotogramma di mezzo e uno dei più lenti, girando forte la rotella o stando fermi.
    fn misura(&mut self, nome: &str, gira: bool) {
        for _ in 0..200 {
            self.fotogramma();
        }
        let mut tempi: Vec<f64> = (0..4_000)
            .map(|n| {
                if gira && n % 3 == 0 {
                    self.shell.handle_input(ShellInput::CrownRotate(if n / 60 % 2 == 0 { 1 } else { -1 }), &mut self.apps);
                }
                self.fotogramma() / 1000.0
            })
            .collect();
        tempi.sort_by(f64::total_cmp);
        println!("{nome:<28} mezzo {:7.1} us   lento {:7.1} us   {} parole", tempi[2_000], tempi[3_880], self.cmd_buf.len_words());
    }
}

#[test]
fn quanto_costa_un_fotogramma() {
    if std::env::var("COSTO").is_err() {
        return;
    }
    let mut b = Banco::new();
    dashboard::update_feed(dashboard::FIELD_WEATHER, "18\u{b0}C Clear".as_bytes());
    dashboard::update_feed(dashboard::FIELD_AGENDA, b"690 750 - Dentista\n840 900 - Riunione sul progetto\n990 1020 - Palestra");
    for (n, cosa) in ["Chiamare la banca\x1foverdue 2h", "Prenotare il treno per Bologna\x1f", "Comprare il pane\x1f", "Ritirare il pacco\x1f"].iter().enumerate() {
        dashboard::update(dashboard::FIELD_TODO, n as u8, 4, 1, cosa.as_bytes());
    }
    b.misura("ora, fermi", false);
    b.misura("ora, girando", true);
    b.shell.open_menu(&mut b.apps);
    b.misura("menu, girando", true);
    b.shell.open_settings(&mut b.apps);
    b.misura("impostazioni, girando", true);
}
