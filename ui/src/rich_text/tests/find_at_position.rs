use super::helpers::*;

use flo_ui_messages::rich_text::*;
use flo_ui_messages::shapes::*;
use crate::rich_text::*;

use flo_draw::canvas::*;
use flo_rope::{Rope, RopeMut};

const ORIGIN_X: f32 = 10.0;
const ORIGIN_Y: f32 = 100.0;

fn origin() -> UiPoint {
    UiPoint(ORIGIN_X as f64, ORIGIN_Y as f64)
}

fn find(cache: &RichTextLayoutCache, x: f32, y: f32) -> Option<usize> {
    cache.find_at_position(origin(), UiPoint((ORIGIN_X + x) as f64, (ORIGIN_Y + y) as f64))
}

fn find_on_line(cache: &RichTextLayoutCache, line_idx: usize, x: f32) -> Option<usize> {
    let line = &cache.lines[line_idx];
    let y    = line.top() - line.height * 0.5;
    find(cache, x, y)
}

fn caret_x(cache: &RichTextLayoutCache, offset: usize) -> f32 {
    cache.measure(offset..offset, origin()).next().unwrap().bounds().origin().0 as f32 - ORIGIN_X
}

fn layout_text(text: &str, max_width: f32) -> RichTextLayoutCache {
    let mut cache = test_layout_cache();
    let mut rope  = test_rope(text);
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    cache.layout(&rope, max_width, 18.0);
    cache
}

fn lato_face() -> std::sync::Arc<CanvasFontFace> {
    CanvasFontFace::from_slice(include_bytes!("../../../test_data/Lato-Regular.ttf"))
}

fn text_width(text: &str) -> f32 {
    measure_text(&lato_face(), text, 18.0).pos.0 as f32
}

fn assert_near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.001, "expected {expected}, got {actual}");
}

#[test]
fn test_find_characters_and_right_biased_ties() {
    let cache = layout_text("Hello world", 1000.0);
    let len   = cache.rope().len();
    let line  = &cache.lines[0];

    for offset in 0..len {
        let x = caret_x(&cache, offset);
        assert_eq!(find_on_line(&cache, 0, x), Some(offset), "caret at offset {offset}");

        let next_x = caret_x(&cache, offset + 1);
        if next_x > x + 0.001 {
            assert_eq!(
                find_on_line(&cache, 0, (x + next_x) * 0.5),
                Some(offset),
                "character at offset {offset}"
            );
        }
    }

    assert_eq!(find_on_line(&cache, 0, caret_x(&cache, 0) - 5.0), Some(0));
    assert_eq!(find_on_line(&cache, 0, line.width), Some(len));
    assert_eq!(find_on_line(&cache, 0, line.width + 5.0), Some(len));
}

#[test]
fn test_find_returns_utf8_character_boundaries() {
    let cache = layout_text("A\u{e9}B", 1000.0);

    assert_eq!(find_on_line(&cache, 0, caret_x(&cache, 0)), Some(0));
    assert_eq!(find_on_line(&cache, 0, caret_x(&cache, 1)), Some(1));
    assert_eq!(find_on_line(&cache, 0, caret_x(&cache, 3)), Some(3));

    // Byte 2 is inside 'é', so it must never be returned as a character boundary
    assert_eq!(caret_x(&cache, 2), caret_x(&cache, 1));
    assert_eq!(find_on_line(&cache, 0, caret_x(&cache, 2)), Some(1));

    let middle = (caret_x(&cache, 1) + caret_x(&cache, 3)) * 0.5;
    assert_eq!(find_on_line(&cache, 0, middle), Some(1));
    assert_eq!(find_on_line(&cache, 0, cache.lines[0].width), Some(4));
}

#[test]
fn test_find_uses_measure_boundaries_within_ligatures() {
    let cache = layout_text("fi", 1000.0);
    let x0    = caret_x(&cache, 0);
    let x1    = caret_x(&cache, 1);
    let x2    = caret_x(&cache, 2);

    assert!(x1 > x0 && x2 > x1);
    assert_eq!(find_on_line(&cache, 0, (x0 + x1) * 0.5), Some(0));
    assert_eq!(find_on_line(&cache, 0, x1), Some(1));
    assert_eq!(find_on_line(&cache, 0, (x1 + x2) * 0.5), Some(1));
    assert_eq!(find_on_line(&cache, 0, cache.lines[0].width), Some(2));
}

#[test]
fn test_find_long_token_fallback() {
    let cache = layout_text(&"abcdefghijklmnopqrstuvwxyz".repeat(8), 1000.0);
    let font_id = cache.lines[0].runs[0].font;
    let claims_before = cache.fonts.lock().unwrap().claim_count(font_id);

    for offset in [0, 1, 17, 64, 127, 208] {
        assert_eq!(find_on_line(&cache, 0, caret_x(&cache, offset)), Some(offset));
    }

    let claims_after = cache.fonts.lock().unwrap().claim_count(font_id);
    assert_eq!(claims_after, claims_before);
}

#[test]
fn test_find_characters_in_midword_wrapped_lines() {
    let mut cache = test_layout_cache();
    let rope      = wrapping_rope("abcdefghijklmnopqrst", WordWrapping::Midword);
    cache.layout(&rope, 50.0, 18.0);
    assert!(cache.lines.len() > 1);

    for (line_idx, line) in cache.lines.iter().enumerate() {
        for offset in line.range.clone() {
            let x = caret_x(&cache, offset);
            assert_eq!(find_on_line(&cache, line_idx, x), Some(offset), "line {line_idx}, offset {offset}");
        }
    }
}

#[test]
fn test_find_soft_hyphenation_boundaries() {
    let text = "hy\u{00ad}phen";
    let soft_start = 2;
    let soft_end = 4;
    let max_width = lato_text_width("hy-", 18.0).max(lato_text_width("phen", 18.0)) + 1.0;
    let mut cache = test_layout_cache();
    let rope = wrapping_rope(text, WordWrapping::SoftHyphenation);
    cache.layout(&rope, max_width, 18.0);
    assert_eq!(cache.lines.len(), 2);

    // The displayed hyphen belongs to the soft hyphen character on the preceding line
    let before_hyphen = caret_x(&cache, soft_start);
    let hyphen_middle = (before_hyphen + cache.lines[0].width) / 2.0;
    assert_eq!(find_on_line(&cache, 0, hyphen_middle), Some(soft_start));
    assert_eq!(find_on_line(&cache, 0, cache.lines[0].width), Some(soft_end));
    assert_eq!(find_on_line(&cache, 1, 0.0), Some(soft_end));

    // An unused soft hyphen has zero width, so exact ties prefer the boundary after it
    let mut invisible = test_layout_cache();
    invisible.layout(&rope, 1000.0, 18.0);
    let x = caret_x(&invisible, soft_start);
    assert_near(x, caret_x(&invisible, soft_end));
    assert_eq!(find_on_line(&invisible, 0, x), Some(soft_end));
}

#[test]
fn test_find_zero_width_ties_prefer_the_right() {
    let cache = layout_text("\u{300}a", 1000.0);
    let x = caret_x(&cache, 0);
    assert_near(x, caret_x(&cache, 2));
    assert_eq!(find_on_line(&cache, 0, x), Some(2));

    let cache = layout_text("a\u{301}b\u{200b}c", 1000.0);
    let combining_x = caret_x(&cache, 1);
    assert_near(combining_x, caret_x(&cache, 3));
    assert_eq!(find_on_line(&cache, 0, combining_x), Some(3));

    let zero_width_x = caret_x(&cache, 4);
    assert_near(zero_width_x, caret_x(&cache, 7));
    assert_eq!(find_on_line(&cache, 0, zero_width_x), Some(7));
}

#[test]
fn test_find_empty_document_gutter() {
    let mut cache = test_layout_cache();
    cache.layout(&RichText::new(), 1000.0, 18.0);

    for (x, y) in [(0.0, 0.0), (63.0, 63.0), (-64.0, -64.0), (64.0, 64.0)] {
        assert_eq!(find(&cache, x, y), Some(0), "point ({x}, {y})");
    }

    for (x, y) in [(64.01, 0.0), (-64.01, 0.0), (0.0, 64.01), (0.0, -64.01)] {
        assert_eq!(find(&cache, x, y), None, "point ({x}, {y})");
    }
}

#[test]
fn test_find_malformed_utf8_stays_within_rope_bounds() {
    let mut cache = test_layout_cache();
    let mut rope = RichText::from(vec![0xf0, 0x9f, 0x92, b'a', 0xff, b'b']);
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    cache.layout(&rope, 1000.0, 18.0);

    for offset in 0..=rope.len() {
        let x = caret_x(&cache, offset);
        let found = find_on_line(&cache, 0, x);
        assert!(found.map_or(true, |pos| pos <= rope.len()), "offset {offset}: {found:?}");
    }
}

#[test]
fn test_find_newline_and_trailing_empty_line() {
    let cache = layout_text("Hello\n", 1000.0);
    assert_eq!(cache.lines.len(), 2);

    // The newline owns the trailing blank area of the first line
    assert_eq!(find_on_line(&cache, 0, caret_x(&cache, 5)), Some(5));
    assert_eq!(find_on_line(&cache, 0, cache.lines[0].width + 5.0), Some(5));

    // The additional line after the trailing newline represents the end of the rope
    assert_eq!(find_on_line(&cache, 1, 0.0), Some(6));
    assert_eq!(find_on_line(&cache, 1, cache.size().0 as f32 + 5.0), Some(6));

    // Vertical gutter points use the nearest line, and an exact line edge prefers the line below
    assert_eq!(find(&cache, 0.0, 32.0), Some(0));
    assert_eq!(find(&cache, 0.0, -(cache.size().1 as f32) - 32.0), Some(6));
    assert_eq!(find(&cache, 0.0, -cache.lines[0].height), Some(6));
}

#[test]
fn test_find_empty_lines() {
    let cache = layout_text("\n", 1000.0);
    assert_eq!(cache.lines.len(), 2);
    assert!(cache.lines[0].runs.is_empty());
    assert!(cache.lines[1].runs.is_empty());

    // The first line contains the newline; the additional final line represents the end of the rope
    assert_eq!(find_on_line(&cache, 0, -10.0), Some(0));
    assert_eq!(find_on_line(&cache, 0, 10.0), Some(0));
    assert_eq!(find_on_line(&cache, 1, -10.0), Some(1));
    assert_eq!(find_on_line(&cache, 1, 10.0), Some(1));
}

#[test]
fn test_find_whitespace_dropped_by_wrapping() {
    let hello_width = text_width("Hello");
    let space_width = text_width(" ");
    let cache       = layout_text("Hello world", hello_width + space_width - 0.01);

    assert_eq!(cache.lines.len(), 2);
    assert_eq!(cache.lines[0].range, 0..5);
    assert_eq!(cache.lines[1].range, 6..11);

    // The dropped space belongs to the end of the preceding line, and its caret is there too
    assert_eq!(find_on_line(&cache, 0, caret_x(&cache, 5)), Some(5));
    assert_eq!(find_on_line(&cache, 0, cache.lines[0].width + 5.0), Some(5));
    assert_eq!(find_on_line(&cache, 1, caret_x(&cache, 6)), Some(6));
}

#[test]
fn test_find_only_last_dropped_whitespace_owns_trailing_area() {
    let hello_width = text_width("Hello");
    let space_width = text_width(" ");
    let cache       = layout_text("Hello   world", hello_width + space_width - 0.01);

    assert_eq!(cache.lines.len(), 2);
    assert_eq!(cache.lines[0].range, 0..5);
    assert_eq!(cache.lines[1].range, 8..13);

    assert_eq!(find_on_line(&cache, 0, cache.lines[0].width), Some(7));
    assert_eq!(find_on_line(&cache, 0, cache.lines[0].width + 5.0), Some(7));

    // Immediately before the trailing area, the final visible character still owns the hit
    assert_eq!(find_on_line(&cache, 0, cache.lines[0].width - 0.01), Some(4));
}

#[test]
fn test_find_only_last_rendered_trailing_space_owns_trailing_area() {
    let cache = layout_text("ab  ", 1000.0);
    let x2    = caret_x(&cache, 2);
    let x3    = caret_x(&cache, 3);
    let end   = cache.lines[0].width;

    assert!(x2 < x3 && x3 < end);
    assert_eq!(find_on_line(&cache, 0, x2), Some(2));
    assert_eq!(find_on_line(&cache, 0, (x2 + x3) * 0.5), Some(2));
    assert_eq!(find_on_line(&cache, 0, x3), Some(3));
    assert_eq!(find_on_line(&cache, 0, (x3 + end) * 0.5), Some(3));
    assert_eq!(find_on_line(&cache, 0, end), Some(3));
    assert_eq!(find_on_line(&cache, 0, end + 10.0), Some(3));
}

#[test]
fn test_find_line_end_without_whitespace_uses_following_character() {
    let mut cache = test_layout_cache();
    let mut rope  = test_rope("aaBB");
    rope.set_attributes(0..2, lato_attribute((1.0, 0.0, 0.0, 1.0)));
    rope.set_attributes(2..4, lato_attribute((0.0, 0.0, 1.0, 1.0)));

    // Attribute ranges are shaped as separate tokens, so this wraps without any whitespace at the line end
    cache.layout(&rope, text_width("aa") + 1.0, 18.0);
    assert_eq!(cache.lines.len(), 2);
    assert_eq!(cache.lines[0].range, 0..2);
    assert_eq!(cache.lines[1].range, 2..4);

    assert_eq!(find_on_line(&cache, 0, cache.lines[0].width), Some(2));
    assert_eq!(find_on_line(&cache, 0, cache.lines[0].width + 5.0), Some(2));
    assert_eq!(find_on_line(&cache, 0, cache.lines[0].width - 0.01), Some(1));
    assert_eq!(find_on_line(&cache, 1, caret_x(&cache, 2)), Some(2));
}

#[test]
fn test_find_indexed_attribute_boundaries() {
    let mut cache = test_layout_cache();
    let mut rope  = test_rope("aaBB");
    rope.set_attributes(0..2, lato_attribute((1.0, 0.0, 0.0, 1.0)));
    rope.set_attributes(2..4, lato_attribute((0.0, 0.0, 1.0, 1.0)));
    cache.layout(&rope, 1000.0, 18.0);

    for offset in 0..=rope.len() {
        assert_eq!(find_on_line(&cache, 0, caret_x(&cache, offset)), Some(offset));
    }
}

#[test]
fn test_find_uses_aligned_caret_positions_and_overall_bounds() {
    let mut cache = test_layout_cache();
    let rope      = aligned_rope("Hi", TextAlignment::Right);
    cache.layout(&rope, 200.0, 18.0);

    let first_x = caret_x(&cache, 0);
    assert!(first_x > 0.0);
    assert_near(cache.lines[0].width, 200.0);

    // The blank area before right-aligned content belongs to the first character
    assert_eq!(find_on_line(&cache, 0, 0.0), Some(0));
    assert_eq!(find_on_line(&cache, 0, first_x - 0.01), Some(0));
    assert_eq!(find_on_line(&cache, 0, first_x), Some(0));
    assert_eq!(find_on_line(&cache, 0, 200.0), Some(2));

    // The gutter is measured from the overall layout bounds
    assert_eq!(find_on_line(&cache, 0, -64.0), Some(0));
    assert_eq!(find_on_line(&cache, 0, -64.01), None);
    assert_eq!(find_on_line(&cache, 0, 264.0), Some(2));
    assert_eq!(find_on_line(&cache, 0, 264.01), None);
}

#[test]
fn test_find_uses_full_line_height_and_vertical_gutter() {
    let cache = layout_text("Hi", 1000.0);
    let height = cache.lines[0].height;
    let x      = (caret_x(&cache, 0) + caret_x(&cache, 1)) * 0.5;

    assert_eq!(find(&cache, x, -0.01), Some(0));
    assert_eq!(find(&cache, x, -height + 0.01), Some(0));
    assert_eq!(find(&cache, x, 32.0), Some(0));
    assert_eq!(find(&cache, x, -height - 32.0), Some(0));
    assert_eq!(find(&cache, x, -height - 64.01), None);
}

#[test]
fn test_find_releases_temporary_font_claims() {
    let cache   = layout_text("Hello world", 1000.0);
    let font_id = cache.lines[0].runs[0].font;
    let before  = cache.fonts.lock().unwrap().claim_count(font_id);

    let _ = find_on_line(&cache, 0, caret_x(&cache, 4));
    let _ = find_on_line(&cache, 0, cache.lines[0].width + 5.0);

    let after = cache.fonts.lock().unwrap().claim_count(font_id);
    assert_eq!(after, before);
}
