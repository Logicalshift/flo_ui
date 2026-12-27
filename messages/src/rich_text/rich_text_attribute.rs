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
        }
    }
}
