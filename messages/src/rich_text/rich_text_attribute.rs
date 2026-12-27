use super::line_layout::*;

use flo_canvas::*;
use serde::{Deserialize, Serialize};

use std::sync::*;

///
/// Attribute used for a rich text rope
///
#[derive(Clone, Debug, Serialize, Deserialize)]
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
