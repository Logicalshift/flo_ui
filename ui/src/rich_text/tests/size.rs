use super::helpers::*;

use flo_draw::canvas::*;

///
/// `size()` must contain the glyphs that are actually drawn: callers use it to position, clip and
/// allocate space for the laid out text, so the drawn glyphs must fall inside the reported box.
///
/// This is the left-aligned control, where the reported width matches the drawn text.
///
#[test]
fn test_size_covers_rendered_glyphs_left_aligned() {
    let rope = aligned_rope("Hi", TextAlignment::Left);

    let mut cache = test_layout_cache();
    cache.layout(&rope, 1000.0, 18.0);

    let (min_x, max_x, min_y, max_y) = glyph_origin_bounds(&cache);
    let (width, height) = cache.size();

    assert!(min_x >= -0.01, "glyph drawn left of the layout (min_x = {}, size = {:?})", min_x, cache.size());
    assert!(max_x <= width + 0.01, "glyph drawn beyond the reported width (max_x = {}, size = {:?})", max_x, cache.size());
    assert!(min_y >= -height - 0.01, "glyph drawn below the layout (min_y = {}, size = {:?})", min_y, cache.size());
    assert!(max_y <= 0.01, "glyph drawn above the layout (max_y = {}, size = {:?})", max_y, cache.size());
}

///
/// `size()` currently reports the pre-alignment pen width (`LineLayoutState::x_pos`), not the extent of
/// the drawn glyphs. For right-aligned text the glyphs are shifted to the right edge of `max_width`, so
/// they end up far outside the reported `size()` (which stays at the measured text width).
///
#[test]
fn test_size_covers_rendered_glyphs_right_aligned() {
    let rope = aligned_rope("Hi", TextAlignment::Right);

    let mut cache = test_layout_cache();
    cache.layout(&rope, 1000.0, 18.0);

    let (min_x, max_x, _, _) = glyph_origin_bounds(&cache);
    let (width, _)           = cache.size();

    // The glyphs are shifted towards the right edge of the layout, so they should still be covered by
    // the reported size (the bug is that the reported width is only the measured text width).
    assert!(max_x <= width + 0.01, "glyph drawn beyond the reported width (max_x = {}, size = {:?})", max_x, cache.size());
    assert!(min_x >= -0.01, "glyph drawn left of the layout (min_x = {}, size = {:?})", min_x, cache.size());
}

///
/// As for the right-aligned case: centre-aligned glyphs are shifted by roughly half of `max_width`, which
/// puts them outside the reported `size()`.
///
#[test]
fn test_size_covers_rendered_glyphs_center_aligned() {
    let rope = aligned_rope("Hi", TextAlignment::Center);

    let mut cache = test_layout_cache();
    cache.layout(&rope, 1000.0, 18.0);

    let (min_x, max_x, _, _) = glyph_origin_bounds(&cache);
    let (width, _)           = cache.size();

    assert!(max_x <= width + 0.01, "glyph drawn beyond the reported width (max_x = {}, size = {:?})", max_x, cache.size());
    assert!(min_x >= -0.01, "glyph drawn left of the layout (min_x = {}, size = {:?})", min_x, cache.size());
}

///
/// An empty line (eg, one produced by a trailing newline) has no content, so it must report a width of 0
/// even when the alignment is right/centre (otherwise a lone empty line would inflate `size()` to
/// `max_width`).
///
#[test]
fn test_size_ignores_empty_lines_for_aligned_text() {
    let rope = aligned_rope("Hi\n", TextAlignment::Right);

    let mut cache = test_layout_cache();
    cache.layout(&rope, 1000.0, 18.0);

    assert_eq!(cache.lines.len(), 2);
    assert_eq!(cache.lines[1].range, 0..0);
    assert_eq!(cache.lines[1].width, 0.0);

    // The first (right-aligned) line still reports the width of the layout box
    assert_eq!(cache.lines[0].width, 1000.0);
}