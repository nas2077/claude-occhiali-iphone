//! Writes `creator/src/font.mjs`: the plain letters at the three text sizes of the glasses, made
//! with the firmware's own letter code, so the creator's preview has the same pixels and widths.
//!
//!     cargo run --offline --release -- <SourceHanSansCN_Regular.ttf> ../../src/font.mjs
//!
//! For each size and each character from space to `~` and from U+00C0 to U+00FF: width, height, left bearing and top
//! bearing (one byte each, the bearings signed), then width x height bytes of coverage.

use io_local_font::{MAX_GLYPH_DIM, RasterScratch, TtfFont, rasterize_glyph};

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(data: &[u8]) -> String {
    let mut out = String::new();
    for part in data.chunks(3) {
        let n = (part[0] as u32) << 16 | (*part.get(1).unwrap_or(&0) as u32) << 8 | *part.get(2).unwrap_or(&0) as u32;
        for at in 0..4 {
            out.push(if at <= part.len() { LETTERS[(n >> (18 - 6 * at)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (from, to) = (args.next().expect("the font file"), args.next().expect("the file to write"));
    let file = std::fs::read(from).expect("the font file could not be read");
    let data: &[u8] = &file;
    let font = TtfFont::parse(data).expect("not a TrueType font");
    let letters = || (32..127u32).chain(0xC0..=0xFF).map(|ch| char::from_u32(ch).unwrap());
    let glyph = |ch: char| font.glyph_id(data, ch).expect("a plain letter is missing");
    let advances: Vec<String> = letters().map(|ch| font.hmetrics(data, glyph(ch)).0.to_string()).collect();
    let mut text = format!(
        "// Made by creator/tools/glyphs from Source Han Sans CN Regular, the font of the glasses.\n// Copyright 2014-2021 Adobe, SIL Open Font License 1.1. Do not edit by hand.\nexport const FONT = {{\n  unitsPerEm: {}, ascent: {}, descent: {},\n  // The width of each character from space to ~ and U+00C0 to U+00FF, in font units.\n  advances: [{}],\n  // Width, height, left, top, then the coverage of each pixel, for the same characters.\n  glyphs: {{\n",
        font.units_per_em, font.ascent, font.descent, advances.join(",")
    );
    let mut scratch = Box::new(RasterScratch::new());
    for size in [16u8, 19, 22] {
        let mut bytes = Vec::new();
        for ch in letters() {
            let mut bitmap = [0u8; MAX_GLYPH_DIM * MAX_GLYPH_DIM];
            let m = rasterize_glyph(&font, data, glyph(ch), size as f32, MAX_GLYPH_DIM, MAX_GLYPH_DIM, &mut scratch, &mut bitmap, MAX_GLYPH_DIM);
            bytes.extend([m.width as u8, m.height as u8, m.bearing_x as i8 as u8, m.bearing_y as i8 as u8]);
            for row in 0..m.height as usize {
                bytes.extend(&bitmap[row * MAX_GLYPH_DIM..][..m.width as usize]);
            }
        }
        text += &format!("    {size}: \"{}\",\n", base64(&bytes));
    }
    std::fs::write(to, text + "  },\n};\n").expect("the file could not be written");
}
