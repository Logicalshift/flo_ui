use flo_ui_messages::prelude::*;

///
/// Measures where a contiguous character range appears
///
pub struct RichTextMeasurement {
    /// The overall bounding box of this range
    bounds: UiRect,

    /// The y position of the baseline of this range
    baseline_y: f32,

    /// The y position of the ascender of the text in this range
    ascender_y: f32,

    /// The y position of the descending of the text in this range
    descender_y: f32,
}
