use flo_canvas::*;

use serde::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LineLayout {
    /// How the text is aligned within its layout for this line
    pub text_alignment: TextAlignment,
}
