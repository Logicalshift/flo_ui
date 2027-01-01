use super::helpers::*;

use flo_ui_messages::rich_text::*;

use flo_rope::{Rope, RopeAction, RopeMut};

#[test]
fn test_apply_action_replace() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("Hello world");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);

    // Replace 'world' with 'there'
    let action = RopeAction::Replace(6..11, b"there".to_vec());
    cache.apply_action(std::iter::once(action));

    // The text should now be 'Hello there' (still 11 cells)
    assert_eq!(cache.lines.len(), 1);
    assert_eq!(cache.lines[0].range, 0..11);

    // The stored rope should reflect the change
    let cells = cache.rope().read_cells(0..cache.rope().len()).copied().collect::<Vec<u8>>();
    assert_eq!(String::from_utf8_lossy(&cells), "Hello there");
}

#[test]
fn test_apply_action_set_attributes() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("Hello world");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 1);
    assert_eq!(cache.lines[0].runs.len(), 1);

    // Change the attributes of 'world'
    let action = RopeAction::SetAttributes(6..11, lato_attribute((1.0, 0.0, 0.0, 1.0)));
    cache.apply_action(std::iter::once(action));

    // The text should now be drawn in two runs (one for each colour)
    assert_eq!(cache.lines.len(), 1);
    assert_eq!(cache.lines[0].runs.len(), 2);
}

#[test]
fn test_apply_action_updates_word_wrapping() {
    let mut cache = test_layout_cache();
    let mut rope  = wrapping_rope("abcdefghijklmnopqrst", WordWrapping::Whitespace);

    cache.layout(&rope, 50.0, 18.0);
    assert_eq!(cache.lines.len(), 1);

    // Changing only the wrapping attribute must re-layout the affected text
    let mut midword = lato_attribute((0.0, 0.0, 0.0, 1.0));
    midword.word_wrapping = WordWrapping::Midword;
    let action = RopeAction::SetAttributes(0..rope.len(), midword.clone());
    cache.apply_action(std::iter::once(action.clone()));

    assert!(cache.lines.len() > 1);
    rope.edit(action);

    let mut full = test_layout_cache();
    full.layout(&rope, 50.0, 18.0);
    assert_layouts_match(&cache, &full, "change from Whitespace to Midword");

    // Switching to None must likewise remove all automatic wraps
    let mut none = midword;
    none.word_wrapping = WordWrapping::None;
    let action = RopeAction::SetAttributes(0..rope.len(), none);
    cache.apply_action(std::iter::once(action.clone()));

    assert_eq!(cache.lines.len(), 1);
    rope.edit(action);
    full.layout(&rope, 50.0, 18.0);
    assert_layouts_match(&cache, &full, "change from Midword to None");
}

#[test]
fn test_apply_action_midword_matches_full_relayout() {
    let mut cache = test_layout_cache();
    let mut rope  = wrapping_rope("abcdefghijklmnopqrstuvwxyz\nABCDEFGHIJKLMNOPQRSTUVWXYZ\ntail", WordWrapping::Midword);
    let mut full  = test_layout_cache();

    cache.layout(&rope, 50.0, 18.0);
    assert!(cache.lines.len() > 3);

    // Keep the rope length constant so all of the ranges remain valid. Changing wide letters to narrow ones (and
    // vice versa), whitespace and newlines exercises re-wrapping both within and after a split word.
    let actions = vec![
        RopeAction::Replace(2..8, b"WWWWWW".to_vec()),
        RopeAction::Replace(10..16, b"iiiiii".to_vec()),
        RopeAction::Replace(18..24, b"      ".to_vec()),
        RopeAction::Replace(7..13, b"XYZ\nABC".to_vec()),
        RopeAction::Replace(0..6, b"mmmmmm".to_vec()),
    ];

    for action in actions {
        cache.apply_action(std::iter::once(action.clone()));
        rope.edit(action.clone());
        full.layout(&rope, 50.0, 18.0);

        assert_layouts_match(&cache, &full, &format!("Midword action {:?}", action));
    }
}

#[test]
fn test_apply_action_soft_hyphenation_matches_full_relayout() {
    let max_width = lato_text_width("hy-", 18.0).max(lato_text_width("phen", 18.0)) + 1.0;
    let mut cache = test_layout_cache();
    let mut full = test_layout_cache();
    let mut rope = wrapping_rope("h\u{00ad}y\u{00ad}phen", WordWrapping::SoftHyphenation);

    cache.layout(&rope, max_width, 18.0);
    assert!(cache.lines[0].displays_soft_hyphen);

    // Edit the prefix, remove and reinsert the first soft hyphen, then remove the second. Length changes exercise
    // re-used line ranges as well as adding and removing displayed hyphens.
    let actions = vec![
        RopeAction::Replace(0..1, b"j".to_vec()),
        RopeAction::Replace(1..3, vec![]),
        RopeAction::Replace(1..1, "\u{00ad}".as_bytes().to_vec()),
        RopeAction::Replace(4..6, vec![]),
    ];

    for action in actions {
        cache.apply_action(std::iter::once(action.clone()));
        rope.edit(action.clone());
        full.layout(&rope, max_width, 18.0);

        assert_layouts_match(&cache, &full, &format!("soft hyphen action {:?}", action));
    }
}

#[test]
fn test_apply_action_matches_full_relayout() {
    // Check that applying an action incrementally produces the same layout as re-laying out the whole rope
    let actions = vec![
        RopeAction::Replace(6..11, b"there".to_vec()),
        RopeAction::SetAttributes(0..5, lato_attribute((1.0, 0.0, 0.0, 1.0))),
        RopeAction::ReplaceAttributes(6..11, b"there".to_vec(), lato_attribute((0.0, 1.0, 0.0, 1.0))),
        RopeAction::Replace(0..0, b"Oh, ".to_vec()),
        RopeAction::Replace(11..11, b"!".to_vec()),
    ];

    for action in actions {
        let mut cache = test_layout_cache();

        let mut rope = test_rope("Hello world");
        rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

        cache.layout(&rope, 1000.0, 18.0);

        // Apply the action incrementally and keep a copy of the result
        cache.apply_action(std::iter::once(action.clone()));
        let incremental_lines = cache.lines.clone();
        let incremental_size  = cache.size();

        // Apply the same action to the caller's rope and re-lay out the whole thing
        rope.edit(action.clone());
        cache.layout(&rope, 1000.0, 18.0);

        assert_eq!(cache.lines.len(), incremental_lines.len(), "action: {:?}", action);
        assert_eq!(cache.size(), incremental_size, "action: {:?}", action);

        for (incremental, full) in incremental_lines.iter().zip(cache.lines.iter()) {
            assert_eq!(incremental.range, full.range, "action: {:?}", action);
            assert_eq!(incremental.width, full.width, "action: {:?}", action);
            assert_eq!(incremental.height, full.height, "action: {:?}", action);
            assert_eq!(incremental.runs.len(), full.runs.len(), "action: {:?}", action);

            for (incremental_run, full_run) in incremental.runs.iter().zip(full.runs.iter()) {
                assert_eq!(incremental_run.font, full_run.font, "action: {:?}", action);
                assert_eq!(incremental_run.color, full_run.color, "action: {:?}", action);
                assert_eq!(incremental_run.glyphs, full_run.glyphs, "action: {:?}", action);
            }
        }
    }
}

#[test]
fn test_apply_action_matches_full_relayout_multiline() {
    // Check that a partial re-layout (which keeps the lines that aren't affected) produces the same layout
    // as re-laying out the whole rope, for a rope that wraps onto multiple lines
    let actions = vec![
        // Change somewhere in the middle of the text
        RopeAction::Replace(20..25, b"XYZ".to_vec()),
        RopeAction::SetAttributes(15..30, lato_attribute((1.0, 0.0, 0.0, 1.0))),
        // Append at the end
        RopeAction::Replace(43..43, b" again".to_vec()),
    ];

    for action in actions {
        let mut cache = test_layout_cache();

        let mut rope = test_rope("The quick brown fox jumps over the lazy dog");
        rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

        // Lay out at a width that wraps the text onto multiple lines
        cache.layout(&rope, 120.0, 18.0);
        assert!(cache.lines.len() > 1);

        // Apply the action incrementally and keep a copy of the result
        cache.apply_action(std::iter::once(action.clone()));
        let incremental_lines = cache.lines.clone();
        let incremental_size  = cache.size();

        // Apply the same action to the caller's rope and re-lay out the whole thing
        rope.edit(action.clone());
        cache.layout(&rope, 120.0, 18.0);

        assert_eq!(cache.lines.len(), incremental_lines.len(), "action: {:?}", action);
        assert_eq!(cache.size(), incremental_size, "action: {:?}", action);

        for (incremental, full) in incremental_lines.iter().zip(cache.lines.iter()) {
            assert_eq!(incremental.range, full.range, "action: {:?}", action);
            assert_eq!(incremental.width, full.width, "action: {:?}", action);
            assert_eq!(incremental.height, full.height, "action: {:?}", action);
            assert_eq!(incremental.runs.len(), full.runs.len(), "action: {:?}", action);

            for (incremental_run, full_run) in incremental.runs.iter().zip(full.runs.iter()) {
                assert_eq!(incremental_run.font, full_run.font, "action: {:?}", action);
                assert_eq!(incremental_run.color, full_run.color, "action: {:?}", action);
                assert_eq!(incremental_run.glyphs, full_run.glyphs, "action: {:?}", action);
            }
        }
    }
}

#[test]
fn test_apply_action_random_matches_full_relayout() {
    // Apply a sequence of random edits incrementally, checking after each one that the incremental layout is
    // identical to a full re-layout of the rope. This catches cases where keeping a line that looks
    // unaffected turns out to be wrong (eg, because the following text now fits onto it).
    let mut state: u64 = 0x0123_4567_89ab_cdef;
    let mut rand       = move || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as usize
    };

    let black = lato_attribute((0.0, 0.0, 0.0, 1.0));
    let red   = lato_attribute((1.0, 0.0, 0.0, 1.0));

    // Start with a rope that wraps onto several lines
    let mut reference = test_rope("The quick brown fox jumps over the lazy dog");
    reference.set_attributes(0..reference.len(), black.clone());

    let mut cache = test_layout_cache();
    cache.layout(&reference, 120.0, 18.0);

    // A second cache that is used to perform the full re-layout that the incremental layout is compared to
    let mut full = test_layout_cache();

    for iteration in 0..10 {
        let len = reference.len();

        // Build a random action (a replacement, an attribute change or both)
        let action = match rand() % 3 {
            0 => {
                let start       = if len == 0 { 0 } else { rand() % (len + 1) };
                let end         = start + if len > start { rand() % (len - start + 1) } else { 0 };
                let new_text: Vec<u8> = (0..rand() % 5).map(|_| random_cell(&mut rand)).collect();
                RopeAction::Replace(start..end, new_text)
            },

            1 => {
                if len == 0 {
                    RopeAction::SetAttributes(0..0, red.clone())
                } else {
                    let start = rand() % len;
                    let end   = start + 1 + rand() % (len - start);
                    RopeAction::SetAttributes(start..end, red.clone())
                }
            },

            _ => {
                let color = if rand() % 2 == 0 { red.clone() } else { black.clone() };

                if len == 0 {
                    RopeAction::ReplaceAttributes(0..0, vec![], color)
                } else {
                    let start       = rand() % len;
                    let end         = start + 1 + rand() % (len - start);
                    let cells: Vec<u8> = (start..end).map(|_| random_cell(&mut rand)).collect();
                    RopeAction::ReplaceAttributes(start..end, cells, color)
                }
            },
        };

        // Apply the action incrementally to the cache, and to the reference rope
        reference.edit(action.clone());
        cache.apply_action(std::iter::once(action.clone()));

        // Lay the reference rope out from scratch
        full.layout(&reference, 120.0, 18.0);

        // The incremental layout must be identical to the full re-layout
        let context = format!("iteration {} action {:?}", iteration, action);

        assert_eq!(cache.lines.len(), full.lines.len(), "{}", context);
        assert_eq!(cache.size(), full.size(), "{}", context);

        for (incremental, expected) in cache.lines.iter().zip(full.lines.iter()) {
            assert_eq!(incremental.range, expected.range, "{}", context);
            assert_eq!(incremental.width, expected.width, "{}", context);
            assert_eq!(incremental.height, expected.height, "{}", context);
            assert_eq!(incremental.runs.len(), expected.runs.len(), "{}", context);

            for (incremental_run, expected_run) in incremental.runs.iter().zip(expected.runs.iter()) {
                assert_eq!(incremental_run.font, expected_run.font, "{}", context);
                assert_eq!(incremental_run.color, expected_run.color, "{}", context);
                assert_eq!(incremental_run.glyphs, expected_run.glyphs, "{}", context);
            }
        }
    }
}

#[test]
fn test_apply_action_reuses_unchanged_suffix() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("AAA\nBBB\nCCC");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 3);

    // Put a sentinel glyph id on the last line: if the suffix is re-used this survives, but if the line is
    // re-laid out it gets the real glyph ids back
    let sentinel = 0xbeef_u16;
    cache.lines[2].runs[0].glyphs[0].id = sentinel;

    // Change the first line (same length, so the following lines don't move)
    let action = RopeAction::Replace(0..3, b"XXX".to_vec());
    cache.apply_action(std::iter::once(action.clone()));

    assert_eq!(cache.lines.len(), 3);

    // The last line should have been re-used rather than regenerated
    assert_eq!(cache.lines[2].runs[0].glyphs[0].id, sentinel);

    // And the reused layout should still match a full re-layout
    rope.edit(action);

    let mut full = test_layout_cache();
    full.layout(&rope, 1000.0, 18.0);

    assert_eq!(cache.lines.len(), full.lines.len());
    for (incremental, expected) in cache.lines.iter().zip(full.lines.iter()) {
        assert_eq!(incremental.range, expected.range);
        assert_eq!(incremental.width, expected.width);
        assert_eq!(incremental.height, expected.height);
    }
}

#[test]
fn test_apply_action_reuses_suffix_beyond_the_text_chunk_size() {
    let mut cache = test_layout_cache();
    let line      = "A".repeat(100);
    let text      = (line.clone() + "\n").repeat(44) + &line;
    let mut rope  = test_rope(&text);
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);
    assert!(rope.len() > 4096);

    // A sentinel on the last line shows that the edit stops at the first re-usable line rather than laying out
    // the uniformly formatted suffix
    let sentinel = 0xbeef_u16;
    cache.lines.last_mut().unwrap().runs[0].glyphs[0].id = sentinel;

    let action = RopeAction::Replace(0..3, b"XXX".to_vec());
    cache.apply_action(std::iter::once(action.clone()));

    assert_eq!(cache.lines.last().unwrap().runs[0].glyphs[0].id, sentinel);

    rope.edit(action);
    let mut full = test_layout_cache();
    full.layout(&rope, 1000.0, 18.0);
    full.lines.last_mut().unwrap().runs[0].glyphs[0].id = sentinel;
    assert_layouts_match(&cache, &full, "edit larger than the text chunk size");
}

#[test]
fn test_apply_action_reuses_suffix_when_length_changes() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("AAA\nBBB\nCCC");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 3);

    // Put a sentinel glyph id on the last line (so we can tell whether it was reused)
    let sentinel            = 0xbeef_u16;
    let last_range_before   = cache.lines[2].range.clone();
    cache.lines[2].runs[0].glyphs[0].id = sentinel;

    // Insert a cell at the end of the first line, so the following lines shift by one cell
    let action = RopeAction::Replace(3..3, b"Z".to_vec());
    cache.apply_action(std::iter::once(action.clone()));

    assert_eq!(cache.lines.len(), 3);

    // The last line should have been reused, with its range shifted by the inserted cell
    assert_eq!(cache.lines[2].runs[0].glyphs[0].id, sentinel);
    assert_eq!(cache.lines[2].range, (last_range_before.start + 1)..(last_range_before.end + 1));

    // And the reused layout should still match a full re-layout
    rope.edit(action);

    let mut full = test_layout_cache();
    full.layout(&rope, 1000.0, 18.0);

    assert_eq!(cache.lines.len(), full.lines.len());
    for (incremental, expected) in cache.lines.iter().zip(full.lines.iter()) {
        assert_eq!(incremental.range, expected.range);
        assert_eq!(incremental.width, expected.width);
        assert_eq!(incremental.height, expected.height);
    }
}

#[test]
fn test_apply_action_preserves_unaffected_lines() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("The quick brown fox jumps over the lazy dog");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    // Lay out the text at a width that wraps it onto multiple lines
    cache.layout(&rope, 120.0, 18.0);
    assert!(cache.lines.len() > 1);

    // Keep a copy of the first line
    let first_line_before = cache.lines[0].clone();

    // Apply an action that only affects the end of the text
    let action = RopeAction::Replace(rope.len() - 3..rope.len(), b"cat".to_vec());
    cache.apply_action(std::iter::once(action));

    // The first line should be untouched (same cells, metrics and glyphs)
    assert_eq!(cache.lines[0].range, first_line_before.range);
    assert_eq!(cache.lines[0].width, first_line_before.width);
    assert_eq!(cache.lines[0].height, first_line_before.height);
    assert_eq!(cache.lines[0].runs.len(), first_line_before.runs.len());

    for (run_before, run_after) in first_line_before.runs.iter().zip(cache.lines[0].runs.iter()) {
        assert_eq!(run_before.glyphs, run_after.glyphs);
    }
}

#[test]
fn test_apply_action_append_and_remove() {
    let mut cache = test_layout_cache();

    let mut rope = test_rope("Hello");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 1);

    // Appending text at the end should extend the layout
    let action = RopeAction::Replace(5..5, b" world".to_vec());
    cache.apply_action(std::iter::once(action));
    rope.edit(RopeAction::Replace(5..5, b" world".to_vec()));

    assert_eq!(cache.lines.len(), 1);
    assert_eq!(cache.lines[0].range, 0..11);

    // Removing that text should bring it back
    let action = RopeAction::Replace(5..11, vec![]);
    cache.apply_action(std::iter::once(action));
    rope.edit(RopeAction::Replace(5..11, vec![]));

    assert_eq!(cache.lines.len(), 1);
    assert_eq!(cache.lines[0].range, 0..5);
}

#[test]
fn test_apply_action_before_first_rendered_cell() {
    let black = lato_attribute((0.0, 0.0, 0.0, 1.0));
    let red   = lato_attribute((1.0, 0.0, 0.0, 1.0));

    // The first two cells use the default font, and the last cell uses Lato
    let mut rope = test_rope("cur");
    rope.set_attributes(2..3, black.clone());

    // Reproduce the state where the default font is unavailable without depending on the system fonts:
    // lay out the Lato suffix on its own, then move its ranges into the coordinates of the full rope
    let mut suffix = test_rope("r");
    suffix.set_attributes(0..1, black.clone());

    let mut cache = test_layout_cache();
    cache.layout(&suffix, 1000.0, 18.0);
    cache.lines[0].range          = 2..3;
    cache.rope                    = rope.clone();

    // Give the previously skipped cells a bundled font, so that they should now be included in the layout
    let action = RopeAction::SetAttributes(0..2, red);
    cache.apply_action(std::iter::once(action.clone()));

    let incremental_lines = cache.lines.clone();
    let incremental_size  = cache.size();

    rope.edit(action);
    cache.layout(&rope, 1000.0, 18.0);

    assert_eq!(incremental_lines.len(), cache.lines.len());
    for (incremental, full) in incremental_lines.iter().zip(cache.lines.iter()) {
        assert_eq!(incremental.range, full.range);
        assert_eq!(incremental.baseline, full.baseline);
        assert_eq!(incremental.width, full.width);
        assert_eq!(incremental.height, full.height);
        assert_eq!(incremental.runs.len(), full.runs.len());

        for (incremental_run, full_run) in incremental.runs.iter().zip(full.runs.iter()) {
            assert_eq!(incremental_run.font, full_run.font);
            assert_eq!(incremental_run.color, full_run.color);
            assert_eq!(incremental_run.glyphs, full_run.glyphs);
        }
    }
    assert_eq!(incremental_size, cache.size());
}

#[test]
fn test_apply_action_before_first_rendered_cell_with_trailing_newline() {
    let black = lato_attribute((0.0, 0.0, 0.0, 1.0));
    let red   = lato_attribute((1.0, 0.0, 0.0, 1.0));

    let mut rope = test_rope("cur\n");
    rope.set_attributes(2..4, black.clone());

    // Lay out the suffix independently to reproduce a skipped prefix without relying on system fonts
    let mut suffix = test_rope("r\n");
    suffix.set_attributes(0..2, black.clone());

    let mut cache = test_layout_cache();
    cache.layout(&suffix, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 2);
    assert_eq!(cache.lines[1].range, 0..0);

    cache.lines[0].range          = 2..4;
    cache.rope                    = rope.clone();

    // The trailing empty line must not prevent the skipped prefix from being re-laid out
    cache.apply_action(std::iter::once(RopeAction::SetAttributes(0..2, red)));

    assert_eq!(cache.lines.len(), 2);
    assert_eq!(cache.lines[0].range, 0..4);
    assert_eq!(cache.lines[0].runs.len(), 2);
    assert_eq!(cache.lines[1].range, 0..0);
}
#[test]
fn test_apply_action_batch_matches_full_relayout() {
    // A whole batch of actions applied in one call must produce the same layout as applying the same actions one
    // at a time, and as applying them all to the rope and re-laying it out from scratch.
    let mut cache = test_layout_cache();

    let mut rope = test_rope("The quick brown fox jumps over the lazy dog");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 160.0, 18.0);
    assert!(cache.lines.len() > 1);

    // Ranges are in the coordinates of the rope after the preceding actions in the batch, and the length changes
    let actions = vec![
        RopeAction::Replace(4..9, b"slow".to_vec()),
        RopeAction::SetAttributes(0..3, lato_attribute((1.0, 0.0, 0.0, 1.0))),
        RopeAction::Replace(20..23, b"cat".to_vec()),
        RopeAction::Replace(rope.len() - 3..rope.len(), b"dogs".to_vec()),
    ];

    // Apply the batch to a cache that is laid out from the original rope
    cache.apply_action(actions.clone());

    // Apply the actions one at a time to a second cache (also laid out from the original rope)
    let mut sequential = test_layout_cache();
    let mut original    = rope.clone();
    sequential.layout(&original, 160.0, 18.0);
    for action in actions.clone() {
        sequential.apply_action(std::iter::once(action));
    }

    // Apply all of the actions to the caller's rope and re-lay it out from scratch
    let mut edited = original.clone();
    for action in actions {
        edited.edit(action);
    }

    let mut full = test_layout_cache();
    full.layout(&edited, 160.0, 18.0);

    assert_layouts_match(&sequential, &full, "batch matches one-at-a-time");
    assert_layouts_match(&cache, &full, "batch matches full relayout");
    assert_eq!(cache.rope().len(), edited.len());
}

#[test]
fn test_apply_action_batch_reuses_unchanged_suffix() {
    // A batch that only changes the start of the rope should still re-use the unchanged suffix
    let mut cache = test_layout_cache();

    let mut rope = test_rope("AAA\nBBB\nCCC");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 3);

    // Put a sentinel glyph id on the last line so we can tell whether it was regenerated
    let sentinel            = 0xf00d_u16;
    let last_range_before   = cache.lines[2].range.clone();
    cache.lines[2].runs[0].glyphs[0].id = sentinel;

    // Insert a cell at the end of the first line and change the second line, so the last line only shifts
    let actions = vec![
        RopeAction::Replace(3..3, b"Z".to_vec()),
        RopeAction::Replace(5..8, b"YYY".to_vec()),
    ];
    cache.apply_action(actions.clone());

    assert_eq!(cache.lines.len(), 3);
    assert_eq!(cache.lines[2].runs[0].glyphs[0].id, sentinel);
    assert_eq!(cache.lines[2].range, (last_range_before.start + 1)..(last_range_before.end + 1));

    // The reused layout should still match what a full re-layout produces (ignoring the sentinel glyph id)
    for action in actions {
        rope.edit(action);
    }

    let mut full = test_layout_cache();
    full.layout(&rope, 1000.0, 18.0);

    assert_eq!(cache.lines.len(), full.lines.len());
    assert_eq!(cache.size(), full.size());
    for (incremental, expected) in cache.lines.iter().zip(full.lines.iter()) {
        assert_eq!(incremental.range, expected.range);
        assert_eq!(incremental.width, expected.width);
        assert_eq!(incremental.height, expected.height);
    }
}

#[test]
fn test_apply_action_rechecks_paragraph_start_before_reusing_padded_lines() {
    let mut attr = lato_attribute((0.0, 0.0, 0.0, 1.0));
    attr.padding = std::sync::Arc::new(RichTextPadding {
        top:        2.0,
        bottom:     3.0,
        first_line: 11.0,
        last_line:  7.0,
        ..Default::default()
    });

    let mut rope = test_rope("AA\nBB\nCC");
    rope.set_attributes(0..rope.len(), attr);

    let max_width = lato_text_width("AA", 18.0) + 1.0;
    let mut cache = test_layout_cache();
    cache.layout(&rope, max_width, 18.0);
    assert_eq!(cache.lines.len(), 3);

    // Turn both paragraph breaks into spaces. With this narrow width, CC still starts at cell 6 on a new line,
    // so its old layout is a suffix-reuse candidate. It is now a continuation line, however, and must not keep
    // the first-line padding from its old paragraph.
    let actions = vec![
        RopeAction::Replace(2..3, b" ".to_vec()),
        RopeAction::Replace(5..6, b" ".to_vec()),
    ];
    cache.apply_action(actions.clone());
    for action in actions {
        rope.edit(action);
    }

    let mut full = test_layout_cache();
    full.layout(&rope, max_width, 18.0);
    assert_layouts_match(&cache, &full, "paragraph start changes at a reusable suffix");
    assert!(!cache.lines[2].paragraph_start);
}

#[test]
fn test_apply_action_padding_matches_full_relayout_from_inside_a_paragraph() {
    let mut attr = lato_attribute((0.0, 0.0, 0.0, 1.0));
    attr.padding = std::sync::Arc::new(RichTextPadding {
        top:        2.0,
        bottom:     3.0,
        first_line: 11.0,
        last_line:  7.0,
        ..Default::default()
    });

    let mut rope = test_rope("aa aa aa aa");
    rope.set_attributes(0..rope.len(), attr);

    let max_width = lato_text_width("aa aa", 18.0) - 0.01;
    let mut cache = test_layout_cache();
    cache.layout(&rope, max_width, 18.0);
    assert!(cache.lines.len() >= 3);

    // Editing the final word starts partial layout on the preceding continuation line. It must recover that this
    // is not a paragraph start, and adding a word must also move the last-line padding to the new final line.
    let action = RopeAction::Replace(8..11, b" bb cc".to_vec());
    cache.apply_action(std::iter::once(action.clone()));
    rope.edit(action);

    let mut full = test_layout_cache();
    full.layout(&rope, max_width, 18.0);
    assert_layouts_match(&cache, &full, "padding after an edit inside a paragraph");
}

#[test]
fn test_apply_action_random_batch_matches_full_relayout() {
    // Build batches of random edits (whose ranges are in the coordinates of the rope after the preceding edits in
    // the batch) and check that applying the batch in one call matches a full re-layout. This exercises the
    // dirty-region tracking used to decide where suffix re-use can start when there are several actions.
    let mut state: u64 = 0xdead_beef_1234_5678;
    let mut rand       = move || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as usize
    };

    let black = lato_attribute((0.0, 0.0, 0.0, 1.0));
    let red   = lato_attribute((1.0, 0.0, 0.0, 1.0));

    for iteration in 0..20 {
        // Start from a rope that wraps onto several lines
        let mut reference = test_rope("The quick brown fox jumps over the lazy dog");
        reference.set_attributes(0..reference.len(), black.clone());

        let mut cache = test_layout_cache();
        cache.layout(&reference, 120.0, 18.0);

        // Build a batch of random actions, applying each to the reference rope as we go so the next range is valid
        let mut actions = vec![];
        for _ in 0..(1 + rand() % 5) {
            let len = reference.len();

            let action = match rand() % 3 {
                0 => {
                    let start       = if len == 0 { 0 } else { rand() % (len + 1) };
                    let end         = start + if len > start { rand() % (len - start + 1) } else { 0 };
                    let new_text: Vec<u8> = (0..rand() % 5).map(|_| random_cell(&mut rand)).collect();
                    RopeAction::Replace(start..end, new_text)
                },

                1 => {
                    if len == 0 {
                        RopeAction::SetAttributes(0..0, red.clone())
                    } else {
                        let start = rand() % len;
                        let end   = start + 1 + rand() % (len - start);
                        RopeAction::SetAttributes(start..end, red.clone())
                    }
                },

                _ => {
                    let color = if rand() % 2 == 0 { red.clone() } else { black.clone() };

                    if len == 0 {
                        RopeAction::ReplaceAttributes(0..0, vec![], color)
                    } else {
                        let start       = rand() % len;
                        let end         = start + 1 + rand() % (len - start);
                        let cells: Vec<u8> = (start..end).map(|_| random_cell(&mut rand)).collect();
                        RopeAction::ReplaceAttributes(start..end, cells, color)
                    }
                },
            };

            reference.edit(action.clone());
            actions.push(action);
        }

        // Apply the whole batch in one call, then compare against a full re-layout
        cache.apply_action(actions.clone());

        let mut full = test_layout_cache();
        full.layout(&reference, 120.0, 18.0);

        assert_layouts_match(&cache, &full, &format!("iteration {} actions {:?}", iteration, actions));
    }
}

#[test]
fn test_length_change_leaves_reused_tail_glyphs_untouched() {
    // Inserting cells before a re-used line shifts that line's own range, but its glyphs are stored relative to
    // the line and must be left untouched.
    let mut cache = test_layout_cache();

    let mut rope = test_rope("AAA\nBBB\nCCC");
    rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

    cache.layout(&rope, 1000.0, 18.0);
    assert_eq!(cache.lines.len(), 3);
    assert_eq!(cache.lines[2].range, 8..11);

    let sentinel = 0xbeef_u16;
    cache.lines[2].runs[0].glyphs[0].id = sentinel;

    // Insert a cell at the end of the first line: the last line is re-used and shifts by one cell
    let action = RopeAction::Replace(3..3, b"Z".to_vec());
    cache.apply_action(std::iter::once(action.clone()));

    assert_eq!(cache.lines[2].range, 9..12);
    assert_eq!(cache.lines[2].runs[0].glyphs[0].id, sentinel);

    // It must still match a full re-layout
    rope.edit(action);

    let mut full = test_layout_cache();
    full.layout(&rope, 1000.0, 18.0);
    full.lines[2].runs[0].glyphs[0].id = sentinel;

    assert_layouts_match(&cache, &full, "length change + reused tail");
}
