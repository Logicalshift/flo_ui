use super::font_cache::*;
use super::font_claims::*;
use super::layout_engine::*;
use super::layout_lines::*;
use super::measurement::*;
use super::rope_cells::*;
use super::suffix_reuse::*;

use flo_ui_messages::rich_text::*;
use flo_ui_messages::shapes::*;

use flo_draw::canvas::*;
use flo_rope::{Rope, RopeAction, RopeMut};

use std::mem;
use std::ops::{Range};
use std::sync::*;

/// The size of a laid out rope, kept as f32 to match the layout calculations
struct LayoutSize {
    width:  f32,
    height: f32,
}

/// The line and rope position at which an incremental re-layout should start
struct RelayoutStart {
    line_idx: usize,
    pos:      usize,
}

///
/// Provides cached layout for a rich text rope, allowing for changes and partial renderings to be made without
/// needing to recalculate the entire layout every time, and also providing the drawing instructions for the
/// laid out text.
///
/// The layout is stored as a list of lines, and each line is stored as a list of runs of glyphs sharing the same
/// font and colour. The cell range stored for each line means that when `RopeAction`s arrive, the lines affected by
/// a change can be identified and re-laid out without recalculating the whole rope.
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

    /// The fonts that have been claimed by this layout, and how many runs use each one (a font is released when no
    /// run uses it any more, when the layout is replaced, or when the cache is dropped)
    pub(super) font_claims: FontClaims,

    /// The size of the laid out text
    size: LayoutSize,

    /// The maximum width that the text is wrapped at (used when re-laying out after a `RopeAction`)
    max_width: f32,

    /// The em size that the text is laid out at (used when re-laying out after a `RopeAction`)
    pub(super) em_size: f32,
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
            font_claims:    FontClaims::new(),
            size:           LayoutSize { width: 0.0, height: 0.0 },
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
    pub fn size(&self) -> UiSize { UiSize(self.size.width as f64, self.size.height as f64) }

    ///
    /// Lays out the given rope, generating and storing the glyphs for it
    ///
    /// The text is wrapped at `max_width`, and all of the text is laid out at `em_size`.
    ///
    /// Any fonts that are required by the rope are added to the font cache as needed (claiming them so that
    /// their IDs aren't re-used while this layout is in effect).
    ///
    pub fn layout(&mut self, rope: &RichText, max_width: f32, em_size: f32) {
        // The lines that have been laid out
        let mut lines: Vec<RichTextLayoutLine>  = vec![];

        // The state of the line that is currently being built
        let mut line                            = LineLayoutState::new();

        // Lay out the text in the rope
        let mut layout_claims = vec![];
        let _ = layout_range(&self.fonts, &mut layout_claims, rope, 0, &mut line, &mut lines, max_width, em_size, None);

        // Finish the last line (if there's anything to show)
        if line.has_content || !lines.is_empty() {
            lines.push(line.finish(max_width, em_size, true));
        }

        // Claim the fonts used by the new layout, then release the ones claimed by the previous layout (in this order so
        // that fonts used by both stay loaded)
        if let Ok(mut font_cache) = self.fonts.lock() {
            let mut old_claims = mem::replace(&mut self.font_claims, FontClaims::new());

            self.font_claims.add_lines(&mut font_cache, &lines);
            old_claims.release_all(&mut font_cache);
            release_layout_claims(&mut font_cache, layout_claims);
        }

        // Store the layout
        self.lines = lines;

        // Remember the rope and the layout parameters so that changes can be applied incrementally
        self.rope       = rope.clone();
        self.max_width  = max_width;
        self.em_size    = em_size;

        // Calculate the size of the laid out text (everything was just laid out, so this starts from the top)
        let size_width  = self.recalc_size_from(0, usize::MAX, 0);
        self.size.width = size_width;
    }

    ///
    /// Applies a batch of editing actions to the laid out rope, updating the layout to reflect the changes
    ///
    /// The actions are applied to the rope that this layout is based on (see `rope()`) in the order they are
    /// supplied, exactly as if `edit()` were called on the rope for each one, and the layout is updated once for
    /// the whole batch. Only the parts of the layout that are affected by the batch are re-laid out: the lines
    /// that come before the first change are kept as they are (their glyphs aren't regenerated), and the part of
    /// the old layout that comes after the last change is re-used.
    ///
    /// Accepting an iterator means the caller decides how to batch the changes (eg, applying all of the edits
    /// received during a frame in one go). This matters because a single re-layout is done for the whole batch, so
    /// the region affected by several edits in the same area is only laid out once rather than once per action.
    ///
    /// If there's nothing laid out yet, the whole rope is re-laid out instead.
    ///
    /// This is the incremental counterpart to `layout()`: use `layout()` to (re)calculate the whole layout and
    /// `apply_action()` to keep it up to date as the rope changes.
    ///
    pub fn apply_action<I>(&mut self, actions: I)
    where
        I: IntoIterator<Item = RopeAction<u8, RichTextAttribute>>,
    {
        // Apply each action to the stored rope, tracking the region that the batch affects
        let old_len         = self.rope.len();
        let mut first_pos   = None;
        let mut dirty_end   = 0;

        for action in actions {
            // Find the range that this action affects, clamped to the current rope
            let range = match &action {
                RopeAction::Replace(range, _)               => range.clone(),
                RopeAction::SetAttributes(range, _)         => range.clone(),
                RopeAction::ReplaceAttributes(range, _, _)  => range.clone(),
            };

            let current_len = self.rope.len();
            let start       = range.start.min(current_len);
            let end         = range.end.max(start).min(current_len);

            // How long the affected region becomes, and how far that shifts the text after it
            let new_len = match &action {
                RopeAction::Replace(_, cells)               => cells.len(),
                RopeAction::ReplaceAttributes(_, cells, _)  => cells.len(),
                RopeAction::SetAttributes(_, _)             => end - start,
            };
            let delta   = new_len as i64 - (end - start) as i64;

            // Track the earliest affected position and the end of the dirty region after the batch. The earliest
            // position is used in the coordinates of the rope that was laid out: nothing before the leftmost
            // change can have been shifted by an earlier action, so the minimum start is at or before every
            // change that has been applied.
            first_pos = Some(first_pos.map_or(start, |pos: usize| pos.min(start)));

            if dirty_end <= start {
                // The change is after everything that is already dirty (or nothing is dirty yet)
                dirty_end = dirty_end.max(start + new_len);
            } else if dirty_end >= end {
                // The change is before the dirty region, which moves by the change in length
                dirty_end = (dirty_end as i64 + delta) as usize;
            } else {
                // The change overlaps the end of the dirty region, so the dirty region ends with the replacement
                dirty_end = start + new_len;
            }

            // Apply the action to the stored rope
            self.rope.edit(action);
        }

        // Nothing to do if no actions were supplied (and `first_pos` would otherwise be meaningless)
        let Some(first_pos) = first_pos else { return; };

        // How far the end of the rope moved, and the first position in the new rope that is past the changes
        let delta       = self.rope.len() as i64 - old_len as i64;
        let edit_end    = dirty_end;

        // Find the first line that the batch could affect and the position to re-layout from
        match self.find_relayout_start(first_pos) {
            // The text before the first affected line is unaffected, so re-layout from that line and keep the
            // lines before it
            Some(start) => {
                self.relayout_from(start.line_idx, start.pos, delta, edit_end);
            },

            // There's nothing laid out yet, so re-layout the whole rope
            None => {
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
    fn find_relayout_start(&self, range_start: usize) -> Option<RelayoutStart> {
        // Nothing has been laid out yet, so a full re-layout is needed
        if self.lines.is_empty() {
            return None;
        }

        // Line ranges are ordered, so the first line that extends past the start of the change can be found with
        // a binary search. The exception is a trailing empty line (eg, after a final newline), which has no
        // position (its range is empty), so it's left to the 'appended at the end' fallback below.
        let searchable_len = if self.lines.last().map_or(false, |line| line.range.end <= line.range.start) {
            self.lines.len() - 1
        } else {
            self.lines.len()
        };

        // The first line that extends past the start of the change is the first line that could be affected by it
        let first_affected = self.lines[..searchable_len].partition_point(|line| line.range.end <= range_start);

        let first_affected = if first_affected < searchable_len {
            first_affected
        } else {
            // No line extends past the change (it's at or past the end of the laid out text): re-layout from the
            // last line so that text appended at the end is picked up
            self.lines.len() - 1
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
            return Some(RelayoutStart { line_idx: 0, pos: 0 });
        }

        Some(RelayoutStart { line_idx: start_line, pos })
    }

    ///
    /// Re-lays out the layout from the given line and position, keeping the lines before it
    ///
    /// The actions that this follows have already been applied to the stored rope. `delta` is how far the end of
    /// the rope moved as a result, and `edit_end` is the first position in the new rope that is past the changes.
    ///
    /// The rest of the old layout is re-used once the re-layout reaches a line that starts where an old line after
    /// the changes starts (so an edit normally only re-shapes the line it's on and any following lines that are
    /// affected by the re-wrap).
    ///
    fn relayout_from(&mut self, start_line: usize, pos: usize, delta: i64, edit_end: usize) {
        // The width of the layout before this change, and the widest line in the part that's about to be re-laid
        // out (used to decide whether the widest line survives in the part that's kept)
        let old_total_width = self.size.width;

        // Peel the old suffix off, keeping the lines before the first affected line in place in `self.lines` (this
        // only moves the suffix, and the re-laid-out lines are appended in place rather than into a second vector)
        let mut old_suffix: Vec<RichTextLayoutLine> = self.lines.split_off(start_line);
        let old_suffix_width = old_suffix.iter().map(|line| line.width).fold(0.0, f32::max);

        // A partial re-layout can begin in the middle of a paragraph. Recover whether this line starts a paragraph
        // from the preceding cell so that `first_line` padding is applied correctly.
        let paragraph_start = pos == 0 || read_rope_byte(&self.rope, pos - 1) == b'\n';
        let mut line        = LineLayoutState::new_at(paragraph_start);

        // Re-lay out the affected part of the rope, stopping early if we reach a point where the old layout can
        // be re-used
        let mut reuse       = SuffixReuse::new(&old_suffix, delta, edit_end);
        let mut layout_claims = vec![];
        let reuse_index     = layout_range(&self.fonts, &mut layout_claims, &self.rope, pos, &mut line, &mut self.lines, self.max_width, self.em_size, Some(&mut reuse));

        drop(reuse);

        // The index of the first re-used line: the re-used lines are still in the coordinates of the rope before
        // the changes, so they need to be shifted by `delta` (the lines that were just laid out are already in the
        // coordinates of the edited rope). This is done while updating the height totals below, so there's no
        // separate pass over the re-used tail. (`usize::MAX` means nothing is re-used.)
        let mut reused_start = usize::MAX;

        if let Some(reuse_index) = reuse_index {
            // Count the fonts used by the lines that were just laid out, and stop counting the ones used by the old
            // lines that they superseded (the kept and re-used lines are already counted)
            self.update_font_claims(start_line, &old_suffix[..reuse_index], layout_claims);

            // Drop the old lines that the re-layout superseded, keeping the rest to re-use
            old_suffix.drain(..reuse_index);

            // Append the re-used lines in place (moving them rather than building a second vector). The glyphs are
            // stored relative to their line, so only the line's own cell range needs shifting, which is folded into
            // the size recalculation below.
            reused_start = self.lines.len();
            self.lines.append(&mut old_suffix);
        } else {
            // Finish the last line (if there's anything to show)
            if line.has_content || !self.lines.is_empty() {
                self.lines.push(line.finish(self.max_width, self.em_size, true));
            }

            // Everything from the start line was replaced
            self.update_font_claims(start_line, &old_suffix, layout_claims);
        }

        // Update the running height totals, shift the re-used lines into the coordinates of the edited rope, and
        // find the widest line in the part that changed
        let suffix_width = self.recalc_size_from(start_line, reused_start, delta);

        // The widest line overall is the widest kept line or the widest line that was just laid out. The kept
        // lines' maximum is the previous overall maximum unless the widest line was in the replaced suffix.
        let kept_width = if start_line == 0 {
            0.0
        } else if old_suffix_width < old_total_width {
            // The widest line was not in the replaced suffix, so it's still in the kept part
            old_total_width
        } else {
            // The widest line may have been in the replaced suffix, so re-check the kept lines
            self.lines[..start_line].iter().map(|line| line.width).fold(0.0, f32::max)
        };
        self.size.width = kept_width.max(suffix_width);
    }

    ///
    /// Updates the font claims after part of the layout has been laid out again
    ///
    /// The lines from `first_new_line` to the end of `self.lines` are the ones that were just laid out, and `replaced`
    /// are the old lines that they replace. `layout_claims` are the temporary claims made while laying out the new
    /// lines, which are released once the new lines have been counted.
    ///
    fn update_font_claims(&mut self, first_new_line: usize, replaced: &[RichTextLayoutLine], layout_claims: Vec<LoadedFont>) {
        if let Ok(mut font_cache) = self.fonts.lock() {
            // Count the new lines first, so the fonts that are used by both the new and the replaced lines aren't
            // released (and their IDs aren't re-used) in between
            self.font_claims.add_lines(&mut font_cache, &self.lines[first_new_line..]);
            self.font_claims.remove_lines(&mut font_cache, replaced);

            release_layout_claims(&mut font_cache, layout_claims);
        }
    }

    ///
    /// Recalculates the cached size after the lines from `start_line` have been (re)built
    ///
    /// The heights are accumulated in line order, continuing from the last kept line, so that the cached total
    /// matches what a full re-layout would produce exactly (floating point addition is not associative, so a
    /// subtract/add update would drift from the value produced by summing the final lines).
    ///
    /// Lines from `shift_from` onwards are re-used (still in the coordinates of the rope before the change), so
    /// their cell ranges are shifted by `shift` as they're visited: this avoids a separate pass over the re-used
    /// tail just to renumber it.
    ///
    /// Returns the largest line width in `start_line..` (the caller combines this with the widest kept line).
    ///
    fn recalc_size_from(&mut self, start_line: usize, shift_from: usize, shift: i64) -> f32 {
        let mut height = if start_line == 0 {
            0.0
        } else {
            self.lines[start_line - 1].height_so_far
        };

        let mut max_width: f32 = 0.0;

        for (offset, line) in self.lines[start_line..].iter_mut().enumerate() {
            // Re-used lines are still in the pre-change coordinates, so move them into the edited rope
            if shift != 0 && start_line + offset >= shift_from {
                line.range = shift_range(&line.range, shift);
            }

            height              += line.height;
            line.height_so_far  = height;
            max_width           = max_width.max(line.width);
        }

        self.size.height = height;

        max_width
    }

    ///
    /// Appends the drawing instructions for the laid out text to the given drawing
    ///
    /// The `origin` is the position of the top left corner of the laid out text.
    ///
    /// If a `region` is given, only the lines that fall within it are drawn: lines entirely above or below the
    /// region are skipped (and drawing stops once the region has been passed). The region is given in the layout's
    /// own coordinates — the same space as the line positions, where the top of the layout is 0 and lines run
    /// downwards (so a line's top is `-(height_so_far - height)`). It follows the usual `UiRect` convention: the
    /// rect's origin is its bottom-left corner and its size extends upwards, so a region covering the first `h`
    /// units of the layout is `UiRect::new(UiPoint(0.0, -h), UiSize(width, h))`. The `origin` only shifts where
    /// the glyphs are emitted, it doesn't change which lines are visible. Only the vertical axis is considered — text is generally tall
    /// rather than wide, so clipping horizontally isn't done. The clipping is approximate: a line that overlaps
    /// the region by even a small amount is drawn in full rather than being clipped to the edge.
    ///
    /// This matters for large layouts: finding the first visible line is a binary search over the running height
    /// totals, so drawing a small region of a very long layout only touches the lines in (and around) that
    /// region rather than the whole layout.
    ///
    /// The drawing is wrapped in `PushState`/`PopState`, so the namespace it selects for the fonts (along with the
    /// fill colour it sets for each run) doesn't leak into whatever the caller draws afterwards.
    ///
    /// This does not include the font setup actions required to load the fonts into the renderer: callers should
    /// take those separately from the font cache with `RichTextFontCache::take_pending_setup()` (they need to be
    /// applied before the text is rendered, and the ordering can matter when several sessions share the same font
    /// cache).
    ///
    pub fn draw(&self, drawing: &mut Vec<Draw>, origin: UiPoint, region: Option<UiRect>) {
        if self.lines.is_empty() {
            return;
        }

        let origin = (origin.0 as f32, origin.1 as f32);

        let fonts = self.fonts.lock().unwrap();

        // The fonts are loaded into the font cache's namespace, so make sure that namespace is active. The state is
        // pushed first so that the caller's namespace (and fill colour) is restored once the text has been drawn.
        drawing.push(Draw::PushState);
        drawing.push(Draw::Namespace(fonts.namespace()));

        // The region is given in the layout's own coordinates (the top of the layout is 0 and lines run
        // downwards), so work out the vertical bounds of the lines that should be drawn. A line's top is
        // `-(height_so_far - height)` and its bottom is `-height_so_far`, both in this space. The rect's origin is
        // its bottom edge and its size extends upwards (the `UiRect` convention, matching its `min()`/`max()`).
        //
        // Only the vertical axis is considered (text is generally tall rather than wide), and the bounds are
        // widened slightly so that a line that overlaps the region is drawn in full rather than being clipped at
        // the edge.
        let (region_top, region_bottom) = match region {
            Some(rect) => {
                let bottom = rect.0.1 as f32;
                let top    = bottom + rect.1.1 as f32;
                (top + 1.0, bottom - 1.0)
            },

            None       => (f32::INFINITY, f32::NEG_INFINITY),
        };

        // Find the first line that could be visible. The lines are laid out top to bottom, so their tops
        // decrease monotonically (each line's top is the negated total height of the lines before it, and the
        // heights are non-negative): the first line whose top is at or below the top of the region is the first
        // line that starts within the region (or below it, in which case nothing after it is visible either).
        // This is a binary search over the running height totals rather than a walk from the start.
        //
        // The line *before* the one found starts above the region but can still reach down into it, so the start
        // is wound back below to include it. (The lines are contiguous, so this normally steps back exactly one
        // line: the line containing the top of the region.)
        let start_line = if region.is_some() {
            let mut start = self.lines.partition_point(|line| line.top() > region_top);

            // Wind back over the lines above the region: a line whose bottom reaches down to or past the top of
            // the region overlaps it, so it has to be drawn. (A line above the region has its top above the
            // region's top, so it can only overlap by reaching downwards; this stops as soon as a line is
            // entirely above the region.)
            while start > 0 && self.lines[start - 1].top() - self.lines[start - 1].height <= region_top {
                start -= 1;
            }

            start
        } else {
            0
        };

        // Glyphs are stored relative to their line's baseline. A line's top is the negated running height of the
        // previous line (or 0 for the first line), so it can be recovered directly from the height totals. This is
        // the same accumulation order used by `recalc_size_from()`, so clipping doesn't move any glyphs.
        for line_idx in start_line..self.lines.len() {
            let line      = &self.lines[line_idx];
            let line_top  = if line_idx == 0 { 0.0 } else { -self.lines[line_idx - 1].height_so_far };

            // Once a line is entirely below the region, every following line is too (the layout grows
            // downwards), so there's no point drawing the rest of the layout
            if line_top < region_bottom {
                break;
            }

            // The glyphs are emitted relative to the origin, so shift the line's baseline by the origin's y
            let baseline = origin.1 + line_top + line.baseline;

            for run in &line.runs {
                drawing.push(Draw::FillColor(*run.color));
                drawing.push(Draw::Font(run.font, FontOp::DrawGlyphs(
                    run.glyphs.iter().enumerate().map(|(glyph_idx, glyph)| GlyphPosition {
                        id:         GlyphId(glyph.id as u32),
                        location:   (glyph.x + origin.0, run.y_offset(glyph_idx) + baseline),
                        em_size:    self.em_size,
                    }).collect()
                )));
            }
        }

        // Restore the namespace and fill colour that were active before the text was drawn
        drawing.push(Draw::PopState);
    }

    ///
    /// Measures where a character range appears in the laid out text
    ///
    /// Supplying a 0-length range will provide where a specific character appears (for example, to generate a caret).
    /// If the range spans several lines, then multiple measurements will be returned for each line. If the range spans
    /// several styles, extra measurements will be returned where things like the baseline differ (but otherwise the
    /// measurements will be merged into single blocks)
    ///
    /// Ranges are UTF-8 cell offsets into the rope and are clamped to its bounds. The `origin` is the top-left corner
    /// of the laid out text. Returned rectangles use the usual `UiRect` convention: their origin is the bottom-left
    /// corner and their height extends upwards. A caret is represented by a zero-width rectangle.
    ///
    pub fn measure(&self, character_range: Range<usize>, origin: UiPoint) -> impl Iterator<Item=RichTextMeasurement> {
        let origin = (origin.0 as f32, origin.1 as f32);
        measure(self, character_range, origin).into_iter()
    }

    ///
    /// Given text laid out at the specified origin point (the top-left coordinates of the text), finds the UTF-8 cell
    /// offset of the character boundary under the specified point
    ///
    /// Can be used to position the caret for editing, or picking a range to select. The result can be `rope.len()` when
    /// the point is at or past the final character. Returns `None` outside the layout bounds expanded by 64 coordinate
    /// units on every side. Points in the vertical gutter use the nearest line, and an empty document returns 0 anywhere
    /// inside its gutter.
    ///
    /// Characters are considered to begin at the point 'measure' would place the caret for that character and end at
    /// the point where it would put the next character, so ligatures like 'fi' might be split up according to how they'd
    /// be arranged as separate glyphs when a point is within the middle of them. This also ensures that this picks a
    /// consistent block when being used to define selections. Exact horizontal ties prefer the character on the right.
    ///
    /// Each character occupies the full height of its line, including the line gap; exact vertical ties prefer the line
    /// below. Blank area at the start of a line belongs to its first character. Blank area at the end belongs to the last
    /// whitespace character on the line (only the last character if there are several), or to the following character
    /// boundary if the line does not end in whitespace. This includes whitespace dropped by wrapping. A document with a
    /// trailing newline has an additional empty line for these rules.
    ///
    pub fn find_at_position(&self, origin: UiPoint, position: UiPoint) -> Option<usize> {
        find_at_position(
            self,
            (origin.0 as f32, origin.1 as f32),
            (position.0 as f32, position.1 as f32),
        )
    }

    ///
    /// Releases the fonts that have been claimed by this layout
    ///
    fn release_fonts(&mut self) {
        if !self.font_claims.is_empty() {
            if let Ok(mut font_cache) = self.fonts.lock() {
                self.font_claims.release_all(&mut font_cache);
            }
        }
    }
}

impl Drop for RichTextLayoutCache {
    fn drop(&mut self) {
        self.release_fonts();
    }
}