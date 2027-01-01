use super::font_cache::*;
use super::layout_lines::*;
use super::rope_cells::*;
use super::suffix_reuse::SuffixReuse;
use super::text_tokenizer::*;

use flo_ui_messages::rich_text::*;

use flo_draw::canvas::*;
use flo_rope::Rope;

use std::sync::*;

/// The maximum number of rope cells to copy and tokenize in one chunk of an attribute range.
///
/// Limiting the range gives `SuffixReuse` regular opportunities to stop a partial re-layout instead of reading
/// the rest of a uniformly formatted document first. The loop in `layout_range()` continues from the end of the
/// shortened range when more text needs to be laid out.
const MAX_TEXT_RANGE_CELLS: usize = 4096;

///
/// Lays out the text in a rope starting at the given position
///
/// Completed lines are pushed onto `lines`, and the line that is currently being built is updated in `line`.
/// The fonts that are used are claimed and added to `claimed_fonts` (once each, however many times they're used), so
/// that they stay loaded until the caller has counted the new lines in its `FontClaims`. The caller should then
/// release them with `release_layout_claims()`.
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

        // Claim the font for this range of text (keeping one claim for each font: heavily formatted text can switch
        // between the same few fonts many times)
        let font = fonts.lock().ok().and_then(|mut fonts| {
            let font = fonts.font(&attr.font)?;

            if claimed_fonts.iter().any(|claimed| claimed.id() == font.id()) {
                fonts.release(&font);
            } else {
                claimed_fonts.push(font.clone());
            }

            Some(font)
        });

        let Some(font) = font else {
            // If we can't load any font at all, skip this range
            pos = attribute_end;
            continue;
        };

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
            if let Some(reuse_index) = layout_text_run(line, lines, &font, &attr.color, attr.line_layout.text_alignment, attr.word_wrapping, &text, pos, em_size, max_width, reuse_ref) {
                return Some(reuse_index);
            }

            // Every boundary is at least one cell past `pos`, so this also guards against looping forever
            pos = extent_end;
        }
    }

    None
}

///
/// Lays out a word that is too wide for an empty line, splitting it between lines at UTF-8 character boundaries
///
/// The line is empty when this is called. Each fragment is shaped independently, which keeps its glyphs and cell
/// range consistent when measurement subsequently reads just that fragment from the rope.
///
fn layout_midword(
    line:           &mut LineLayoutState,
    lines:          &mut Vec<RichTextLayoutLine>,
    font:           &LoadedFont,
    color:          &Arc<Color>,
    alignment:      TextAlignment,
    text:           &str,
    cell_offset:    usize,
    em_size:        f32,
    max_width:      f32,
    mut reuse:      Option<&mut SuffixReuse>,
) -> Option<usize> {
    // Byte offsets at every character boundary, including both ends of the word
    let boundaries = text.char_indices().map(|(offset, _)| offset).chain(std::iter::once(text.len())).collect::<Vec<_>>();
    let last       = boundaries.len() - 1;
    let mut start  = 0;

    while start < last {
        // A split can converge with an old line in the middle of a word as well as at a token boundary
        if let Some(reuse) = reuse.as_mut() {
            if let Some(reuse_index) = reuse.find(cell_offset + boundaries[start]) {
                return Some(reuse_index);
            }
        }

        let end     = midword_fit_end(font, text, &boundaries, start, em_size, max_width);
        let shaped  = layout_token(font, &text[boundaries[start]..boundaries[end]], em_size);
        let width   = shaped.width();

        line.add_glyphs(
            shaped.glyphs(),
            shaped.y_offsets(),
            font,
            color,
            alignment,
            (cell_offset + boundaries[start])..(cell_offset + boundaries[end]),
            em_size,
        );
        line.x_pos += width;
        start       = end;

        if start < last {
            lines.push(line.finish(max_width, em_size));
            line.reset();
        }
    }

    None
}

///
/// Finds the end of the longest prefix of a word that fits in the available width
///
/// `start` and the returned value are indices into `boundaries`, rather than byte offsets. At least one character is
/// returned so that even a character wider than `max_width` makes progress. An exponential search avoids shaping
/// prefixes containing the whole remaining word when only a few characters fit on each line, and a binary search
/// then finds the exact boundary.
///
fn midword_fit_end(
    font:       &LoadedFont,
    text:       &str,
    boundaries: &[usize],
    start:      usize,
    em_size:    f32,
    max_width:  f32,
) -> usize {
    let last = boundaries.len() - 1;
    let mut best = start;
    let mut step = 1;

    // Find a prefix that doesn't fit, bracketed by the best fitting prefix found so far
    let overflow = loop {
        let candidate = start.saturating_add(step).min(last);
        let width     = layout_token(font, &text[boundaries[start]..boundaries[candidate]], em_size).width();

        if width <= max_width {
            best = candidate;
            if candidate == last {
                return last;
            }
            step = step.saturating_mul(2);
        } else {
            break candidate;
        }
    };

    // Find the last fitting boundary before the overflow. If even one character doesn't fit, `best` remains
    // `start`, and the fallback below returns that one character to guarantee progress.
    let mut low  = best + 1;
    let mut high = overflow;

    while low < high {
        let mid   = (low + high) / 2;
        let width = layout_token(font, &text[boundaries[start]..boundaries[mid]], em_size).width();

        if width <= max_width {
            best = mid;
            low  = mid + 1;
        } else {
            high = mid;
        }
    }

    if best == start { start + 1 } else { best }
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
    color:          &Arc<Color>,
    alignment:      TextAlignment,
    word_wrapping:  WordWrapping,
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

                // Finish this line and start a new one
                lines.push(line.finish(max_width, em_size));
                line.reset();
            },

            TextTokenKind::Space | TextTokenKind::Word => {
                // Lay out the token so that we can measure it and generate its glyphs
                let shaped = layout_token(font, token_text, em_size);
                let width  = shaped.width();

                // Wrap to a new line if the token doesn't fit on the current one. `None` only allows explicit
                // newlines to end a line.
                if word_wrapping != WordWrapping::None && line.has_content && line.x_pos + width > max_width {
                    lines.push(line.finish(max_width, em_size));
                    line.reset();

                    // Don't start a line with whitespace: drop the space that caused the wrap
                    if kind == TextTokenKind::Space {
                        continue;
                    }
                }

                if kind == TextTokenKind::Word && word_wrapping == WordWrapping::Midword && line.x_pos + width > max_width {
                    // The word still doesn't fit on an empty line, so split it at character boundaries. Words that
                    // fit on the next line are kept whole, just as they are with `Whitespace` wrapping.
                    let reuse_ref = reuse.as_mut().map(|reuse| &mut **reuse);
                    if let Some(reuse_index) = layout_midword(line, lines, font, color, alignment, token_text, cell_offset + token_range.start, em_size, max_width, reuse_ref) {
                        return Some(reuse_index);
                    }
                } else {
                    // Add the glyphs to the line
                    line.add_glyphs(shaped.glyphs(), shaped.y_offsets(), font, color, alignment, cell_range, em_size);
                    line.x_pos += width;
                }
            },
        }
    }

    None
}