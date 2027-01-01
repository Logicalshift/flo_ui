use super::font_cache::*;
use super::layout_cache::*;
use super::layout_lines::*;
use super::rope_cells::*;
use super::text_tokenizer::*;

use flo_rope::{Rope};
use flo_ui_messages::prelude::*;

use std::ops::Range;

///
/// Measures where a contiguous character range appears
///
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RichTextMeasurement {
    /// The overall bounding box of this range
    pub bounds: UiRect,

    /// The y position of the baseline of this range
    pub baseline_y: f32,

    /// The y position of the ascender of the text in this range
    pub ascender_y: f32,

    /// The y position of the descender of the text in this range
    pub descender_y: f32,
}

impl RichTextMeasurement {
    ///
    /// The overall bounding box of this range
    ///
    #[inline]
    pub fn bounds(&self) -> UiRect {
        self.bounds
    }

    ///
    /// The y position of the baseline of this range
    ///
    #[inline]
    pub fn baseline_y(&self) -> f32 {
        self.baseline_y
    }

    ///
    /// The y position of the ascender of the text in this range
    ///
    #[inline]
    pub fn ascender_y(&self) -> f32 {
        self.ascender_y
    }

    ///
    /// The y position of the descender of the text in this range
    ///
    #[inline]
    pub fn descender_y(&self) -> f32 {
        self.descender_y
    }
}

///
/// A measurement before the line's alignment and origin have been applied
///
#[derive(Clone, Copy)]
struct PendingMeasurement {
    start_x:    f32,
    end_x:      f32,
    ascent:     f32,
    descent:    f32,
}

///
/// The part of a line that is being measured
///
#[derive(Clone, Copy)]
struct LineQuery {
    start:  usize,
    end:    usize,
    caret:  bool,
}

///
/// Measures a range in a laid out rope
///
/// Line positions and alignment are read from the cache. Only the lines that intersect the range are walked, and
/// the shaped-token cache is used to recover their horizontal positions.
///
pub(super) fn measure(
    cache:              &RichTextLayoutCache,
    character_range:    Range<usize>,
    origin:             (f32, f32),
) -> Vec<RichTextMeasurement> {
    let rope_len    = cache.rope.len();
    let caret       = character_range.start == character_range.end;
    let mut start   = character_range.start.min(rope_len);
    let mut end     = character_range.end.max(start).min(rope_len);

    // Rope offsets are UTF-8 cell offsets. Do not split a character when a caller supplies an offset in the middle
    // of one. In particular, a zero-length range must remain zero-length after this adjustment.
    if caret {
        if start < rope_len && is_continuation_byte(&cache.rope, start) {
            start = char_start_before(&cache.rope, start);
            end = start;
        }
    } else if start < end {
        if start < rope_len && is_continuation_byte(&cache.rope, start) {
            start = char_start_before(&cache.rope, start);
        }
        if end < rope_len && is_continuation_byte(&cache.rope, end) {
            end = char_end_after(&cache.rope, end);
        }
    }

    // An empty rope has no cached line to supply metrics. Its caret still needs a useful position and an em-height
    // box, so synthesize the same sort of empty-line measurement used for a trailing newline.
    if cache.lines.is_empty() {
        if caret {
            return vec![empty_line_measurement(origin.0, origin.1, cache.em_size)];
        } else {
            return vec![];
        }
    }

    if !caret && start == end {
        return vec![];
    }

    let Ok(mut fonts) = cache.fonts.lock() else {
        return vec![];
    };
    let mut result = vec![];

    if caret {
        // A caret belongs to exactly one line. At a shared line boundary, prefer the line on the right/below;
        // positions in whitespace dropped by wrapping stay at the end of the preceding line.
        let line_idx = caret_line(cache, start);
        let line_range = line_cell_range(cache, line_idx);
        let pos = start.clamp(line_range.start, line_range.end);
        let query = LineQuery {
            start:  pos,
            end:    pos,
            caret:  true,
        };

        measure_line(cache, &mut fonts, line_idx, query, origin, &mut result);
    } else {
        // The trailing empty line cannot intersect a nonempty range and its 0..0 range would break the ordering used
        // by this search. Everywhere else, line ends are ordered, so only the intersecting suffix needs to be visited.
        let searchable_len = cache.lines.len() - usize::from(has_trailing_empty_line(cache));
        let first_line =
            cache.lines[..searchable_len].partition_point(|line| line.range.end <= start);

        for line_idx in first_line..searchable_len {
            let line_range = line_cell_range(cache, line_idx);
            if line_range.start >= end {
                break;
            }

            let query_start = start.max(line_range.start);
            let query_end = end.min(line_range.end);

            if query_start < query_end {
                let query = LineQuery {
                    start: query_start,
                    end: query_end,
                    caret: false,
                };
                measure_line(cache, &mut fonts, line_idx, query, origin, &mut result);
            }
        }
    }

    result
}

///
/// Finds the line that should contain a caret at the given rope position
///
fn caret_line(cache: &RichTextLayoutCache, pos: usize) -> usize {
    let trailing_empty = has_trailing_empty_line(cache);

    if trailing_empty && pos >= cache.rope.len() {
        return cache.lines.len() - 1;
    }

    let searchable_len = cache.lines.len() - usize::from(trailing_empty);
    let next_line = cache.lines[..searchable_len].partition_point(|line| line.range.start <= pos);

    next_line.saturating_sub(1).min(searchable_len - 1)
}

///
/// Returns true if the layout ends with an empty line after a newline
///
fn has_trailing_empty_line(cache: &RichTextLayoutCache) -> bool {
    cache.lines.len() > 1
        && cache
            .lines
            .last()
            .map_or(false, |line| line.range.start == line.range.end)
}

///
/// Returns the cells covered by a line
///
/// The final empty line has an empty range at 0, which carries no positional information. Its position is the end
/// of the rope instead.
///
fn line_cell_range(cache: &RichTextLayoutCache, line_idx: usize) -> Range<usize> {
    let line = &cache.lines[line_idx];

    if line.range.start == line.range.end && line_idx + 1 == cache.lines.len() && line_idx > 0 {
        cache.rope.len()..cache.rope.len()
    } else {
        line.range.clone()
    }
}

///
/// Measures the requested part of one line
///
fn measure_line(
    cache:      &RichTextLayoutCache,
    fonts:      &mut RichTextFontCache,
    line_idx:   usize,
    query:      LineQuery,
    origin:     (f32, f32),
    result:     &mut Vec<RichTextMeasurement>,
) {
    let line        = &cache.lines[line_idx];
    let line_range  = line_cell_range(cache, line_idx);
    let rope_len    = cache.rope.len();
    let em_size     = cache.em_size;

    if line.runs.is_empty() {
        // There are no shaped runs from which to recover horizontal or vertical metrics. Empty lines always start at
        // x=0 in the cached layout and use their line box for measurements.
        let measurement = PendingMeasurement {
            start_x:    0.0,
            end_x:      0.0,
            ascent:     0.0,
            descent:    0.0,
        };
        finish_line_measurements(line, vec![measurement], 0.0, query.caret, origin, result);
        return;
    }

    let mut pending = vec![];
    let mut pos = line_range.start;
    let mut pen_x = 0.0;
    let mut previous_x = 0.0;

    while pos < line_range.end {
        // Follow the same attribute and UTF-8 boundary rules as layout_range(), so that the text shaped here has
        // exactly the same token boundaries and fonts as the cached line.
        let (attr, extent) = cache.rope.read_attributes(pos);
        let mut attribute_end = extent.end.max(pos + 1).min(rope_len).min(line_range.end);
        let mut attr = attr;

        if attribute_end < rope_len && is_continuation_byte(&cache.rope, attribute_end) {
            let char_start = char_start_before(&cache.rope, attribute_end).max(pos);

            if char_start > pos {
                attribute_end = char_start;
            } else {
                attribute_end = char_end_after(&cache.rope, pos).min(line_range.end);
                attr = cache
                    .rope
                    .read_attributes(attribute_end.saturating_sub(1).max(pos))
                    .0;
            }
        }

        // A malformed range must not cause the measurement walk to stop making progress.
        if attribute_end <= pos {
            attribute_end = (pos + 1).min(line_range.end);
        }

        let Some(font) = fonts.font(&attr.font) else {
            pos = attribute_end;
            continue;
        };

        let (ascent, descent) = font
            .face()
            .font_metrics(em_size)
            .map(|metrics| (metrics.ascender, metrics.descender))
            .unwrap_or((em_size * 0.8, em_size * -0.2));

        let cells = cache
            .rope
            .read_cells(pos..attribute_end)
            .copied()
            .collect::<Vec<u8>>();
        let text = String::from_utf8_lossy(&cells);

        for (token_range, kind) in tokenize(&text) {
            let token_text = &text[token_range.clone()];
            let token_start = pos + token_range.start;
            let token_end = pos + token_range.end;
            let token_query = token_query(query, token_start, token_end, line_range.end);

            match kind {
                TextTokenKind::Newline => {
                    // Newlines terminate the cached line but occupy no horizontal space.
                    if token_query.is_some() {
                        pending.push(PendingMeasurement {
                            start_x:    pen_x,
                            end_x:      pen_x,
                            ascent:     ascent,
                            descent:    descent,
                        });
                    }
                }

                TextTokenKind::Space | TextTokenKind::Word => {
                    let shaped = layout_token(&font, token_text, em_size);
                    let width = shaped.width();

                    if let Some((query_start, query_end)) = token_query {
                        let start_offset = boundary_offset(
                            token_text,
                            query_start.saturating_sub(token_start),
                            false,
                        );
                        let end_offset = boundary_offset(
                            token_text,
                            query_end.saturating_sub(token_start),
                            true,
                        );
                        let start_x =
                            pen_x + token_offset(&font, token_text, start_offset, width, em_size);
                        let end_x =
                            pen_x + token_offset(&font, token_text, end_offset, width, em_size);

                        pending.push(PendingMeasurement {
                            start_x: start_x,
                            end_x: end_x,
                            ascent: ascent,
                            descent: descent,
                        });
                    }

                    pen_x = pen_x + width;
                    if token_end <= query.start {
                        previous_x = pen_x;
                    }
                }
            }
        }

        fonts.release(&font);
        pos = attribute_end;
    }

    if query.caret && pending.is_empty() {
        // This can happen for an empty line, whitespace dropped at a wrap, or a range whose font could not be
        // loaded. Use the closest preceding pen position and the attributes at the caret for a useful fallback.
        let x = if query.start >= line_range.end {
            pen_x
        } else {
            previous_x
        };
        let (ascent, descent) = metrics_at(cache, fonts, query.start, &line_range, em_size);

        pending.push(PendingMeasurement {
            start_x:    x,
            end_x:      x,
            ascent:     ascent,
            descent:    descent,
        });
    }

    finish_line_measurements(line, pending, pen_x, query.caret, origin, result);
}

///
/// Returns the intersection of a line query with a token
///
/// Caret positions at a token boundary belong to the token on the right, except at the end of the line where the
/// final token supplies the metrics.
///
fn token_query(
    query:          LineQuery,
    token_start:    usize,
    token_end:      usize,
    line_end:       usize,
) -> Option<(usize, usize)> {
    if query.caret {
        let pos = query.start;

        if (pos >= token_start && pos < token_end) || (pos == line_end && pos == token_end) {
            Some((pos, pos))
        } else {
            None
        }
    } else {
        let start = query.start.max(token_start);
        let end = query.end.min(token_end);

        if start < end {
            Some((start, end))
        } else {
            None
        }
    }
}

///
/// Clamps an offset within shaped text to a UTF-8 boundary
///
fn boundary_offset(text: &str, offset: usize, round_up: bool) -> usize {
    let mut offset = offset.min(text.len());

    if round_up {
        while offset < text.len() && !text.is_char_boundary(offset) {
            offset += 1;
        }
    } else {
        while offset > 0 && !text.is_char_boundary(offset) {
            offset -= 1;
        }
    }

    offset
}

///
/// Finds the horizontal offset of a byte boundary within a shaped token
///
fn token_offset(
    font:       &super::font_cache::LoadedFont,
    text:       &str,
    offset:     usize,
    full_width: f32,
    em_size:    f32,
) -> f32 {
    if offset == 0 {
        0.0
    } else if offset == text.len() {
        // Always use the complete token's width at its end. This keeps adjacent token measurements contiguous even
        // when shaping a prefix on its own would produce different kerning or ligatures.
        full_width
    } else {
        layout_token(font, &text[..offset], em_size).width()
    }
}

///
/// Gets fallback vertical metrics for a caret that doesn't intersect a shaped token
///
fn metrics_at(
    cache:      &RichTextLayoutCache,
    fonts:      &mut RichTextFontCache,
    pos:        usize,
    line_range: &Range<usize>,
    em_size:    f32,
) -> (f32, f32) {
    let attr_pos = if pos < line_range.end {
        pos
    } else {
        pos.saturating_sub(1)
    };

    if attr_pos < cache.rope.len() {
        let (attr, _) = cache.rope.read_attributes(attr_pos);

        if let Some(font) = fonts.font(&attr.font) {
            let metrics = font
                .face()
                .font_metrics(em_size)
                .map(|metrics| (metrics.ascender, metrics.descender))
                .unwrap_or((em_size * 0.8, em_size * -0.2));
            fonts.release(&font);
            return metrics;
        }
    }

    (em_size * 0.8, em_size * -0.2)
}

///
/// Applies cached line alignment and position to pending measurements, merges compatible neighbours, and appends
/// the resulting public measurements
///
fn finish_line_measurements(
    line:           &RichTextLayoutLine,
    pending:        Vec<PendingMeasurement>,
    content_width:  f32,
    caret:          bool,
    origin:         (f32, f32),
    result:         &mut Vec<RichTextMeasurement>,
) {
    // line.width includes the alignment shift, whereas pen_x is the unshifted right edge. Their difference recovers
    // the alignment without needing to lay out any other line or retain a separate alignment value in the cache.
    let alignment_offset    = line.width - content_width;
    let has_width           = pending
        .iter()
        .any(|measurement| measurement.start_x != measurement.end_x);
    let mut merged: Vec<PendingMeasurement> = vec![];

    for measurement in pending {
        // A newline at the end of a non-empty selection adds no useful extra rectangle. Keep zero-width measurements
        // when they are the only representation of the requested range (and always for carets).
        if !caret && has_width && measurement.start_x == measurement.end_x {
            continue;
        }

        if let Some(previous) = merged.last_mut() {
            let same_metrics =
                previous.ascent == measurement.ascent && previous.descent == measurement.descent;
            let touching = (previous.end_x - measurement.start_x).abs()
                <= f32::EPSILON
                    * previous.end_x.abs().max(measurement.start_x.abs()).max(1.0)
                    * 4.0;

            if same_metrics && touching {
                previous.end_x = measurement.end_x;
                continue;
            }
        }

        merged.push(measurement);
    }

    let line_top = origin.1 + line.top();
    let empty_line = line.runs.is_empty();

    for measurement in merged {
        let x1 = origin.0 + alignment_offset + measurement.start_x;
        let x2 = origin.0 + alignment_offset + measurement.end_x;
        let (min_x, max_x) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };

        let (baseline_y, ascender_y, descender_y) = if empty_line {
            // Empty lines have no font from which to take metrics. Centre the usual em-box fallback in the cached
            // line height so empty-document and post-newline carets behave consistently.
            let ascent = line.height * 0.8;
            let baseline = line_top - ascent;
            (baseline, line_top, line_top - line.height)
        } else {
            let baseline = line_top + line.baseline;
            (
                baseline,
                baseline + measurement.ascent,
                baseline + measurement.descent,
            )
        };

        result.push(RichTextMeasurement {
            bounds: UiRect::new(
                UiPoint(min_x as f64, descender_y as f64),
                UiSize((max_x - min_x) as f64, (ascender_y - descender_y) as f64),
            ),
            baseline_y: baseline_y,
            ascender_y: ascender_y,
            descender_y: descender_y,
        });
    }
}

///
/// Creates a caret measurement for an empty rope
///
fn empty_line_measurement(x: f32, top: f32, em_size: f32) -> RichTextMeasurement {
    let ascent      = em_size * 0.8;
    let baseline_y  = top - ascent;
    let ascender_y  = top;
    let descender_y = top - em_size;

    RichTextMeasurement {
        bounds:         UiRect::new(
            UiPoint(x as f64, descender_y as f64),
            UiSize(0.0, em_size as f64),
        ),
        baseline_y:     baseline_y,
        ascender_y:     ascender_y,
        descender_y:    descender_y,
    }
}
