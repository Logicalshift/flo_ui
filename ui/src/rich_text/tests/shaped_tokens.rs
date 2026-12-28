use super::helpers::*;

use crate::rich_text::*;
use crate::rich_text::text_tokenizer::layout_token;

use flo_draw::canvas::*;
use flo_rope::{Rope, RopeMut};

///
/// Loads the Lato font from a new font cache
///
fn lato_font() -> LoadedFont {
    let mut fonts = RichTextFontCache::new(NamespaceId::new());
    let face      = CanvasFontFace::from_slice(include_bytes!("../../../test_data/Lato-Regular.ttf"));

    fonts.add_font(FontSpec::from("Lato"), face).unwrap()
}

///
/// Shapes a token directly with flo_draw, bypassing the cache
///
fn uncached_shape(font: &LoadedFont, text: &str, em_size: f32) -> (Vec<GlyphPosition>, f32) {
    let mut layout = CanvasFontLineLayout::with_font_face(font.face(), em_size);
    layout.add_text(text);

    let width = layout.measure().pos.0 as f32;
    (layout.to_glyphs(), width)
}

fn assert_same_shape(actual: &(Vec<GlyphPosition>, f32), expected: &(Vec<GlyphPosition>, f32)) {
    assert_eq!(actual.1, expected.1);
    assert_eq!(actual.0.len(), expected.0.len());

    for (actual, expected) in actual.0.iter().zip(expected.0.iter()) {
        assert_eq!(actual.id, expected.id);
        assert_eq!(actual.location, expected.location);
        assert_eq!(actual.em_size, expected.em_size);
    }
}

#[test]
fn test_cached_token_matches_uncached_shape() {
    let font     = lato_font();
    let expected = uncached_shape(&font, "Hello", 18.0);

    // The first call shapes the token, the second is served from the cache: both should match flo_draw
    let first  = layout_token(&font, "Hello", 18.0);
    let second = layout_token(&font, "Hello", 18.0);

    assert_same_shape(&first, &expected);
    assert_same_shape(&second, &expected);
    assert_eq!(font.shaped_tokens().len(), 1);
}

#[test]
fn test_token_cache_is_keyed_by_em_size() {
    let font = lato_font();

    let small = layout_token(&font, "Hello", 12.0);
    let large = layout_token(&font, "Hello", 24.0);

    assert_same_shape(&small, &uncached_shape(&font, "Hello", 12.0));
    assert_same_shape(&large, &uncached_shape(&font, "Hello", 24.0));
    assert!(large.1 > small.1);
    assert_eq!(font.shaped_tokens().len(), 2);
}

#[test]
fn test_long_tokens_are_not_cached() {
    let font = lato_font();
    let long = "x".repeat(200);

    let shaped = layout_token(&font, &long, 18.0);

    assert_same_shape(&shaped, &uncached_shape(&font, &long, 18.0));
    assert_eq!(font.shaped_tokens().len(), 0);
}

#[test]
fn test_token_cache_is_shared_by_font_clones() {
    let font  = lato_font();
    let clone = font.clone();

    layout_token(&font, "Hello", 18.0);

    assert_eq!(clone.shaped_tokens().len(), 1);
}

#[test]
fn test_layout_reuses_shaped_words() {
    let mut cache = test_layout_cache();

    // 'the' and the space between the words repeat, so only the distinct tokens are shaped
    let mut rope = test_rope("the cat the dog the end");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);

    let font = cache.fonts.lock().unwrap().font(&FontSpec::from("Lato")).unwrap();

    // Distinct tokens: 'the', ' ', 'cat', 'dog', 'end'
    assert_eq!(font.shaped_tokens().len(), 5);
}
