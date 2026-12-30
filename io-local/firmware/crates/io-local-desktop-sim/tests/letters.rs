//! The common letters got ready between frames: drawn as a frame would draw them, in cells
//! nothing was in, and without the page being drawn again for it.

use io_local_desktop_sim::LoadedFont;
use io_local_desktop_sim::soft_backend::load_ttf_from_path;
use io_local_font::{GlyphAtlas, TtfFont};
use io_local_ui::warm::{COUNT, WarmUp};

/// The font the tests are told to use; without one there is nothing to look at.
fn font() -> Option<LoadedFont> {
    let path = std::env::var_os("IO_LOCAL_TEST_FONT")?;
    Some(load_ttf_from_path(path.as_ref()).unwrap())
}

#[test]
fn common_letters_are_got_ready_as_a_frame_draws_them_and_throw_nothing_out() {
    let Some(font) = font() else { return };
    let bytes = font.data.as_slice();
    let ttf = TtfFont::parse(bytes).unwrap();
    let mut atlas = Box::new(GlyphAtlas::<512, 512, 512>::new());
    atlas.set_max_misses_per_frame(2);
    atlas.begin_frame();
    for ch in ['A', 'b', 'c'] {
        atlas.get_or_rasterize(Some(&ttf), Some(bytes), ch, 19);
    }
    // The frame owes a letter. Getting others ready neither pays that nor adds to it.
    assert!(atlas.has_deferred_misses());
    assert_eq!(atlas.frame_new_glyphs().0, 2);
    let mut warm = WarmUp::new();
    while let Some((ch, size)) = warm.take() {
        assert!(atlas.warm(Some(&ttf), Some(bytes), ch, size), "{ch} at {size}");
    }
    assert!(atlas.has_deferred_misses());
    assert_eq!((atlas.frame_new_glyphs().0, atlas.evictions()), (2, 0));
    atlas.begin_frame();
    assert!(!atlas.has_deferred_misses());

    // Now every one is there, and the same as drawn in a frame.
    let made = atlas.cache_misses();
    assert_eq!(made, COUNT as u32);
    let mut plain = Box::new(GlyphAtlas::<512, 512, 512>::new());
    let mut warm = WarmUp::new();
    while let Some((ch, size)) = warm.take() {
        let ready = atlas.get_or_rasterize(Some(&ttf), Some(bytes), ch, size);
        let fresh = plain.get_or_rasterize(Some(&ttf), Some(bytes), ch, size);
        assert_eq!((ready.w, ready.h, ready.bearing_x, ready.bearing_y, ready.advance_x), (fresh.w, fresh.h, fresh.bearing_x, fresh.bearing_y, fresh.advance_x));
        for row in 0..ready.h as usize {
            let line = |atlas: &GlyphAtlas<512, 512, 512>, x: u16, y: u16| atlas.pixels()[(y as usize + row) * 512 + x as usize..][..ready.w as usize].to_vec();
            assert_eq!(line(&atlas, ready.atlas_x, ready.atlas_y), line(&plain, fresh.atlas_x, fresh.atlas_y), "{ch} at {size}");
        }
    }
    assert_eq!((atlas.cache_misses(), atlas.evictions()), (made, 0));
}

#[test]
fn letters_already_drawn_are_never_thrown_out_for_ones_that_may_be_wanted() {
    let Some(font) = font() else { return };
    let bytes = font.data.as_slice();
    let ttf = TtfFont::parse(bytes).unwrap();
    let mut atlas = Box::new(GlyphAtlas::<512, 512, 512>::new());
    atlas.begin_frame();
    for size in [13, 15, 17] {
        for ch in '!'..='~' {
            atlas.get_or_rasterize(Some(&ttf), Some(bytes), ch, size);
        }
    }
    let mut warm = WarmUp::new();
    let mut ready = 0;
    while let Some((ch, size)) = warm.take() {
        if !atlas.warm(Some(&ttf), Some(bytes), ch, size) {
            break;
        }
        ready += 1;
    }
    assert_eq!((ready, atlas.evictions()), (9, 0), "315 cells, 282 in use, 24 left empty");
    atlas.get_or_rasterize(Some(&ttf), Some(bytes), 'a', 13);
    assert_eq!(atlas.cache_misses(), 282 + 9);
}

#[test]
fn no_two_ascii_letters_share_a_place_for_their_width() {
    use io_local_font::FontData;
    use std::cell::Cell;
    struct Counted<'a>(&'a [u8], Cell<u32>);
    impl FontData for Counted<'_> {
        fn len(&self) -> usize {
            self.0.len()
        }
        fn read_at(&self, offset: usize, out: &mut [u8]) -> usize {
            self.1.set(self.1.get() + 1);
            self.0.read_at(offset, out)
        }
    }
    let Some(font) = font() else { return };
    let ttf = TtfFont::parse(font.data.as_slice()).unwrap();
    let data = Counted(font.data.as_slice(), Cell::new(0));
    let atlas = Box::new(GlyphAtlas::<512, 512, 512>::new());
    let all: String = (' '..='~').collect();
    let first = atlas.measure_line_font(0, Some(&ttf), Some(&data), &all, 19);
    assert!(data.1.replace(0) > 0);
    assert_eq!(atlas.measure_line_font(0, Some(&ttf), Some(&data), &all, 19), first);
    assert_eq!(data.1.get(), 0, "the font is not read again for a line measured before");
}
