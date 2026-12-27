use super::font_cache::*;

use std::sync::*;

///
/// Provides cached layout for a rich text rope, allowing for changes and partial renderings to be made without
/// needing to recalculate the entire layout every time, and also providing 
///
pub struct RichTextLayoutCache {
    /// The fonts used by this layout
    fonts: Arc<Mutex<RichTextFontCache>>,
}
