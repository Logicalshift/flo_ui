use flo_draw::canvas::*;

use std::collections::{HashMap};

///
/// Describes the fonts that are loaded into the renderer and available to be re-used
///
pub struct RichTextFontCache {
    /// The namespace associated with the loaded fonts
    font_namespace: NamespaceId,

    /// The fonts that are loaded into the cache
    loaded_fonts: HashMap<FontSpec, FontId>,

    /// The next font ID to allocate, if a new ID is required
    next_font: FontId,

    /// Freed up font IDs that can be re-used
    available_ids: Vec<FontId>,

    /// Drawing actions required to load the fonts (must be performed before rendering any text that relies on this cache, emptied after these actions are performed)
    pending_setup: Vec<Draw>,
}

impl RichTextFontCache {
    ///
    /// Creates a new font cache by specifying the namespace
    ///
    pub fn new(namespace: NamespaceId) -> Self {
        Self {
            font_namespace: namespace,
            loaded_fonts:   HashMap::new(),
            next_font:      FontId(0),
            available_ids:  vec![],
            pending_setup:  vec![],
        }
    }
}
