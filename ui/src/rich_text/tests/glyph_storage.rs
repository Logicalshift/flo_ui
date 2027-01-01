use super::helpers::*;

use crate::messages::UiPoint;
use crate::rich_text::*;
use crate::rich_text::layout_lines::{LineLayoutState, RichTextLayoutLine, RichTextLayoutRun, RunGlyph};

use flo_draw::canvas::*;
use flo_rope::{Rope, RopeMut};

use std::sync::*;

///
/// Loads the Lato font from a new font cache
///
fn lato_font() -> LoadedFont {
    let mut fonts = RichTextFontCache::new(NamespaceId::new());
    let face      = CanvasFontFace::from_slice(include_bytes!("../../../test_data/Lato-Regular.ttf"));

    fonts.add_font(FontSpec::from("Lato"), face).unwrap()
}

///
/// Shapes some text with flo_draw directly
///
fn shape(text: &str, em_size: f32) -> Vec<GlyphPosition> {
    let face       = CanvasFontFace::from_slice(include_bytes!("../../../test_data/Lato-Regular.ttf"));
    let mut layout = CanvasFontLineLayout::with_font_face(&face, em_size);
    layout.add_text(text);
    layout.to_glyphs()
}

///
/// Returns the glyphs that a drawing renders
///
fn drawn_glyphs(drawing: &[Draw]) -> Vec<GlyphPosition> {
    drawing.iter().flat_map(|draw| match draw {
        Draw::Font(_, FontOp::DrawGlyphs(glyphs)) => glyphs.clone(),
        _                                          => vec![],
    }).collect()
}

#[test]
fn test_layout_storage_is_compact() {
    assert_eq!(std::mem::size_of::<RunGlyph>(), 8);
    assert_eq!(std::mem::size_of::<RichTextLayoutRun>(), 40);
    // The content width lets measurement stop at the requested range rather than walk the whole line
    assert_eq!(std::mem::size_of::<RichTextLayoutLine>(), 56);
}

#[test]
fn test_run_colour_is_shared_with_the_rope() {
    let mut cache = test_layout_cache();

    let attribute = lato_attribute((0.2, 0.4, 0.6, 1.0));
    let mut rope  = test_rope("Hello");
    rope.set_attributes(0..rope.len(), attribute.clone());
    cache.layout(&rope, 1000.0, 18.0);

    // The run refers to the colour in the attribute rather than storing its own copy
    assert!(Arc::ptr_eq(&cache.lines[0].runs[0].color, &attribute.color));
}

#[test]
fn test_equal_colours_from_different_attributes_share_a_run() {
    let mut cache = test_layout_cache();

    // Two attributes with the same font and colour (separately allocated) that differ in another way, so the rope
    // keeps them apart (a line's alignment comes from its start, so the second one doesn't change the layout)
    let first      = lato_attribute((0.2, 0.4, 0.6, 1.0));
    let mut second = lato_attribute((0.2, 0.4, 0.6, 1.0));
    let mut layout = crate::messages::LineLayout::default();
    layout.text_alignment = TextAlignment::Right;
    second.line_layout    = Arc::new(layout);

    let mut rope = test_rope("Hello world");
    rope.set_attributes(0..6, first);
    rope.set_attributes(6..11, second);
    assert_eq!(rope.read_attributes(0).1, 0..6, "the rope should keep the two attributes apart");

    cache.layout(&rope, 1000.0, 18.0);

    assert_eq!(cache.lines[0].runs.len(), 1);
}

#[test]
fn test_drawn_glyphs_match_the_shaper() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("Hello");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    cache.layout(&rope, 1000.0, 18.0);

    let mut drawing = vec![];
    cache.draw(&mut drawing, UiPoint(10.0, 20.0), None);

    let drawn    = drawn_glyphs(&drawing);
    let expected = shape("Hello", 18.0);
    let baseline = 20.0 + cache.lines[0].baseline;

    // The glyphs are drawn with the shaper's IDs and x positions (moved by the origin), on the line's baseline and at the
    // layout's em size
    assert_eq!(drawn.len(), expected.len());
    for (drawn, expected) in drawn.iter().zip(expected.iter()) {
        assert_eq!(drawn.id, expected.id);
        assert_eq!(drawn.location.0, expected.location.0 + 10.0);
        assert_eq!(drawn.location.1, baseline);
        assert_eq!(drawn.em_size, 18.0);
    }
}

#[test]
fn test_runs_without_vertical_offsets_dont_store_them() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("Hello, world\nSecond line");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    cache.layout(&rope, 1000.0, 18.0);

    assert!(cache.lines.iter().all(|line| line.runs.iter().all(|run| run.y_offsets.is_none())));
}

#[test]
fn test_vertical_offsets_are_kept_when_runs_merge() {
    let font     = lato_font();
    let color    = Arc::new(Color::Rgba(0.0, 0.0, 0.0, 1.0));
    let mut line = LineLayoutState::new();

    let glyph = |id: u16, x: f32| RunGlyph { x, id };

    // The first token is on the baseline, the second has a glyph that the shaper moved upwards, and the third is on
    // the baseline again: they share a font and colour, so they all end up in the same run
    line.add_glyphs(&[glyph(1, 0.0), glyph(2, 5.0)], None, &font, &color, TextAlignment::Left, 0..2, 18.0);
    line.x_pos += 10.0;
    line.add_glyphs(&[glyph(3, 0.0), glyph(4, 2.0)], Some(&[0.0, 4.5]), &font, &color, TextAlignment::Left, 2..4, 18.0);
    line.x_pos += 10.0;
    line.add_glyphs(&[glyph(5, 0.0)], None, &font, &color, TextAlignment::Left, 4..5, 18.0);

    let line = line.finish(1000.0, 18.0);

    assert_eq!(line.runs.len(), 1);
    let run = &line.runs[0];

    assert_eq!(&run.glyphs[..], &[
        RunGlyph { x: 0.0,  id: 1 },
        RunGlyph { x: 5.0,  id: 2 },
        RunGlyph { x: 10.0, id: 3 },
        RunGlyph { x: 12.0, id: 4 },
        RunGlyph { x: 20.0, id: 5 },
    ][..]);
    assert_eq!(run.y_offsets.as_deref().map(Vec::as_slice), Some(&[0.0, 0.0, 0.0, 4.5, 0.0][..]));
}

#[test]
fn test_vertical_offsets_are_drawn() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("Hi");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    cache.layout(&rope, 1000.0, 18.0);

    // Move the second glyph up, as the shaper might for a positioned mark
    cache.lines[0].runs[0].y_offsets = Some(Box::new(vec![0.0, 3.0]));

    let mut drawing = vec![];
    cache.draw(&mut drawing, UiPoint(0.0, 0.0), None);

    let drawn = drawn_glyphs(&drawing);
    assert_eq!(drawn.len(), 2);
    assert_eq!(drawn[1].location.1, drawn[0].location.1 + 3.0);
}
