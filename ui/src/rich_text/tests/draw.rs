use super::helpers::*;

use crate::messages::{RichText, UiPoint, UiRect, UiSize};
use crate::rich_text::RichTextLayoutCache;

use flo_draw::canvas::*;
use flo_rope::{Rope, RopeMut};

///
/// Builds a rope with one line per entry, all using the same attribute
///
fn multiline_rope(lines: &[&str]) -> RichText {
    let text = lines.join("\n");
    let mut rope = test_rope(&text);
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    rope
}

///
/// Computes line tops independently of `RichTextLayoutLine::top()` by following the same `y_offset` chain
/// that an unclipped draw uses
///
fn line_tops_from_offsets(cache: &RichTextLayoutCache) -> Vec<f32> {
    let mut top = 0.0;

    cache.lines.iter().map(|line| {
        top += line.y_offset;
        top
    }).collect()
}

///
/// Returns the glyph arrays emitted by a drawing, in drawing order
///
fn glyph_runs(drawing: &[Draw]) -> Vec<&[GlyphPosition]> {
    drawing.iter().filter_map(|draw| match draw {
        Draw::Font(_, FontOp::DrawGlyphs(glyphs)) if !glyphs.is_empty() => Some(glyphs.as_slice()),
        _ => None,
    }).collect()
}

#[test]
fn test_draw_region_culls_using_actual_line_bounds() {
    let mut cache = test_layout_cache();
    let rope = multiline_rope(&["First", "Second", "Third", "Fourth", "Fifth"]);
    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 5);

    // Use the actual top of the third line, not `line.top()`: the latter is what the clipping implementation
    // uses internally, so using it here would make this test unable to detect a top/bottom mix-up.
    let tops = line_tops_from_offsets(&cache);
    let target = 2;
    // (UiRect's origin is its bottom edge, so the region starts at the line's bottom and extends up to its top)
    let height = cache.lines[target].height;
    let region = UiRect::new(
        UiPoint(0.0, (tops[target] - height) as f64),
        UiSize(1000.0, height as f64),
    );

    let mut all = vec![];
    cache.draw(&mut all, (0.0, 0.0), None);
    let all_runs = glyph_runs(&all);
    assert_eq!(all_runs.len(), 5);

    let mut clipped = vec![];
    cache.draw(&mut clipped, (0.0, 0.0), Some(region));
    let clipped_runs = glyph_runs(&clipped);

    // The target line overlaps the region and must be present. The first line is far above the region (much
    // farther than the one-pixel clipping allowance), so it must not be emitted.
    assert!(clipped_runs.iter().any(|glyphs| *glyphs == all_runs[target]),
        "the line overlapping the region was not drawn");
    assert!(!clipped_runs.iter().any(|glyphs| *glyphs == all_runs[0]),
        "a line entirely above the region was drawn");
}

#[test]
fn test_draw_region_preserves_positions_when_start_line_is_not_zero() {
    let mut cache = test_layout_cache();
    let rope = multiline_rope(&["First", "Second", "Third", "Fourth", "Fifth"]);
    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 5);

    // Target the last line so that clipping has to start after the first couple of lines. The region uses the
    // actual line top obtained from the y_offset chain, independently of the clipping implementation.
    let tops = line_tops_from_offsets(&cache);
    let target = 4;
    let height = cache.lines[target].height;
    let region = UiRect::new(
        UiPoint(0.0, (tops[target] - height) as f64),
        UiSize(1000.0, height as f64),
    );

    let mut all = vec![];
    cache.draw(&mut all, (0.0, 0.0), None);
    let all_runs = glyph_runs(&all);
    assert_eq!(all_runs.len(), 5);

    let mut clipped = vec![];
    cache.draw(&mut clipped, (0.0, 0.0), Some(region));
    let clipped_runs = glyph_runs(&clipped);

    // Clipping may include neighbouring lines, but it must not change any glyph's position. In particular, the
    // target line must be emitted exactly as it is in the unclipped drawing.
    assert!(clipped_runs.iter().any(|glyphs| *glyphs == all_runs[target]),
        "the target line was omitted or its glyphs were moved by clipping");

    for glyphs in clipped_runs {
        assert!(all_runs.iter().any(|expected| *expected == glyphs),
            "clipping emitted glyphs at a position that differs from the unclipped drawing");
    }
}
