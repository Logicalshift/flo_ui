use crate::rich_text::*;

use flo_ui_messages::rich_text::*;
use flo_draw::canvas::*;
use flo_rope::{Rope, RopeMut};

use std::sync::{Arc, Mutex};

///
/// Creates a layout cache with the Lato font registered (so that the tests don't depend on the system fonts)
///
pub(super) fn test_layout_cache() -> RichTextLayoutCache {
    let mut fonts = RichTextFontCache::new(NamespaceId::new());

    let face = CanvasFontFace::from_slice(include_bytes!("../../../test_data/Lato-Regular.ttf"));
    fonts.add_font(FontSpec::from("Lato"), face).unwrap();

    RichTextLayoutCache::new(Arc::new(Mutex::new(fonts)))
}

///
/// Creates a rich text rope with the given text
///
pub(super) fn test_rope(text: &str) -> RichText {
    RichText::from(text.bytes().collect::<Vec<u8>>())
}

///
/// Measures text directly with the Lato font used by the tests
///
pub(super) fn lato_text_width(text: &str, em_size: f32) -> f32 {
    let face = CanvasFontFace::from_slice(include_bytes!("../../../test_data/Lato-Regular.ttf"));
    measure_text(&face, text, em_size).pos.0 as f32
}

///
/// Creates a rich text attribute that uses the Lato font
///
pub(super) fn lato_attribute(color: (f32, f32, f32, f32)) -> RichTextAttribute {
    RichTextAttribute {
        font:           Arc::new(FontSpec::from("Lato")),
        color:          Arc::new(Color::Rgba(color.0, color.1, color.2, color.3)),
        line_layout:    Arc::new(LineLayout::default()),
        ..Default::default()
    }
}

///
/// Creates a rope containing the given text with a particular word-wrapping mode
///
pub(super) fn wrapping_rope(text: &str, word_wrapping: WordWrapping) -> RichText {
    let mut rope = test_rope(text);
    let mut attr = lato_attribute((0.0, 0.0, 0.0, 1.0));
    attr.word_wrapping = word_wrapping;
    rope.set_attributes(0..rope.len(), attr);

    rope
}

///
/// Creates a rope containing the given text that is aligned in the given way
///
pub(super) fn aligned_rope(text: &str, alignment: TextAlignment) -> RichText {
    let mut rope   = test_rope(text);
    let mut layout = LineLayout::default();
    layout.text_alignment = alignment;

    let mut attr = lato_attribute((0.0, 0.0, 0.0, 1.0));
    attr.line_layout = Arc::new(layout);
    rope.set_attributes(0..rope.len(), attr);

    rope
}

///
/// Computes line tops independently of the layout's running height totals by accumulating the line heights
///
pub(super) fn line_tops_from_heights(cache: &RichTextLayoutCache) -> Vec<f32> {
    let mut tops = Vec::with_capacity(cache.lines.len());
    let mut top  = 0.0;

    for index in 0..cache.lines.len() {
        if index > 0 {
            top -= cache.lines[index - 1].height;
        }
        tops.push(top);
    }

    tops
}

///
/// Computes the absolute baseline of each line
///
pub(super) fn absolute_baselines(cache: &RichTextLayoutCache) -> Vec<f32> {
    line_tops_from_heights(cache).into_iter()
        .zip(cache.lines.iter())
        .map(|(top, line)| top + line.baseline)
        .collect()
}

/// The bounds of the glyph origins in a laid out cache
pub(super) struct GlyphOriginBounds {
    pub(super) min_x: f32,
    pub(super) max_x: f32,
    pub(super) min_y: f32,
    pub(super) max_y: f32,
}

///
/// Computes the bounds of the glyph origins in a laid out cache
///
pub(super) fn glyph_origin_bounds(cache: &RichTextLayoutCache) -> GlyphOriginBounds {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    // Glyphs are stored relative to their line's baseline, so accumulate the line positions to get the
    // absolute position of each glyph
    for (line, top) in cache.lines.iter().zip(line_tops_from_heights(cache)) {
        let baseline = top + line.baseline;

        for run in &line.runs {
            for (glyph_idx, glyph) in run.glyphs.iter().enumerate() {
                min_x = min_x.min(glyph.x);
                max_x = max_x.max(glyph.x);
                min_y = min_y.min(run.y_offset(glyph_idx) + baseline);
                max_y = max_y.max(run.y_offset(glyph_idx) + baseline);
            }
        }
    }

    GlyphOriginBounds { min_x, max_x, min_y, max_y }
}

///
/// Picks a random cell for the random relayout test (mostly letters, with the occasional space or newline)
///
pub(super) fn random_cell(rand: &mut impl FnMut() -> usize) -> u8 {
    match rand() % 10 {
        0 => b' ',
        1 => b'\n',
        _ => b'a' + (rand() % 26) as u8,
    }
}

///
/// Asserts that two layouts are identical (used to check that an incremental update matches a full re-layout)
///
pub(super) fn assert_layouts_match(actual: &RichTextLayoutCache, expected: &RichTextLayoutCache, context: &str) {
    assert_eq!(actual.lines.len(), expected.lines.len(), "{}", context);
    assert_eq!(actual.size(), expected.size(), "{}", context);

    for (actual, expected) in actual.lines.iter().zip(expected.lines.iter()) {
        assert_eq!(actual.range, expected.range, "{}", context);
        assert_eq!(actual.paragraph_start, expected.paragraph_start, "{}", context);
        assert_eq!(actual.baseline, expected.baseline, "{}", context);
        assert_eq!(actual.width, expected.width, "{}", context);
        assert_eq!(actual.content_width, expected.content_width, "{}", context);
        assert_eq!(actual.height, expected.height, "{}", context);
        assert_eq!(actual.height_so_far, expected.height_so_far, "{}", context);
        assert_eq!(actual.displays_soft_hyphen, expected.displays_soft_hyphen, "{}", context);
        assert_eq!(actual.runs.len(), expected.runs.len(), "{}", context);

        for (actual_run, expected_run) in actual.runs.iter().zip(expected.runs.iter()) {
            assert_eq!(actual_run.font, expected_run.font, "{}", context);
            assert_eq!(actual_run.color, expected_run.color, "{}", context);
            assert_eq!(actual_run.glyphs, expected_run.glyphs, "{}", context);
            assert_eq!(actual_run.y_offsets, expected_run.y_offsets, "{}", context);
        }
    }
}