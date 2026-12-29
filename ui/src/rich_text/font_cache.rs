use super::shaped_token_cache::ShapedTokenCache;

use flo_draw::canvas::*;

use std::collections::{HashMap};
use std::mem;
use std::sync::*;

///
/// A font that has been loaded into the font cache
///
#[derive(Clone)]
pub struct LoadedFont {
    /// The specification that was used to load this font
    spec: FontSpec,

    /// The ID that this font is known by in the renderer
    id: FontId,

    /// The font face itself (used for measuring text and generating glyphs)
    face: Arc<CanvasFontFace>,

    /// The tokens that have been shaped with this font (shared by every clone of this font)
    shaped_tokens: Arc<ShapedTokenCache>,
}

impl LoadedFont {
    ///
    /// The specification that was used to load this font
    ///
    #[inline]
    pub fn spec(&self) -> &FontSpec { &self.spec }

    ///
    /// The ID that this font is known by in the renderer
    ///
    #[inline]
    pub fn id(&self) -> FontId { self.id }

    ///
    /// The font face itself (used for measuring text and generating glyphs)
    ///
    #[inline]
    pub fn face(&self) -> &Arc<CanvasFontFace> { &self.face }

    ///
    /// The cache of tokens that have been shaped with this font
    ///
    #[inline]
    pub(super) fn shaped_tokens(&self) -> &ShapedTokenCache { &self.shaped_tokens }
}

///
/// Describes the fonts that are loaded into the renderer and available to be re-used
///
pub struct RichTextFontCache {
    /// The namespace associated with the loaded fonts
    font_namespace: NamespaceId,

    /// The fonts that are loaded into the cache
    loaded_fonts: HashMap<FontSpec, LoadedFont>,

    /// The next font ID to allocate, if a new ID is required
    next_font: FontId,

    /// Freed up font IDs that can be re-used
    available_ids: Vec<FontId>,

    /// The number of active claims on each font ID (a font is only released when all of its claims have been released)
    refcounts: HashMap<FontId, usize>,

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
            refcounts:      HashMap::new(),
            pending_setup:  vec![],
        }
    }

    ///
    /// The namespace that the fonts in this cache are loaded into
    ///
    #[inline]
    pub fn namespace(&self) -> NamespaceId { self.font_namespace }

    ///
    /// Retrieves the font with the given specification, loading it into the cache if it isn't already loaded
    ///
    /// If the specified font can't be found, the default system font is used instead (None is only returned if
    /// even the default font can't be loaded).
    ///
    /// Each call claims the returned font: the claim should be released with `release()` when the font is no
    /// longer needed (eg, when a layout that uses it is replaced or discarded). A font ID is only made available
    /// for re-use once all of its claims have been released.
    ///
    pub fn font(&mut self, spec: &FontSpec) -> Option<LoadedFont> {
        // Try to load the requested font
        if let Some(font) = self.load_font(spec) {
            return Some(font);
        }

        // Fall back to the default font
        let default_spec = FontSpec::default();
        if default_spec == *spec {
            return None;
        }

        self.load_font(&default_spec)
    }

    ///
    /// Adds a font with the given specification and face to the cache
    ///
    /// Use this when the font data is already available (eg, a font that is bundled with the application),
    /// rather than loading it from the system by specification. If the specification is already in the cache,
    /// the existing font is claimed and returned instead.
    ///
    pub fn add_font(&mut self, spec: FontSpec, face: Arc<CanvasFontFace>) -> Option<LoadedFont> {
        // Re-use an already loaded font if we have one
        if let Some(font) = self.loaded_fonts.get(&spec) {
            // Claim the font
            *self.refcounts.entry(font.id).or_insert(0) += 1;
            return Some(font.clone());
        }

        Some(self.register_font(spec, face))
    }

    ///
    /// Loads a font with the given specification (or retrieves it from the cache if it's already loaded)
    ///
    fn load_font(&mut self, spec: &FontSpec) -> Option<LoadedFont> {
        // Re-use an already loaded font if we have one
        if let Some(font) = self.loaded_fonts.get(spec) {
            // Claim the font
            *self.refcounts.entry(font.id).or_insert(0) += 1;
            return Some(font.clone());
        }

        // Load the font from the system (this goes through the shared font cache in flo_draw, so the font
        // data itself is only loaded once per specification)
        let face = font(spec.clone())?;

        Some(self.register_font(spec.clone(), face))
    }

    ///
    /// Registers a font face in the cache, allocating an ID for it and queueing the actions needed to load
    /// it into the renderer
    ///
    fn register_font(&mut self, spec: FontSpec, face: Arc<CanvasFontFace>) -> LoadedFont {
        // Allocate an ID for this font
        let id = if let Some(id) = self.available_ids.pop() {
            id
        } else {
            let id = self.next_font;
            self.next_font = FontId(self.next_font.0 + 1);
            id
        };

        // Queue the actions that are needed to load this font into the renderer
        self.pending_setup.push(Draw::Namespace(self.font_namespace));
        self.pending_setup.push(Draw::Font(id, FontOp::UseFontDefinition(Arc::clone(&face))));

        // Store the font in the cache
        let font = LoadedFont {
            spec:           spec,
            id:             id,
            face:           face,
            shaped_tokens:  Arc::new(ShapedTokenCache::new()),
        };

        self.loaded_fonts.insert(font.spec.clone(), font.clone());
        *self.refcounts.entry(id).or_insert(0) += 1;

        font
    }

    ///
    /// Releases a claim on a font
    ///
    /// When all of the claims on a font have been released, its ID is made available for re-use.
    ///
    pub fn release(&mut self, font: &LoadedFont) {
        let claims = self.refcounts.get(&font.id).copied().unwrap_or(1);

        if claims > 1 {
            self.refcounts.insert(font.id, claims - 1);
        } else {
            self.refcounts.remove(&font.id);
            self.loaded_fonts.remove(&font.spec);
            self.available_ids.push(font.id);
        }
    }

    ///
    /// Claims an already loaded font by its ID
    ///
    /// Unlike `font()`, this doesn't load a font from the system: it re-claims a font that is already in the
    /// cache. This is used when a layout is partially re-laid out and the fonts used by the parts that aren't
    /// being re-laid out need to be re-claimed (so that their IDs aren't re-used while the existing layout
    /// still refers to them).
    ///
    /// Returns None if the font with the given ID isn't in the cache (eg, if all of its claims have been
    /// released and it has been removed).
    ///
    pub fn claim(&mut self, id: FontId) -> Option<LoadedFont> {
        let font = self.loaded_fonts.values()
            .find(|font| font.id() == id)
            .cloned()?;

        *self.refcounts.entry(font.id()).or_insert(0) += 1;

        Some(font)
    }

    ///
    /// The number of claims on the font with the given ID (0 if it isn't loaded)
    ///
    #[cfg(test)]
    pub(super) fn claim_count(&self, id: FontId) -> usize {
        self.refcounts.get(&id).copied().unwrap_or(0)
    }

    ///
    /// Takes the drawing actions that are required to load the fonts in this cache into the renderer
    ///
    /// These actions must be performed before rendering any text that relies on this cache. The actions are
    /// removed from the cache: once they have been read, the cache assumes they will be the next actions performed
    /// (so the caller must render them, or the font definitions will never reach the renderer).
    ///
    pub fn take_pending_setup(&mut self) -> Vec<Draw> {
        mem::take(&mut self.pending_setup)
    }
}