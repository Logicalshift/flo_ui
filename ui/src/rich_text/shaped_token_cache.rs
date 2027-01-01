use super::glyph::RunGlyph;

use flo_draw::canvas::*;

use std::collections::HashMap;
use std::mem;
use std::sync::*;

/// Tokens longer than this (in bytes) aren't cached: long tokens rarely repeat, and caching them would let a
/// single huge word (eg, a long run of text without spaces) use a lot of memory
const MAX_CACHED_TOKEN_LEN: usize = 64;

/// The approximate maximum amount of memory to use for shaped tokens for a single font. This includes token text,
/// glyph data and an allowance for hash-map, `Arc` and allocator overhead.
const MAX_CACHED_BYTES: usize = 4 * 1024 * 1024;

/// Allowance per entry for the `Arc` allocation, hash-map bucket, boxed string and allocator metadata. Payload bytes
/// (the string itself, glyphs and vertical offsets) are accounted for separately.
const ESTIMATED_ENTRY_OVERHEAD: usize = 128;

///
/// The result of shaping a token before its glyphs are converted to the compact cached representation
///
pub(super) struct TokenShape {
    /// The glyphs, positioned relative to the start of the token
    pub(super) glyphs: Vec<GlyphPosition>,

    /// The width occupied by the token
    pub(super) width: f32,
}

///
/// A token that has been shaped: its compact glyphs (positioned relative to the start of the token) and the width
/// that it occupies
///
/// The em size is represented by the cache key. Vertical offsets are only stored when at least one glyph is off the
/// baseline, which is uncommon.
///
pub(super) struct ShapedToken {
    glyphs:     Box<[RunGlyph]>,
    y_offsets:  Option<Box<Vec<f32>>>,
    width:      f32,
}

impl ShapedToken {
    ///
    /// Converts the shaper's output to the compact representation used by both the token cache and laid-out runs
    ///
    fn from_positions(shape: TokenShape) -> Self {
        let TokenShape { glyphs, width } = shape;
        let mut compact_glyphs = Vec::with_capacity(glyphs.len());
        let mut y_offsets      = None;

        for (index, glyph) in glyphs.iter().enumerate() {
            if y_offsets.is_some() || glyph.location.1 != 0.0 {
                y_offsets
                    .get_or_insert_with(|| vec![0.0; index])
                    .push(glyph.location.1);
            }

            compact_glyphs.push(RunGlyph::from_position(glyph, 0.0));
        }

        ShapedToken {
            glyphs:     compact_glyphs.into_boxed_slice(),
            y_offsets:  y_offsets.map(|mut offsets| {
                offsets.shrink_to_fit();
                Box::new(offsets)
            }),
            width:      width,
        }
    }

    ///
    /// The compact glyphs, positioned relative to the start of the token
    ///
    #[inline]
    pub(super) fn glyphs(&self) -> &[RunGlyph] { &self.glyphs }

    ///
    /// The vertical offset of a glyph from the token's baseline
    ///
    #[cfg(test)]
    #[inline]
    pub(super) fn y_offset(&self, glyph_index: usize) -> f32 {
        self.y_offsets.as_ref().map_or(0.0, |offsets| offsets[glyph_index])
    }

    ///
    /// The vertical offsets for all glyphs, if any glyph is off the baseline
    ///
    #[inline]
    pub(super) fn y_offsets(&self) -> Option<&[f32]> {
        self.y_offsets.as_deref().map(Vec::as_slice)
    }

    ///
    /// The width occupied by the token
    ///
    #[inline]
    pub(super) fn width(&self) -> f32 { self.width }

    ///
    /// Estimated memory used by caching this token with a key of the given length
    ///
    fn memory_usage(&self, key_len: usize) -> usize {
        let glyph_bytes = self.glyphs.len() * mem::size_of::<RunGlyph>();
        let offset_bytes = self.y_offsets.as_ref().map_or(0, |offsets| {
            mem::size_of::<Vec<f32>>() + offsets.len() * mem::size_of::<f32>()
        });

        ESTIMATED_ENTRY_OVERHEAD + key_len + glyph_bytes + offset_bytes
    }
}

///
/// The mutable state of a shaped-token cache
///
struct CacheState {
    /// The shaped tokens, indexed by the bits of the em size and then by the text of the token
    tokens: HashMap<u32, HashMap<Box<str>, Arc<ShapedToken>>>,

    /// The estimated number of bytes used by all entries
    bytes: usize,
}

impl CacheState {
    ///
    /// Creates an empty cache state
    ///
    fn new() -> Self {
        Self {
            tokens: HashMap::new(),
            bytes:  0,
        }
    }

    ///
    /// Inserts a token, clearing the cache first if the byte budget would be exceeded
    ///
    fn insert(&mut self, em_bits: u32, text: &str, shaped: Arc<ShapedToken>) {
        let entry_bytes = shaped.memory_usage(text.len());

        // A single entry can be larger than the budget when shaping produces an unusual number of glyphs. Such an
        // entry is returned to the caller but not cached.
        if entry_bytes > MAX_CACHED_BYTES {
            return;
        }

        // Another thread may have inserted the same token while this thread was shaping it. Account for the entry
        // being replaced when deciding whether the cache needs to be cleared.
        let previous_bytes = self.tokens.get(&em_bits)
            .and_then(|tokens| tokens.get(text))
            .map_or(0, |previous| previous.memory_usage(text.len()));

        if self.bytes.saturating_sub(previous_bytes).saturating_add(entry_bytes) > MAX_CACHED_BYTES {
            self.clear();
        }

        let previous = self.tokens.entry(em_bits)
            .or_insert_with(HashMap::new)
            .insert(text.into(), shaped);

        if let Some(previous) = previous {
            self.bytes = self.bytes.saturating_sub(previous.memory_usage(text.len()));
        }

        self.bytes = self.bytes.saturating_add(entry_bytes);
    }

    ///
    /// Clears all entries and releases the hash-map allocations as well as their payloads
    ///
    fn clear(&mut self) {
        self.tokens = HashMap::new();
        self.bytes  = 0;
    }
}

///
/// Caches the result of shaping tokens of text for a single font face
///
/// Text repeats the same words (and spaces) heavily, so remembering the shaped form of each token means that most
/// tokens never need to be shaped at all: looking a token up is much cheaper than shaping it with a
/// `CanvasFontLineLayout` (even though flo_draw re-uses the shaper for each font face).
///
/// Shaping a token is a pure function of the font face, the em size and the text, so the cached results never
/// need to be invalidated: the cache belongs to a single `LoadedFont` and is discarded along with it. Entries share
/// their compact glyph storage with callers, so cache hits only clone an `Arc` rather than a glyph vector.
///
pub(super) struct ShapedTokenCache {
    state: Mutex<CacheState>,
}

impl ShapedTokenCache {
    ///
    /// Creates a new, empty token cache
    ///
    pub(super) fn new() -> Self {
        Self {
            state: Mutex::new(CacheState::new()),
        }
    }

    ///
    /// Retrieves the shaped token, calling `shape` to generate it if it isn't already cached
    ///
    pub(super) fn shape_token(&self, text: &str, em_size: f32, shape: impl FnOnce() -> TokenShape) -> Arc<ShapedToken> {
        // Long tokens are shaped directly without being cached
        if text.len() > MAX_CACHED_TOKEN_LEN {
            return Arc::new(ShapedToken::from_positions(shape()));
        }

        let em_bits = em_size.to_bits();

        // Use the cached version of the token if there is one. Only the `Arc` is cloned, not the glyph storage.
        if let Ok(state) = self.state.lock() {
            if let Some(shaped) = state.tokens.get(&em_bits).and_then(|tokens| tokens.get(text)) {
                return Arc::clone(shaped);
            }
        }

        // Shape the token (without holding the lock, so other layouts using this font aren't blocked)
        let shaped = Arc::new(ShapedToken::from_positions(shape()));

        // Store it for next time
        if let Ok(mut state) = self.state.lock() {
            state.insert(em_bits, text, Arc::clone(&shaped));
        }

        shaped
    }

    ///
    /// The number of tokens that are currently cached
    ///
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.state.lock().map(|state| state.tokens.values().map(|tokens| tokens.len()).sum()).unwrap_or(0)
    }

    ///
    /// The estimated number of bytes used by cached entries
    ///
    #[cfg(test)]
    fn bytes(&self) -> usize {
        self.state.lock().map(|state| state.bytes).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph(id: u32, x: f32, y: f32) -> GlyphPosition {
        GlyphPosition {
            id:       GlyphId(id),
            location: (x, y),
            em_size:  18.0,
        }
    }

    #[test]
    fn test_cached_tokens_share_compact_glyphs_and_keep_offsets() {
        let cache = ShapedTokenCache::new();
        let first = cache.shape_token("marks", 18.0, || TokenShape {
            glyphs: vec![glyph(1, 1.5, 0.0), glyph(2, 2.5, 3.0), glyph(3, 4.5, 0.0)],
            width:  10.0,
        });
        let second = cache.shape_token("marks", 18.0, || panic!("cached token was shaped again"));

        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.bytes(), first.memory_usage(5));
        assert_eq!(mem::size_of::<RunGlyph>(), 8);
        assert_eq!(mem::size_of::<ShapedToken>(), 32);
        assert_eq!(first.width(), 10.0);
        assert_eq!(first.glyphs(), &[
            RunGlyph { x: 1.5, id: 1 },
            RunGlyph { x: 2.5, id: 2 },
            RunGlyph { x: 4.5, id: 3 },
        ]);
        assert_eq!(first.y_offsets(), Some(&[0.0, 3.0, 0.0][..]));
        assert_eq!((0..3).map(|index| first.y_offset(index)).collect::<Vec<_>>(), vec![0.0, 3.0, 0.0]);
    }

    #[test]
    fn test_cache_respects_its_byte_budget() {
        let cache      = ShapedTokenCache::new();
        let insertions = MAX_CACHED_BYTES / ESTIMATED_ENTRY_OVERHEAD + 1;

        // Every entry costs more than ESTIMATED_ENTRY_OVERHEAD once its key and glyph are included, so these
        // insertions must cause at least one eviction even though each individual token is small.
        for index in 0..insertions {
            let text = format!("token-{index}");
            let _    = cache.shape_token(&text, 18.0, || TokenShape {
                glyphs: vec![glyph(1, 0.0, 0.0)],
                width:  1.0,
            });
        }

        assert!(cache.len() > 0);
        assert!(cache.len() < insertions);
        assert!(cache.bytes() <= MAX_CACHED_BYTES);
    }
}
