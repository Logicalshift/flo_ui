use super::helpers::*;
use crate::rich_text::*;

use flo_ui_messages::rich_text::*;
use flo_ui_messages::shapes::*;
use flo_draw::canvas::*;
use flo_rope::{Rope, RopeMut};

use std::ops::Range;

fn assert_near(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.001,
        "expected {expected}, got {actual}"
    );
}

fn measure(cache: &RichTextLayoutCache, range: Range<usize>) -> Vec<RichTextMeasurement> {
    cache.measure(range, UiPoint(10.0, 100.0)).collect()
}

fn lato_face() -> std::sync::Arc<CanvasFontFace> {
    CanvasFontFace::from_slice(include_bytes!("../../../test_data/Lato-Regular.ttf"))
}

#[test]
fn test_measure_caret_and_selection_on_one_line() {
    let mut cache = test_layout_cache();
    let mut rope = test_rope("Hello world");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    cache.layout(&rope, 1000.0, 18.0);

    let face = lato_face();
    let hello_width = measure_text(&face, "Hello", 18.0).pos.0 as f32;
    let line = &cache.lines[0];

    let start = measure(&cache, 0..0);
    assert_eq!(start.len(), 1);
    assert_near(start[0].bounds().origin().0 as f32, 10.0);
    assert_near(start[0].bounds().size().0 as f32, 0.0);

    // Position 5 is the boundary between 'Hello' and the following space.
    let after_hello = measure(&cache, 5..5);
    assert_eq!(after_hello.len(), 1);
    assert_near(
        after_hello[0].bounds().origin().0 as f32,
        10.0 + hello_width,
    );

    let end = measure(&cache, rope.len()..rope.len());
    assert_eq!(end.len(), 1);
    assert_near(end[0].bounds().origin().0 as f32, 10.0 + line.width);

    let selection = measure(&cache, 0..rope.len());
    assert_eq!(selection.len(), 1);
    assert_near(selection[0].bounds().origin().0 as f32, 10.0);
    assert_near(selection[0].bounds().size().0 as f32, line.width);

    let expected_baseline = 100.0 + line.top() + line.baseline;
    let metrics = face.font_metrics(18.0).unwrap();
    assert_near(selection[0].baseline_y(), expected_baseline);
    assert_near(
        selection[0].ascender_y(),
        expected_baseline + metrics.ascender,
    );
    assert_near(
        selection[0].descender_y(),
        expected_baseline + metrics.descender,
    );
    assert_near(
        selection[0].bounds().origin().1 as f32,
        selection[0].descender_y(),
    );
    assert_near(
        selection[0].bounds().size().1 as f32,
        selection[0].ascender_y() - selection[0].descender_y(),
    );
}

#[test]
fn test_measure_uses_metric_overrides_without_including_line_padding() {
    let mut cache = test_layout_cache();
    let mut rope  = test_rope("Hello");
    let mut attr  = lato_attribute((0.0, 0.0, 0.0, 1.0));

    attr.padding = std::sync::Arc::new(RichTextPadding {
        ascender:   Some(30.0),
        descender:  Some(-10.0),
        top:        4.0,
        bottom:     6.0,
        first_line: 8.0,
        last_line:  9.0,
    });
    rope.set_attributes(0..rope.len(), attr);
    cache.layout(&rope, 1000.0, 18.0);

    let selection = measure(&cache, 0..rope.len());
    let baseline  = 100.0 + cache.lines[0].top() + cache.lines[0].baseline;
    assert_eq!(selection.len(), 1);
    assert_near(selection[0].baseline_y(), baseline);
    assert_near(selection[0].ascender_y(), baseline + 30.0);
    assert_near(selection[0].descender_y(), baseline - 10.0);

    // Padding changes the line box and baseline, but is not part of the text's own ascender/descender metrics.
    assert_near(selection[0].bounds().size().1 as f32, 40.0);
}

#[test]
fn test_measure_merges_style_changes_with_the_same_metrics() {
    let mut cache = test_layout_cache();
    let mut rope = test_rope("Hello world");
    rope.set_attributes(0..rope.len(), lato_attribute((1.0, 0.0, 0.0, 1.0)));
    rope.set_attributes(6..rope.len(), lato_attribute((0.0, 0.0, 1.0, 1.0)));
    cache.layout(&rope, 1000.0, 18.0);

    assert_eq!(cache.lines[0].runs.len(), 2);

    // Colour changes do not affect selection geometry, so the two runs form one measurement.
    let selection = measure(&cache, 0..rope.len());
    assert_eq!(selection.len(), 1);
    assert_near(selection[0].bounds().size().0 as f32, cache.lines[0].width);
}

#[test]
fn test_measure_multiple_lines_and_newline_caret() {
    let mut cache = test_layout_cache();
    let mut rope = test_rope("Hello\nWorld");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    cache.layout(&rope, 1000.0, 18.0);

    let selection = measure(&cache, 2..8);
    assert_eq!(selection.len(), 2);

    let baselines = absolute_baselines(&cache);
    assert_near(selection[0].baseline_y(), 100.0 + baselines[0]);
    assert_near(selection[1].baseline_y(), 100.0 + baselines[1]);
    assert!(selection[0].bounds().size().0 > 0.0);
    assert!(selection[1].bounds().size().0 > 0.0);

    // The caret before the newline is at the end of line 0; the caret after it is at the start of line 1.
    let before_newline = measure(&cache, 5..5);
    assert_eq!(before_newline.len(), 1);
    assert_near(before_newline[0].baseline_y(), 100.0 + baselines[0]);
    assert_near(
        before_newline[0].bounds().origin().0 as f32,
        10.0 + cache.lines[0].width,
    );

    let after_newline = measure(&cache, 6..6);
    assert_eq!(after_newline.len(), 1);
    assert_near(after_newline[0].baseline_y(), 100.0 + baselines[1]);
    assert_near(after_newline[0].bounds().origin().0 as f32, 10.0);
}

#[test]
fn test_measure_uses_cached_alignment() {
    let rope = aligned_rope("Hello world", TextAlignment::Left);
    let mut left = test_layout_cache();
    left.layout(&rope, 1000.0, 18.0);
    let content_width = left.lines[0].width;

    let mut right = test_layout_cache();
    right.layout(
        &aligned_rope("Hello world", TextAlignment::Right),
        1000.0,
        18.0,
    );
    let right_caret = measure(&right, 0..0);
    assert_eq!(right_caret.len(), 1);
    assert_near(
        right_caret[0].bounds().origin().0 as f32,
        10.0 + 1000.0 - content_width,
    );

    let right_selection = measure(&right, 0..rope.len());
    assert_eq!(right_selection.len(), 1);
    assert_near(
        right_selection[0].bounds().origin().0 as f32,
        10.0 + 1000.0 - content_width,
    );
    assert_near(
        right_selection[0].bounds().origin().0 as f32 + right_selection[0].bounds().size().0 as f32,
        1010.0,
    );

    // Partial measurements and the end-of-line fast path use the same cached alignment as full-line measurements
    for range in [2..2, 2..8, rope.len()..rope.len()] {
        let expected = measure(&left, range.clone());
        let actual   = measure(&right, range);

        assert_eq!(actual.len(), expected.len());
        for (actual, expected) in actual.iter().zip(expected.iter()) {
            assert_near(
                actual.bounds().origin().0 as f32,
                expected.bounds().origin().0 as f32 + 1000.0 - content_width,
            );
            assert_near(
                actual.bounds().size().0 as f32,
                expected.bounds().size().0 as f32,
            );
        }
    }

    let mut centre = test_layout_cache();
    centre.layout(
        &aligned_rope("Hello world", TextAlignment::Center),
        1000.0,
        18.0,
    );
    let centre_caret = measure(&centre, 0..0);
    assert_eq!(centre_caret.len(), 1);
    assert_near(
        centre_caret[0].bounds().origin().0 as f32,
        10.0 + (1000.0 - content_width) / 2.0,
    );
}

#[test]
fn test_measure_wrapped_lines() {
    let mut cache = test_layout_cache();
    let mut rope = test_rope("one two three four");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    cache.layout(&rope, 45.0, 18.0);
    assert!(cache.lines.len() > 1);

    let selection = measure(&cache, 0..rope.len());
    assert_eq!(selection.len(), cache.lines.len());

    let baselines = absolute_baselines(&cache);
    for (index, measurement) in selection.iter().enumerate() {
        assert_near(measurement.baseline_y(), 100.0 + baselines[index]);
        assert!(measurement.bounds().size().0 > 0.0);
    }
}

#[test]
fn test_measure_midword_wrapped_lines() {
    let mut cache = test_layout_cache();
    let rope      = wrapping_rope("abcdefghijklmnopqrst", WordWrapping::Midword);
    cache.layout(&rope, 50.0, 18.0);
    assert!(cache.lines.len() > 1);

    let baselines = absolute_baselines(&cache);
    for (index, line) in cache.lines.iter().enumerate() {
        // Each fragment can be measured independently even though it is only part of the original word token
        let selection = measure(&cache, line.range.clone());
        assert_eq!(selection.len(), 1);
        assert_near(selection[0].bounds().origin().0 as f32, 10.0);
        assert_near(selection[0].bounds().size().0 as f32, line.content_width);
        assert_near(selection[0].baseline_y(), 100.0 + baselines[index]);

        // A caret at a shared intra-word boundary belongs to the line below and starts at its left edge
        let caret = measure(&cache, line.range.start..line.range.start);
        assert_eq!(caret.len(), 1);
        assert_near(caret[0].bounds().origin().0 as f32, 10.0);
        assert_near(caret[0].baseline_y(), 100.0 + baselines[index]);
    }
}

#[test]
fn test_measure_soft_hyphenation() {
    let text = "hy\u{00ad}phen";
    let soft_start = 2;
    let soft_end = 4;
    let max_width = lato_text_width("hy-", 18.0).max(lato_text_width("phen", 18.0)) + 1.0;
    let mut cache = test_layout_cache();
    let rope = wrapping_rope(text, WordWrapping::SoftHyphenation);
    cache.layout(&rope, max_width, 18.0);
    assert_eq!(cache.lines.len(), 2);

    // The caret before the soft hyphen precedes the displayed hyphen; the caret after it is on the next line
    let before = measure(&cache, soft_start..soft_start);
    let after = measure(&cache, soft_end..soft_end);
    assert_near(before[0].bounds().origin().0 as f32, 10.0 + lato_text_width("hy", 18.0));
    assert_near(after[0].bounds().origin().0 as f32, 10.0);
    assert_near(after[0].baseline_y(), 100.0 + absolute_baselines(&cache)[1]);

    // Selecting the first line includes the displayed hyphen, and selecting the whole rope measures both fragments
    let first_line = measure(&cache, 0..soft_end);
    assert_eq!(first_line.len(), 1);
    assert_near(first_line[0].bounds().size().0 as f32, cache.lines[0].content_width);

    let whole = measure(&cache, 0..rope.len());
    assert_eq!(whole.len(), 2);
    for (measurement, line) in whole.iter().zip(&cache.lines) {
        assert_near(measurement.bounds().size().0 as f32, line.content_width);
    }

    // When the soft hyphen is not used, carets on either side have the same horizontal position
    let mut invisible = test_layout_cache();
    invisible.layout(&rope, 1000.0, 18.0);
    let before = measure(&invisible, soft_start..soft_start);
    let after = measure(&invisible, soft_end..soft_end);
    assert_near(before[0].bounds().origin().0 as f32, after[0].bounds().origin().0 as f32);
}

#[test]
fn test_measure_empty_rope_and_trailing_newline() {
    let mut empty = test_layout_cache();
    empty.layout(&RichText::new(), 1000.0, 18.0);

    let caret = measure(&empty, 0..0);
    assert_eq!(caret.len(), 1);
    assert_eq!(caret[0].bounds().origin(), UiPoint(10.0, 82.0));
    assert_eq!(caret[0].bounds().size().0, 0.0);
    assert_eq!(caret[0].bounds().size().1, 18.0);
    assert!(empty.measure(0..1, UiPoint(10.0, 100.0)).next().is_none());

    let mut cache = test_layout_cache();
    let mut rope = test_rope("Hello\n");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 2);

    let caret = measure(&cache, rope.len()..rope.len());
    assert_eq!(caret.len(), 1);
    assert_near(caret[0].bounds().origin().0 as f32, 10.0);
    assert_near(caret[0].ascender_y(), 100.0 + cache.lines[1].top());
    assert_near(
        caret[0].descender_y(),
        100.0 + cache.lines[1].top() - cache.lines[1].height,
    );
}

#[test]
fn test_measure_clamps_ranges_and_utf8_boundaries() {
    let mut cache = test_layout_cache();
    let mut rope = test_rope("A\u{e9}B");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    cache.layout(&rope, 1000.0, 18.0);

    // Byte 2 is inside 'é'. A caret there moves to the character's start, while a nonempty range is expanded to
    // include the whole character.
    let inside = measure(&cache, 2..2);
    let before = measure(&cache, 1..1);
    assert_eq!(inside.len(), 1);
    assert_eq!(before.len(), 1);
    assert_near(
        inside[0].bounds().origin().0 as f32,
        before[0].bounds().origin().0 as f32,
    );

    let character = measure(&cache, 1..2);
    assert_eq!(character.len(), 1);
    assert!(character[0].bounds().size().0 > 0.0);

    let after = measure(&cache, 3..3);
    assert_near(
        character[0].bounds().origin().0 as f32 + character[0].bounds().size().0 as f32,
        after[0].bounds().origin().0 as f32,
    );

    assert!(cache.measure(20..30, UiPoint(10.0, 100.0)).next().is_none());
    assert!(cache.measure(2..1, UiPoint(10.0, 100.0)).next().is_none());
    let clamped_caret = measure(&cache, 20..20);
    assert_eq!(clamped_caret.len(), 1);
    assert_near(
        clamped_caret[0].bounds().origin().0 as f32,
        10.0 + cache.lines[0].width,
    );
}

#[test]
fn test_measure_malformed_utf8_caret_is_zero_width() {
    let mut cache = test_layout_cache();
    let mut rope = RichText::from(vec![0xf0, 0x9f, 0x92, b'a', 0xff, b'b']);
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    cache.layout(&rope, 1000.0, 18.0);

    for pos in 0..=rope.len() {
        let caret = measure(&cache, pos..pos);
        assert_eq!(caret.len(), 1, "caret at {pos}");
        assert_eq!(caret[0].bounds().size().0, 0.0, "caret at {pos}");
    }
}

#[test]
fn test_measure_releases_temporary_font_claims() {
    let mut cache = test_layout_cache();
    let mut rope = test_rope("Hello world");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    cache.layout(&rope, 1000.0, 18.0);

    let font_id = cache.lines[0].runs[0].font;
    let claims_before = cache.fonts.lock().unwrap().claim_count(font_id);

    let _ = measure(&cache, 1..10);
    let _ = measure(&cache, 4..4);

    let claims_after = cache.fonts.lock().unwrap().claim_count(font_id);
    assert_eq!(claims_after, claims_before);
}
