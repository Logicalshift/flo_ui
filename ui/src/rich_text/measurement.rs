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
/// Line positions, alignment and content widths are read from the cache. Only the lines that intersect the range are
/// walked, and only as far as the end of the requested range. The shaped-token cache is used to recover horizontal
/// positions within that prefix.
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

/// The amount by which the layout bounds are expanded for hit-testing
const FIND_AT_POSITION_GUTTER: f32 = 64.0;

///
/// Finds the character boundary at a position in a laid out rope
///
/// Horizontal positions use the same token boundaries and shaping as `measure()`. A binary search over the character
/// boundaries avoids generating every prefix of every token (which would be quadratic for a long word), and a
/// temporary token index avoids repeatedly walking the same prefix for each probe.
///
pub(super) fn find_at_position(
    cache:      &RichTextLayoutCache,
    origin:     (f32, f32),
    position:   (f32, f32),
) -> Option<usize> {
    let local_x = position.0 - origin.0;
    let y       = position.1 - origin.1;
    let size    = cache.size();
    let width   = size.0 as f32;
    let height  = size.1 as f32;

    if !local_x.is_finite() || !y.is_finite() {
        return None;
    }

    // The gutter surrounds the overall layout bounds, rather than being applied independently to each line
    if local_x < -FIND_AT_POSITION_GUTTER || local_x > width + FIND_AT_POSITION_GUTTER
        || y < -height - FIND_AT_POSITION_GUTTER || y > FIND_AT_POSITION_GUTTER
    {
        return None;
    }

    // An empty layout has zero-sized bounds, but its gutter still represents character 0
    if cache.lines.is_empty() {
        return Some(0);
    }

    // Lines are contiguous and grow downwards. The first line whose running height is greater than -y contains
    // the point; at a shared edge this selects the line below. Points in the vertical gutter use the nearest line.
    let line_idx = cache.lines.partition_point(|line| line.height_so_far <= -y)
        .min(cache.lines.len() - 1);

    find_in_line(cache, line_idx, position.0, origin.0)
}

///
/// Finds the character boundary at an absolute x coordinate on a particular line
///
fn find_in_line(cache: &RichTextLayoutCache, line_idx: usize, x: f32, origin_x: f32) -> Option<usize> {
    let line          = &cache.lines[line_idx];
    let line_range    = line_cell_range(cache, line_idx);
    let first_offset  = line_range.start;
    let next_offset   = if line_idx + 1 < cache.lines.len() {
        line_cell_range(cache, line_idx + 1).start
    } else {
        cache.rope.len()
    };

    // Whitespace dropped at a wrap occupies the gap between this line and the next. If the whole gap is whitespace,
    // its last character owns the trailing blank area; otherwise the last whitespace character on the line itself
    // does. With no trailing whitespace, the following character boundary owns that area.
    let trailing_whitespace = trailing_whitespace_offset(cache, &line_range, next_offset);
    let trailing_offset     = trailing_whitespace.unwrap_or(next_offset);

    // Use the same origin as the caller so that an exact caret position compares equal without a translate/back
    // round-trip. Blank space before the first caret belongs to the first character.
    let first_x = measure_caret_x(cache, first_offset, origin_x)?;
    if x < first_x - x_tolerance(x, first_x) {
        return Some(first_offset);
    }

    // A line without trailing whitespace already has its trailing position cached. Check it before the second caret
    // so hits at the right edge remain immediate.
    let known_trailing_x = match trailing_whitespace {
        None                                    => Some(origin_x + line.width),
        Some(offset) if offset == first_offset  => Some(first_x),
        Some(_)                                 => None,
    };
    if let Some(trailing_x) = known_trailing_x {
        if x >= trailing_x - x_tolerance(x, trailing_x) {
            return Some(trailing_offset);
        }
    }

    // Hits before the second caret don't need a search or a trailing measurement. Checking the second caret rather
    // than just comparing with the first preserves right-biased tie breaking for zero-width characters.
    if first_offset < line_range.end {
        let second_offset = char_end_after(&cache.rope, first_offset).min(line_range.end);
        let second_x = measure_caret_x(cache, second_offset, origin_x)?;
        if x < second_x - x_tolerance(x, second_x) {
            return Some(first_offset);
        }
    }

    // Defer the trailing measurement until the early start-of-line cases have been handled. It is reused if the
    // binary search visits the trailing caret again.
    let trailing_x = match known_trailing_x {
        Some(trailing_x)    => trailing_x,
        None                => measure_caret_x(
            cache,
            trailing_whitespace.expect("an unknown trailing position has a whitespace offset"),
            origin_x,
        )?,
    };

    // Blank space from the trailing caret onwards belongs to the trailing whitespace character or the following
    // boundary. These checks also handle empty lines.
    if x >= trailing_x - x_tolerance(x, trailing_x) {
        return Some(trailing_offset);
    }

    let cells       = cache.rope.read_cells(line_range.clone()).copied().collect::<Vec<u8>>();
    let boundaries  = character_boundaries(&cells, line_range.start);
    if boundaries.is_empty() {
        return Some(first_offset);
    }

    // Indexing the line makes each binary-search probe independent of the length of the preceding text. If the line
    // can't be indexed without changing measurement semantics, the original measurement-based search is the fallback.
    if let Some(found) = find_in_indexed_line(
        cache,
        line_idx,
        &line_range,
        &cells,
        first_offset,
        trailing_whitespace,
        first_x,
        trailing_x,
        &boundaries,
        x,
        origin_x,
    ) {
        return Some(found);
    }

    let mut caret_x = |offset: usize| -> Option<f32> {
        if offset == first_offset {
            Some(first_x)
        } else if trailing_whitespace == Some(offset) {
            Some(trailing_x)
        } else {
            measure_caret_x(cache, offset, origin_x)
        }
    };

    find_character_boundary(&boundaries, first_offset, x, &mut caret_x)
}

///
/// Measures just the x coordinate of a caret
///
fn measure_caret_x(cache: &RichTextLayoutCache, offset: usize, origin_x: f32) -> Option<f32> {
    measure(cache, offset..offset, (origin_x, 0.0))
        .into_iter()
        .next()
        .map(|measurement| measurement.bounds().origin().0 as f32)
}

///
/// Finds the last character boundary whose caret is at or before the hit position
///
fn find_character_boundary(
    boundaries:     &[usize],
    first_offset:   usize,
    x:              f32,
    caret_x:        &mut impl FnMut(usize) -> Option<f32>,
) -> Option<usize> {
    // Using <= gives exact ties to the character on the right, and also chooses the rightmost of any zero-width
    // characters at the same position.
    let mut low  = 0;
    let mut high = boundaries.len();

    while low < high {
        let mid     = low + (high - low) / 2;
        let mid_x   = caret_x(boundaries[mid])?;

        if mid_x <= x + x_tolerance(mid_x, x) {
            low = mid + 1;
        } else {
            high = mid;
        }
    }

    if low == 0 {
        Some(first_offset)
    } else {
        Some(boundaries[low - 1])
    }
}

///
/// A token whose position has been indexed for hit-testing
///
struct IndexedToken<'a> {
    /// The cells covered by the token
    range:      Range<usize>,

    /// The token's unaligned starting pen position
    start_x:    f32,

    /// The font used to shape prefixes of this token
    font_index: u32,

    /// The attributes used to shape this token
    attr:       &'a RichTextAttribute,

    /// The soft hyphen displayed in this token, if any (as an absolute rope cell offset)
    displayed_soft_hyphen: Option<usize>,
}

/// Long tokens gain little from an index (there are no preceding tokens to skip), and indexing them requires shaping
/// the whole token before the search starts. The regular binary search avoids that extra work.
const MAX_INDEXED_TOKEN_LEN: usize = 64;

///
/// Temporary per-line index used to avoid repeatedly walking the same prefix during a binary search
///
/// This is built afresh for each hit test, so it doesn't increase the size of the layout cache.
///
#[derive(Default)]
struct LineMeasurementIndex<'a> {
    tokens: Vec<IndexedToken<'a>>,
    fonts:  Vec<LoadedFont>,
}

impl<'a> LineMeasurementIndex<'a> {
    ///
    /// Indexes a line, returning false if the regular measurement path should be used instead
    ///
    /// Invalid UTF-8 and missing fonts use the fallback because their lossy conversion and fallback positioning need
    /// to remain exactly the same as `measure()`. Valid lines can share their font claims between all of their tokens.
    ///
    fn build(
        &mut self,
        cache:                  &'a RichTextLayoutCache,
        fonts:                  &mut RichTextFontCache,
        line_range:             &Range<usize>,
        cells:                  &[u8],
        displayed_soft_hyphen:  Option<usize>,
    ) -> bool {
        let rope_len  = cache.rope.len();
        let em_size   = cache.em_size;
        let mut pos   = line_range.start;
        let mut pen_x = 0.0;

        while pos < line_range.end {
            // Follow the same attribute and UTF-8 boundary rules as measure_line()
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

            if attribute_end <= pos {
                attribute_end = (pos + 1).min(line_range.end);
            }

            let Some(font) = fonts.font(&attr.font) else {
                return false;
            };

            // Hold one temporary claim per distinct font rather than one per attribute range or token
            let font_index = if let Some(index) = self.fonts.iter().position(|loaded| loaded.id() == font.id()) {
                fonts.release(&font);
                index as u32
            } else {
                let Ok(index) = u32::try_from(self.fonts.len()) else {
                    fonts.release(&font);
                    return false;
                };
                self.fonts.push(font);
                index
            };

            let Some(cells) = cells.get((pos - line_range.start)..(attribute_end - line_range.start)) else {
                return false;
            };
            let Ok(text) = std::str::from_utf8(cells) else {
                return false;
            };

            for (token_range, kind) in tokenize(text) {
                let token_text  = &text[token_range.clone()];
                let token_start = pos + token_range.start;
                let token_end   = pos + token_range.end;
                if token_text.len() > MAX_INDEXED_TOKEN_LEN {
                    return false;
                }

                let width = match kind {
                    TextTokenKind::Newline => 0.0,
                    TextTokenKind::Space | TextTokenKind::Word => {
                        layout_token_for_attribute(&self.fonts[font_index as usize], attr, token_text, token_start, em_size, displayed_soft_hyphen).width()
                    }
                };

                self.tokens.push(IndexedToken {
                    range:      token_start..token_end,
                    start_x:    pen_x,
                    font_index: font_index,
                    attr:       attr,
                    displayed_soft_hyphen: displayed_soft_hyphen.filter(|offset| *offset >= token_start && *offset < token_end),
                });
                pen_x = pen_x + width;
            }

            pos = attribute_end;
        }

        // Gaps need the fallback positioning from measure_line(). Wrapped whitespace is outside the line range, so a
        // fully rendered valid line should have one contiguous sequence of tokens.
        self.tokens.first().map_or(false, |token| token.range.start == line_range.start)
            && self.tokens.last().map_or(false, |token| token.range.end == line_range.end)
            && self.tokens.windows(2).all(|pair| pair[0].range.end == pair[1].range.start)
    }

    ///
    /// Finds a caret's x position from the index, shaping only the prefix within its token
    ///
    fn caret_x(
        &self,
        cache:            &RichTextLayoutCache,
        cells:            &[u8],
        line_start:       usize,
        offset:           usize,
        origin_x:         f32,
        alignment_offset: f32,
    ) -> Option<f32> {
        let token_index = self.tokens.partition_point(|token| token.range.start <= offset)
            .saturating_sub(1);
        let token = self.tokens.get(token_index)?;

        if offset < token.range.start || offset >= token.range.end {
            return None;
        }

        let prefix_width = if offset == token.range.start {
            0.0
        } else {
            let cells = cells.get((token.range.start - line_start)..(offset - line_start))?;
            let text = std::str::from_utf8(cells).ok()?;
            layout_token_for_attribute(&self.fonts[token.font_index as usize], token.attr, text, token.range.start, cache.em_size, token.displayed_soft_hyphen).width()
        };

        // Keep the same addition order as measure_line() and finish_line_measurements()
        let measurement_x = token.start_x + prefix_width;
        Some(origin_x + alignment_offset + measurement_x)
    }

    ///
    /// Releases the temporary font claims
    ///
    fn release(self, fonts: &mut RichTextFontCache) {
        for font in &self.fonts {
            fonts.release(font);
        }
    }
}

///
/// Searches a line using a temporary token index
///
fn find_in_indexed_line(
    cache:              &RichTextLayoutCache,
    line_idx:           usize,
    line_range:         &Range<usize>,
    cells:              &[u8],
    first_offset:       usize,
    trailing_whitespace: Option<usize>,
    first_x:            f32,
    trailing_x:         f32,
    boundaries:         &[usize],
    x:                  f32,
    origin_x:           f32,
) -> Option<usize> {
    if cache.lines[line_idx].runs.is_empty() {
        return None;
    }

    let Ok(mut fonts) = cache.fonts.lock() else {
        return None;
    };
    let mut index = LineMeasurementIndex::default();
    let line = &cache.lines[line_idx];
    let displayed_soft_hyphen = displayed_soft_hyphen(line, line_range);

    if !index.build(cache, &mut fonts, line_range, cells, displayed_soft_hyphen) {
        index.release(&mut fonts);
        return None;
    }

    let alignment_offset = line.width - line.content_width;
    let mut caret_x = |offset: usize| -> Option<f32> {
        if offset == first_offset {
            Some(first_x)
        } else if trailing_whitespace == Some(offset) {
            Some(trailing_x)
        } else {
            index.caret_x(cache, cells, line_range.start, offset, origin_x, alignment_offset)
        }
    };

    let result = find_character_boundary(boundaries, first_offset, x, &mut caret_x);
    index.release(&mut fonts);
    result
}

///
/// Tolerance for comparing caret x coordinates that may have been rounded differently during translation
///
fn x_tolerance(a: f32, b: f32) -> f32 {
    f32::EPSILON * a.abs().max(b.abs()).max(1.0) * 4.0
}

///
/// Returns the UTF-8 character boundaries in a cell range
///
fn character_boundaries(cells: &[u8], line_start: usize) -> Vec<usize> {
    let mut boundaries = Vec::with_capacity(cells.len());
    let mut pos = 0;

    while pos < cells.len() {
        boundaries.push(line_start + pos);
        pos += 1;

        while pos < cells.len() && cells[pos] & 0xC0 == 0x80 {
            pos += 1;
        }
    }

    boundaries
}

///
/// Finds the whitespace character that owns the trailing blank area of a line
///
fn trailing_whitespace_offset(
    cache:          &RichTextLayoutCache,
    line_range:     &Range<usize>,
    next_offset:    usize,
) -> Option<usize> {
    // A wrapped line can be followed by whitespace that was dropped and therefore appears in no line's cell range
    if next_offset > line_range.end {
        if let Some(offset) = whitespace_run_last(&cache.rope, line_range.end..next_offset) {
            return Some(offset);
        }
    }

    last_whitespace_character(&cache.rope, line_range.clone())
}

///
/// Returns the last character in a range if every character in the range is whitespace
///
fn whitespace_run_last(rope: &RichText, range: Range<usize>) -> Option<usize> {
    let mut pos  = range.start;
    let mut last = None;

    while pos < range.end {
        let end = char_end_after(rope, pos);
        if end <= pos || end > range.end || !is_whitespace_character(rope, pos..end) {
            return None;
        }

        last = Some(pos);
        pos  = end;
    }

    last
}

///
/// Returns the final character in a range if that character is whitespace
///
fn last_whitespace_character(rope: &RichText, range: Range<usize>) -> Option<usize> {
    if range.start >= range.end {
        return None;
    }

    let mut start = range.end - 1;
    while start > range.start && is_continuation_byte(rope, start) {
        start -= 1;
    }

    let end = char_end_after(rope, start);
    if end == range.end && is_whitespace_character(rope, start..end) {
        Some(start)
    } else {
        None
    }
}

///
/// Returns true if a cell range contains exactly one whitespace character
///
fn is_whitespace_character(rope: &RichText, range: Range<usize>) -> bool {
    let cells = rope.read_cells(range).copied().collect::<Vec<u8>>();
    let Ok(text) = std::str::from_utf8(&cells) else {
        return false;
    };

    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None)   => ch.is_whitespace(),
        _                  => false,
    }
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
/// Returns the absolute rope offset of the soft hyphen displayed at the end of a line, if any
///
fn displayed_soft_hyphen(line: &RichTextLayoutLine, line_range: &Range<usize>) -> Option<usize> {
    if line.displays_soft_hyphen {
        Some(line_range.end - SOFT_HYPHEN.len_utf8())
    } else {
        None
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
    let displayed_soft_hyphen = displayed_soft_hyphen(line, &line_range);

    if line.runs.is_empty() {
        // There are no shaped runs from which to recover horizontal or vertical metrics. Empty lines always start at
        // x=0 in the cached layout and use their line box for measurements.
        let measurement = PendingMeasurement {
            start_x:    0.0,
            end_x:      0.0,
            ascent:     0.0,
            descent:    0.0,
        };
        finish_line_measurements(line, vec![measurement], query.caret, origin, result);
        return;
    }

    if query.caret && query.start >= line_range.end {
        // The aligned right edge is already cached. Only the vertical metrics need to be looked up for an end-of-line
        // caret (including a caret in whitespace dropped by wrapping).
        let x       = line.content_width;
        let metrics = metrics_at(cache, fonts, query.start, &line_range, em_size);
        let measurement = PendingMeasurement {
            start_x:    x,
            end_x:      x,
            ascent:     metrics.ascender,
            descent:    metrics.descender,
        };

        finish_line_measurements(line, vec![measurement], true, origin, result);
        return;
    }

    // There's no need to read beyond the requested range. A caret at a token boundary belongs to the token on its
    // right, so read one whole character past it to include that token. Elsewhere the final (possibly truncated)
    // token is sufficient: shaping its prefix gives exactly the offset needed at the query boundary.
    let measurement_end = if query.caret {
        char_end_after(&cache.rope, query.start).min(line_range.end)
    } else {
        query.end.min(line_range.end)
    };

    let mut pending     = vec![];
    let mut pos         = line_range.start;
    let mut pen_x       = 0.0;
    let mut previous_x  = 0.0;

    while pos < measurement_end {
        // Follow the same attribute and UTF-8 boundary rules as layout_range(), so that the text shaped here has
        // exactly the same token boundaries and fonts as the cached line.
        let (attr, extent) = cache.rope.read_attributes(pos);
        let mut attribute_end = extent.end.max(pos + 1).min(rope_len).min(measurement_end);
        let mut attr = attr;

        if attribute_end < rope_len && is_continuation_byte(&cache.rope, attribute_end) {
            let char_start = char_start_before(&cache.rope, attribute_end).max(pos);

            if char_start > pos {
                attribute_end = char_start;
            } else {
                attribute_end = char_end_after(&cache.rope, pos).min(measurement_end);
                attr = cache
                    .rope
                    .read_attributes(attribute_end.saturating_sub(1).max(pos))
                    .0;
            }
        }

        // A malformed range must not cause the measurement walk to stop making progress.
        if attribute_end <= pos {
            attribute_end = (pos + 1).min(measurement_end);
        }

        let Some(font) = fonts.font(&attr.font) else {
            pos = attribute_end;
            continue;
        };

        let metrics = text_metrics(&font, attr, em_size);

        let cells = cache
            .rope
            .read_cells(pos..attribute_end)
            .copied()
            .collect::<Vec<u8>>();
        let text = String::from_utf8_lossy(&cells);

        for (token_range, kind) in tokenize(&text) {
            let token_text  = &text[token_range.clone()];
            let token_start = pos + token_range.start;
            let token_end   = pos + token_range.end;
            let token_query = token_query(query, token_start, token_end, line_range.end);

            match kind {
                TextTokenKind::Newline => {
                    // Newlines terminate the cached line but occupy no horizontal space.
                    if token_query.is_some() {
                        pending.push(PendingMeasurement {
                            start_x:    pen_x,
                            end_x:      pen_x,
                            ascent:     metrics.ascender,
                            descent:    metrics.descender,
                        });

                        if query.caret {
                            break;
                        }
                    }
                }

                TextTokenKind::Space | TextTokenKind::Word => {
                    if query.caret {
                        if let Some((query_start, _)) = token_query {
                            // Only the prefix before the caret affects its position. In particular, don't shape the
                            // token at all when the caret is on its left boundary.
                            let offset = boundary_offset(
                                token_text,
                                query_start.saturating_sub(token_start),
                                false,
                            );
                            let offset_x = if offset == 0 {
                                0.0
                            } else {
                                layout_token_for_attribute(&font, attr, &token_text[..offset], token_start, em_size, displayed_soft_hyphen).width()
                            };
                            let x = pen_x + offset_x;

                            pending.push(PendingMeasurement {
                                start_x:    x,
                                end_x:      x,
                                ascent:     metrics.ascender,
                                descent:    metrics.descender,
                            });
                            break;
                        }
                    }

                    let shaped = layout_token_for_attribute(&font, attr, token_text, token_start, em_size, displayed_soft_hyphen);
                    let width = shaped.width();

                    if !query.caret {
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
                            let start_x = pen_x + token_offset(&font, attr, token_text, token_start, start_offset, width, em_size, displayed_soft_hyphen);
                            let end_x = pen_x + token_offset(&font, attr, token_text, token_start, end_offset, width, em_size, displayed_soft_hyphen);

                            pending.push(PendingMeasurement {
                                start_x: start_x,
                                end_x: end_x,
                                ascent: metrics.ascender,
                                descent: metrics.descender,
                            });
                        }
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
        let metrics = metrics_at(cache, fonts, query.start, &line_range, em_size);

        pending.push(PendingMeasurement {
            start_x:    x,
            end_x:      x,
            ascent:     metrics.ascender,
            descent:    metrics.descender,
        });
    }

    finish_line_measurements(line, pending, query.caret, origin, result);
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
    font:                   &super::font_cache::LoadedFont,
    attr:                   &RichTextAttribute,
    text:                   &str,
    text_offset:            usize,
    offset:                 usize,
    full_width:             f32,
    em_size:                f32,
    displayed_soft_hyphen:  Option<usize>,
) -> f32 {
    if offset == 0 {
        0.0
    } else if offset == text.len() {
        // Always use the complete token's width at its end. This keeps adjacent token measurements contiguous even
        // when shaping a prefix on its own would produce different kerning or ligatures.
        full_width
    } else {
        layout_token_for_attribute(font, attr, &text[..offset], text_offset, em_size, displayed_soft_hyphen).width()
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
) -> TextMetrics {
    let attr_pos = if pos < line_range.end {
        pos
    } else {
        pos.saturating_sub(1)
    };

    if attr_pos < cache.rope.len() {
        let (attr, _) = cache.rope.read_attributes(attr_pos);

        if let Some(font) = fonts.font(&attr.font) {
            let metrics = text_metrics(&font, &attr, em_size);
            fonts.release(&font);
            return metrics;
        }

        // Explicit overrides still provide useful metrics when the font itself is unavailable.
        let fallback = TextMetrics::fallback(em_size);
        return TextMetrics {
            ascender:   attr.padding.ascender.unwrap_or(fallback.ascender),
            descender:  attr.padding.descender.unwrap_or(fallback.descender),
            line_gap:   fallback.line_gap,
        };
    }

    TextMetrics::fallback(em_size)
}

///
/// Applies cached line alignment and position to pending measurements, merges compatible neighbours, and appends
/// the resulting public measurements
///
fn finish_line_measurements(
    line:           &RichTextLayoutLine,
    pending:        Vec<PendingMeasurement>,
    caret:          bool,
    origin:         (f32, f32),
    result:         &mut Vec<RichTextMeasurement>,
) {
    // Recover the alignment from the aligned and unaligned right edges.
    let alignment_offset    = line.width - line.content_width;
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

    let line_top    = origin.1 + line.top();
    let empty_line  = line.runs.is_empty();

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
