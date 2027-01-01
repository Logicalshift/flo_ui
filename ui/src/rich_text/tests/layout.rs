use super::helpers::*;
use crate::rich_text::RichTextLayoutCache;

use flo_ui_messages::rich_text::*;
use flo_ui_messages::shapes::*;
use flo_draw::canvas::*;
use flo_rope::{Rope, RopeMut};

#[test]
fn test_basic_layout() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("Hello, world");
    rope.set_attributes(0..rope.len(), lato_attribute((1.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);

    // The text should fit on a single line
    assert_eq!(cache.lines.len(), 1);

    let line = &cache.lines[0];
    assert_eq!(line.range, 0..12);
    assert!(line.width > 0.0);
    assert!(line.height > 0.0);

    // There should be glyphs for the text
    assert_eq!(line.runs.len(), 1);
    assert!(line.runs[0].glyphs.len() > 0);

    // The size should reflect the laid out text
    assert!(cache.size().0 > 0.0);
    assert!(cache.size().1 > 0.0);

    // Drawing should produce the namespace, the fill colour and the glyphs, but not the font setup
    // (which is retrieved separately). It's wrapped in PushState/PopState so the namespace is restored afterwards.
    let mut drawing = vec![];
    cache.draw(&mut drawing, UiPoint(0.0, 0.0), None);

    assert!(matches!(drawing[0], Draw::PushState));
    assert!(matches!(drawing[1], Draw::Namespace(_)));
    assert!(matches!(drawing.last(), Some(Draw::PopState)));
    assert!(!drawing.iter().any(|draw| matches!(draw, Draw::Font(_, FontOp::UseFontDefinition(_)))));
    assert!(drawing.iter().any(|draw| matches!(draw, Draw::FillColor(_))));
    assert!(drawing.iter().any(|draw| match draw {
        Draw::Font(_, FontOp::DrawGlyphs(glyphs))    => glyphs.len() > 0,
        _                                            => false,
    }));

    // The font setup is produced separately by the font cache (and it can still be taken after drawing)
    let setup = cache.fonts.lock().unwrap().take_pending_setup();
    assert!(setup.iter().any(|draw| matches!(draw, Draw::Font(_, FontOp::UseFontDefinition(_)))));
}

#[test]
fn test_wrapping() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("Hello, world");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    // Lay out the text at a width that's too narrow for it to fit on a single line
    cache.layout(&rope, 50.0, 18.0);

    // The text should wrap onto multiple lines
    assert!(cache.lines.len() >= 2);

    // The lines should cover the whole rope
    let covered = cache.lines.iter()
        .map(|line| line.range.clone())
        .fold(0..0, |acc, range| acc.start.min(range.start)..acc.end.max(range.end));
    assert_eq!(covered, 0..rope.len());
}

#[test]
fn test_wrapping_none() {
    let mut cache = test_layout_cache();
    let rope      = wrapping_rope("Hello world", WordWrapping::None);

    cache.layout(&rope, 50.0, 18.0);

    // Without word wrapping, only an explicit newline can end a line
    assert_eq!(cache.lines.len(), 1);
    assert_eq!(cache.lines[0].range, 0..rope.len());
    assert!(cache.lines[0].content_width > 50.0);

    let mut cache = test_layout_cache();
    let rope      = wrapping_rope("Hello\nworld", WordWrapping::None);
    cache.layout(&rope, 50.0, 18.0);

    assert_eq!(cache.lines.len(), 2);
    assert_eq!(cache.lines[0].range, 0..6);
    assert_eq!(cache.lines[1].range, 6..11);
}

#[test]
fn test_wrapping_midword_splits_an_oversized_word() {
    let mut cache = test_layout_cache();
    let text      = "abcdefghijklmnopqrst";
    let rope      = wrapping_rope(text, WordWrapping::Midword);

    cache.layout(&rope, 50.0, 18.0);

    assert!(cache.lines.len() > 1);
    assert_eq!(cache.lines.first().unwrap().range.start, 0);
    assert_eq!(cache.lines.last().unwrap().range.end, text.len());

    for (index, line) in cache.lines.iter().enumerate() {
        assert!(line.content_width <= 50.0, "line {index} is too wide: {}", line.content_width);
        assert!(line.range.start < line.range.end);
        assert!(text.is_char_boundary(line.range.start));
        assert!(text.is_char_boundary(line.range.end));

        if index > 0 {
            assert_eq!(cache.lines[index - 1].range.end, line.range.start);
        }
    }

    // ASCII characters in this string each produce one glyph, and splitting must not duplicate or drop any
    let glyph_count = cache.lines.iter().flat_map(|line| line.runs.iter()).map(|run| run.glyphs.len()).sum::<usize>();
    assert_eq!(glyph_count, text.len());
}

#[test]
fn test_wrapping_midword_keeps_a_word_that_fits_on_the_next_line_whole() {
    let mut cache = test_layout_cache();
    let rope      = wrapping_rope("aa aaaa", WordWrapping::Midword);

    // The second word fits within 40 units but not in the space remaining after 'aa '.
    cache.layout(&rope, 40.0, 18.0);

    assert_eq!(cache.lines.len(), 2);
    assert_eq!(cache.lines[0].range, 0..3);
    assert_eq!(cache.lines[1].range, 3..7);
    assert_eq!(cache.lines[1].runs.len(), 1);
    assert_eq!(cache.lines[1].runs[0].glyphs.len(), 4);
}

#[test]
fn test_wrapping_midword_splits_at_utf8_boundaries() {
    let mut cache = test_layout_cache();
    let text      = "éééééé";
    let rope      = wrapping_rope(text, WordWrapping::Midword);

    cache.layout(&rope, 25.0, 18.0);

    assert!(cache.lines.len() > 1);
    assert_eq!(cache.lines.first().unwrap().range.start, 0);
    assert_eq!(cache.lines.last().unwrap().range.end, text.len());

    for (index, line) in cache.lines.iter().enumerate() {
        assert!(text.is_char_boundary(line.range.start));
        assert!(text.is_char_boundary(line.range.end));
        if index > 0 {
            assert_eq!(cache.lines[index - 1].range.end, line.range.start);
        }
    }
}

#[test]
fn test_soft_hyphenation_without_soft_hyphens_matches_midword() {
    let text = "aa aaaa abcdefghij";
    let mut soft = test_layout_cache();
    let mut midword = test_layout_cache();
    let soft_rope = wrapping_rope(text, WordWrapping::SoftHyphenation);
    let midword_rope = wrapping_rope(text, WordWrapping::Midword);

    soft.layout(&soft_rope, 40.0, 18.0);
    midword.layout(&midword_rope, 40.0, 18.0);

    assert_layouts_match(&soft, &midword, "SoftHyphenation without soft hyphens");
}

#[test]
fn test_soft_hyphen_is_invisible_when_not_used() {
    let mut soft = test_layout_cache();
    let mut plain = test_layout_cache();
    let soft_rope = wrapping_rope("hy\u{00ad}phen", WordWrapping::SoftHyphenation);
    let plain_rope = wrapping_rope("hyphen", WordWrapping::Midword);

    soft.layout(&soft_rope, 1000.0, 18.0);
    plain.layout(&plain_rope, 1000.0, 18.0);

    assert_eq!(soft.lines.len(), 1);
    assert_eq!(soft.lines[0].range, 0..soft_rope.len());
    assert!(!soft.lines[0].displays_soft_hyphen);
    assert_eq!(soft.lines[0].content_width, plain.lines[0].content_width);
    assert_eq!(soft.lines[0].runs[0].glyphs, plain.lines[0].runs[0].glyphs);
}

#[test]
fn test_soft_hyphenation_breaks_and_displays_a_hyphen() {
    let text = "hy\u{00ad}phen";
    let soft_end = 4;
    let max_width = lato_text_width("hy-", 18.0).max(lato_text_width("phen", 18.0)) + 1.0;
    assert!(lato_text_width("hyphen", 18.0) > max_width);

    let mut cache = test_layout_cache();
    let rope = wrapping_rope(text, WordWrapping::SoftHyphenation);
    cache.layout(&rope, max_width, 18.0);

    assert_eq!(cache.lines.len(), 2);
    assert_eq!(cache.lines[0].range, 0..soft_end);
    assert_eq!(cache.lines[1].range, soft_end..rope.len());
    assert!(cache.lines[0].displays_soft_hyphen);
    assert!(!cache.lines[1].displays_soft_hyphen);

    let mut prefix = test_layout_cache();
    let mut remainder = test_layout_cache();
    prefix.layout(&wrapping_rope("hy-", WordWrapping::Whitespace), 1000.0, 18.0);
    remainder.layout(&wrapping_rope("phen", WordWrapping::Whitespace), 1000.0, 18.0);

    assert_eq!(cache.lines[0].runs[0].glyphs, prefix.lines[0].runs[0].glyphs);
    assert_eq!(cache.lines[1].runs[0].glyphs, remainder.lines[0].runs[0].glyphs);
    assert_eq!(cache.lines[0].content_width, prefix.lines[0].content_width);
    assert_eq!(cache.lines[1].content_width, remainder.lines[0].content_width);
}

#[test]
fn test_soft_hyphenation_uses_the_latest_fitting_opportunity() {
    let text = "h\u{00ad}y\u{00ad}phen";
    let second_soft_end = 6;
    let max_width = lato_text_width("hy-", 18.0).max(lato_text_width("phen", 18.0)) + 1.0;
    assert!(lato_text_width("hyphen", 18.0) > max_width);

    let mut cache = test_layout_cache();
    let rope = wrapping_rope(text, WordWrapping::SoftHyphenation);
    cache.layout(&rope, max_width, 18.0);

    assert_eq!(cache.lines.len(), 2);
    assert_eq!(cache.lines[0].range, 0..second_soft_end);
    assert_eq!(cache.lines[1].range, second_soft_end..rope.len());
    assert!(cache.lines[0].displays_soft_hyphen);
    assert!((cache.lines[0].content_width - lato_text_width("hy-", 18.0)).abs() < 0.001);
}

#[test]
fn test_soft_hyphenation_can_break_after_existing_line_content() {
    let text = "aa hy\u{00ad}phen";
    let soft_end = 7;
    let max_width = lato_text_width("aa", 18.0) + lato_text_width(" ", 18.0) + lato_text_width("hy-", 18.0) + 1.0;
    assert!(lato_text_width("phen", 18.0) <= max_width);

    let mut cache = test_layout_cache();
    let rope = wrapping_rope(text, WordWrapping::SoftHyphenation);
    cache.layout(&rope, max_width, 18.0);

    assert_eq!(cache.lines.len(), 2);
    assert_eq!(cache.lines[0].range, 0..soft_end);
    assert_eq!(cache.lines[1].range, soft_end..rope.len());
    assert!(cache.lines[0].displays_soft_hyphen);
    assert!(cache.lines[0].content_width <= max_width);
}

#[test]
fn test_soft_hyphenation_can_break_on_successive_lines() {
    let text = "a\u{00ad}b\u{00ad}c\u{00ad}d\u{00ad}e\u{00ad}f";
    let max_width = lato_text_width("ab-", 18.0)
        .max(lato_text_width("cd-", 18.0))
        .max(lato_text_width("ef", 18.0)) + 1.0;

    let mut cache = test_layout_cache();
    let rope = wrapping_rope(text, WordWrapping::SoftHyphenation);
    cache.layout(&rope, max_width, 18.0);

    assert_eq!(cache.lines.len(), 3);
    assert_eq!(cache.lines[0].range, 0..6);
    assert_eq!(cache.lines[1].range, 6..12);
    assert_eq!(cache.lines[2].range, 12..rope.len());
    assert!(cache.lines[0].displays_soft_hyphen);
    assert!(cache.lines[1].displays_soft_hyphen);
    assert!(!cache.lines[2].displays_soft_hyphen);

    for (line, expected) in cache.lines.iter().zip(["ab-", "cd-", "ef"]) {
        assert!((line.content_width - lato_text_width(expected, 18.0)).abs() < 0.001);
    }
}

#[test]
fn test_soft_hyphenation_falls_back_to_midword() {
    let max_width = lato_text_width("a", 18.0);
    let mut soft = test_layout_cache();
    let mut midword = test_layout_cache();
    let soft_rope = wrapping_rope("ab\u{00ad}cd", WordWrapping::SoftHyphenation);
    let midword_rope = wrapping_rope("abcd", WordWrapping::Midword);

    soft.layout(&soft_rope, max_width, 18.0);
    midword.layout(&midword_rope, max_width, 18.0);

    assert!(soft.lines.len() > 1);
    assert_eq!(soft.lines.len(), midword.lines.len());
    assert!(soft.lines.iter().all(|line| !line.displays_soft_hyphen));

    for (soft, midword) in soft.lines.iter().zip(&midword.lines) {
        assert_eq!(soft.content_width, midword.content_width);
        assert_eq!(soft.runs[0].glyphs, midword.runs[0].glyphs);
    }
}

#[test]
fn test_padding_and_metric_overrides() {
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

    // A single-line paragraph is both its first and last line. The baseline moves down by the ascender and all
    // top padding, while the height also includes the descender and all bottom padding.
    let face    = CanvasFontFace::from_slice(include_bytes!("../../../test_data/Lato-Regular.ttf"));
    let metrics = face.font_metrics(18.0).unwrap();
    let line    = &cache.lines[0];

    assert!((line.baseline + 42.0).abs() < 0.001);
    assert!((line.height - (67.0 + metrics.line_gap)).abs() < 0.001);
    assert_eq!(cache.size().1 as f32, line.height);
}

#[test]
fn test_padding_combines_each_runs_metrics_before_finding_line_extents() {
    let mut cache = test_layout_cache();
    let mut rope  = test_rope("ab");
    let mut first = lato_attribute((0.0, 0.0, 0.0, 1.0));
    let mut last  = lato_attribute((0.0, 0.0, 0.0, 1.0));

    first.padding = std::sync::Arc::new(RichTextPadding {
        ascender:   Some(10.0),
        descender:  Some(-20.0),
        top:        1.0,
        bottom:     2.0,
        first_line: 3.0,
        last_line:  4.0,
    });
    last.padding = std::sync::Arc::new(RichTextPadding {
        ascender:   Some(30.0),
        descender:  Some(-5.0),
        top:        6.0,
        bottom:     7.0,
        first_line: 8.0,
        last_line:  9.0,
    });

    rope.set_attributes(0..1, first);
    rope.set_attributes(1..2, last);
    cache.layout(&rope, 1000.0, 18.0);

    // The first run has the deepest bottom extent (-20 - 2 - 4 = -26), and the second has the greatest top
    // extent (30 + 6 + 8 = 44). In particular, the largest `last_line` value must not be applied to whichever
    // run happens to have the deepest regular descender.
    let face    = CanvasFontFace::from_slice(include_bytes!("../../../test_data/Lato-Regular.ttf"));
    let metrics = face.font_metrics(18.0).unwrap();
    let line    = &cache.lines[0];

    assert!((line.baseline + 44.0).abs() < 0.001);
    assert!((line.height - (70.0 + metrics.line_gap)).abs() < 0.001);
}

#[test]
fn test_first_and_last_line_padding_follow_paragraphs_not_wrapped_lines() {
    let mut cache = test_layout_cache();
    let mut rope  = test_rope("aa aa\nbb bb");
    let mut attr  = lato_attribute((0.0, 0.0, 0.0, 1.0));

    attr.padding = std::sync::Arc::new(RichTextPadding {
        top:        2.0,
        bottom:     3.0,
        first_line: 5.0,
        last_line:  7.0,
        ..Default::default()
    });
    rope.set_attributes(0..rope.len(), attr);

    // Each paragraph wraps once, giving a first line, a last line, and then another first/last pair.
    let max_width = lato_text_width("aa aa", 18.0) - 0.01;
    cache.layout(&rope, max_width, 18.0);
    assert_eq!(cache.lines.len(), 4);

    let face    = CanvasFontFace::from_slice(include_bytes!("../../../test_data/Lato-Regular.ttf"));
    let metrics = face.font_metrics(18.0).unwrap();
    let base_height = metrics.ascender - metrics.descender + metrics.line_gap;

    for (index, line) in cache.lines.iter().enumerate() {
        let first = index % 2 == 0;
        let expected_height = if first {
            base_height + 2.0 + 5.0 + 3.0
        } else {
            base_height + 2.0 + 3.0 + 7.0
        };
        let expected_baseline = if first {
            -(metrics.ascender + 2.0 + 5.0)
        } else {
            -(metrics.ascender + 2.0)
        };

        assert_eq!(line.paragraph_start, first, "line {index}");
        assert!((line.height - expected_height).abs() < 0.001, "line {index}");
        assert!((line.baseline - expected_baseline).abs() < 0.001, "line {index}");
    }
}

#[test]
fn test_newlines() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("Hello\nWorld");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);

    // The explicit newline should produce two lines
    assert_eq!(cache.lines.len(), 2);

    // The first line should cover 'Hello' and the newline that terminates it
    assert_eq!(cache.lines[0].range, 0..6);
    assert_eq!(cache.lines[1].range, 6..11);

    // The second line's baseline should be below the first line's
    let baselines = absolute_baselines(&cache);
    assert!(baselines[1] < baselines[0]);
}

#[test]
fn test_lines_store_running_height_totals() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("Hello\nWorld\nAgain");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 3);

    let mut expected_height = 0.0;
    for line in &cache.lines {
        expected_height += line.height;
        assert_eq!(line.height_so_far, expected_height);
    }

    // Glyphs are stored relative to their line's baseline, so their y positions don't include the line's
    // position or baseline (which means repositioning a line doesn't require rewriting its glyphs)
    for line in &cache.lines {
        for run in &line.runs {
            for glyph_idx in 0..run.glyphs.len() {
                assert!(run.y_offset(glyph_idx).abs() < 0.01, "glyph y position {} is not relative to the baseline", run.y_offset(glyph_idx));
            }
        }
    }
}

#[test]
fn test_multiple_attributes() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("Hello world");
    rope.set_attributes(0..rope.len(), lato_attribute((1.0, 0.0, 0.0, 1.0)));
    rope.set_attributes(6..rope.len(), lato_attribute((0.0, 0.0, 1.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);

    // The text should fit on a single line, but with two runs (one for each colour)
    assert_eq!(cache.lines.len(), 1);
    assert_eq!(cache.lines[0].runs.len(), 2);

    // Drawing should produce a fill colour for each run
    let mut drawing = vec![];
    cache.draw(&mut drawing, UiPoint(0.0, 0.0), None);

    let fill_colors = drawing.iter()
        .filter_map(|draw| match draw { Draw::FillColor(color) => Some(*color), _ => None })
        .collect::<Vec<_>>();

    assert_eq!(fill_colors.len(), 2);
}

#[test]
fn test_utf8_text() {
    let mut cache = test_layout_cache();

    // 'Héllo' is 6 bytes (the 'é' takes two)
    let mut rope = test_rope("H\u{e9}llo");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);

    assert_eq!(cache.lines.len(), 1);
    assert_eq!(cache.lines[0].range, 0..6);
    assert!(cache.lines[0].runs[0].glyphs.len() > 0);
}

#[test]
fn test_long_word_is_not_split_at_a_chunk_boundary() {
    let mut cache = test_layout_cache();
    let text      = "a".repeat(5000);
    let mut rope  = test_rope(&text);
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    // The whole word is wider than the wrapping width, but it must still be shaped as one token. Splitting it
    // into 4096-cell chunks would incorrectly wrap the remainder onto a second line.
    cache.layout(&rope, 50.0, 18.0);

    assert_eq!(cache.lines.len(), 1);
    assert_eq!(cache.lines[0].range, 0..text.len());
    assert_eq!(cache.lines[0].runs.len(), 1);
    assert_eq!(cache.lines[0].runs[0].glyphs.len(), text.len());
}

#[test]
fn test_chunk_boundaries_preserve_layout() {
    // This is large enough to require more than one chunk when all the text shares an attribute
    let word = "abcdefghijklmnopqrstuvwxyz0123456789abcd ";
    let text = word.repeat(110);

    let mut actual = test_layout_cache();
    let mut actual_rope = test_rope(&text);
    actual_rope.set_attributes(0..actual_rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    actual.layout(&actual_rope, 120.0, 18.0);

    // Alternate the colour at every word boundary in a reference layout. Its short attribute extents prevent
    // chunking, but its tokens and font metrics are otherwise identical to the uniformly formatted layout.
    let mut expected = test_layout_cache();
    let mut expected_rope = test_rope(&text);
    for (word_index, (space_index, _)) in text.match_indices(' ').enumerate() {
        let color = if word_index % 2 == 0 {
            (1.0, 0.0, 0.0, 1.0)
        } else {
            (0.0, 0.0, 1.0, 1.0)
        };
        let start = space_index + 1 - word.len();
        expected_rope.set_attributes(start..space_index + 1, lato_attribute(color));
    }
    expected.layout(&expected_rope, 120.0, 18.0);

    assert_eq!(actual.lines.len(), expected.lines.len());

    for (index, (actual_line, expected_line)) in actual.lines.iter().zip(&expected.lines).enumerate() {
        assert_eq!(actual_line.range, expected_line.range, "line {index}");
        assert_eq!(actual_line.width, expected_line.width, "line {index}");
        assert_eq!(actual_line.height, expected_line.height, "line {index}");

        let actual_glyphs = actual_line.runs.iter().flat_map(|run| run.glyphs.iter()).collect::<Vec<_>>();
        let expected_glyphs = expected_line.runs.iter().flat_map(|run| run.glyphs.iter()).collect::<Vec<_>>();
        assert_eq!(actual_glyphs, expected_glyphs, "line {index}");
    }

    assert_eq!(actual.size(), expected.size());
}

#[test]
fn test_utf8_split_across_attribute_boundary() {
    // Splitting a multi-byte character between attributes must not move the line's cell range outside the rope.
    // The whole character takes the attributes of its final part.
    //
    // 'aéb' is 4 bytes: 'a' (0), 'é' (1..3), 'b' (3). Split the attribute range between the two bytes of 'é'.
    let mut rope = test_rope("a\u{e9}b");
    let red      = lato_attribute((1.0, 0.0, 0.0, 1.0));
    let blue     = lato_attribute((0.0, 0.0, 1.0, 1.0));
    rope.set_attributes(0..2, red);
    rope.set_attributes(2..4, blue);

    let mut cache = test_layout_cache();
    cache.layout(&rope, 1000.0, 18.0);

    let rope_len = rope.len();

    for (line_idx, line) in cache.lines.iter().enumerate() {
        assert!(
            line.range.end <= rope_len,
            "line {} range {:?} extends past the end of the rope ({} cells)",
            line_idx, line.range, rope_len
        );

    }

    // The whole character takes the attributes of its final part, so 'é' belongs to the blue range:
    // the red run covers just 'a' and the blue run covers 'é' and 'b'
    assert_eq!(cache.lines.len(), 1);
    assert_eq!(cache.lines[0].range, 0..4);
    assert_eq!(cache.lines[0].runs.len(), 2);
    assert_eq!(cache.lines[0].runs[0].glyphs.len(), 1);
    assert_eq!(*cache.lines[0].runs[0].color, Color::Rgba(1.0, 0.0, 0.0, 1.0));
    assert_eq!(cache.lines[0].runs[1].glyphs.len(), 2);
    assert_eq!(*cache.lines[0].runs[1].color, Color::Rgba(0.0, 0.0, 1.0, 1.0));
}

#[test]
fn test_utf8_split_at_multiple_boundaries() {
    // A three-byte character ('€' = 0xE2 0x82 0xAC) whose bytes are covered by three different attribute
    // ranges. The whole character must take the attributes of its final part (blue), regardless of the
    // boundaries falling inside it.
    let mut rope = test_rope("a\u{20ac}b");
    let red      = lato_attribute((1.0, 0.0, 0.0, 1.0));
    let green    = lato_attribute((0.0, 1.0, 0.0, 1.0));
    let blue     = lato_attribute((0.0, 0.0, 1.0, 1.0));
    rope.set_attributes(0..2, red);   // 'a' + first byte of '€'
    rope.set_attributes(2..3, green); // second byte of '€'
    rope.set_attributes(3..5, blue);  // final byte of '€' + 'b'

    let mut cache = test_layout_cache();
    cache.layout(&rope, 1000.0, 18.0);

    // The character is formatted with the attributes on its final byte, so '€' goes with the blue range
    assert_eq!(cache.lines.len(), 1);
    assert_eq!(cache.lines[0].range, 0..5);
    assert_eq!(cache.lines[0].runs.len(), 2);
    assert_eq!(cache.lines[0].runs[0].glyphs.len(), 1);
    assert_eq!(*cache.lines[0].runs[0].color, Color::Rgba(1.0, 0.0, 0.0, 1.0));
    assert_eq!(cache.lines[0].runs[1].glyphs.len(), 2);
    assert_eq!(*cache.lines[0].runs[1].color, Color::Rgba(0.0, 0.0, 1.0, 1.0));
}

#[test]
fn test_empty_rope() {
    let mut cache = test_layout_cache();

    let rope = RichText::new();
    cache.layout(&rope, 1000.0, 18.0);

    assert_eq!(cache.lines.len(), 0);
    assert_eq!(cache.size(), UiSize(0.0, 0.0));

    let mut drawing = vec![];
    cache.draw(&mut drawing, UiPoint(0.0, 0.0), None);
    assert!(drawing.is_empty());
}

///
/// Builds a rope with one line per entry (separated by newlines), all using the same attribute
///
fn multiline_rope(lines: &[&str]) -> RichText {
    let text = lines.join("\n");
    let mut rope = test_rope(&text);
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));
    rope
}

///
/// The number of glyph-drawing instructions in a drawing (one per run that has glyphs)
///
fn glyph_draw_count(drawing: &[Draw]) -> usize {
    drawing.iter()
        .filter(|draw| matches!(draw, Draw::Font(_, FontOp::DrawGlyphs(glyphs)) if !glyphs.is_empty()))
        .count()
}

///
/// The y position of the top of each line, relative to the layout origin (negative, since the layout grows
/// downwards)
///
fn line_tops(cache: &RichTextLayoutCache) -> Vec<f32> {
    cache.lines.iter().map(|line| line.top()).collect()
}

#[test]
fn test_draw_region_culls_lines_outside_the_region() {
    // Five lines, each on its own row
    let mut cache = test_layout_cache();
    let rope      = multiline_rope(&["First", "Second", "Third", "Fourth", "Fifth"]);
    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 5);

    // Drawing everything produces a glyph instruction for every line
    let mut all = vec![];
    cache.draw(&mut all, UiPoint(0.0, 0.0), None);
    assert_eq!(glyph_draw_count(&all), 5);

    // The lines are laid out top to bottom, so line 0 is at the top and line 4 at the bottom
    let tops = line_tops(&cache);
    assert!(tops[0] > tops[1] && tops[1] > tops[2] && tops[2] > tops[3] && tops[3] > tops[4]);

    // A region covering only the middle line (line 2) should draw the middle line and not the lines far above
    // or below it. The region is given in layout coordinates (the same space as the line tops), where the top of
    // the layout is 0 and lines run downwards, so line 2's top is `tops[2]` (negative) and its bottom is
    // `tops[2] - height`. UiRect's origin is its bottom edge, so the region starts at the line's bottom.
    let line_height = cache.lines[2].height;
    let region      = UiRect::new(UiPoint(0.0, (tops[2] - line_height) as f64), UiSize(1000.0, line_height as f64));

    let mut middle = vec![];
    cache.draw(&mut middle, UiPoint(0.0, 0.0), Some(region));

    // The middle line must be among those drawn, and the topmost and bottommost lines must not be (the region is
    // in the middle of the layout, so the clipping should have removed the lines at either end)
    let drawn_ys: Vec<f32> = middle.iter()
        .filter_map(|draw| match draw {
            Draw::Font(_, FontOp::DrawGlyphs(glyphs)) => glyphs.first().map(|g| g.location.1),
            _                                        => None,
        })
        .collect();
    assert!(!drawn_ys.is_empty(), "the middle line should have been drawn");
    assert!(drawn_ys.len() < 5, "the region should have culled some lines (drew {})", drawn_ys.len());

    // The middle line's glyphs sit at its baseline, which must be one of the drawn y positions
    let middle_baseline = cache.lines[2].baseline + tops[2];
    assert!(drawn_ys.iter().any(|y| (*y - middle_baseline).abs() < 0.01),
        "the middle line's baseline {} is not among the drawn y positions {:?}", middle_baseline, drawn_ys);
}

#[test]
fn test_draw_region_below_the_last_line_draws_nothing() {
    let mut cache = test_layout_cache();
    let rope      = multiline_rope(&["First", "Second", "Third"]);
    cache.layout(&rope, 1000.0, 18.0);

    // A region entirely below the bottom of the layout should not draw any of the lines. The bottom of the
    // layout is `-size().1` in layout coordinates, so a region whose top (origin + height, as UiRect's origin is
    // its bottom edge) is well below that is entirely outside.
    let region = UiRect::new(UiPoint(0.0, -(cache.size().1 + 150.0)), UiSize(1000.0, 50.0));

    let mut drawing = vec![];
    cache.draw(&mut drawing, UiPoint(0.0, 0.0), Some(region));
    assert_eq!(glyph_draw_count(&drawing), 0);
}

#[test]
fn test_draw_region_above_the_first_line_draws_nothing() {
    let mut cache = test_layout_cache();
    let rope      = multiline_rope(&["First", "Second", "Third"]);
    cache.layout(&rope, 1000.0, 18.0);

    // A region entirely above the top of the layout should not draw any of the lines. The top of the layout is
    // 0 in layout coordinates and lines run downwards (negative), so a region whose bottom is above 0 is entirely
    // outside (UiRect's origin is its bottom edge, so this region covers 10..60).
    let region = UiRect::new(UiPoint(0.0, 10.0), UiSize(1000.0, 50.0));

    let mut drawing = vec![];
    cache.draw(&mut drawing, UiPoint(0.0, 0.0), Some(region));
    assert_eq!(glyph_draw_count(&drawing), 0);
}

#[test]
fn test_draw_region_matching_full_layout_draws_everything() {
    let mut cache = test_layout_cache();
    let rope      = multiline_rope(&["First", "Second", "Third", "Fourth", "Fifth"]);
    cache.layout(&rope, 1000.0, 18.0);

    // A region that covers the whole layout should draw every line, matching an unclipped draw. The layout runs
    // from 0 (top) down to `-size().1` (bottom) in layout coordinates, so the region's origin (its bottom edge)
    // is `-size().1` and its height is `size().1`.
    let region = UiRect::new(UiPoint(0.0, -cache.size().1), UiSize(1000.0, cache.size().1));

    let mut clipped = vec![];
    cache.draw(&mut clipped, UiPoint(0.0, 0.0), Some(region));

    let mut all = vec![];
    cache.draw(&mut all, UiPoint(0.0, 0.0), None);

    assert_eq!(glyph_draw_count(&clipped), glyph_draw_count(&all));
    assert_eq!(glyph_draw_count(&clipped), 5);
}

#[test]
fn test_draw_region_includes_line_that_reaches_into_it() {
    // A region positioned so that the first line's top is above the region but its bottom reaches into it: the
    // first line must still be drawn (the binary search finds the first line whose top is within the region, and
    // the start is wound back to include the line above that reaches down into the region).
    let mut cache = test_layout_cache();
    let rope      = multiline_rope(&["First", "Second", "Third", "Fourth", "Fifth"]);
    cache.layout(&rope, 1000.0, 18.0);

    let tops  = line_tops(&cache);
    let height = cache.lines[0].height;

    // A region whose top is just below the first line's top, so the first line's bottom (top - height) is below
    // the region's top and reaches into it. In layout coordinates the region's top is a little below tops[0].
    let region_top = tops[0] - height / 2.0;
    let region     = UiRect::new(UiPoint(0.0, (region_top - height) as f64), UiSize(1000.0, height as f64));

    let mut drawing = vec![];
    cache.draw(&mut drawing, UiPoint(0.0, 0.0), Some(region));

    // The first line's glyphs sit at its baseline, which must be among those drawn
    let first_baseline = cache.lines[0].baseline + tops[0];
    let drawn_ys: Vec<f32> = drawing.iter()
        .filter_map(|draw| match draw {
            Draw::Font(_, FontOp::DrawGlyphs(glyphs)) => glyphs.first().map(|g| g.location.1),
            _                                        => None,
        })
        .collect();
    assert!(drawn_ys.iter().any(|y| (*y - first_baseline).abs() < 0.01),
        "the first line reaches into the region but was not drawn (baselines: {}, drawn: {:?})", first_baseline, drawn_ys);
}

#[test]
fn test_draw_region_at_the_top_draws_the_first_lines() {
    // A region at the very top of the layout should draw the first line (and not the lines far below)
    let mut cache = test_layout_cache();
    let rope      = multiline_rope(&["First", "Second", "Third", "Fourth", "Fifth"]);
    cache.layout(&rope, 1000.0, 18.0);

    let height = cache.lines[0].height;
    let region = UiRect::new(UiPoint(0.0, -height as f64), UiSize(1000.0, height as f64));

    let mut drawing = vec![];
    cache.draw(&mut drawing, UiPoint(0.0, 0.0), Some(region));

    let first_baseline = cache.lines[0].baseline;
    let drawn_ys: Vec<f32> = drawing.iter()
        .filter_map(|draw| match draw {
            Draw::Font(_, FontOp::DrawGlyphs(glyphs)) => glyphs.first().map(|g| g.location.1),
            _                                        => None,
        })
        .collect();
    assert!(!drawn_ys.is_empty(), "the first line should be drawn");
    assert!(drawn_ys.len() < 5, "the lines far below should be culled (drew {})", drawn_ys.len());
    assert!(drawn_ys.iter().any(|y| (*y - first_baseline).abs() < 0.01),
        "the first line's baseline {} is not among the drawn y positions {:?}", first_baseline, drawn_ys);
}
