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
//! the font lists that variation sequence. A last-resort font, whose `head` table says that its
//! glyphs only stand for ranges of characters, gives no character a glyph here. When the
//! platform picks such a font for a cluster, the cluster takes it without a look at the cascade
//! list. Core Text gives the `LastResort` font only when none of its fonts shows the cluster, and
//! it passes over a font of the list that maps a private-use character, such as STIX Two Math
//! for U+E000 (iOS 27.2 simulator, 2026-12-17).
//!
//! The font of a style run, and the fallback font that a cluster keeps from the cluster before
//! it, also need a glyph for each variation selector of the cluster, or must list the sequence
//! that the selector ends. Core Text's font fixing moves ☺︎ from Menlo to Courier New, although
//! Menlo has a glyph for ☺, and neither font maps U+FE0E or lists the sequence (iOS 27.2
//! simulator, 2026-12-17).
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

/// The most positions of a cascade list that the layout asks about for one grapheme cluster.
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
    ///
    /// A layout that shares a [`FallbackCache`] can find there an index that a call during
    /// another layout added. It asks the provider again when this slice does not hold that
    /// index, so after each call of the methods below the slice holds every instance that was
    /// added before the call.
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
    /// The layout asks about the positions in order from 0 until a font covers the cluster, this
    /// method returns `None` or it has asked about 256 positions. An index that [`Self::fonts`]
    /// does not hold counts as `None`.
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
    /// That is the provider's font when it covers the whole cluster or is a last-resort font, and
    /// otherwise the first font of the cascade list that covers the cluster. When none does, it
    /// is the provider's font, or `base` when the provider gave none. A font in the cache that
    /// the provider's fonts do not hold yet, because a call during another layout added it,
    /// counts as missing from the cache.
    pub(crate) fn alone(&mut self, base: u16, cluster: &str) -> u16 {
        let Some(cache) = self.cache else {
            return base;
        };
        if let Some(font) = cache
            .get(base, self.language, cluster)
            .filter(|&font| self.holds(font))
        {
            return font;
        }
        let picked = self
            .provider
            .fallback_font(base, self.language, cluster)
            .filter(|&font| self.holds(font));
        let font = match picked {
            Some(font)
                if covers(&self.instance(font).font, cluster)
                    || self.instance(font).font.is_last_resort() =>
            {
                font
            }
            _ => self.cascade_font(base, cluster).or(picked).unwrap_or(base),
        };
        let kept = cache.insert(base, self.language, cluster, font);
        if self.holds(kept) { kept } else { font }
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
    covers_with(font, cluster, false)
}

/// Returns whether `font` covers a grapheme cluster and has a glyph or a listed sequence for each
/// of its variation selectors, as the module's documentation asks of a font that a cluster keeps.
pub(crate) fn covers_with_selectors(font: &Font, cluster: &str) -> bool {
    covers_with(font, cluster, true)
}

/// Returns whether `font` covers a grapheme cluster, and when `selectors` is true, whether it
/// also has a glyph or a listed sequence for each variation selector.
fn covers_with(font: &Font, cluster: &str, selectors: bool) -> bool {
    let mut characters = cluster.chars().peekable();
    let mut previous = None;
    while let Some(character) = characters.next() {
        let covered = if is_variation_selector(character) {
            maps(font, character)
                || !selectors
                || previous.is_some_and(|base| lists(font, base, character))
        } else {
            covers_character(font, character)
                || characters.peek().is_some_and(|&next| {
                    is_variation_selector(next) && lists(font, character, next)
                })
        };
        if !covered {
            return false;
        }
        previous = Some(character);
    }
    true
}

/// Returns whether `font` covers `character` without a variation sequence.
pub(crate) fn covers_character(font: &Font, character: char) -> bool {
    maps(font, character) || needs_no_glyph(character)
}

/// Returns whether the character map of `font` gives `character` a glyph that shows it.
fn maps(font: &Font, character: char) -> bool {
    !font.is_last_resort() && font.has_glyph(character)
}

/// Returns whether `font` lists the variation sequence of `base` and `selector` with a glyph that
/// shows it.
fn lists(font: &Font, base: char, selector: char) -> bool {
    !font.is_last_resort() && font.variation_glyph(base, selector).is_some()
}

/// Returns whether `character` has the `Variation_Selector` property.
///
/// Every such character lies in one of three blocks of 256 code points, so most characters skip
/// the property's lookup.
fn is_variation_selector(character: char) -> bool {
    matches!(u32::from(character) >> 8, 0x18 | 0xFE | 0xE01)
        && CodePointSetData::new::<VariationSelector>().contains(character)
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
