use super::font_cache::*;
use super::layout_lines::*;

use flo_draw::canvas::*;

use std::collections::{HashMap};

///
/// The fonts that a layout has claimed from the font cache
///
/// A layout claims each font that it uses once, and counts the runs that use it. When a change is made, only the
/// lines that were added or removed need to be counted (rather than every line in the layout), and a font is
/// released as soon as no run uses it any more, so its ID can be re-used.
///
pub(super) struct FontClaims {
    /// The fonts that have been claimed, along with the number of runs that use each one
    fonts: HashMap<FontId, (LoadedFont, usize)>,
}

impl FontClaims {
    ///
    /// Creates an empty set of claims
    ///
    pub(super) fn new() -> Self {
        Self {
            fonts: HashMap::new(),
        }
    }

    ///
    /// Counts the runs in some lines that have been added to the layout, claiming any fonts that they use that aren't
    /// already claimed
    ///
    /// The fonts must still be loaded in the font cache (eg, because the layout that generated the lines is still
    /// holding a claim on them).
    ///
    pub(super) fn add_lines(&mut self, font_cache: &mut RichTextFontCache, lines: &[RichTextLayoutLine]) {
        for line in lines {
            for run in line.runs.iter() {
                if let Some((_, count)) = self.fonts.get_mut(&run.font) {
                    *count += 1;
                } else if let Some(font) = font_cache.claim(run.font) {
                    self.fonts.insert(run.font, (font, 1));
                }
            }
        }
    }

    ///
    /// Stops counting the runs in some lines that have been removed from the layout, releasing any fonts that are no
    /// longer used by any run
    ///
    /// This should be called after `add_lines()` for any lines that replace these ones, so that fonts that are used by
    /// both aren't released and then claimed again.
    ///
    pub(super) fn remove_lines(&mut self, font_cache: &mut RichTextFontCache, lines: &[RichTextLayoutLine]) {
        for line in lines {
            for run in line.runs.iter() {
                if let Some((_, count)) = self.fonts.get_mut(&run.font) {
                    *count -= 1;

                    if *count == 0 {
                        if let Some((font, _)) = self.fonts.remove(&run.font) {
                            font_cache.release(&font);
                        }
                    }
                }
            }
        }
    }

    ///
    /// Releases all of the claimed fonts
    ///
    pub(super) fn release_all(&mut self, font_cache: &mut RichTextFontCache) {
        for (_, (font, _)) in self.fonts.drain() {
            font_cache.release(&font);
        }
    }

    ///
    /// True if no fonts are claimed
    ///
    pub(super) fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }

    ///
    /// The number of runs that use the font with the specified ID (0 if it isn't claimed)
    ///
    #[cfg(test)]
    pub(super) fn run_count(&self, font: FontId) -> usize {
        self.fonts.get(&font).map_or(0, |(_, count)| *count)
    }
}

///
/// Releases the temporary claims made while laying out some text (see `layout_range()`)
///
/// The layout claims the fonts it uses while it's running, so they stay loaded until the lines it generates have been
/// counted by `FontClaims`.
///
pub(super) fn release_layout_claims(font_cache: &mut RichTextFontCache, claims: Vec<LoadedFont>) {
    for font in claims {
        font_cache.release(&font);
    }
}
