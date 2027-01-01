use super::font_cache::LoadedFont;
use super::shaped_token_cache::{ShapedToken, TokenShape};

use flo_draw::canvas::*;
use flo_ui_messages::rich_text::{RichTextAttribute, WordWrapping};

use std::ops::{Range};
use std::sync::Arc;

/// The Unicode soft hyphen, which is invisible unless it is selected as a line-break opportunity
pub(super) const SOFT_HYPHEN: char = '\u{00ad}';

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
/// Tokens are produced on demand, so callers can stop without tokenizing the rest of the text.
///
pub(super) fn tokenize(text: &str) -> impl Iterator<Item = (Range<usize>, TextTokenKind)> + '_ {
    let mut chars                               = text.char_indices();
    let mut current_kind: Option<TextTokenKind> = None;
    let mut token_start                         = 0;

    std::iter::from_fn(move || {
        for (idx, ch) in chars.by_ref() {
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
                // Start a new token, returning the token that has just ended
                if let Some(previous_kind) = current_kind {
                    let range = token_start..idx;
                    token_start    = idx;
                    current_kind   = Some(kind);
                    return Some((range, previous_kind));
                }

                token_start    = idx;
                current_kind   = Some(kind);
            }
        }

        // Finish the last token (`take` ensures that it is only returned once)
        current_kind.take().map(|kind| (token_start..text.len(), kind))
    })
}

///
/// Lays out a token of text, returning its glyphs (positioned relative to the baseline) and the width that it occupies
///
/// Shaped tokens are cached with the font, so a token that has been laid out before at the same em size isn't
/// shaped again.
///
pub(super) fn layout_token(font: &LoadedFont, text: &str, em_size: f32) -> Arc<ShapedToken> {
    font.shaped_tokens().shape_token(text, em_size, || shape_token(font, text, em_size))
}

///
/// Lays out a token using its rich text attributes
///
/// In `SoftHyphenation` mode, soft hyphens are removed before shaping. If `displayed_soft_hyphen` identifies one of
/// them (as an absolute rope cell offset), that character is replaced with a visible hyphen instead. `text_offset` is
/// the absolute rope cell offset of the start of `text`.
///
pub(super) fn layout_token_for_attribute(
    font:                   &LoadedFont,
    attr:                   &RichTextAttribute,
    text:                   &str,
    text_offset:            usize,
    em_size:                f32,
    displayed_soft_hyphen:  Option<usize>,
) -> Arc<ShapedToken> {
    if attr.word_wrapping != WordWrapping::SoftHyphenation || !text.contains(SOFT_HYPHEN) {
        return layout_token(font, text, em_size);
    }

    let mut visible_text = String::with_capacity(text.len());
    for (offset, ch) in text.char_indices() {
        if ch == SOFT_HYPHEN {
            if displayed_soft_hyphen == Some(text_offset + offset) {
                visible_text.push('-');
            }
        } else {
            visible_text.push(ch);
        }
    }

    layout_token(font, &visible_text, em_size)
}

///
/// Shapes a token of text with the font, returning its glyphs and width
///
/// (`layout_token()` should be used instead so that the result is cached)
///
fn shape_token(font: &LoadedFont, text: &str, em_size: f32) -> TokenShape {
    let mut layout = CanvasFontLineLayout::with_font_face(font.face(), em_size);
    layout.add_text(text);

    // Measuring the text also gives us the position that the next glyph would be placed at (ie, the width of the text)
    let metrics   = layout.measure();
    let width     = metrics.pos.0 as f32;

    // Generate the glyphs for the text
    let glyphs    = layout.to_glyphs();

    TokenShape { glyphs, width }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tokenize_lazy_iterator() {
        let text            = "one  two\nthree";
        let mut tokens      = tokenize(text);

        assert_eq!(tokens.next(), Some((0..3, TextTokenKind::Word)));
        assert_eq!(tokens.next(), Some((3..5, TextTokenKind::Space)));
        assert_eq!(tokens.next(), Some((5..8, TextTokenKind::Word)));
        assert_eq!(tokens.next(), Some((8..9, TextTokenKind::Newline)));
        assert_eq!(tokens.next(), Some((9..14, TextTokenKind::Word)));
        assert_eq!(tokens.next(), None);
        assert_eq!(tokens.next(), None);
    }

    #[test]
    fn test_tokenize_empty_text() {
        assert_eq!(tokenize("").next(), None);
    }
}