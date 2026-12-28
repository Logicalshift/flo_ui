use super::font_cache::*;
use super::layout_engine::*;
use super::layout_lines::*;
use super::rope_cells::*;
use super::suffix_reuse::SuffixReuse;

use crate::messages::{RichText, RichTextAttribute};

use flo_draw::canvas::*;
use flo_rope::{Rope, RopeAction, RopeMut};

use std::mem;
use std::sync::*;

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
    pub(super) fonts: Arc<Mutex<RichTextFontCache>>,

    /// The rope that this layout is based on
    ///
    /// This is kept up to date as `RopeAction`s are applied with `apply_action()`, so that the layout can be
    /// updated incrementally without the caller needing to supply the rope again.
    ///
    pub(super) rope: RichText,

    /// The lines that have been laid out
    pub(super) lines: Vec<RichTextLayoutLine>,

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