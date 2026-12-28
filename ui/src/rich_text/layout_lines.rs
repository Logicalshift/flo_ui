use super::font_cache::LoadedFont;

use flo_draw::canvas::*;

use std::mem;
use std::ops::{Range};

///
/// A run of text within a laid out line: a contiguous range of cells that are drawn with the same font and colour
///
/// The range of cells that the run covers is stored so that future revisions can determine which parts of the
/// layout are affected by a `RopeAction` and re-layout only those parts (rather than the whole rope).
///
#[derive(Clone, Debug)]
pub(super) struct RichTextLayoutRun {
    /// The range of cells within the line that this run covers (`start` is an offset from the line's start)
    ///
    /// Storing the range relative to the line means that moving a line along the rope (eg, because an edit
    /// before it changed the length of the text) doesn't require the runs it contains to be updated.
    pub(super) range: Range<usize>,

    /// The font that this run is drawn in
    pub(super) font: FontId,

    /// The colour that this run is drawn in
    pub(super) color: Color,

    /// The glyphs in this run, positioned relative to the baseline of the line that contains them
    pub(super) glyphs: Vec<GlyphPosition>,
}

///
/// A line of laid out text
///
/// (The baseline is stored for use by future revisions that do partial renderings, so it isn't read by the
/// current revision)
///
#[derive(Clone, Debug)]
pub(super) struct RichTextLayoutLine {
    /// The range of cells in the rope that this line covers
    pub(super) range: Range<usize>,

    /// The y position of the top of this line, relative to the top of the previous line (0 for the first line)
    ///
    /// Storing the position relative to the previous line means that moving or re-flowing one line doesn't
    /// require the glyphs on the following lines to be rewritten (only the chain of offsets changes).
    pub(super) y_offset: f32,

    /// The y position of the baseline for this line, relative to the top of this line (ie, `-ascent`)
    pub(super) baseline: f32,

    /// The width of this line: the x position of the right edge of its content after text alignment
    pub(super) width: f32,

    /// The height of this line (including the line gap)
    pub(super) height: f32,

    /// The total height of all of the lines up to and including this one, from the top of the layout
    ///
    /// This is a running total so that the height of a prefix of the layout can be found without re-summing it
    /// (and it's accumulated in line order so it matches what a full re-layout would produce exactly).
    pub(super) height_so_far: f32,

    /// The runs of text on this line
    pub(super) runs: Vec<RichTextLayoutRun>,
}

impl RichTextLayoutLine {
    ///
    /// The y position of the top of this line, relative to the top of the layout
    ///
    /// (The layout grows downwards from the top left, so this is negative: `height_so_far` includes this line's
    /// own height, so the top is `-(height_so_far - height)`. It's used to find the lines that fall within a
    /// region without walking the chain of per-line offsets.)
    ///
    #[inline]
    pub(super) fn top(&self) -> f32 {
        -(self.height_so_far - self.height)
    }
}

///
/// The state of a line that is being laid out
///
pub(super) struct LineLayoutState {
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
    pub(super) x_pos: f32,

    /// The runs of text on this line
    runs: Vec<RichTextLayoutRun>,

    /// Whether any text has been placed on this line
    pub(super) has_content: bool,
}

impl LineLayoutState {
    ///
    /// Creates a new, empty line state with its top at the given position
    ///
    pub(super) fn new(y_offset: f32) -> Self {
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
    pub(super) fn reset(&mut self, y_offset: f32) {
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
    pub(super) fn height(&self, em_size: f32) -> f32 {
        if self.has_content {
            self.ascent - self.descent + self.line_gap
        } else {
            em_size
        }
    }

    ///
    /// Extends the range of cells covered by this line to include the given range
    ///
    pub(super) fn extend_cell_range(&mut self, cell_range: Range<usize>) {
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
    pub(super) fn add_glyphs(&mut self, glyphs: &mut Vec<GlyphPosition>, font: &LoadedFont, color: Color, alignment: TextAlignment, cell_range: Range<usize>, em_size: f32) {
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

        // Record the cells that this run covers (relative to the start of the line, so that the runs of a
        // re-used line don't need to be updated when the line moves along the rope)
        self.extend_cell_range(cell_range.clone());
        self.has_content = true;

        let line_start = self.cell_range.as_ref().map(|range| range.start).unwrap_or(cell_range.start);
        let run_range  = (cell_range.start - line_start)..(cell_range.end - line_start);

        // Add the run, merging it with the previous run if it uses the same font and colour
        match self.runs.last_mut() {
            Some(run) if run.font == font.id() && run.color == color => {
                run.range.end       = run_range.end;
                run.glyphs.append(glyphs);
            },

            _                       => {
                self.runs.push(RichTextLayoutRun {
                    range:      run_range,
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
    pub(super) fn finish(&mut self, max_width: f32, em_size: f32) -> RichTextLayoutLine {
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

        // The glyphs for each run are built up by appending a token at a time, so their storage grows by doubling and
        // can be close to twice the size that's needed. Lines are kept until they're re-laid out, so trim them now
        // that the line is complete (otherwise the spare capacity is a large part of the memory used by a layout).
        let mut runs = mem::take(&mut self.runs);
        for run in runs.iter_mut() {
            run.glyphs.shrink_to_fit();
        }
        runs.shrink_to_fit();

        RichTextLayoutLine {
            range:        self.cell_range.take().unwrap_or(0..0),
            y_offset:     self.y_offset,
            baseline:     self.baseline,
            width:        width,
            height:       self.height(em_size),
            height_so_far:   0.0,
            runs:         runs,
        }
    }
}