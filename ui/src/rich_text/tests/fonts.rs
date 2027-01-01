use super::helpers::*;
use crate::rich_text::*;

use flo_ui_messages::shapes::*;
use flo_draw::canvas::*;
use flo_rope::{Rope, RopeMut};

use std::sync::{Arc, Mutex};

#[test]
fn test_font_setup_is_taken_once() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("Hello");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);

    // The font setup is not included in the drawing (it's taken separately)
    let mut drawing = vec![];
    cache.draw(&mut drawing, UiPoint(0.0, 0.0), None);
    assert!(!drawing.iter().any(|draw| matches!(draw, Draw::Font(_, FontOp::UseFontDefinition(_)))));

    // Taking the setup removes it from the cache (the caller is assumed to perform these actions next)
    let first_setup = cache.fonts.lock().unwrap().take_pending_setup();
    assert!(first_setup.iter().any(|draw| matches!(draw, Draw::Font(_, FontOp::UseFontDefinition(_)))));

    let second_setup = cache.fonts.lock().unwrap().take_pending_setup();
    assert!(second_setup.is_empty());
}

#[test]
fn test_font_release_and_reuse() {
    let fonts = Arc::new(Mutex::new(RichTextFontCache::new(NamespaceId::new())));
    let face = CanvasFontFace::from_slice(include_bytes!("../../../test_data/Lato-Regular.ttf"));

    // Claim the font, then release the claim
    let font_id = {
        let mut font_cache = fonts.lock().unwrap();

        let font   = font_cache.add_font(FontSpec::from("Lato"), Arc::clone(&face)).unwrap();
        let id     = font.id();
        font_cache.release(&font);

        id
    };

    // The ID should be made available for re-use once the claim has been released
    {
        let mut font_cache = fonts.lock().unwrap();

        let font = font_cache.add_font(FontSpec::from("Lato"), face).unwrap();
        assert_eq!(font.id(), font_id);
    }
}

#[test]
fn test_relayout_and_drop_release_fonts() {
    let fonts = Arc::new(Mutex::new(RichTextFontCache::new(NamespaceId::new())));

    // Register the Lato font (this claim is held for the duration of the test, so the layout can
    // re-use it without needing to load a font from the system)
    {
        let mut font_cache = fonts.lock().unwrap();

        let face = CanvasFontFace::from_slice(include_bytes!("../../../test_data/Lato-Regular.ttf"));
        font_cache.add_font(FontSpec::from("Lato"), face).unwrap();
    }

    let mut cache = RichTextLayoutCache::new(Arc::clone(&fonts));

    let mut rope = test_rope("Hello");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    // Laying out claims the font and produces glyphs
    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 1);
    assert!(cache.lines[0].runs[0].glyphs.len() > 0);

    // Re-laying out releases the previous claims and claims them again
    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 1);

    // Dropping the cache releases its claims
    drop(cache);
}