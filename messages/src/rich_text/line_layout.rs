use flo_canvas::*;

use serde::*;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct LineLayout {
    /// How the text is aligned within its layout for this line
    pub text_alignment: TextAlignment,
}

impl Default for LineLayout {
    ///
    /// Returns the default line layout (text aligned to the left)
    ///
    fn default() -> Self {
        LineLayout {
            text_alignment: TextAlignment::Left,
        }
    }
}
