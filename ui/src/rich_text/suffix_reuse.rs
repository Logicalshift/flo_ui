use super::layout_lines::RichTextLayoutLine;

///
/// Describes the part of an old layout that can be re-used after an edit
///
/// When a `RopeAction` only changes part of a rope, everything after the change is identical (but shifted if the
/// length changed). Once a re-layout reaches a line that starts at the same place as a line in the old layout (and
/// that line is entirely after the change), the rest of the old layout can be re-used rather than re-shaped.
///
pub(super) struct SuffixReuse<'a> {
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
    pub(super) fn new(old_lines: &'a [RichTextLayoutLine], delta: i64, edit_end: usize) -> Self {
        Self { old_lines, delta, edit_end, candidate: 0 }
    }

    ///
    /// If a line starting at the given position in the new rope would be laid out exactly like an old line,
    /// returns the index of that old line (so that it and everything after it can be re-used)
    ///
    /// The paragraph-start position must also match: otherwise the old line could have different `first_line`
    /// padding even when its text and position are unchanged.
    ///
    pub(super) fn find(&mut self, new_start: usize, paragraph_start: bool) -> Option<usize> {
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

        if line.range.end > line.range.start
            && line.range.start as i64 + self.delta == new_start as i64
            && line.paragraph_start == paragraph_start
        {
            Some(self.candidate)
        } else {
            None
        }
    }
}