#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]
//! Un fotogramma, da quello che c'è da mostrare ai comandi per il chip grafico.
//!
//! Sta in un crate suo per una ragione sola: il disegno è scritto per un disegnatore qualunque, e il compilatore lo prepara dove
//! quel disegnatore si sceglie. Dentro `io-local-firmware`, che è compilato il più piccolo possibile, diventava lento; qui è
//! compilato il più veloce possibile (`Cargo.toml`), e il resto resta piccolo.

pub mod app_set;

pub use app_set::IoLocalAppSet;
use io_local_font::{FontData, GlyphAtlas, TtfFont};

use io_local_gpu::{GPU_CMD_WORDS, Gpu25DRecorder, SourceDesc};
use io_local_gpu_backend::{FoglioLettere, Gc265Backend};
use io_local_shell::IoLocalShell;
use io_local_ui::StereoPainter;

/// Da dove si legge il carattere di riserva.
pub enum Caratteri {
    /// Tutto in memoria.
    Ram(&'static [u8]),
    /// Dal disco, un pezzo per volta.
    Disco(&'static dyn FontData),
}

impl Caratteri {
    /// Read at no cost: letters need not be got ready, nor new ones rationed so strictly.
    pub const fn in_ram(&self) -> bool {
        matches!(self, Self::Ram(_))
    }
}

impl FontData for Caratteri {
    #[inline]
    fn len(&self) -> usize {
        match self {
            Self::Ram(s) => s.len(),
            Self::Disco(src) => src.len(),
        }
    }

    #[inline]
    fn read_at(&self, offset: usize, out: &mut [u8]) -> usize {
        match self {
            Self::Ram(s) => s.read_at(offset, out),
            Self::Disco(src) => src.read_at(offset, out),
        }
    }
}

/// Le lettere e le sfumature già pronte per il chip, e dove le legge.
pub struct Pronte<'a> {
    pub atlas: &'a mut GlyphAtlas<512, 448, 512>,
    pub atlas_bus_addr: u32,
    pub lettere: &'a mut FoglioLettere,
    pub lettere_bus_addr: u32,
    pub radial_mask_src: SourceDesc,
    pub edge_fade_src: SourceDesc,
    pub icon_scratch: &'a mut io_local_gpu::PathBuf<{ io_local_gpu_backend::ICON_PATH_WORDS }>,
}

/// Disegna quello che vede un occhio. Vero se i comandi non ci stavano tutti.
#[inline(never)]
pub fn occhio(
    rec: &mut Gpu25DRecorder<'_, GPU_CMD_WORDS>,
    pronte: Pronte<'_>,
    semplice: u8,
    font: Option<&TtfFont>,
    caratteri: Option<&Caratteri>,
    shell: &mut IoLocalShell,
    apps: &mut IoLocalAppSet,
    eye_sign: f32,
) -> bool {
    let mut backend = Gc265Backend::new(rec, pronte.atlas, pronte.atlas_bus_addr, pronte.radial_mask_src, pronte.edge_fade_src)
        .with_icon_scratch(pronte.icon_scratch)
        .with_lettere(pronte.lettere, pronte.lettere_bus_addr)
        .with_semplice(semplice)
        .with_optional_font(font, caratteri);
    let mut painter = StereoPainter::new(&mut backend);
    shell.render_eye(&mut painter, eye_sign, apps);
    backend.had_overflow()
}
