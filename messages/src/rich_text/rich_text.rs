use super::rich_text_attribute::*;

use flo_rope::*;

///
/// The rich text rope type
///
pub type RichText = AttributedRope<u8, RichTextAttribute>;
