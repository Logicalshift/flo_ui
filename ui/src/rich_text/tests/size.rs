use super::helpers::*;

use flo_ui_messages::shapes::*;
use flo_draw::canvas::*;
use flo_rope::{Rope, RopeAction, RopeMut};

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

    let bounds                  = glyph_origin_bounds(&cache);
    let UiSize(width, height)   = cache.size();
    let (width, height)         = (width as f32, height as f32);

    assert!(bounds.min_x >= -0.01, "glyph drawn left of the layout (min_x = {}, size = {:?})", bounds.min_x, cache.size());
    assert!(bounds.max_x <= width + 0.01, "glyph drawn beyond the reported width (max_x = {}, size = {:?})", bounds.max_x, cache.size());
    assert!(bounds.min_y >= -height - 0.01, "glyph drawn below the layout (min_y = {}, size = {:?})", bounds.min_y, cache.size());
    assert!(bounds.max_y <= 0.01, "glyph drawn above the layout (max_y = {}, size = {:?})", bounds.max_y, cache.size());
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

    let bounds              = glyph_origin_bounds(&cache);
    let UiSize(width, _)    = cache.size();
    let width               = width as f32;

    // The glyphs are shifted towards the right edge of the layout, so they should still be covered by
    // the reported size (the bug is that the reported width is only the measured text width).
    assert!(bounds.max_x <= width + 0.01, "glyph drawn beyond the reported width (max_x = {}, size = {:?})", bounds.max_x, cache.size());
    assert!(bounds.min_x >= -0.01, "glyph drawn left of the layout (min_x = {}, size = {:?})", bounds.min_x, cache.size());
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

    let bounds              = glyph_origin_bounds(&cache);
    let UiSize(width, _)    = cache.size();
    let width               = width as f32;

    assert!(bounds.max_x <= width + 0.01, "glyph drawn beyond the reported width (max_x = {}, size = {:?})", bounds.max_x, cache.size());
    assert!(bounds.min_x >= -0.01, "glyph drawn left of the layout (min_x = {}, size = {:?})", bounds.min_x, cache.size());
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

///
/// The cached size must stay correct when an edit replaces the widest line but leaves the lines before it
/// intact (the bookkeeping re-uses the previous maximum width unless the widest line was in the replaced part).
///
#[test]
fn test_size_after_editing_widest_line() {
    // Four lines of differing widths, with the widest in the middle ('WIDEST LINE HERE')
    let mut rope = test_rope("a\nbb\nWIDEST LINE HERE\nd");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    let mut cache = test_layout_cache();
    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 4);

    let widest_before = cache.size().0;

    // Replace the widest line with something short, so the widest line is removed from the layout
    // ('WIDEST LINE HERE' is at cells 5..21)
    let action = RopeAction::Replace(5..21, b"W".to_vec());
    cache.apply_action(std::iter::once(action.clone()));

    // The reported width must have shrunk, and must match a full re-layout of the edited rope exactly
    assert!(cache.size().0 < widest_before);

    rope.edit(action);

    let mut full = test_layout_cache();
    full.layout(&rope, 1000.0, 18.0);

    assert_eq!(cache.size(), full.size());
    assert_eq!(cache.lines.len(), full.lines.len());

    for (incremental, expected) in cache.lines.iter().zip(full.lines.iter()) {
        assert_eq!(incremental.range, expected.range);
        assert_eq!(incremental.width, expected.width);
        assert_eq!(incremental.height, expected.height);
        assert_eq!(incremental.height_so_far, expected.height_so_far);
    }
}

///
/// Appending at the end (including after a trailing newline, which leaves a final empty line with no position)
/// must still find the right place to re-lay out from.
///
#[test]
fn test_size_after_appending_after_trailing_newline() {
    let mut rope = test_rope("one\ntwo\n");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    let mut cache = test_layout_cache();
    cache.layout(&rope, 1000.0, 18.0);

    // The trailing newline leaves an empty final line
    assert_eq!(cache.lines.last().map(|line| line.range.clone()), Some(0..0));

    let action = RopeAction::Replace(rope.len()..rope.len(), b"three".to_vec());
    cache.apply_action(std::iter::once(action.clone()));

    rope.edit(action);

    let mut full = test_layout_cache();
    full.layout(&rope, 1000.0, 18.0);

    assert_eq!(cache.size(), full.size());
    assert_eq!(cache.lines.len(), full.lines.len());

    for (incremental, expected) in cache.lines.iter().zip(full.lines.iter()) {
        assert_eq!(incremental.range, expected.range);
        assert_eq!(incremental.width, expected.width);
        assert_eq!(incremental.height, expected.height);
        assert_eq!(incremental.height_so_far, expected.height_so_far);
    }
}