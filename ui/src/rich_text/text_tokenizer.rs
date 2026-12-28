use super::font_cache::LoadedFont;

use flo_draw::canvas::*;

use std::ops::{Range};

///
/// The kinds of token that text can be split into for the purposes of wrapping
///
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum TextTokenKind {
    /// A word (a sequence of non-whitespace characters)
    Word,

    /// Whitespace that isn't a newline
    Space,

    /// A newline
    Newline,
}

///
/// Splits text into tokens (words, spaces and newlines) along with the byte range that each token covers
///
pub(super) fn tokenize(text: &str) -> Vec<(Range<usize>, TextTokenKind)> {
    let mut tokens: Vec<(Range<usize>, TextTokenKind)>   = vec![];

    let mut current_kind: Option<TextTokenKind>          = None;
    let mut token_start                                  = 0;

    for (idx, ch) in text.char_indices() {
        let kind = if ch == '\n' {
            TextTokenKind::Newline
        } else if ch.is_whitespace() {
            TextTokenKind::Space
        } else {
            TextTokenKind::Word
        };

        if current_kind == Some(kind) {
            // Continue the current token
        } else {
            // Start a new token
            if let Some(kind) = current_kind {
                tokens.push((token_start..idx, kind));
            }

            token_start    = idx;
            current_kind   = Some(kind);
        }
    }

    // Finish the last token
    if let Some(kind) = current_kind {
        tokens.push((token_start..text.len(), kind));
    }

    tokens
}

///
/// Lays out a token of text, returning its glyphs (positioned relative to the baseline) and the width that it occupies
///
pub(super) fn layout_token(font: &LoadedFont, text: &str, em_size: f32) -> (Vec<GlyphPosition>, f32) {
    let mut layout = CanvasFontLineLayout::with_font_face(font.face(), em_size);
    layout.add_text(text);

    // Measuring the text also gives us the position that the next glyph would be placed at (ie, the width of the text)
    let metrics   = layout.measure();
    let width     = metrics.pos.0 as f32;

    // Generate the glyphs for the text
    let glyphs    = layout.to_glyphs();

    (glyphs, width)
}