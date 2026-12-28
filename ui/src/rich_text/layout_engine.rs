use super::font_cache::*;
use super::layout_lines::*;
use super::rope_cells::*;
use super::suffix_reuse::SuffixReuse;
use super::text_tokenizer::*;

use crate::messages::RichText;

use flo_draw::canvas::*;
use flo_rope::Rope;

use std::collections::{HashSet};
use std::sync::*;

/// The maximum number of rope cells to copy and tokenize in one chunk of an attribute range.
///
/// Limiting the range gives `SuffixReuse` regular opportunities to stop a partial re-layout instead of reading
/// the rest of a uniformly formatted document first. The loop in `layout_range()` continues from the end of the
/// shortened range when more text needs to be laid out.
const MAX_TEXT_RANGE_CELLS: usize = 4096;

///
/// Claims the fonts that are used by a set of laid out lines
///
/// Each font is claimed once (the same font may be used by several runs).
///
pub(super) fn claim_fonts_for_lines(fonts: &Arc<Mutex<RichTextFontCache>>, lines: &[RichTextLayoutLine]) -> Vec<LoadedFont> {
    let mut claimed: Vec<LoadedFont>     = vec![];
    let mut claimed_ids: HashSet<FontId> = HashSet::new();

    let Ok(mut fonts) = fonts.lock() else {
        return claimed;
    };

    for line in lines {
        for run in &line.runs {
            if claimed_ids.insert(run.font) {
                if let Some(font) = fonts.claim(run.font) {
                    claimed.push(font);
                }
            }
        }
    }

    claimed
}

///
/// Lays out the text in a rope starting at the given position
///
/// Completed lines are pushed onto `lines`, and the line that is currently being built is updated in `line`.
/// The fonts that are used are claimed and added to `claimed_fonts`.
///
/// This is used both for laying out a whole rope (starting at position 0) and for re-laying out the part of a
/// rope that is affected by a `RopeAction` (starting at the first affected line).
///
/// If a `reuse` state is given, this stops early and returns the index into the old lines from which the rest of
/// the layout can be re-used (see `SuffixReuse`).
///
pub(super) fn layout_range(
    fonts:          &Arc<Mutex<RichTextFontCache>>,
    claimed_fonts:  &mut Vec<LoadedFont>,
    rope:           &RichText,
    start_pos:      usize,
    line:           &mut LineLayoutState,
    lines:          &mut Vec<RichTextLayoutLine>,
    max_width:      f32,
    em_size:        f32,
    mut reuse:      Option<&mut SuffixReuse>,
) -> Option<usize> {
    let rope_len = rope.len();
    let mut pos  = start_pos;

    // Walk the rope, reading the attributes that apply to each range of cells
    while pos < rope_len {
        // Read the attribute and the extent of the cells that use it
        let (attr, extent) = rope.read_attributes(pos);

        // The extent may start before `pos` (if `pos` falls in the middle of a range of cells that share an
        // attribute), so the text is read from `pos` rather than from the start of the extent
        let mut attribute_end = extent.end.max(pos + 1).min(rope_len);
        let mut attr          = attr;

        // Keep whole multi-byte characters within a single range: if the range would end in the middle of a
        // character, the character is left for the following range so that it is formatted according to its
        // final part. (Line-wide attributes such as the alignment use the attributes in effect at the end of
        // the line in the same way, and a range that splits a character can't be decoded reliably.)
        if attribute_end < rope_len && is_continuation_byte(rope, attribute_end) {
            let char_start = char_start_before(rope, attribute_end).max(pos);

            if char_start > pos {
                // End this range before the split character: the following range picks up the whole character
                attribute_end = char_start;
            } else {
                // The split character starts at `pos`, so read the whole character and format it with the
                // attributes that apply to its final part
                attribute_end = char_end_after(rope, pos);
                attr          = rope.read_attributes(attribute_end - 1).0;
            }
        }

        // Claim the font for this range of text
        let Some(font) = fonts.lock().ok().and_then(|mut fonts| fonts.font(&attr.font)) else {
            // If we can't load any font at all, skip this range
            pos = attribute_end;
            continue;
        };
        claimed_fonts.push(font.clone());

        // Process a large attribute extent in chunks. In particular, this lets suffix re-use stop an edit after
        // only a small part of a uniformly formatted document has been copied and tokenized. Keep the extent and
        // attributes for the next chunk so that finding them doesn't walk the rest of the rope again.
        while pos < attribute_end {
            let mut extent_end = attribute_end.min(pos.saturating_add(MAX_TEXT_RANGE_CELLS));

            // A chunk boundary must not split a UTF-8 character either
            if extent_end < attribute_end && is_continuation_byte(rope, extent_end) {
                let char_start = char_start_before(rope, extent_end).max(pos);
                extent_end     = if char_start > pos {
                    char_start
                } else {
                    char_end_after(rope, pos)
                };
            }

            // Read the text in this chunk
            let mut cells: Vec<u8> = rope.read_cells(pos..extent_end).copied().collect();

            if extent_end < attribute_end {
                if let Some(boundary) = token_boundary(&cells) {
                    // End at a token boundary so that chunking doesn't change word shaping or wrapping
                    extent_end = pos + boundary;
                    cells.truncate(boundary);
                } else {
                    // The window contains only part of one token (or isn't valid UTF-8). Read the whole attribute
                    // range rather than turning one token into several, which would change its shaped width.
                    extent_end = attribute_end;
                    cells      = rope.read_cells(pos..extent_end).copied().collect();
                }
            }

            let text = String::from_utf8_lossy(&cells);

            // Lay out the text, wrapping it into lines as necessary (stopping if the rest of the old layout can be
            // re-used from this point)
            let reuse_ref = reuse.as_mut().map(|reuse| &mut **reuse);
            if let Some(reuse_index) = layout_text_run(line, lines, &font, *attr.color, attr.line_layout.text_alignment, &text, pos, em_size, max_width, reuse_ref) {
                return Some(reuse_index);
            }

            // Every boundary is at least one cell past `pos`, so this also guards against looping forever
            pos = extent_end;
        }
    }

    None
}

///
/// Finds the start of the last token in a valid UTF-8 buffer
///
/// Returns `None` if the buffer contains only one token or isn't valid UTF-8. Splitting at the returned boundary
/// leaves the tokens on either side exactly as they would be if the buffer were tokenized in one piece.
///
fn token_boundary(cells: &[u8]) -> Option<usize> {
    let text           = std::str::from_utf8(cells).ok()?;
    let (last, _)      = tokenize(text).last()?;

    if last.start > 0 { Some(last.start) } else { None }
}

///
/// Lays out a run of text (a range of cells that share the same attributes), wrapping it into lines as necessary
///
/// Completed lines are pushed onto `lines`, and the line that is currently being built is updated in `line`.
///
/// If a `reuse` state is given, this stops early and returns the index into the old lines from which the rest of
/// the layout can be re-used (see `SuffixReuse`).
///
fn layout_text_run(
    line:           &mut LineLayoutState,
    lines:          &mut Vec<RichTextLayoutLine>,
    font:           &LoadedFont,
    color:          Color,
    alignment:      TextAlignment,
    text:           &str,
    cell_offset:    usize,
    em_size:        f32,
    max_width:      f32,
    mut reuse:      Option<&mut SuffixReuse>,
) -> Option<usize> {
    for (token_range, kind) in tokenize(text) {
        let token_text    = &text[token_range.clone()];
        let cell_range    = (cell_offset + token_range.start)..(cell_offset + token_range.end);

        // If this token starts a new line, check whether the old layout can be re-used from this point
        if !line.has_content {
            if let Some(reuse) = reuse.as_mut() {
                if let Some(reuse_index) = reuse.find(cell_offset + token_range.start) {
                    return Some(reuse_index);
                }
            }
        }

        match kind {
            TextTokenKind::Newline => {
                // The newline is part of the current line (it's what terminates it)
                line.extend_cell_range(cell_range);

                // Finish this line and start a new one (the next line's top is one line height below this one)
                let next_offset = -line.height(em_size);
                lines.push(line.finish(max_width, em_size));
                line.reset(next_offset);
            },

            TextTokenKind::Space | TextTokenKind::Word => {
                // Lay out the token so that we can measure it and generate its glyphs
                let (mut glyphs, width) = layout_token(font, token_text, em_size);

                // Wrap to a new line if the token doesn't fit on the current one
                if line.has_content && line.x_pos + width > max_width {
                    let next_offset = -line.height(em_size);
                    lines.push(line.finish(max_width, em_size));
                    line.reset(next_offset);

                    // Don't start a line with whitespace: drop the space that caused the wrap
                    if kind == TextTokenKind::Space {
                        continue;
                    }
                }

                // Add the glyphs to the line
                line.add_glyphs(&mut glyphs, font, color, alignment, cell_range, em_size);
                line.x_pos += width;
            },
        }
    }

    None
}