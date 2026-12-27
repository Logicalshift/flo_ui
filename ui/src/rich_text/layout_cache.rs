use super::font_cache::*;

use crate::messages::RichText;

use flo_draw::canvas::*;
use flo_rope::Rope;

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

    /// The glyphs in this run, positioned relative to the top left corner of the layout
    glyphs: Vec<GlyphPosition>,
}

///
/// A line of laid out text
///
/// (The cell range and baseline are stored for use by future revisions that handle `RopeAction`s and partial
/// renderings, so they aren't all read by the current revision)
///
#[derive(Clone, Debug)]
#[allow(dead_code)]
struct RichTextLayoutLine {
    /// The range of cells in the rope that this line covers
    range: Range<usize>,

    /// The y position of the baseline for this line, relative to the top of the layout
    baseline: f32,

    /// The width of this line (the pen position after the last glyph that was placed on it)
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
    /// The y position of the top of this line, relative to the top of the layout
    top: f32,

    /// The y position of the baseline of this line, relative to the top of the layout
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
    fn new(top: f32) -> Self {
        Self {
            top:            top,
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
    fn reset(&mut self, top: f32) {
        self.top            = top;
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
            // This is the first text on the line: position the baseline so that the tops of the glyphs align with the top of the line
            self.ascent      = ascent;
            self.descent     = descent;
            self.line_gap    = line_gap;
            self.baseline    = self.top - self.ascent;
            self.alignment   = alignment;
        } else {
            // If this font is taller than the others on the line, move the existing glyphs down so that the
            // tops of the text stay aligned
            if ascent > self.ascent {
                let delta = ascent - self.ascent;

                for run in &mut self.runs {
                    for glyph in &mut run.glyphs {
                        glyph.location.1 -= delta;
                    }
                }

                self.baseline -= delta;
                self.ascent    = ascent;
            }

            self.descent     = self.descent.min(descent);
            self.line_gap    = self.line_gap.max(line_gap);
        }

        // Position the glyphs relative to the line
        for glyph in glyphs.iter_mut() {
            glyph.location.0 += self.x_pos;
            glyph.location.1 += self.baseline;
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

        RichTextLayoutLine {
            range:        self.cell_range.take().unwrap_or(0..0),
            baseline:     self.baseline,
            width:        self.x_pos,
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

    /// The lines that have been laid out
    lines: Vec<RichTextLayoutLine>,

    /// The fonts that have been claimed by this layout (these are released when the layout is replaced or the cache is dropped)
    claimed_fonts: Vec<LoadedFont>,

    /// The size of the laid out text (width, height)
    size: (f32, f32),
}

impl RichTextLayoutCache {
    ///
    /// Creates a new layout cache that uses the given font cache
    ///
    pub fn new(fonts: Arc<Mutex<RichTextFontCache>>) -> Self {
        Self {
            fonts,
            lines:          vec![],
            claimed_fonts:  vec![],
            size:           (0.0, 0.0),
        }
    }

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

        // Walk the rope, reading the attributes that apply to each range of cells
        let rope_len    = rope.len();
        let mut pos     = 0;
        while pos < rope_len {
            // Read the attribute and the extent of the cells that use it
            let (attr, extent) = rope.read_attributes(pos);

            // Claim the font for this range of text
            let Some(font) = self.fonts.lock().ok().and_then(|mut fonts| fonts.font(&attr.font)) else {
                // If we can't load any font at all, skip this range
                pos = extent.end.max(pos + 1);
                continue;
            };
            self.claimed_fonts.push(font.clone());

            // Read the text in this range
            let cells: Vec<u8>   = rope.read_cells(extent.clone()).copied().collect();
            let text             = String::from_utf8_lossy(&cells);

            // Lay out the text, wrapping it into lines as necessary
            layout_text_run(&mut line, &mut lines, &font, *attr.color, attr.line_layout.text_alignment, &text, extent.start, em_size, max_width);

            // Move to the next range (guarding against an empty extent so that we can't loop forever)
            pos = extent.end.max(pos + 1);
        }

        // Finish the last line (if there's anything to show)
        if line.has_content || !lines.is_empty() {
            lines.push(line.finish(max_width, em_size));
        }

        // Store the layout
        self.lines = lines;

        // Calculate the size of the laid out text
        let width  = self.lines.iter().map(|line| line.width).fold(0.0, f32::max);
        let height = self.lines.iter().map(|line| line.height).sum();
        self.size  = (width, height);
    }

    ///
    /// Appends the drawing instructions for the laid out text to the given drawing
    ///
    /// The `origin` is the position of the top left corner of the laid out text.
    ///
    /// Any font setup actions that are pending in the font cache are included in the drawing (and removed from
    /// the cache): they must be performed before the text can be rendered.
    ///
    pub fn draw(&self, drawing: &mut Vec<Draw>, origin: (f32, f32)) {
        if self.lines.is_empty() {
            return;
        }

        let mut fonts = self.fonts.lock().unwrap();

        // The fonts are loaded into the font cache's namespace, so make sure that namespace is active
        drawing.push(Draw::Namespace(fonts.namespace()));

        // Include any pending font setup actions (these are removed from the cache: they only need to be performed once)
        drawing.extend(fonts.take_pending_setup());

        // Draw the glyphs for each run on each line
        for line in &self.lines {
            for run in &line.runs {
                drawing.push(Draw::FillColor(run.color));
                drawing.push(Draw::Font(run.font, FontOp::DrawGlyphs(
                    run.glyphs.iter().map(|glyph| GlyphPosition {
                        id:         glyph.id,
                        location:   (glyph.location.0 + origin.0, glyph.location.1 + origin.1),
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
) {
    for (token_range, kind) in tokenize(text) {
        let token_text    = &text[token_range.clone()];
        let cell_range    = (cell_offset + token_range.start)..(cell_offset + token_range.end);

        match kind {
            TextTokenKind::Newline => {
                // The newline is part of the current line (it's what terminates it)
                line.extend_cell_range(cell_range);

                // Finish this line and start a new one
                let next_top    = line.top - line.height(em_size);
                lines.push(line.finish(max_width, em_size));
                line.reset(next_top);
            },

            TextTokenKind::Space | TextTokenKind::Word => {
                // Lay out the token so that we can measure it and generate its glyphs
                let (mut glyphs, width) = layout_token(font, token_text, em_size);

                // Wrap to a new line if the token doesn't fit on the current one
                if line.has_content && line.x_pos + width > max_width {
                    let next_top    = line.top - line.height(em_size);
                    lines.push(line.finish(max_width, em_size));
                    line.reset(next_top);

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

        // Drawing should produce the namespace, the font setup, the fill colour and the glyphs
        let mut drawing = vec![];
        cache.draw(&mut drawing, (0.0, 0.0));

        assert!(matches!(drawing[0], Draw::Namespace(_)));
        assert!(drawing.iter().any(|draw| matches!(draw, Draw::Font(_, FontOp::UseFontDefinition(_)))));
        assert!(drawing.iter().any(|draw| matches!(draw, Draw::FillColor(_))));
        assert!(drawing.iter().any(|draw| match draw {
            Draw::Font(_, FontOp::DrawGlyphs(glyphs))    => glyphs.len() > 0,
            _                                            => false,
        }));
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
        assert!(cache.lines[1].baseline < cache.lines[0].baseline);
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
    fn test_font_setup_only_included_once() {
        let mut cache = test_layout_cache();

        let mut rope = test_rope("Hello");
        rope.set_attributes(0..rope.len(), lato_attribute((0.0, 0.0, 0.0, 1.0)));

        cache.layout(&rope, 1000.0, 18.0);

        // The first drawing should include the font setup
        let mut drawing = vec![];
        cache.draw(&mut drawing, (0.0, 0.0));
        assert!(drawing.iter().any(|draw| matches!(draw, Draw::Font(_, FontOp::UseFontDefinition(_)))));

        // Subsequent drawings should not (the setup actions are removed from the cache once they've been handed out)
        let mut drawing = vec![];
        cache.draw(&mut drawing, (0.0, 0.0));
        assert!(!drawing.iter().any(|draw| matches!(draw, Draw::Font(_, FontOp::UseFontDefinition(_)))));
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
}
