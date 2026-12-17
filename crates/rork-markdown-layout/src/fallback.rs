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
//! the cluster that draws, as [`Font::glyph`](crate::font::Font::glyph) reads the map, and the
//! font's character set holds each of them when
//! [`Font::with_character_set`](crate::font::Font::with_character_set) limits it to one.
//! Default-ignorable characters, such as variation selectors and joiners, and characters that end
//! a line need no glyph. A character followed by a variation selector also counts as covered when
//! the font lists that variation sequence. A last-resort font, whose `head` table says that its
//! glyphs only stand for ranges of characters, gives no character a glyph here. When the
//! platform picks such a font for a cluster, the cluster takes it without a look at the cascade
//! list. Core Text gives the `LastResort` font only when none of its fonts shows the cluster, and
//! it passes over a font of the list that maps a private-use character, such as STIX Two Math
//! for U+E000 (iOS 27.2 simulator, 2026-12-17).
//!
//! The font of a style run also needs a glyph for each variation selector of the cluster, or must
//! list the sequence that the selector ends. Core Text's font fixing moves ☺︎ from Menlo to
//! Courier New, although Menlo has a glyph for ☺, and neither font maps U+FE0E or lists the
//! sequence. It keeps ⚙︎ in Apple Symbols, which maps U+FE0E and lists no sequence (iOS 27.2
//! simulator, 2026-12-17).
//!
//! A cluster never keeps the fallback font of the cluster before it when it holds a variation
//! selector. Font fixing gives ⚙︎ after 🂡 Menlo, although Apple Symbols, which 🂡 takes, maps ⚙
//! and U+FE0E. In Georgia it gives 辻 followed by U+E0100 after あ the font for that cluster on
//! its own, although Hiragino Mincho, which あ takes, lists that sequence (iOS 27.2 simulator,
//! 2026-12-17).
//!
//! Nor does a cluster keep that font when the cluster before it ends with a variation selector.
//! Font fixing gives ✉ after ✉︎ Apple Color Emoji where ✉︎ takes Menlo, although Menlo covers ✉
//! (iOS 27.2 simulator, 2026-12-17). It gives 漢 after ☀︎ the font for 漢 on its own where ☀︎ takes
//! Hiragino, and it keeps 漢 after a bare ☀ in Hiragino (macOS 27.0.1, 2026-12-17).
//!
//! A cluster also keeps no fallback font from the cluster before it when the font of its style run
//! has a glyph for its first character. In Georgia, which has no glyph for U+0332, font fixing
//! gives e followed by U+0332 after あ Times New Roman, although the font that あ takes covers both
//! (iOS 27.2 simulator, 2026-12-17).
//!
//! A cluster asks for text presentation when U+FE0E follows its first character. Otherwise it asks
//! for emoji presentation when it holds U+FE0F or a character with the `Emoji_Presentation`
//! property, such as 😀 or a regional indicator. A font fits emoji presentation when shaping gives
//! the cluster a color glyph, and text presentation when shaping gives it only outline glyphs, as
//! [`Font::is_color_glyph`](crate::font::Font::is_color_glyph) tells them apart. Any glyphs fit a
//! cluster that asks for neither, such as ❤ or 1.

use std::collections::HashMap;
use std::fmt;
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

/// The length in bytes of the longest grapheme cluster that a [`FallbackCache`] keeps a font for.
const LONGEST_CACHED_CLUSTER: usize = 64;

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
    /// another layout added. When this slice does not hold that index, the layout calls
    /// [`Self::refresh_fonts`] and looks again.
    fn fonts(&self) -> &[FontInstance];

    /// Brings [`Self::fonts`] up to date with the instances that calls during other layouts
    /// added. The default does nothing, for a provider whose fonts never fall behind.
    fn refresh_fonts(&mut self) {}

    /// Returns the index of the font that the platform picks for `cluster` when the font at
    /// `base` cannot show it, as Core Text's `CTFontCreateForStringWithLanguage` picks one, or
    /// `None` when the platform has no font for it.
    ///
    /// The font may show only the start of the cluster, and the layout works out from its tables
    /// how much it covers. An index that [`Self::fonts`] does not hold counts as `None`.
    fn fallback_font(&mut self, base: u16, language: Option<&str>, cluster: &str) -> Option<u16>;

    /// Returns the index of the font at `position`, counting from 0, of the font list that the
    /// platform falls back through from the font at `base`, or `None` past its end. On iOS the list
    /// starts with the fonts of the base font's `kCTFontCascadeListAttribute` and goes on with
    /// those of `CTFontCopyDefaultCascadeListForLanguages`.
    ///
    /// The layout asks about the positions in order from 0 until a font covers the cluster, this
    /// method returns `None` or it has asked about 256 positions. It passes over a position whose
    /// index [`Self::fonts`] does not hold, and asks about the next one.
    fn cascade_font(&mut self, base: u16, language: Option<&str>, position: usize) -> Option<u16>;
}

/// The font that fallback picked for each grapheme cluster on its own, which every layout with
/// the same provider can share.
///
/// The cache keeps a font for each base font, language and cluster text that a layout looked up,
/// and it keeps them until it is dropped. It keeps none for a cluster longer than 64 bytes of
/// UTF-8, which the provider answers each time instead. A cluster that grows one character at a
/// time while text streams in would otherwise leave a copy of each of its beginnings in the
/// cache. An emoji sequence as long as 🧑🏻‍❤️‍💋‍🧑🏼 takes 35 bytes. Several threads can use the cache at
/// the same time. A cache belongs to one provider, because the indices it holds are that
/// provider's.
#[derive(Default)]
pub struct FallbackCache {
    fonts: RwLock<FontsByBase>,
}

/// Prints none of the cached clusters, so that text from an earlier paragraph never reaches a log.
impl fmt::Debug for FallbackCache {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FallbackCache")
            .finish_non_exhaustive()
    }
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
        if cluster.len() > LONGEST_CACHED_CLUSTER {
            return None;
        }
        self.fonts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&base)?
            .get(language.unwrap_or_default())?
            .get(cluster)
            .copied()
    }

    /// Keeps `font` for `cluster` on its own, unless another layout kept a font first, and
    /// returns the font that the cache then holds, or `font` when it keeps none for the cluster.
    fn insert(&self, base: u16, language: Option<&str>, cluster: &str, font: u16) -> u16 {
        if cluster.len() > LONGEST_CACHED_CLUSTER {
            return font;
        }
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
    /// is the provider's font, or `base` when the provider gave none. When the cache holds a font
    /// for the cluster, which a call during another layout may have added, the provider refreshes
    /// its fonts to take it. A font that they still do not hold counts as missing from the cache.
    pub(crate) fn alone(&mut self, base: u16, cluster: &str) -> u16 {
        let Some(cache) = self.cache else {
            return base;
        };
        if let Some(font) = cache.get(base, self.language, cluster)
            && self.holds_refreshed(font)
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
        if self.holds_refreshed(kept) {
            kept
        } else {
            font
        }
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

    /// Returns whether the provider holds a font at `index`, after it refreshes its fonts when it
    /// does not hold one at first.
    fn holds_refreshed(&mut self, index: u16) -> bool {
        if !self.holds(index) {
            self.provider.refresh_fonts();
        }
        self.holds(index)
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

/// Returns whether `font` gives `character` a glyph that shows it.
pub(crate) fn maps(font: &Font, character: char) -> bool {
    !font.is_last_resort() && font.shows(character)
}

/// Returns whether `font` lists the variation sequence of `base` and `selector` with a glyph that
/// shows it.
fn lists(font: &Font, base: char, selector: char) -> bool {
    !font.is_last_resort()
        && font.in_character_set(base)
        && font.variation_glyph(base, selector).is_some()
}

/// Returns whether `character` has the `Variation_Selector` property.
///
/// Every such character lies in one of three blocks of 256 code points, so most characters skip
/// the property's lookup.
pub(crate) fn is_variation_selector(character: char) -> bool {
    matches!(u32::from(character) >> 8, 0x18 | 0xFE | 0xE01)
        && CodePointSetData::new::<VariationSelector>().contains(character)
}

/// Returns whether glyphs that hold a color glyph, when `color` is true, or only outline glyphs
/// fit the presentation of a grapheme cluster, as the module's documentation defines it.
pub(crate) fn fits(color: bool, cluster: &str) -> bool {
    if cluster.chars().nth(1) == Some('\u{FE0E}') {
        !color
    } else if cluster
        .chars()
        .any(|character| character == '\u{FE0F}' || has_emoji_presentation(character))
    {
        color
    } else {
        true
    }
}

/// Returns whether `character` has the `Emoji_Presentation` property.
///
/// In the Unicode data of `icu_properties` 2.4, every such character lies from U+231A to U+2BFF or
/// from U+1F000 on, so the characters of most scripts skip the property's lookup.
fn has_emoji_presentation(character: char) -> bool {
    matches!(character, '\u{231A}'..='\u{2BFF}' | '\u{1F000}'..)
        && CodePointSetData::new::<EmojiPresentation>().contains(character)
}

/// Returns whether a character draws nothing of its own, so a font covers it without a glyph.
fn needs_no_glyph(character: char) -> bool {
    ends_line(character) || CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(character)
}
