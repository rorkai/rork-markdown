//! Font fallback, which gives a grapheme cluster that the font of its style run cannot show a
//! font from the platform that can.
//!
//! The rules are those by which iOS fixes the fonts of an attributed string, and
//! [`FallbackProvider`] answers with the platform's own choices, so the layout never picks a font
//! by rules of its own. The provider also decides which cluster keeps the fallback font of the
//! cluster before it. What this module says about that is the rule of iOS, which
//! [`FontFallback`](crate::font_state::FontFallback) follows by default.
//! [`Typesetter::layout_with_fallback`](crate::typesetter::Typesetter::layout_with_fallback)
//! describes the order in which grapheme clusters take fonts. With Core Text's choices, the rules
//! picked fonts that draw each fallback sample of the parity tests as the fonts of font fixing do,
//! on the iOS 26.5 and 27.2 simulators (2026-12-17), as `docs/TextEngineMeasurements.md` records.
//!
//! A font covers a grapheme cluster when its character map gives a glyph to every character of the
//! cluster that draws, as [`Font::glyph`](crate::font::Font::glyph) reads the map, and the font's
//! character set holds each of them when
//! [`Font::with_character_set`](crate::font::Font::with_character_set) limits it to one.
//! Default-ignorable characters, such as variation selectors and joiners, and characters that end a
//! line need no glyph. The Hangul fillers and the shorthand format controls from U+1BCA0 to U+1BCA3
//! are the exception, because shaping draws them, so iOS gives U+115F followed by U+FE00 in the
//! system font Apple SD Gothic Neo, as it gives U+115F alone (iOS 26.5 and 27.2 simulators,
//! 2026-12-17). A character followed by a variation selector also counts as covered when the font
//! lists that variation sequence. A last-resort font, whose `head` table says that its glyphs only
//! stand for ranges of characters, gives no character a glyph here. When the platform picks such a
//! font for a cluster, the cluster takes it without a look at the cascade list. Core Text gives the
//! `LastResort` font only when none of its fonts shows the cluster, and it passes over a font of
//! the list that maps a private-use character, such as STIX Two Math for U+E000 (iOS 27.2
//! simulator, 2026-12-17).
//!
//! The font of a style run also needs a glyph for each variation selector of the cluster, or must
//! list the sequence that the selector ends. Core Text's font fixing moves ☺︎ from Menlo to
//! Courier New, although Menlo has a glyph for ☺, and neither font maps U+FE0E or lists the
//! sequence. It keeps ⚙︎ in Apple Symbols, which maps U+FE0E and lists no sequence (iOS 27.2
//! simulator, 2026-12-17).
//!
//! A variation selector other than U+FE0E and U+FE0F, such as U+FE00 or an ideographic one from
//! U+E0100, also counts as covered in a font whose character map holds a record for it among its
//! variation sequences, whatever characters that record lists. In a font that
//! [`Font::with_character_set`](crate::font::Font::with_character_set) limits, it counts as covered
//! when the set holds it, and not otherwise, whatever the font maps or lists. When the font of its
//! style run does not cover a cluster with such a selector after its first character in this way,
//! the cluster takes the first font of the cascade list that does, whether or not that font covers
//! any U+FE0E and U+FE0F of the cluster. When none does, it keeps the font of its style run if that
//! font covers it apart from those selectors, with any U+FE0E and U+FE0F that it holds, and
//! otherwise takes the provider's font as any other cluster does. A cluster that starts with such a
//! selector, such as U+180B on its own, falls back as any other cluster does. So does a cluster
//! that the font of its style run covers with its selectors, when its glyphs in that font do not
//! fit its presentation.
//!
//! Font fixing gives 辻 followed by U+E0100 in the system font PingFang HK, which holds a record for
//! U+E0100 and does not list 辻, although `CTFontCreateForStringWithLanguage` picks PingFang SC. It
//! gives A followed by U+FE00 in the system font PingFang HK too, although the system font maps A,
//! and in PingFang SC it keeps 辻 followed by U+E01EF, which no font holds a record for. It moves 辻
//! followed by U+E0100 from Hiragino Sans limited to 辻 to PingFang HK, although Hiragino Sans lists
//! that sequence. It gives ☀ followed by U+FE0E and U+FE00 in Apple Symbols, which has no record
//! for U+FE00, Hiragino Sans from the cascade list, and ⛳ followed by U+FE0E and U+FE00 in Apple
//! Color Emoji STIX Two Math. It keeps ⚪ followed by U+FE00 in Hiragino Sans, which draws ⚪ as an
//! outline (iOS 26.5 and 27.2 simulators, 2026-12-18). On iOS 27.2 it keeps 辻 followed by U+E0100
//! in PingFang SC limited to those two characters, while iOS 26.5 moves it to PingFang HK.
//!
//! U+FE0F after a character without the `Emoji` property, such as A, keeps the rule above for
//! U+FE0E and U+FE0F, and there the core can differ from iOS. `fixAttributes(in:)` keeps A followed
//! by U+FE0F in Georgia, but iOS draws it in Times New Roman, which
//! `CTFontCreateForStringWithLanguage` picks on iOS 27.2 and not on iOS 26.5 (iOS 26.5 and 27.2
//! simulators, 2026-12-17).
//!
//! A cluster never keeps the fallback font of the cluster before it when it holds a variation
//! selector. Font fixing gives ⚙︎ after 🂡 Menlo, although Apple Symbols, which 🂡 takes, maps ⚙
//! and U+FE0E. In Georgia it gives 辻 followed by U+E0100 after あ PingFang HK, the font for that
//! cluster on its own, although Hiragino Mincho, which あ takes, lists that sequence (iOS 27.2
//! simulator, 2026-12-17).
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
//! No font covers some clusters, such as 😀 or a Thai letter followed by U+0336. When such a cluster
//! lacks a glyph in the font for it on its own, each of its characters that draws takes a font by
//! itself, with the characters after it that draw nothing. The first one takes the font that the
//! whole cluster would take, and a later one takes that of the character before it, as long as that
//! font covers it. Otherwise the character takes the font of its style run when that covers it, and
//! else the font for it on its own. Font fixing followed this rule in 6,219 of the 6,222 clusters
//! that it gave several fonts, among 11,917 clusters of a letter, an emoji or a symbol with
//! combining marks (iOS 27.2 simulator, 2026-12-25).
//!
//! A cluster asks for text presentation when U+FE0E follows its first character. Otherwise it asks
//! for emoji presentation when it holds U+FE0F or a character with the `Emoji_Presentation`
//! property, such as 😀 or a regional indicator. A font fits emoji presentation when shaping gives
//! the cluster a color glyph, and text presentation when shaping gives it only outline glyphs, as
//! [`Font::is_color_glyph`](crate::font::Font::is_color_glyph) tells them apart. Any glyphs fit a
//! cluster that asks for neither, such as ❤ or 1.
//!
//! A cluster with U+FE0F after its first character passes over the fonts without color glyphs in
//! the cascade list. So font fixing gives the heart of ❤️ followed by U+0336 Apple Color Emoji,
//! although Menlo covers both characters, and it gives ☕ followed by U+0336 Menlo (iOS 27.2
//! simulator, 2026-12-25).

use std::collections::HashMap;
use std::fmt;
use std::sync::{PoisonError, RwLock};

use icu_properties::CodePointSetData;
use icu_properties::props::{EmojiPresentation, VariationSelector};

use crate::font::Font;
use crate::shape::{FontInstance, shaping_hides};
use crate::typesetter::{SOFT_HYPHEN, ends_line};

/// The most positions of a cascade list that the layout asks about for one grapheme cluster.
///
/// Core Text's cascade list for the system font held 43 fonts on the iOS 27.2 simulator
/// (2026-12-17), so the limit only stops a provider that never reports the end of the list.
const CASCADE_LIMIT: usize = 256;

/// The length in bytes of the longest grapheme cluster that a [`FallbackCache`] keeps a font for.
const LONGEST_CACHED_CLUSTER: usize = 64;

/// How the font of its style run covers a grapheme cluster, as the module's documentation defines
/// it.
///
/// It tells [`FallbackProvider::keeps_fallback_font`] all that the rule of iOS looks at. When
/// several cases apply, it is the first of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseCoverage {
    /// The font covers the whole cluster.
    Whole,
    /// The font has a glyph for the first character and does not cover the whole cluster, such as e
    /// followed by U+0332 in Georgia.
    FirstCharacter,
    /// The font has no glyph for the first character, and the cluster holds a variation selector or
    /// comes directly after one.
    Selector,
    /// The font has no glyph for the first character.
    Missing,
}

impl BaseCoverage {
    /// Returns how `font` covers `cluster`, which follows the text `before`.
    pub(crate) fn new(font: &Font, cluster: &str, before: &str) -> Self {
        if covers_with_selectors(font, cluster) {
            Self::Whole
        } else if cluster.chars().next().is_none_or(|first| maps(font, first)) {
            Self::FirstCharacter
        } else if cluster
            .chars()
            .chain(before.chars().next_back())
            .any(is_variation_selector)
        {
            Self::Selector
        } else {
            Self::Missing
        }
    }
}

/// The platform's choices of fonts for grapheme clusters that the font of their style run cannot
/// show, and the font instances that style runs and those choices name by index.
///
/// The methods that give a font get the paragraph's language as a BCP 47 tag, such as `"ja"`, or
/// `None` when the language is not known.
///
/// A provider gives the same font for the same arguments for as long as it lives, because a
/// [`FallbackCache`] keeps the fonts that it gave.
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
    /// how much it covers. When no font shows the whole cluster, the layout also asks about a part
    /// of it, which is one of its characters with the characters after it that draw nothing. An
    /// index that [`Self::fonts`] does not hold counts as `None`.
    fn fallback_font(&mut self, base: u16, language: Option<&str>, cluster: &str) -> Option<u16>;

    /// Returns the index of the font at `position`, counting from 0, of the font list that the
    /// platform falls back through from the font at `base`, or `None` past its end. On iOS the list
    /// starts with the fonts of the base font's `kCTFontCascadeListAttribute` and goes on with
    /// those of `CTFontCopyDefaultCascadeListForLanguages`.
    ///
    /// The layout asks about the positions in order from 0 until a font covers the cluster, this
    /// method returns `None` or it has asked about 256 positions. It passes over a position whose
    /// index [`Self::fonts`] does not hold, and over a font without color glyphs when U+FE0F
    /// follows the cluster's first character, and asks about the next one.
    fn cascade_font(&mut self, base: u16, language: Option<&str>, position: usize) -> Option<u16>;

    /// Returns whether `cluster` keeps the fallback font of the cluster directly before it, whose
    /// style run has the same font. `coverage` says how that font covers `cluster`.
    ///
    /// The answer `true` is not enough on its own, because the cluster keeps the font only when
    /// that font covers it. When the font of the style run has the cluster's first character, all
    /// of these have to hold as well.
    ///
    /// - Both clusters have the same style and run in the same direction.
    /// - The fallback font lists each character that draws something. A glyph that stands in for
    ///   another character, such as a space for a no-break space, does not count.
    /// - For a soft hyphen, the fallback font has a hyphen instead, which a line can end with.
    ///
    /// A cluster that does not keep the font takes the one that it takes after any other cluster.
    /// The layout asks each time, so the answer has to be quick.
    fn keeps_fallback_font(&self, cluster: &str, coverage: BaseCoverage) -> bool;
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

    fn keeps_fallback_font(&self, _: &str, _: BaseCoverage) -> bool {
        false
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
    /// Returns whether `cluster` keeps the font at `font`, the fallback font of the cluster before
    /// it. `coverage` says how the font of its style run covers it, and `starts_run` whether text of
    /// another style, direction or embedding ends before it.
    ///
    /// Where the font of the style run has the cluster's first character, the cluster only keeps a
    /// font that serves it as well. Both clusters have to belong to one style and one level run,
    /// because Android, which prefers the fallback font there, picks the fonts of each such run
    /// anew. The font has to list each character itself, because the space that stands in for a
    /// no-break space is far too wide in an emoji font. For a soft hyphen it has to have the hyphen
    /// that a line can end with.
    pub(crate) fn keeps(
        &self,
        font: u16,
        cluster: &str,
        coverage: BaseCoverage,
        starts_run: bool,
    ) -> bool {
        let font = &self.instance(font).font;
        let serves_as_well = || {
            !starts_run
                && cluster.chars().all(|character| match character {
                    SOFT_HYPHEN => font.glyph('\u{2010}').is_some(),
                    _ => needs_no_glyph(character) || font.own_glyph(character).is_some(),
                })
        };
        self.provider.keeps_fallback_font(cluster, coverage)
            && covers(font, cluster)
            && match coverage {
                BaseCoverage::Whole | BaseCoverage::FirstCharacter => serves_as_well(),
                BaseCoverage::Selector | BaseCoverage::Missing => true,
            }
    }

    /// Returns the font for `cluster` on its own, when the font at `base` cannot show it, which is
    /// `base` when no font can.
    ///
    /// For a cluster with a variation selector other than U+FE0E and U+FE0F, that is the font
    /// that the module's documentation names for it, when there is one. Otherwise it is the
    /// provider's font when it covers the whole cluster or is a last-resort font, and else the
    /// first font of the cascade list that covers the cluster, with color glyphs when U+FE0F follows
    /// the cluster's first character. When none does, it is the provider's font, or `base` when the
    /// provider gave none. When the cache holds a font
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
        let font = if let Some(font) = self.selector_font(base, cluster) {
            font
        } else {
            let picked = self
                .provider
                .fallback_font(base, self.language, cluster)
                .filter(|&font| self.holds(font));
            match picked {
                Some(font)
                    if covers(&self.instance(font).font, cluster)
                        || self.instance(font).font.is_last_resort() =>
                {
                    font
                }
                _ => self
                    .cascade_font(base, cluster, covers_in_color)
                    .or(picked)
                    .unwrap_or(base),
            }
        };
        let kept = cache.insert(base, self.language, cluster, font);
        if self.holds_refreshed(kept) {
            kept
        } else {
            font
        }
    }

    /// Returns the font for `part`, a character of a grapheme cluster that no font covers as a
    /// whole and the characters after it that draw nothing, in a style run of the font at `base`.
    ///
    /// The part keeps the font at `previous`, that of the character before it, when that font
    /// covers it. Otherwise it takes the font at `base` when that covers it, and else the font for
    /// it on its own. For the first part, `previous` is the font that [`Self::alone`] gives the
    /// whole cluster.
    pub(crate) fn part(&mut self, base: u16, previous: u16, part: &str) -> u16 {
        for font in [previous, base] {
            if covers(&self.instance(font).font, part) {
                return font;
            }
        }
        self.alone(base, part)
    }

    /// Returns whether the font at `font` covers `cluster`, or whether only one character of the
    /// cluster draws, so that no two of its characters can take different fonts.
    pub(crate) fn draws_whole(&self, font: u16, cluster: &str) -> bool {
        covers(&self.instance(font).font, cluster)
            || cluster.chars().filter(|&c| !needs_no_glyph(c)).count() < 2
    }

    /// Returns the font for a cluster with a variation selector other than U+FE0E and U+FE0F
    /// after its first character, as the module's documentation describes, when the font at
    /// `base` does not cover the cluster with each of its selectors.
    ///
    /// Returns `None` for any other cluster, and for one that no font of the cascade list covers
    /// with each such selector and the font at `base` does not cover apart from them.
    fn selector_font(&mut self, base: u16, cluster: &str) -> Option<u16> {
        let mut characters = cluster.chars();
        if characters.next().is_none_or(is_variation_selector)
            || !characters.any(|character| {
                is_variation_selector(character) && !is_presentation_selector(character)
            })
            || covers_with_selectors(&self.instance(base).font, cluster)
        {
            return None;
        }
        self.cascade_font(base, cluster, covers_with_other_selectors)
            .or_else(|| {
                covers_with_presentation_selectors(&self.instance(base).font, cluster)
                    .then_some(base)
            })
    }

    /// Returns the first font of the cascade list of the font at `base` that `accepts` for
    /// `cluster`.
    fn cascade_font(
        &mut self,
        base: u16,
        cluster: &str,
        accepts: fn(&Font, &str) -> bool,
    ) -> Option<u16> {
        for position in 0..CASCADE_LIMIT {
            let font = self.provider.cascade_font(base, self.language, position)?;
            if self.holds(font) && accepts(&self.instance(font).font, cluster) {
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
    covers_with(font, cluster, Selectors::Ignored)
}

/// Returns whether `font` covers a grapheme cluster and has color glyphs when U+FE0F follows the
/// cluster's first character, so that ❤️ followed by U+0336 stays an emoji although Menlo covers
/// both characters.
fn covers_in_color(font: &Font, cluster: &str) -> bool {
    covers(font, cluster) && (font.has_color_tables() || cluster.chars().nth(1) != Some('\u{FE0F}'))
}

/// Returns whether `font` covers a grapheme cluster with each of its variation selectors, as the
/// module's documentation asks of a font that a cluster keeps.
pub(crate) fn covers_with_selectors(font: &Font, cluster: &str) -> bool {
    covers_with(font, cluster, Selectors::All)
}

/// Returns whether `font` covers a grapheme cluster with U+FE0E and U+FE0F, as
/// [`covers_with_selectors`] asks, and apart from its other variation selectors.
fn covers_with_presentation_selectors(font: &Font, cluster: &str) -> bool {
    covers_with(font, cluster, Selectors::Presentation)
}

/// Returns whether `font` covers a grapheme cluster with its variation selectors other than
/// U+FE0E and U+FE0F, as [`covers_with_selectors`] asks, and apart from U+FE0E and U+FE0F.
fn covers_with_other_selectors(font: &Font, cluster: &str) -> bool {
    covers_with(font, cluster, Selectors::Other)
}

/// The variation selectors of a cluster that [`covers_with`] asks a font to cover.
#[derive(Clone, Copy)]
enum Selectors {
    /// No selector, so every selector counts as covered.
    Ignored,
    /// U+FE0E and U+FE0F only.
    Presentation,
    /// The selectors other than U+FE0E and U+FE0F only.
    Other,
    /// Every selector.
    All,
}

/// Returns whether `font` covers a grapheme cluster, and also covers the variation selectors that
/// `selectors` names, as [`covers_selector`] decides for each.
fn covers_with(font: &Font, cluster: &str, selectors: Selectors) -> bool {
    let mut characters = cluster.chars().peekable();
    let mut previous = None;
    while let Some(character) = characters.next() {
        let covered = if is_variation_selector(character) {
            match (selectors, is_presentation_selector(character)) {
                (Selectors::Ignored, _)
                | (Selectors::Presentation, false)
                | (Selectors::Other, true) => true,
                _ => covers_selector(font, previous, character),
            }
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

/// Returns whether `font` covers the variation selector `selector` after `base`, the character
/// before it, as the module's documentation describes.
///
/// The font covers U+FE0E or U+FE0F when it has a glyph for it or lists the sequence that it ends.
/// It covers another selector when the set that [`Font::with_character_set`] limits it to holds
/// the selector, and in a font without such a set, when it has a glyph or a record for it.
fn covers_selector(font: &Font, base: Option<char>, selector: char) -> bool {
    if is_presentation_selector(selector) {
        maps(font, selector) || base.is_some_and(|base| lists(font, base, selector))
    } else if font.is_last_resort() {
        false
    } else if font.has_character_set() {
        font.in_character_set(selector)
    } else {
        font.shows(selector) || font.has_selector_record(selector)
    }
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

/// Returns whether `character` is U+FE0E or U+FE0F, the variation selectors that ask for text and
/// emoji presentation.
fn is_presentation_selector(character: char) -> bool {
    matches!(character, '\u{FE0E}' | '\u{FE0F}')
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
pub(crate) fn needs_no_glyph(character: char) -> bool {
    ends_line(character) || shaping_hides(character)
}
