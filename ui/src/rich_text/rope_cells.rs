use flo_ui_messages::rich_text::*;

use flo_rope::Rope;

use std::ops::{Range};

///
/// Reads a single cell of a rope as a byte
///
/// (Used to locate UTF-8 character boundaries: a missing cell is treated as a leading byte so that the
/// boundary walks in `char_start_before` and `char_end_after` can't run away.)
///
pub(super) fn read_rope_byte(rope: &RichText, pos: usize) -> u8 {
    rope.read_cells(pos..pos + 1).next().copied().unwrap_or(0)
}

///
/// Returns true if the cell at the given position is a UTF-8 continuation byte (`0b10xxxxxx`)
///
pub(super) fn is_continuation_byte(rope: &RichText, pos: usize) -> bool {
    read_rope_byte(rope, pos) & 0xC0 == 0x80
}

///
/// Finds the position of the first cell (the leading byte) of the character that contains `pos`
///
/// `pos` is expected to be a cell offset that falls inside a multi-byte character (ie, the cell at `pos` is a
/// continuation byte), so the character starts at the last non-continuation byte before it.
///
pub(super) fn char_start_before(rope: &RichText, pos: usize) -> usize {
    let mut start = pos.saturating_sub(1);

    while start > 0 && is_continuation_byte(rope, start) {
        start -= 1;
    }

    start
}

///
/// Finds the position just past the final cell of the character that starts at `pos`
///
pub(super) fn char_end_after(rope: &RichText, pos: usize) -> usize {
    let len = rope.len();
    let mut end = pos + 1;

    while end < len && is_continuation_byte(rope, end) {
        end += 1;
    }

    end
}

///
/// Shifts a range of cells to account for an edit that changed the length of the rope
///
pub(super) fn shift_range(range: &Range<usize>, delta: i64) -> Range<usize> {
    // Empty ranges (eg, the final empty line) don't have a meaningful position, so they're left alone
    if range.end <= range.start {
        return range.clone();
    }

    let start = range.start as i64 + delta;
    let end   = range.end as i64 + delta;

    debug_assert!(start >= 0 && end >= 0, "Re-used range shifted before the start of the rope");

    start as usize..end as usize
}