use flo_draw::canvas::*;

use std::collections::{HashMap};
use std::sync::*;

/// Tokens longer than this (in bytes) aren't cached: long tokens rarely repeat, and caching them would let a
/// single huge word (eg, a long run of text without spaces) use a lot of memory
const MAX_CACHED_TOKEN_LEN: usize = 64;

/// The maximum number of tokens to cache for a single font (the cache is cleared when this is exceeded, which
/// bounds its memory use when laying out text with a very large vocabulary)
const MAX_CACHED_TOKENS: usize = 16384;

///
/// A token that has been shaped: its glyphs (positioned relative to the start of the token, on the baseline) and
/// the width that it occupies
///
#[derive(Clone)]
struct ShapedToken {
    glyphs: Vec<GlyphPosition>,
    width:  f32,
}

///
/// Caches the result of shaping tokens of text for a single font face
///
/// Text repeats the same words (and spaces) heavily, so remembering the shaped form of each token means that most
/// tokens never need to be shaped at all: looking a token up is much cheaper than shaping it with a
/// `CanvasFontLineLayout` (even though flo_draw re-uses the shaper for each font face).
///
/// Shaping a token is a pure function of the font face, the em size and the text, so the cached results never
/// need to be invalidated: the cache belongs to a single `LoadedFont` and is discarded along with it.
///
pub(super) struct ShapedTokenCache {
    /// The shaped tokens, indexed by the bits of the em size and then by the text of the token
    tokens: Mutex<HashMap<u32, HashMap<Box<str>, ShapedToken>>>,
}

impl ShapedTokenCache {
    ///
    /// Creates a new, empty token cache
    ///
    pub(super) fn new() -> Self {
        Self {
            tokens: Mutex::new(HashMap::new()),
        }
    }

    ///
    /// Retrieves the glyphs and width for a token, calling `shape` to generate them if they aren't already cached
    ///
    pub(super) fn shape_token(&self, text: &str, em_size: f32, shape: impl FnOnce() -> (Vec<GlyphPosition>, f32)) -> (Vec<GlyphPosition>, f32) {
        // Long tokens are shaped directly without being cached
        if text.len() > MAX_CACHED_TOKEN_LEN {
            return shape();
        }

        let em_bits = em_size.to_bits();

        // Use the cached version of the token if there is one
        if let Ok(tokens) = self.tokens.lock() {
            if let Some(shaped) = tokens.get(&em_bits).and_then(|tokens| tokens.get(text)) {
                return (shaped.glyphs.clone(), shaped.width);
            }
        }

        // Shape the token (without holding the lock, so other layouts using this font aren't blocked)
        let (glyphs, width) = shape();

        // Store it for next time
        if let Ok(mut tokens) = self.tokens.lock() {
            let num_cached = tokens.values().map(|tokens| tokens.len()).sum::<usize>();
            if num_cached >= MAX_CACHED_TOKENS {
                tokens.clear();
            }

            tokens.entry(em_bits)
                .or_insert_with(HashMap::new)
                .insert(text.into(), ShapedToken { glyphs: glyphs.clone(), width });
        }

        (glyphs, width)
    }

    ///
    /// The number of tokens that are currently cached
    ///
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.tokens.lock().map(|tokens| tokens.values().map(|tokens| tokens.len()).sum()).unwrap_or(0)
    }
}
