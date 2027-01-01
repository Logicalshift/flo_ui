use super::line_layout::*;

use flo_canvas::*;
use serde::{Deserialize, Serialize};

use std::sync::*;

///
/// Attribute used for a rich text rope
///
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RichTextAttribute {
    /// Which font this text should be displayed in
    pub font: Arc<FontSpec>,

    /// The colour to display this region of text in
    pub color: Arc<Color>,

    /// How to arrange the text within the line it's on
    ///
    /// Whatever is in effect at the point the line wraps is the layout that's applied to the rest of the
    /// line
    pub line_layout: Arc<LineLayout>,

    /// How word-wrapping should be performed
    pub word_wrapping: WordWrapping,
}

impl Default for RichTextAttribute {
    ///
    /// Returns the default rich text attribute (the default font, in black, aligned to the left)
    ///
    fn default() -> Self {
        RichTextAttribute {
            font:           Arc::new(FontSpec::default()),
            color:          Arc::new(Color::Rgba(0.0, 0.0, 0.0, 1.0)),
            line_layout:    Arc::new(LineLayout::default()),
            word_wrapping:  WordWrapping::default(),
        }
    }
}

///
/// Behaviour for word-wrapping
///
#[derive(Copy, Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum WordWrapping {
    /// Do not word wrap at all (lines grow forever until a newline is hit)
    None,

    /// Word wrap only at whitespace characters
    Whitespace,

    /// Word wrap mid-word if a word is too long for the line
    Midword,

    /// Look for u00AD characters within the text: break there and add a hyphen if the word won't fit on the line and it improves layout.
    /// Acts like 'Midword' for the cases where the word is still too long to fit on a single line.
    SoftHyphenation,
}

impl Default for WordWrapping {
    fn default() -> Self {
        Self::Whitespace
    }
}
