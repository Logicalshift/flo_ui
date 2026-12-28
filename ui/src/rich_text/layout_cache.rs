use super::font_cache::*;

use crate::messages::{RichText, RichTextAttribute};

use flo_draw::canvas::*;
use flo_rope::{Rope, RopeAction, RopeMut};

use std::collections::{HashSet};
use std::mem;
use std::ops::{Range};
use std::sync::*;

///
/// A run of text within a laid out line: a contiguous range of cells that are drawn with the same font and colour
///
/// The range of cells that the run covers is stored so that future revisions can determine which parts of the
/// layout are affected by a `RopeAction` and re-layout only those parts (rather than the whole rope).
///
#[derive(Clone, Debug)]
struct RichTextLayoutRun {
    /// The range of cells in the rope that this run covers
    range: Range<usize>,

    /// The font that this run is drawn in
    font: FontId,

    /// The colour that this run is drawn in
    color: Color,

    /// The glyphs in this run, positioned relative to the baseline of the line that contains them
    glyphs: Vec<GlyphPosition>,
}

///
/// A line of laid out text
///
/// (The baseline is stored for use by future revisions that do partial renderings, so it isn't read by the
/// current revision)
///
#[derive(Clone, Debug)]
#[allow(dead_code)]
struct RichTextLayoutLine {
    /// The range of cells in the rope that this line covers
    range: Range<usize>,

    /// The y position of the top of this line, relative to the top of the previous line (0 for the first line)
    ///
    /// Storing the position relative to the previous line means that moving or re-flowing one line doesn't
    /// require the glyphs on the following lines to be rewritten (only the chain of offsets changes).
    y_offset: f32,

    /// The y position of the baseline for this line, relative to the top of this line (ie, `-ascent`)
    baseline: f32,

    /// The width of this line: the x position of the right edge of its content after text alignment
    width: f32,

    /// The height of this line (including the line gap)
    height: f32,

    /// The runs of text on this line
    runs: Vec<RichTextLayoutRun>,
}

///
/// The state of a line that is being laid out
///
struct LineLayoutState {
    /// The y position of the top of this line, relative to the top of the previous line
    y_offset: f32,

    /// The y position of the baseline of this line, relative to the top of this line
    baseline: f32,

    /// The ascent of the tallest font on this line
    ascent: f32,

    /// The descent of the deepest font on this line (negative)
    descent: f32,

    /// The line gap of the fonts on this line
    line_gap: f32,

    /// The text alignment in effect for this line (determined by the attributes at the start of the line)
    alignment: TextAlignment,

    /// The range of cells in the rope that this line covers
    cell_range: Option<Range<usize>>,

    /// The current pen position (x only: the y position is determined by the baseline)
    x_pos: f32,

    /// The runs of text on this line
    runs: Vec<RichTextLayoutRun>,

    /// Whether any text has been placed on this line
    has_content: bool,
}

impl LineLayoutState {
    ///
    /// Creates a new, empty line state with its top at the given position
    ///
    fn new(y_offset: f32) -> Self {
        Self {
            y_offset:       y_offset,
            baseline:       0.0,
            ascent:         0.0,
            descent:        0.0,
            line_gap:       0.0,
            alignment:      TextAlignment::Left,
            cell_range:     None,
            x_pos:          0.0,
            runs:           vec![],
            has_content:    false,
        }
    }

    ///
    /// Resets this line state to start a new line with its top at the given position
    ///
    fn reset(&mut self, y_offset: f32) {
        self.y_offset       = y_offset;
        self.baseline       = 0.0;
        self.ascent         = 0.0;
        self.descent        = 0.0;
        self.line_gap       = 0.0;
        self.alignment      = TextAlignment::Left;
        self.cell_range     = None;
        self.x_pos          = 0.0;
        self.runs.clear();
        self.has_content    = false;
    }

    ///
    /// The height of this line (including the line gap)
    ///
    /// Empty lines use the em size as their height.
    ///
    fn height(&self, em_size: f32) -> f32 {
        if self.has_content {
            self.ascent - self.descent + self.line_gap
        } else {
            em_size
        }
    }

    ///
    /// Extends the range of cells covered by this line to include the given range
    ///
    fn extend_cell_range(&mut self, cell_range: Range<usize>) {
        match &mut self.cell_range {
            Some(range) => {
                range.start = range.start.min(cell_range.start);
                range.end   = range.end.max(cell_range.end);
            },

            None        => {
                self.cell_range = Some(cell_range);
            },
        }
    }

    ///
    /// Adds a run of glyphs to this line, updating the line's metrics and extending the range of cells it covers
    ///
    fn add_glyphs(&mut self, glyphs: &mut Vec<GlyphPosition>, font: &LoadedFont, color: Color, alignment: TextAlignment, cell_range: Range<usize>, em_size: f32) {
        // Determine the metrics for this font (falling back to estimates based on the em size if the font doesn't provide them)
        let (ascent, descent, line_gap) = font.face().font_metrics(em_size)
            .map(|metrics| (metrics.ascender, metrics.descender, metrics.line_gap))
            .unwrap_or((em_size * 0.8, em_size * -0.2, 0.0));

        if !self.has_content {
            // This is the first text on the line
            self.ascent      = ascent;
            self.descent     = descent;
            self.line_gap    = line_gap;
            self.alignment   = alignment;
        } else {
            // Use the tallest ascent and the deepest descent on the line for its metrics
            self.ascent      = self.ascent.max(ascent);
            self.descent     = self.descent.min(descent);
            self.line_gap    = self.line_gap.max(line_gap);
        }

        // The baseline is stored relative to the top of the line, so it moves down whenever a taller font
        // increases the line's ascent. The glyphs are stored relative to the baseline, so the glyphs that are
        // already on the line stay on the baseline and don't need to be rewritten when this happens.
        self.baseline = -self.ascent;

        // Position the glyphs horizontally within the line (they're already relative to the baseline)
        for glyph in glyphs.iter_mut() {
            glyph.location.0 += self.x_pos;
        }

        // Record the cells that this run covers
        self.extend_cell_range(cell_range.clone());
        self.has_content = true;

        // Add the run, merging it with the previous run if it uses the same font and colour
        match self.runs.last_mut() {
            Some(run) if run.font == font.id() && run.color == color => {
                run.range.end       = cell_range.end;
                run.glyphs.append(glyphs);
            },

            _                       => {
                self.runs.push(RichTextLayoutRun {
                    range:      cell_range,
                    font:       font.id(),
                    color:      color,
                    glyphs:     mem::take(glyphs),
                });
            },
        }
    }

    ///
    /// Finishes this line, applying the text alignment and producing the stored layout for it
    ///
    fn finish(&mut self, max_width: f32, em_size: f32) -> RichTextLayoutLine {
        // Apply the text alignment by shifting all of the glyphs on the line
        let offset = match self.alignment {
            TextAlignment::Left     => 0.0,
            TextAlignment::Right    => max_width - self.x_pos,
            TextAlignment::Center   => (max_width - self.x_pos) / 2.0,
        };

        if offset.abs() > f32::EPSILON {
            for run in &mut self.runs {
                for glyph in &mut run.glyphs {
                    glyph.location.0 += offset;
                }
            }
        }

        // The width of the line is the position of the right edge of its content *after* alignment: the
        // reported size must cover the glyphs that are actually drawn, and right/centre alignment shifts
        // them to the right (so the unshifted pen position would under-report the width). Lines with no
        // content (eg, an empty line created by a newline) have no width regardless of the alignment.
        let width = if self.has_content {
            self.x_pos + offset
        } else {
            0.0
        };

        RichTextLayoutLine {
            range:        self.cell_range.take().unwrap_or(0..0),
            y_offset:     self.y_offset,
            baseline:     self.baseline,
            width:        width,
            height:       self.height(em_size),
            runs:         mem::take(&mut self.runs),
        }
    }
}

///
/// The kinds of token that text can be split into for the purposes of wrapping
///
#[derive(Clone, Copy, PartialEq, Debug)]
enum TextTokenKind {
    /// A word (a sequence of non-whitespace characters)
    Word,

    /// Whitespace that isn't a newline
    Space,

    /// A newline
    Newline,
}

///
/// Splits text into tokens (words, spaces and newlines) along with the byte range that each token covers
///
fn tokenize(text: &str) -> Vec<(Range<usize>, TextTokenKind)> {
    let mut tokens: Vec<(Range<usize>, TextTokenKind)>   = vec![];

    let mut current_kind: Option<TextTokenKind>          = None;
    let mut token_start                                  = 0;

    for (idx, ch) in text.char_indices() {
        let kind = if ch == '\n' {
            TextTokenKind::Newline
        } else if ch.is_whitespace() {
            TextTokenKind::Space
        } else {
            TextTokenKind::Word
        };

        if current_kind == Some(kind) {
            // Continue the current token
        } else {
            // Start a new token
            if let Some(kind) = current_kind {
                tokens.push((token_start..idx, kind));
            }

            token_start    = idx;
            current_kind   = Some(kind);
        }
    }

    // Finish the last token
    if let Some(kind) = current_kind {
        tokens.push((token_start..text.len(), kind));
    }

    tokens
}

///
/// Lays out a token of text, returning its glyphs (positioned relative to the baseline) and the width that it occupies
///
fn layout_token(font: &LoadedFont, text: &str, em_size: f32) -> (Vec<GlyphPosition>, f32) {
    let mut layout = CanvasFontLineLayout::with_font_face(font.face(), em_size);
    layout.add_text(text);

    // Measuring the text also gives us the position that the next glyph would be placed at (ie, the width of the text)
    let metrics   = layout.measure();
    let width     = metrics.pos.0 as f32;

    // Generate the glyphs for the text
    let glyphs    = layout.to_glyphs();

    (glyphs, width)
}

///
/// Provides cached layout for a rich text rope, allowing for changes and partial renderings to be made without
/// needing to recalculate the entire layout every time, and also providing the drawing instructions for the
/// laid out text.
///
/// The layout is stored as a list of lines, and each line is stored as a list of runs of glyphs (each run covering
/// a range of cells in the rope and sharing the same font and colour). Storing the cell ranges alongside the glyphs
/// means that when `RopeAction`s arrive in a future revision, the lines and runs that are affected by a change can
/// be identified and re-laid out without recalculating the whole rope.
///
pub struct RichTextLayoutCache {
    /// The fonts used by this layout
    fonts: Arc<Mutex<RichTextFontCache>>,

    /// The rope that this layout is based on
    ///
    /// This is kept up to date as `RopeAction`s are applied with `apply_action()`, so that the layout can be
    /// updated incrementally without the caller needing to supply the rope again.
    ///
    rope: RichText,

    /// The lines that have been laid out
    lines: Vec<RichTextLayoutLine>,

    /// The fonts that have been claimed by this layout (these are released when the layout is replaced or the cache is dropped)
    claimed_fonts: Vec<LoadedFont>,

    /// The size of the laid out text (width, height)
    size: (f32, f32),

    /// The maximum width that the text is wrapped at (used when re-laying out after a `RopeAction`)
    max_width: f32,

    /// The em size that the text is laid out at (used when re-laying out after a `RopeAction`)
    em_size: f32,
}

impl RichTextLayoutCache {
    ///
    /// Creates a new layout cache that uses the given font cache
    ///
    pub fn new(fonts: Arc<Mutex<RichTextFontCache>>) -> Self {
        Self {
            fonts:          fonts,
            rope:           RichText::new(),
            lines:          vec![],
            claimed_fonts:  vec![],
            size:           (0.0, 0.0),
            max_width:      0.0,
            em_size:        0.0,
        }
    }

    ///
    /// The rope that this layout is based on
    ///
    /// The rope is kept up to date as `RopeAction`s are applied with `apply_action()`.
    ///
    #[inline]
    pub fn rope(&self) -> &RichText { &self.rope }

    ///
    /// The size of the laid out text (width, height)
    ///
    #[inline]
    pub fn size(&self) -> (f32, f32) { self.size }

    ///
    /// Lays out the given rope, generating and storing the glyphs for it
    ///
    /// The text is wrapped at `max_width`, and all of the text is laid out at `em_size`.
    ///
    /// Any fonts that are required by the rope are added to the font cache as needed (claiming them so that
    /// their IDs aren't re-used while this layout is in effect).
    ///
    pub fn layout(&mut self, rope: &RichText, max_width: f32, em_size: f32) {
        // Release the fonts that were claimed by the previous layout
        self.release_fonts();

        // The lines that have been laid out
        let mut lines: Vec<RichTextLayoutLine>  = vec![];

        // The state of the line that is currently being built
        let mut line                            = LineLayoutState::new(0.0);

        // Lay out the text in the rope
        let _ = layout_range(&self.fonts, &mut self.claimed_fonts, rope, 0, &mut line, &mut lines, max_width, em_size, None);

        // Finish the last line (if there's anything to show)
        if line.has_content || !lines.is_empty() {
            lines.push(line.finish(max_width, em_size));
        }

        // Store the layout
        self.lines = lines;

        // Remember the rope and the layout parameters so that changes can be applied incrementally
        self.rope       = rope.clone();
        self.max_width  = max_width;
        self.em_size    = em_size;

        // Calculate the size of the laid out text
        self.update_size();
    }

    ///
    /// Applies an editing action to the laid out rope, updating the layout to reflect the change
    ///
    /// The action is applied to the rope that this layout is based on (see `rope()`), and the layout is updated
    /// accordingly. Only the parts of the layout that are affected by the action are re-laid out: the lines that
    /// come before the change are kept as they are (their glyphs aren't regenerated).
    ///
    /// If there's nothing laid out yet, the whole rope is re-laid out instead.
    ///
    /// This is the incremental counterpart to `layout()`: use `layout()` to (re)calculate the whole layout and
    /// `apply_action()` to keep it up to date as the rope changes.
    ///
    pub fn apply_action(&mut self, action: RopeAction<u8, RichTextAttribute>) {
        // The range of cells that the action affects, in the coordinates of the rope that was laid out
        let range = match &action {
            RopeAction::Replace(range, _)               => range.clone(),
            RopeAction::SetAttributes(range, _)         => range.clone(),
            RopeAction::ReplaceAttributes(range, _, _)  => range.clone(),
        };

        // Find the first line that the action could affect and the position to re-layout from
        match self.find_relayout_start(range.start) {
            // The text before the first affected line is unaffected, so re-layout from that line and keep the
            // lines before it
            Some((start_line, pos)) => {
                self.relayout_from(start_line, pos, action);
            },

            // There's nothing laid out yet, so apply the action and re-layout the whole rope
            None => {
                self.rope.edit(action);

                let rope = mem::take(&mut self.rope);
                let (max_width, em_size) = (self.max_width, self.em_size);
                self.layout(&rope, max_width, em_size);
            },
        }
    }

    ///
    /// Finds the first line that could be affected by a change starting at the given position, and the position
    /// in the rope to re-layout from
    ///
    /// Returns None if there's nothing laid out (in which case a full re-layout is needed).
    ///
    fn find_relayout_start(&self, range_start: usize) -> Option<(usize, usize)> {
        // The first line that extends past the start of the change is the first line that could be affected by it
        let first_affected = self.lines.iter().position(|line| line.range.end > range_start);

        let first_affected = match first_affected {
            Some(idx)  => idx,

            None       => {
                // No line extends past the start of the change (it's at or past the end of the laid out text):
                // re-layout from the last line so that text appended at the end is picked up
                if self.lines.is_empty() {
                    return None;
                }

                self.lines.len() - 1
            },
        };

        // The line before the first affected line may also be affected: a wrapped line that ends in whitespace
        // can absorb the first word of the following line, so it can't be kept verbatim when the following text
        // changes. Re-laying out from it also means the whitespace that was dropped at the wrap is reconsidered.
        let start_line = first_affected.saturating_sub(1);
        let pos        = self.lines[start_line].range.start;

        // The selected line can start after the action if earlier cells were skipped (eg, because their font
        // couldn't be loaded). Its old position can't be used in the edited rope in that case, so re-layout from
        // the start of the rope instead.
        if range_start < pos {
            return Some((0, 0));
        }

        Some((start_line, pos))
    }

    ///
    /// Re-lays out the layout from the given line and position, keeping the lines before it
    ///
    /// The action is applied to the stored rope before the affected part of the layout is recalculated. The
    /// rest of the old layout is re-used once the re-layout reaches a line that starts where an old line after
    /// the change starts (so an edit normally only re-shapes the line it's on and any following lines that are
    /// affected by the re-wrap).
    ///
    fn relayout_from(&mut self, start_line: usize, pos: usize, action: RopeAction<u8, RichTextAttribute>) {
        // Claim the fonts that are used by the lines that will be kept. This must happen before the existing
        // claims are released, so that the font IDs aren't re-used while the kept lines still refer to them.
        let kept_claims = claim_fonts_for_lines(&self.fonts, &self.lines[0..start_line]);

        // Take the claims made by the previous layout out of the cache. They're released at the end (once the new
        // layout has claimed its own fonts) so that fonts used by re-used lines stay alive, and their IDs aren't
        // re-used, while the new layout is being generated.
        let old_claims = mem::take(&mut self.claimed_fonts);

        // Find the range of the rope that the action affects, then apply it
        let range = match &action {
            RopeAction::Replace(range, _)               => range.clone(),
            RopeAction::SetAttributes(range, _)         => range.clone(),
            RopeAction::ReplaceAttributes(range, _, _)  => range.clone(),
        };
        let old_len = self.rope.len();

        self.rope.edit(action);

        // Work out how far the rope shifted, and the first position in the new rope that is past the change
        let new_len         = self.rope.len();
        let delta           = new_len as i64 - old_len as i64;
        let old_edit_end    = range.end.min(old_len);
        let edit_end        = (old_edit_end as i64 + delta) as usize;

        // Keep the lines before the first affected line, and remember the old lines that we might be able to
        // re-use (in the coordinates of the rope before the action was applied)
        let mut lines: Vec<RichTextLayoutLine>      = self.lines.drain(..start_line).collect();
        let mut old_suffix: Vec<RichTextLayoutLine> = mem::take(&mut self.lines);

        // The first affected line is positioned relative to the last line that was kept
        let start_offset    = lines.last().map(|line| -line.height).unwrap_or(0.0);
        let mut line        = LineLayoutState::new(start_offset);

        // Re-lay out the affected part of the rope, stopping early if we reach a point where the old layout can
        // be re-used
        let mut reuse       = SuffixReuse::new(&old_suffix, delta, edit_end);
        let reuse_index     = layout_range(&self.fonts, &mut self.claimed_fonts, &self.rope, pos, &mut line, &mut lines, self.max_width, self.em_size, Some(&mut reuse));

        drop(reuse);

        let mut reused_claims: Vec<LoadedFont> = vec![];

        if let Some(reuse_index) = reuse_index {
            // The rest of the old layout can be used as-is: take it out and claim the fonts it uses (the old
            // claims are still held, so the font IDs are still valid)
            let mut reused  = old_suffix.split_off(reuse_index);
            reused_claims   = claim_fonts_for_lines(&self.fonts, &reused);

            // The first re-used line is positioned relative to the last line that was laid out
            if let Some(first) = reused.first_mut() {
                first.y_offset = lines.last().map(|line| -line.height).unwrap_or(0.0);
            }

            // The re-used lines are still in the coordinates of the rope before the action was applied, so shift
            // them to match the edited rope
            for reused_line in &mut reused {
                reused_line.range = shift_range(&reused_line.range, delta);

                for run in &mut reused_line.runs {
                    run.range = shift_range(&run.range, delta);
                }
            }

            lines.extend(reused);
        } else {
            // Finish the last line (if there's anything to show)
            if line.has_content || !lines.is_empty() {
                lines.push(line.finish(self.max_width, self.em_size));
            }
        }

        // Store the layout
        self.lines = lines;

        // The fonts claimed for the kept and re-used lines are added on top of the fonts claimed by the re-layout
        self.claimed_fonts.extend(kept_claims);
        self.claimed_fonts.extend(reused_claims);

        // Release the claims made by the previous layout now that the new layout has its own claims
        if let Ok(mut fonts) = self.fonts.lock() {
            for font in old_claims {
                fonts.release(&font);
            }
        }

        // Calculate the size of the laid out text
        self.update_size();
    }

    ///
    /// Calculates the size of the laid out text from the lines
    ///
    fn update_size(&mut self) {
        let width   = self.lines.iter().map(|line| line.width).fold(0.0, f32::max);
        let height  = self.lines.iter().map(|line| line.height).sum();
        self.size   = (width, height);
    }

    ///
    /// Appends the drawing instructions for the laid out text to the given drawing
    ///
    /// The `origin` is the position of the top left corner of the laid out text.
    ///
    /// This does not include the font setup actions required to load the fonts into the renderer: callers should
    /// take those separately from the font cache with `RichTextFontCache::take_pending_setup()` (they need to be
    /// applied before the text is rendered, and the ordering can matter when several sessions share the same font
    /// cache).
    ///
    pub fn draw(&self, drawing: &mut Vec<Draw>, origin: (f32, f32)) {
        if self.lines.is_empty() {
            return;
        }

        let fonts = self.fonts.lock().unwrap();

        // The fonts are loaded into the font cache's namespace, so make sure that namespace is active
        drawing.push(Draw::Namespace(fonts.namespace()));

        // The lines store their position relative to the previous line, and their glyphs relative to their own
        // baseline, so walk them while keeping track of the absolute position of each line
        let mut line_top = origin.1;

        for line in &self.lines {
            line_top += line.y_offset;

            let baseline = line_top + line.baseline;

            for run in &line.runs {
                drawing.push(Draw::FillColor(run.color));
                drawing.push(Draw::Font(run.font, FontOp::DrawGlyphs(
                    run.glyphs.iter().map(|glyph| GlyphPosition {
                        id:         glyph.id,
                        location:   (glyph.location.0 + origin.0, glyph.location.1 + baseline),
                        em_size:    glyph.em_size,
                    }).collect()
                )));
            }
        }
    }

    ///
    /// Releases the fonts that have been claimed by this layout
    ///
    fn release_fonts(&mut self) {
        if !self.claimed_fonts.is_empty() {
            if let Ok(mut fonts) = self.fonts.lock() {
                for font in self.claimed_fonts.drain(..) {
                    fonts.release(&font);
                }
            }
        }
    }
}

impl Drop for RichTextLayoutCache {
    fn drop(&mut self) {
        self.release_fonts();
    }
}

///
/// Reads a single cell of a rope as a byte
///
/// (Used to locate UTF-8 character boundaries: a missing cell is treated as a leading byte so that the
/// boundary walks in `char_start_before` and `char_end_after` can't run away.)
///
fn read_rope_byte(rope: &RichText, pos: usize) -> u8 {
    rope.read_cells(pos..pos + 1).next().copied().unwrap_or(0)
}

///
/// Returns true if the cell at the given position is a UTF-8 continuation byte (`0b10xxxxxx`)
///
fn is_continuation_byte(rope: &RichText, pos: usize) -> bool {
    read_rope_byte(rope, pos) & 0xC0 == 0x80
}

///
/// Finds the position of the first cell (the leading byte) of the character that contains `pos`
///
/// `pos` is expected to be a cell offset that falls inside a multi-byte character (ie, the cell at `pos` is a
/// continuation byte), so the character starts at the last non-continuation byte before it.
///
fn char_start_before(rope: &RichText, pos: usize) -> usize {
    let mut start = pos.saturating_sub(1);

    while start > 0 && is_continuation_byte(rope, start) {
        start -= 1;
    }

    start
}

///
/// Finds the position just past the final cell of the character that starts at `pos`
///
fn char_end_after(rope: &RichText, pos: usize) -> usize {
    let len = rope.len();
    let mut end = pos + 1;

    while end < len && is_continuation_byte(rope, end) {
        end += 1;
    }

    end
}

//
/// Describes the part of an old layout that can be re-used after an edit
///
/// When a `RopeAction` only changes part of a rope, everything after the change is identical (but shifted if the
/// length changed). Once a re-layout reaches a line that starts at the same place as a line in the old layout (and
/// that line is entirely after the change), the rest of the old layout can be re-used rather than re-shaped.
///
struct SuffixReuse<'a> {
    /// The old lines that can potentially be re-used (in the coordinates of the rope before the action)
    old_lines:  &'a [RichTextLayoutLine],

    /// The number of cells that the rope grew by (negative if it shrank)
    delta:      i64,

    /// The first position in the new rope that is past the part of the rope that changed
    edit_end:   usize,

    /// The next old line that could be re-used (advanced as the layout proceeds: both this and the position
    /// being laid out only ever move forwards)
    candidate:  usize,
}

impl<'a> SuffixReuse<'a> {
    ///
    /// Creates a re-use state for the old lines after an edit
    ///
    fn new(old_lines: &'a [RichTextLayoutLine], delta: i64, edit_end: usize) -> Self {
        Self { old_lines, delta, edit_end, candidate: 0 }
    }

    ///
    /// If a line starting at the given position in the new rope would be laid out exactly like an old line,
    /// returns the index of that old line (so that it and everything after it can be re-used)
    ///
    fn find(&mut self, new_start: usize) -> Option<usize> {
        // Nothing before the end of the change can be re-used
        if new_start < self.edit_end {
            return None;
        }

        // Advance past the old lines that start before the position we've reached
        while self.candidate < self.old_lines.len() {
            let line        = &self.old_lines[self.candidate];
            let is_empty    = line.range.end <= line.range.start;
            let old_start   = line.range.start as i64 + self.delta;

            // Empty lines (eg, the final line after a trailing newline) don't have a meaningful start position
            if is_empty || old_start < new_start as i64 {
                self.candidate += 1;
            } else {
                break;
            }
        }

        // The old layout can be re-used from the candidate if it starts exactly where the new line does
        let line = self.old_lines.get(self.candidate)?;

        if line.range.end > line.range.start && line.range.start as i64 + self.delta == new_start as i64 {
            Some(self.candidate)
        } else {
            None
        }
    }
}

///
/// Shifts a range of cells to account for an edit that changed the length of the rope
///
fn shift_range(range: &Range<usize>, delta: i64) -> Range<usize> {
    // Empty ranges (eg, the final empty line) don't have a meaningful position, so they're left alone
    if range.end <= range.start {
        return range.clone();
    }

    let start = range.start as i64 + delta;
    let end   = range.end as i64 + delta;

    debug_assert!(start >= 0 && end >= 0, "Re-used range shifted before the start of the rope");

    start as usize..end as usize
}

///
/// Claims the fonts that are used by a set of laid out lines
///
/// Each font is claimed once (the same font may be used by several runs).
///
fn claim_fonts_for_lines(fonts: &Arc<Mutex<RichTextFontCache>>, lines: &[RichTextLayoutLine]) -> Vec<LoadedFont> {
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
fn layout_range(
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
        let mut extent_end = extent.end.max(pos + 1).min(rope_len);
        let mut attr        = attr;

        // Keep whole multi-byte characters within a single range: if the range would end in the middle of a
        // character, the character is left for the following range so that it is formatted according to its
        // final part. (Line-wide attributes such as the alignment use the attributes in effect at the end of
        // the line in the same way, and a range that splits a character can't be decoded reliably.)
        if extent_end < rope_len && is_continuation_byte(rope, extent_end) {
            let char_start = char_start_before(rope, extent_end).max(pos);

            if char_start > pos {
                // End this range before the split character: the following range picks up the whole character
                extent_end = char_start;
            } else {
                // The split character starts at `pos`, so read the whole character and format it with the
                // attributes that apply to its final part
                extent_end = char_end_after(rope, pos);
                attr       = rope.read_attributes(extent_end - 1).0;
            }
        }

        // Claim the font for this range of text
        let Some(font) = fonts.lock().ok().and_then(|mut fonts| fonts.font(&attr.font)) else {
            // If we can't load any font at all, skip this range
            pos = extent_end;
            continue;
        };
        claimed_fonts.push(font.clone());

        // Read the text in this range
        let cells: Vec<u8>   = rope.read_cells(pos..extent_end).copied().collect();
        let text             = String::from_utf8_lossy(&cells);

        // Lay out the text, wrapping it into lines as necessary (stopping if the rest of the old layout can be
        // re-used from this point)
        let reuse_ref = reuse.as_mut().map(|reuse| &mut **reuse);
        if let Some(reuse_index) = layout_text_run(line, lines, &font, *attr.color, attr.line_layout.text_alignment, &text, pos, em_size, max_width, reuse_ref) {
            return Some(reuse_index);
        }

        // Move to the next range (guarding against an empty extent so that we can't loop forever)
        pos = extent_end;
    }

    None
}

///
/// Lays out a run of text (a range of cells that share the same attributes), wrapping it into lines as necessary
///
/// Completed lines are pushed onto `lines`, and the line that is currently being built is updated in `line`.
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

#[cfg(test)]
mod test {
    use super::*;

    use crate::messages::{LineLayout, RichTextAttribute};

    use flo_rope::RopeMut;

    use std::sync::{Arc, Mutex};

    ///
    /// Creates a layout cache with the Lato font registered (so that the tests don't depend on the system fonts)
    ///
    fn test_layout_cache() -> RichTextLayoutCache {
        let mut fonts = RichTextFontCache::new(NamespaceId::new());

        let face = CanvasFontFace::from_slice(include_bytes!("../../test_data/Lato-Regular.ttf"));
        fonts.add_font(FontSpec::from("Lato"), face).unwrap();

        RichTextLayoutCache::new(Arc::new(Mutex::new(fonts)))
    }

    ///
    /// Creates a rich text rope with the given text
    ///
    fn test_rope(text: &str) -> RichText {
        RichText::from(text.bytes().collect::<Vec<u8>>())
    }

    ///
    /// Creates a rich text attribute that uses the Lato font
    ///
    fn lato_attribute(color: (f32, f32, f32, f32)) -> RichTextAttribute {
        RichTextAttribute {
            font:           Arc::new(FontSpec::from("Lato")),
            color:          Arc::new(Color::Rgba(color.0, color.1, color.2, color.3)),
            line_layout:    Arc::new(LineLayout::default()),
        }
    }

    ///
    /// Computes the absolute baseline of each line (lines store their positions relative to the previous line)
    ///
    fn absolute_baselines(cache: &RichTextLayoutCache) -> Vec<f32> {
        let mut top = 0.0;
        cache.lines.iter().map(|line| {
            top += line.y_offset;
            top + line.baseline
        }).collect()
    }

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
        // (which is retrieved separately)
        let mut drawing = vec![];
        cache.draw(&mut drawing, (0.0, 0.0));

        assert!(matches!(drawing[0], Draw::Namespace(_)));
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
    fn test_lines_store_positions_relative_to_previous_line() {
        let mut cache = test_layout_cache();

        let mut rope = test_rope("Hello\nWorld\nAgain");
        rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

        cache.layout(&rope, 1000.0, 18.0);
        assert_eq!(cache.lines.len(), 3);

        // The first line is positioned relative to the top of the layout
        assert_eq!(cache.lines[0].y_offset, 0.0);

        // Every following line is exactly one line height below the previous line
        for idx in 1..cache.lines.len() {
            assert_eq!(cache.lines[idx].y_offset, -cache.lines[idx - 1].height);
        }

        // Glyphs are stored relative to their line's baseline, so their y positions don't include the line's
        // position or baseline (which means repositioning a line doesn't require rewriting its glyphs)
        for line in &cache.lines {
            for run in &line.runs {
                for glyph in &run.glyphs {
                    assert!(glyph.location.1.abs() < 0.01, "glyph y position {} is not relative to the baseline", glyph.location.1);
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
        assert_eq!(cache.lines[0].runs[0].range, 0..6);
        assert_eq!(cache.lines[0].runs[1].range, 6..11);

        // Drawing should produce a fill colour for each run
        let mut drawing = vec![];
        cache.draw(&mut drawing, (0.0, 0.0));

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
    fn test_utf8_split_across_attribute_boundary() {
        // The stored cell ranges are meant to be offsets into the rope (they are used to decide which lines a
        // `RopeAction` affects), so they must always stay within the rope and the runs on a line must cover
        // disjoint ranges.
        //
        // When an attribute boundary falls in the middle of a multi-byte character, the partial UTF-8 sequence
        // that `layout_range` reads for each range is decoded with `String::from_utf8_lossy`, which replaces it
        // with U+FFFD (three bytes). The token offsets then come from the *decoded string* rather than the rope,
        // so they no longer line up with the rope's cell offsets. This test is expected to fail until the ranges
        // are mapped back to rope offsets correctly.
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

            let mut covered_end = line.range.start;
            for (run_idx, run) in line.runs.iter().enumerate() {
                assert!(
                    run.range.end <= rope_len,
                    "line {} run {} range {:?} extends past the end of the rope ({} cells)",
                    line_idx, run_idx, run.range, rope_len
                );
                assert!(
                    run.range.start >= line.range.start && run.range.end <= line.range.end,
                    "line {} run {} range {:?} is not contained by the line range {:?}",
                    line_idx, run_idx, run.range, line.range
                );
                assert!(
                    run.range.start >= covered_end,
                    "line {} run {} range {:?} overlaps the previous run (which ended at {})",
                    line_idx, run_idx, run.range, covered_end
                );
                covered_end = run.range.end;
            }
        }

        // The whole character takes the attributes of its final part, so 'é' belongs to the blue range:
        // the red run covers just 'a' and the blue run covers 'é' and 'b'
        assert_eq!(cache.lines.len(), 1);
        assert_eq!(cache.lines[0].range, 0..4);
        assert_eq!(cache.lines[0].runs.len(), 2);
        assert_eq!(cache.lines[0].runs[0].range, 0..1);
        assert_eq!(cache.lines[0].runs[0].color, Color::Rgba(1.0, 0.0, 0.0, 1.0));
        assert_eq!(cache.lines[0].runs[1].range, 1..4);
        assert_eq!(cache.lines[0].runs[1].color, Color::Rgba(0.0, 0.0, 1.0, 1.0));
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
        assert_eq!(cache.lines[0].runs[0].range, 0..1);
        assert_eq!(cache.lines[0].runs[0].color, Color::Rgba(1.0, 0.0, 0.0, 1.0));
        assert_eq!(cache.lines[0].runs[1].range, 1..5);
        assert_eq!(cache.lines[0].runs[1].color, Color::Rgba(0.0, 0.0, 1.0, 1.0));
    }

    #[test]
    fn test_empty_rope() {
        let mut cache = test_layout_cache();

        let rope = RichText::new();
        cache.layout(&rope, 1000.0, 18.0);

        assert_eq!(cache.lines.len(), 0);
        assert_eq!(cache.size(), (0.0, 0.0));

        let mut drawing = vec![];
        cache.draw(&mut drawing, (0.0, 0.0));
        assert!(drawing.is_empty());
    }

    #[test]
    fn test_font_setup_is_taken_once() {
        let mut cache = test_layout_cache();

        let mut rope = test_rope("Hello");
        rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

        cache.layout(&rope, 1000.0, 18.0);

        // The font setup is not included in the drawing (it's taken separately)
        let mut drawing = vec![];
        cache.draw(&mut drawing, (0.0, 0.0));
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
        let face = CanvasFontFace::from_slice(include_bytes!("../../test_data/Lato-Regular.ttf"));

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

            let face = CanvasFontFace::from_slice(include_bytes!("../../test_data/Lato-Regular.ttf"));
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

    #[test]
    fn test_apply_action_replace() {
        let mut cache = test_layout_cache();

        let mut rope = test_rope("Hello world");
        rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

        cache.layout(&rope, 1000.0, 18.0);

        // Replace 'world' with 'there'
        let action = RopeAction::Replace(6..11, b"there".to_vec());
        cache.apply_action(action);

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
        cache.apply_action(action);

        // The text should now be drawn in two runs (one for each colour)
        assert_eq!(cache.lines.len(), 1);
        assert_eq!(cache.lines[0].runs.len(), 2);
        assert_eq!(cache.lines[0].runs[0].range, 0..6);
        assert_eq!(cache.lines[0].runs[1].range, 6..11);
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
            cache.apply_action(action.clone());
            let incremental_lines = cache.lines.clone();
            let incremental_size  = cache.size();

            // Apply the same action to the caller's rope and re-lay out the whole thing
            rope.edit(action.clone());
            cache.layout(&rope, 1000.0, 18.0);

            assert_eq!(cache.lines.len(), incremental_lines.len(), "action: {:?}", action);
            assert_eq!(cache.size(), incremental_size, "action: {:?}", action);

            for (incremental, full) in incremental_lines.iter().zip(cache.lines.iter()) {
                assert_eq!(incremental.range, full.range, "action: {:?}", action);
                assert_eq!(incremental.y_offset, full.y_offset, "action: {:?}", action);
                assert_eq!(incremental.width, full.width, "action: {:?}", action);
                assert_eq!(incremental.height, full.height, "action: {:?}", action);
                assert_eq!(incremental.runs.len(), full.runs.len(), "action: {:?}", action);

                for (incremental_run, full_run) in incremental.runs.iter().zip(full.runs.iter()) {
                    assert_eq!(incremental_run.range, full_run.range, "action: {:?}", action);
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
            cache.apply_action(action.clone());
            let incremental_lines = cache.lines.clone();
            let incremental_size  = cache.size();

            // Apply the same action to the caller's rope and re-lay out the whole thing
            rope.edit(action.clone());
            cache.layout(&rope, 120.0, 18.0);

            assert_eq!(cache.lines.len(), incremental_lines.len(), "action: {:?}", action);
            assert_eq!(cache.size(), incremental_size, "action: {:?}", action);

            for (incremental, full) in incremental_lines.iter().zip(cache.lines.iter()) {
                assert_eq!(incremental.range, full.range, "action: {:?}", action);
                assert_eq!(incremental.y_offset, full.y_offset, "action: {:?}", action);
                assert_eq!(incremental.width, full.width, "action: {:?}", action);
                assert_eq!(incremental.height, full.height, "action: {:?}", action);
                assert_eq!(incremental.runs.len(), full.runs.len(), "action: {:?}", action);

                for (incremental_run, full_run) in incremental.runs.iter().zip(full.runs.iter()) {
                    assert_eq!(incremental_run.range, full_run.range, "action: {:?}", action);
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
            cache.apply_action(action.clone());

            // Lay the reference rope out from scratch
            full.layout(&reference, 120.0, 18.0);

            // The incremental layout must be identical to the full re-layout
            let context = format!("iteration {} action {:?}", iteration, action);

            assert_eq!(cache.lines.len(), full.lines.len(), "{}", context);
            assert_eq!(cache.size(), full.size(), "{}", context);

            for (incremental, expected) in cache.lines.iter().zip(full.lines.iter()) {
                assert_eq!(incremental.range, expected.range, "{}", context);
                assert_eq!(incremental.y_offset, expected.y_offset, "{}", context);
                assert_eq!(incremental.width, expected.width, "{}", context);
                assert_eq!(incremental.height, expected.height, "{}", context);
                assert_eq!(incremental.runs.len(), expected.runs.len(), "{}", context);

                for (incremental_run, expected_run) in incremental.runs.iter().zip(expected.runs.iter()) {
                    assert_eq!(incremental_run.range, expected_run.range, "{}", context);
                    assert_eq!(incremental_run.font, expected_run.font, "{}", context);
                    assert_eq!(incremental_run.color, expected_run.color, "{}", context);
                    assert_eq!(incremental_run.glyphs, expected_run.glyphs, "{}", context);
                }
            }
        }
    }

    ///
    /// Picks a random cell for the random relayout test (mostly letters, with the occasional space or newline)
    ///
    fn random_cell(rand: &mut impl FnMut() -> usize) -> u8 {
        match rand() % 10 {
            0 => b' ',
            1 => b'\n',
            _ => b'a' + (rand() % 26) as u8,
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
        let sentinel = GlyphId(0x1234_5678);
        cache.lines[2].runs[0].glyphs[0].id = sentinel;

        // Change the first line (same length, so the following lines don't move)
        let action = RopeAction::Replace(0..3, b"XXX".to_vec());
        cache.apply_action(action.clone());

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
            assert_eq!(incremental.y_offset, expected.y_offset);
            assert_eq!(incremental.width, expected.width);
            assert_eq!(incremental.height, expected.height);
        }
    }

    #[test]
    fn test_apply_action_reuses_suffix_when_length_changes() {
        let mut cache = test_layout_cache();

        let mut rope = test_rope("AAA\nBBB\nCCC");
        rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

        cache.layout(&rope, 1000.0, 18.0);
        assert_eq!(cache.lines.len(), 3);

        // Put a sentinel glyph id on the last line (so we can tell whether it was reused)
        let sentinel            = GlyphId(0x1234_5678);
        let last_range_before   = cache.lines[2].range.clone();
        cache.lines[2].runs[0].glyphs[0].id = sentinel;

        // Insert a cell at the end of the first line, so the following lines shift by one cell
        let action = RopeAction::Replace(3..3, b"Z".to_vec());
        cache.apply_action(action.clone());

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
            assert_eq!(incremental.y_offset, expected.y_offset);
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
        cache.apply_action(action);

        // The first line should be untouched (same cells, metrics and glyphs)
        assert_eq!(cache.lines[0].range, first_line_before.range);
        assert_eq!(cache.lines[0].y_offset, first_line_before.y_offset);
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
        cache.apply_action(action);
        rope.edit(RopeAction::Replace(5..5, b" world".to_vec()));

        assert_eq!(cache.lines.len(), 1);
        assert_eq!(cache.lines[0].range, 0..11);

        // Removing that text should bring it back
        let action = RopeAction::Replace(5..11, vec![]);
        cache.apply_action(action);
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
        cache.lines[0].runs[0].range  = 2..3;
        cache.rope                    = rope.clone();

        // Give the previously skipped cells a bundled font, so that they should now be included in the layout
        let action = RopeAction::SetAttributes(0..2, red);
        cache.apply_action(action.clone());

        let incremental_lines = cache.lines.clone();
        let incremental_size  = cache.size();

        rope.edit(action);
        cache.layout(&rope, 1000.0, 18.0);

        assert_eq!(incremental_lines.len(), cache.lines.len());
        for (incremental, full) in incremental_lines.iter().zip(cache.lines.iter()) {
            assert_eq!(incremental.range, full.range);
            assert_eq!(incremental.y_offset, full.y_offset);
            assert_eq!(incremental.baseline, full.baseline);
            assert_eq!(incremental.width, full.width);
            assert_eq!(incremental.height, full.height);
            assert_eq!(incremental.runs.len(), full.runs.len());

            for (incremental_run, full_run) in incremental.runs.iter().zip(full.runs.iter()) {
                assert_eq!(incremental_run.range, full_run.range);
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
        cache.lines[0].runs[0].range  = 2..3;
        cache.rope                    = rope.clone();

        // The trailing empty line must not prevent the skipped prefix from being re-laid out
        cache.apply_action(RopeAction::SetAttributes(0..2, red));

        assert_eq!(cache.lines.len(), 2);
        assert_eq!(cache.lines[0].range, 0..4);
        assert_eq!(cache.lines[0].runs.len(), 2);
        assert_eq!(cache.lines[0].runs[0].range, 0..2);
        assert_eq!(cache.lines[0].runs[1].range, 2..3);
        assert_eq!(cache.lines[1].range, 0..0);
    }

    ///
    /// Creates a rope containing the given text that is aligned in the given way
    ///
    fn aligned_rope(text: &str, alignment: TextAlignment) -> RichText {
        let mut rope   = test_rope(text);
        let mut layout = LineLayout::default();
        layout.text_alignment = alignment;

        let mut attr = lato_attribute((0.0, 0.0, 0.0, 1.0));
        attr.line_layout = Arc::new(layout);
        rope.set_attributes(0..rope.len(), attr);

        rope
    }

    ///
    /// The bounds of the glyph origins in a laid out cache: (min_x, max_x, min_y, max_y)
    ///
    fn glyph_origin_bounds(cache: &RichTextLayoutCache) -> (f32, f32, f32, f32) {
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        // Glyphs are stored relative to their line's baseline, so accumulate the line positions to get the
        // absolute position of each glyph
        let mut top = 0.0;
        for line in &cache.lines {
            top += line.y_offset;
            let baseline = top + line.baseline;

            for run in &line.runs {
                for glyph in &run.glyphs {
                    min_x = min_x.min(glyph.location.0);
                    max_x = max_x.max(glyph.location.0);
                    min_y = min_y.min(glyph.location.1 + baseline);
                    max_y = max_y.max(glyph.location.1 + baseline);
                }
            }
        }

        (min_x, max_x, min_y, max_y)
    }

    ///
    /// `size()` must contain the glyphs that are actually drawn: callers use it to position, clip and
    /// allocate space for the laid out text, so the drawn glyphs must fall inside the reported box.
    ///
    /// This is the left-aligned control, where the reported width matches the drawn text.
    ///
    #[test]
    fn test_size_covers_rendered_glyphs_left_aligned() {
        let rope = aligned_rope("Hi", TextAlignment::Left);

        let mut cache = test_layout_cache();
        cache.layout(&rope, 1000.0, 18.0);

        let (min_x, max_x, min_y, max_y) = glyph_origin_bounds(&cache);
        let (width, height) = cache.size();

        assert!(min_x >= -0.01, "glyph drawn left of the layout (min_x = {}, size = {:?})", min_x, cache.size());
        assert!(max_x <= width + 0.01, "glyph drawn beyond the reported width (max_x = {}, size = {:?})", max_x, cache.size());
        assert!(min_y >= -height - 0.01, "glyph drawn below the layout (min_y = {}, size = {:?})", min_y, cache.size());
        assert!(max_y <= 0.01, "glyph drawn above the layout (max_y = {}, size = {:?})", max_y, cache.size());
    }

    ///
    /// `size()` currently reports the pre-alignment pen width (`LineLayoutState::x_pos`), not the extent of
    /// the drawn glyphs. For right-aligned text the glyphs are shifted to the right edge of `max_width`, so
    /// they end up far outside the reported `size()` (which stays at the measured text width).
    ///
    #[test]
    fn test_size_covers_rendered_glyphs_right_aligned() {
        let rope = aligned_rope("Hi", TextAlignment::Right);

        let mut cache = test_layout_cache();
        cache.layout(&rope, 1000.0, 18.0);

        let (min_x, max_x, _, _) = glyph_origin_bounds(&cache);
        let (width, _)           = cache.size();

        // The glyphs are shifted towards the right edge of the layout, so they should still be covered by
        // the reported size (the bug is that the reported width is only the measured text width).
        assert!(max_x <= width + 0.01, "glyph drawn beyond the reported width (max_x = {}, size = {:?})", max_x, cache.size());
        assert!(min_x >= -0.01, "glyph drawn left of the layout (min_x = {}, size = {:?})", min_x, cache.size());
    }

    ///
    /// As for the right-aligned case: centre-aligned glyphs are shifted by roughly half of `max_width`, which
    /// puts them outside the reported `size()`.
    ///
    #[test]
    fn test_size_covers_rendered_glyphs_center_aligned() {
        let rope = aligned_rope("Hi", TextAlignment::Center);

        let mut cache = test_layout_cache();
        cache.layout(&rope, 1000.0, 18.0);

        let (min_x, max_x, _, _) = glyph_origin_bounds(&cache);
        let (width, _)           = cache.size();

        assert!(max_x <= width + 0.01, "glyph drawn beyond the reported width (max_x = {}, size = {:?})", max_x, cache.size());
        assert!(min_x >= -0.01, "glyph drawn left of the layout (min_x = {}, size = {:?})", min_x, cache.size());
    }

    ///
    /// An empty line (eg, one produced by a trailing newline) has no content, so it must report a width of 0
    /// even when the alignment is right/centre (otherwise a lone empty line would inflate `size()` to
    /// `max_width`).
    ///
    #[test]
    fn test_size_ignores_empty_lines_for_aligned_text() {
        let rope = aligned_rope("Hi\n", TextAlignment::Right);

        let mut cache = test_layout_cache();
        cache.layout(&rope, 1000.0, 18.0);

        assert_eq!(cache.lines.len(), 2);
        assert_eq!(cache.lines[1].range, 0..0);
        assert_eq!(cache.lines[1].width, 0.0);

        // The first (right-aligned) line still reports the width of the layout box
        assert_eq!(cache.lines[0].width, 1000.0);
    }
}
