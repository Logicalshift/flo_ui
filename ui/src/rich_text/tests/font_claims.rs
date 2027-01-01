use super::helpers::*;

use crate::messages::{LineLayout, RichTextAttribute};
use crate::rich_text::*;

use flo_draw::canvas::*;
use flo_rope::{Rope, RopeAction, RopeMut};

use std::collections::{HashMap};
use std::sync::{Arc, Mutex};

///
/// Creates a font cache with two fonts ('Lato' and 'Other', which use the same face but have different IDs), returning
/// the cache and the IDs of the two fonts
///
/// The font cache holds one claim on each font for as long as the test runs (from registering it).
///
fn two_fonts() -> (Arc<Mutex<RichTextFontCache>>, FontId, FontId) {
    let mut fonts = RichTextFontCache::new(NamespaceId::new());
    let face      = CanvasFontFace::from_slice(include_bytes!("../../../test_data/Lato-Regular.ttf"));

    let lato  = fonts.add_font(FontSpec::from("Lato"), face.clone()).unwrap().id();
    let other = fonts.add_font(FontSpec::from("Other"), face).unwrap().id();

    (Arc::new(Mutex::new(fonts)), lato, other)
}

///
/// An attribute that uses the 'Other' font
///
fn other_attribute() -> RichTextAttribute {
    RichTextAttribute {
        font:           Arc::new(FontSpec::from("Other")),
        color:          Arc::new(Color::Rgba(0.0, 0.0, 0.0, 1.0)),
        line_layout:    Arc::new(LineLayout::default()),
        ..Default::default()
    }
}

///
/// The number of claims on a font in the font cache
///
fn claims(fonts: &Arc<Mutex<RichTextFontCache>>, font: FontId) -> usize {
    fonts.lock().unwrap().claim_count(font)
}

///
/// Checks that the run counts in a layout's font claims match the runs that are actually in the layout
///
fn assert_run_counts_match(cache: &RichTextLayoutCache, fonts: &[FontId]) {
    let mut actual: HashMap<FontId, usize> = HashMap::new();
    for line in cache.lines.iter() {
        for run in line.runs.iter() {
            *actual.entry(run.font).or_insert(0) += 1;
        }
    }

    for font in fonts {
        assert_eq!(cache.font_claims.run_count(*font), actual.get(font).copied().unwrap_or(0), "run count for font {:?}", font);
    }
}

#[test]
fn test_one_claim_per_font_however_many_runs_use_it() {
    let (fonts, lato, _) = two_fonts();
    let mut cache        = RichTextLayoutCache::new(Arc::clone(&fonts));

    // Every other word is a different colour, so there's a run (and an attribute range) for every word
    let text     = "one two three four five six seven eight nine ten";
    let mut rope = test_rope(text);
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    let mut pos = 0;
    for (idx, word) in text.split(' ').enumerate() {
        if idx % 2 == 1 {
            rope.set_attributes(pos..pos + word.len(), lato_attribute((1.0, 0.0, 0.0, 1.0)));
        }
        pos += word.len() + 1;
    }

    cache.layout(&rope, 1000.0, 18.0);

    // The layout holds a single claim on the font (on top of the one from registering it), however many runs use it
    assert!(cache.lines[0].runs.len() >= 10);
    assert_eq!(claims(&fonts, lato), 2);
    assert_run_counts_match(&cache, &[lato]);
}

#[test]
fn test_font_is_released_when_an_edit_stops_using_it() {
    let (fonts, lato, other) = two_fonts();
    let mut cache            = RichTextLayoutCache::new(Arc::clone(&fonts));

    let mut rope = test_rope("Hello world");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    rope.set_attributes(6..11, other_attribute());

    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(claims(&fonts, other), 2);

    // Deleting the only text in the 'Other' font releases the layout's claim on it
    cache.apply_action(std::iter::once(RopeAction::Replace(5..11, vec![])));

    assert_eq!(claims(&fonts, other), 1);
    assert_eq!(claims(&fonts, lato), 2);
    assert_run_counts_match(&cache, &[lato, other]);
}

#[test]
fn test_font_is_claimed_when_an_edit_starts_using_it() {
    let (fonts, lato, other) = two_fonts();
    let mut cache            = RichTextLayoutCache::new(Arc::clone(&fonts));

    let mut rope = test_rope("Hello");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(claims(&fonts, other), 1);

    cache.apply_action(std::iter::once(RopeAction::SetAttributes(0..2, other_attribute())));

    assert_eq!(claims(&fonts, other), 2);
    assert_eq!(claims(&fonts, lato), 2);
    assert_run_counts_match(&cache, &[lato, other]);
}

#[test]
fn test_reused_lines_keep_their_fonts() {
    let (fonts, lato, other) = two_fonts();
    let mut cache            = RichTextLayoutCache::new(Arc::clone(&fonts));

    // The last line uses the 'Other' font
    let mut rope = test_rope("AAA\nBBB\nCCC");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    rope.set_attributes(8..11, other_attribute());

    cache.layout(&rope, 1000.0, 18.0);

    // Put a sentinel glyph on the last line to check that it's re-used rather than laid out again
    let sentinel = 0xbeef_u16;
    cache.lines[2].runs[0].glyphs[0].id = sentinel;

    // Editing the first line re-uses the last one, and its font stays claimed
    cache.apply_action(std::iter::once(RopeAction::Replace(0..3, b"XXXX".to_vec())));

    assert_eq!(cache.lines[2].runs[0].glyphs[0].id, sentinel);
    assert_eq!(claims(&fonts, other), 2);
    assert_eq!(claims(&fonts, lato), 2);
    assert_run_counts_match(&cache, &[lato, other]);
}

#[test]
fn test_claims_stay_the_same_while_typing() {
    let (fonts, lato, other) = two_fonts();
    let mut cache            = RichTextLayoutCache::new(Arc::clone(&fonts));

    let mut rope = test_rope("The quick brown fox jumps over the lazy dog\nand then some more text on another line");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    rope.set_attributes(4..9, other_attribute());

    cache.layout(&rope, 150.0, 18.0);

    // Type a phrase one character at a time (re-wrapping the paragraph), then delete it again
    let typed = " and a few more words that wrap";
    for (idx, ch) in typed.bytes().enumerate() {
        cache.apply_action(std::iter::once(RopeAction::Replace(19 + idx..19 + idx, vec![ch])));

        assert_eq!(claims(&fonts, lato), 2);
        assert_eq!(claims(&fonts, other), 2);
        assert_run_counts_match(&cache, &[lato, other]);
    }

    for idx in (0..typed.len()).rev() {
        cache.apply_action(std::iter::once(RopeAction::Replace(19 + idx..19 + idx + 1, vec![])));
    }

    assert_eq!(claims(&fonts, lato), 2);
    assert_eq!(claims(&fonts, other), 2);
    assert_run_counts_match(&cache, &[lato, other]);
}

#[test]
fn test_full_layout_and_drop_release_claims() {
    let (fonts, lato, other) = two_fonts();
    let mut cache            = RichTextLayoutCache::new(Arc::clone(&fonts));

    let mut rope = test_rope("Hello world");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    rope.set_attributes(6..11, other_attribute());

    // Laying out again replaces the claims rather than adding to them
    cache.layout(&rope, 1000.0, 18.0);
    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(claims(&fonts, lato), 2);
    assert_eq!(claims(&fonts, other), 2);

    // A new layout that doesn't use the 'Other' font releases it
    let mut lato_only = test_rope("Hello");
    lato_only.set_attributes(0..lato_only.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    cache.layout(&lato_only, 1000.0, 18.0);
    assert_eq!(claims(&fonts, other), 1);

    // Dropping the cache releases everything it claimed
    drop(cache);
    assert_eq!(claims(&fonts, lato), 1);
    assert_eq!(claims(&fonts, other), 1);
}
