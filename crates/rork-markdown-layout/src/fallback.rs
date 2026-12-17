//! Font fallback, which gives a grapheme cluster that the font of its style run cannot show a
//! font from the platform that can.
//!
//! The rules follow TextKit's font fixing, and [`FallbackProvider`] answers with the platform's
//! own choices, so the layout never picks a font by rules of its own.
//! [`Typesetter::lay_out_with_fallback`](crate::typesetter::Typesetter::lay_out_with_fallback)
//! describes the order in which grapheme clusters take fonts. With Core Text's choices, the rules
//! picked fonts that draw each fallback sample of the parity tests as the fonts of font fixing do,
//! on the iOS 26.5 and 27.2 simulators (2026-12-17), as `docs/TextEngineMeasurements.md` records.
//!
//! A font covers a grapheme cluster when its character map gives a glyph to every character of
//! the cluster that draws, as [`Font::glyph`](crate::font::Font::glyph) reads the map.
//! Default-ignorable characters, such as variation selectors and joiners, and characters that end
//! a line need no glyph. A character followed by a variation selector also counts as covered when
//! the font lists that variation sequence.
//!
//! A cluster takes emoji presentation when U+FE0F follows its first character, and text
//! presentation when U+FE0E does. Otherwise it takes emoji presentation when one of its
//! characters has the `Emoji_Presentation` property, such as 😀 or a regional indicator, and text
//! presentation when none has, such as ❤ or 1. A font fits a cluster's presentation when shaping
//! gives the cluster a color glyph in emoji presentation, and only outline glyphs in text
//! presentation, as [`Font::is_color_glyph`](crate::font::Font::is_color_glyph) tells them apart.

use std::collections::HashMap;
use std::sync::{PoisonError, RwLock};

use icu_properties::CodePointSetData;
use icu_properties::props::{DefaultIgnorableCodePoint, EmojiPresentation, VariationSelector};

use crate::font::Font;
use crate::shape::FontInstance;
use crate::typesetter::ends_line;

/// The most fonts of a cascade list that the layout checks for one grapheme cluster.
///
/// Core Text's cascade list for the system font held 43 fonts on the iOS 27.2 simulator
/// (2026-12-17), so the limit only stops a provider that never reports the end of the list.
const CASCADE_LIMIT: usize = 256;

/// The platform's choices of fonts for grapheme clusters that the font of their style run cannot
/// show, and the font instances that style runs and those choices name by index.
///
/// Each method gets the paragraph's language as a BCP 47 tag, such as `"ja"`, or `None` when the
/// language is not known.
pub trait FallbackProvider {
    /// Returns the font instances. An instance keeps its index for as long as the provider
    /// lives, and the methods below can add instances after it.
    fn fonts(&self) -> &[FontInstance];

    /// Returns the index of the font that the platform picks for `cluster` when the font at
    /// `base` cannot show it, as Core Text's `CTFontCreateForStringWithLanguage` picks one, or
    /// `None` when the platform has no font for it.
    ///
    /// The font may show only the start of the cluster, and the layout works out from its tables
    /// how much it covers. An index that [`Self::fonts`] does not hold counts as `None`.
    fn fallback_font(&mut self, base: u16, language: Option<&str>, cluster: &str) -> Option<u16>;

    /// Returns the index of the font at `position`, counting from 0, of the font list that the
    /// platform falls back through from the font at `base`, as Core Text's
    /// `CTFontCopyDefaultCascadeListForLanguages` gives the list, or `None` past its end.
    ///
    /// An index that [`Self::fonts`] does not hold counts as `None`.
    fn cascade_font(&mut self, base: u16, language: Option<&str>, position: usize) -> Option<u16>;
}

/// The font that fallback picked for each grapheme cluster on its own, which every layout with
/// the same provider can share.
///
/// The cache keeps a font for each base font, language and cluster text that a layout looked up,
/// and it keeps them until it is dropped. Several threads can use it at the same time. A cache
/// belongs to one provider, because the indices it holds are that provider's.
#[derive(Debug, Default)]
pub struct FallbackCache {
    fonts: RwLock<FontsByBase>,
}

/// The fonts for grapheme clusters on their own, keyed by the base font, then the language, which
/// is empty when it is not known, and then the cluster's text.
type FontsByBase = HashMap<u16, HashMap<Box<str>, HashMap<Box<str>, u16>>>;

impl FallbackCache {
    /// Creates an empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the font that the cache holds for `cluster` on its own.
    fn get(&self, base: u16, language: Option<&str>, cluster: &str) -> Option<u16> {
        self.fonts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&base)?
            .get(language.unwrap_or_default())?
            .get(cluster)
            .copied()
    }

    /// Keeps `font` for `cluster` on its own, unless another layout kept a font first, and
    /// returns the font that the cache then holds.
    fn insert(&self, base: u16, language: Option<&str>, cluster: &str, font: u16) -> u16 {
        *self
            .fonts
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(base)
            .or_default()
            .entry(language.unwrap_or_default().into())
            .or_default()
            .entry(cluster.into())
            .or_insert(font)
    }
}

/// A provider without fallback fonts, whose fonts are fixed.
pub(crate) struct FixedFonts<'a>(pub(crate) &'a [FontInstance]);

impl FallbackProvider for FixedFonts<'_> {
    fn fonts(&self) -> &[FontInstance] {
        self.0
    }

    fn fallback_font(&mut self, _: u16, _: Option<&str>, _: &str) -> Option<u16> {
        None
    }

    fn cascade_font(&mut self, _: u16, _: Option<&str>, _: usize) -> Option<u16> {
        None
    }
}

/// A provider with the cache of its answers and the language of the paragraph that it picks
/// fonts for. Without a cache, every grapheme cluster keeps the font of its style run.
pub(crate) struct Fallback<'a> {
    pub(crate) provider: &'a mut dyn FallbackProvider,
    pub(crate) cache: Option<&'a FallbackCache>,
    pub(crate) language: Option<&'a str>,
}

impl Fallback<'_> {
    /// Returns the font for `cluster` on its own, when the font at `base` cannot show it, which is
    /// `base` when no font can.
    ///
    /// That is the provider's font when it covers the whole cluster, and otherwise the first font
    /// of the cascade list that does. When none does, it is the provider's font, or `base` when
    /// the provider gave none.
    pub(crate) fn alone(&mut self, base: u16, cluster: &str) -> u16 {
        let Some(cache) = self.cache else {
            return base;
        };
        if let Some(font) = cache.get(base, self.language, cluster) {
            return font;
        }
        let picked = self
            .provider
            .fallback_font(base, self.language, cluster)
            .filter(|&font| self.holds(font));
        let font = match picked {
            Some(font) if covers(&self.instance(font).font, cluster) => font,
            _ => self.cascade_font(base, cluster).or(picked).unwrap_or(base),
        };
        cache.insert(base, self.language, cluster, font)
    }

    /// Returns the first font of the cascade list of the font at `base` that covers `cluster`.
    fn cascade_font(&mut self, base: u16, cluster: &str) -> Option<u16> {
        for position in 0..CASCADE_LIMIT {
            let font = self.provider.cascade_font(base, self.language, position)?;
            if self.holds(font) && covers(&self.instance(font).font, cluster) {
                return Some(font);
            }
        }
        None
    }

    /// Returns the font instance at `index`, which the provider holds.
    pub(crate) fn instance(&self, index: u16) -> &FontInstance {
        &self.provider.fonts()[usize::from(index)]
    }

    /// Returns whether the provider holds a font at `index`.
    fn holds(&self, index: u16) -> bool {
        usize::from(index) < self.provider.fonts().len()
    }
}

/// Returns whether `font` covers a grapheme cluster, as the module's documentation defines it.
pub(crate) fn covers(font: &Font, cluster: &str) -> bool {
    let mut characters = cluster.chars().peekable();
    while let Some(character) = characters.next() {
        if covers_character(font, character) {
            continue;
        }
        let listed = characters.peek().is_some_and(|&next| {
            CodePointSetData::new::<VariationSelector>().contains(next)
                && font.variation_glyph(character, next).is_some()
        });
        if !listed {
            return false;
        }
    }
    true
}

/// Returns whether `font` covers `character` without a variation sequence.
pub(crate) fn covers_character(font: &Font, character: char) -> bool {
    font.has_glyph(character) || needs_no_glyph(character)
}

/// Returns whether a grapheme cluster takes emoji presentation, as the module's documentation
/// defines it.
pub(crate) fn is_emoji(cluster: &str) -> bool {
    match cluster.chars().nth(1) {
        Some('\u{FE0E}') => false,
        Some('\u{FE0F}') => true,
        _ => cluster.chars().any(|character| {
            character >= FIRST_EMOJI_PRESENTATION
                && CodePointSetData::new::<EmojiPresentation>().contains(character)
        }),
    }
}

/// The first character with the `Emoji_Presentation` property, ⌚, which lets text before it skip
/// the property's lookup.
const FIRST_EMOJI_PRESENTATION: char = '\u{231A}';

/// Returns whether a character draws nothing of its own, so a font covers it without a glyph.
fn needs_no_glyph(character: char) -> bool {
    ends_line(character) || CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(character)
}
