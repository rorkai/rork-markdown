//! Shaping with HarfRust, which turns a range of a paragraph's text into positioned glyphs of one
//! font instance.
//!
//! Shaping looks up each character's glyph the way [`Font::glyph`] and [`Font::variation_glyph`]
//! do, and the font's substitutions can then replace that glyph with others. HarfRust can split
//! a character before that lookup, as it splits the Thai vowel U+0E33 into U+0E4D and U+0E32, so
//! a character that the font maps can still shape to glyph 0, the missing glyph.
//!
//! Every behavior of HarfRust, HarfBuzz, Core Text and TextKit 2 that this module describes is
//! that of HarfRust 0.16.2, the HarfBuzz code that it ports, and Core Text and TextKit 2 on macOS
//! 27.0.1, observed from 2026-12-16 to 2026-12-17, apart from the placement under a font matrix,
//! which [`FontMatrix`] dates.

use std::fmt;
use std::ops::Range;
use std::str::FromStr;

use harfrust::{
    Buffer, BufferFlags, Direction, Feature, FontFuncs, GlyphExtents, GlyphId, GlyphInfo,
    GlyphPosition, Language, Script, ShapeOptions, ShaperFont, Tag,
};
use icu_normalizer::properties::{CanonicalDecompositionBorrowed, Decomposed};
use icu_properties::props::{
    DefaultIgnorableCodePoint, GeneralCategory, GeneralCategoryGroup, VariationSelector, WhiteSpace,
};
use icu_properties::{CodePointMapData, CodePointSetData};
use read_fonts::TableProvider;

use crate::analysis::ends_line;
use crate::display_list::WritingDirection;
use crate::font::Font;

/// A font at one point size, with the feature settings and the matrix that shaping applies.
///
/// The font carries its point on the variation axes, which [`Font::with_variation`] sets. On iOS
/// that is the variation that Core Text applies, the optical size of the system font included.
#[derive(Clone, Debug)]
pub struct FontInstance {
    /// The font, at its point on the variation axes.
    pub font: Font,
    /// The size in points, which scales the glyphs and picks the tracking of the font's `trak`
    /// table. HarfRust applies that table only when the font also has a `STAT` table, as Apple's
    /// system fonts do.
    pub point_size: f32,
    /// The OpenType features that shaping sets apart from its defaults, such as `tnum` for
    /// tabular digits, as `kCTFontFeatureSettingsAttribute` holds them in their OpenType form. A
    /// later setting of a tag replaces an earlier one. As Core Text does in horizontal text,
    /// shaping ignores `falt` and most features for vertical text only, such as `vert` or `vkna`.
    pub features: Vec<FeatureSetting>,
    /// The matrix that transforms the font's glyphs, as `CTFontGetMatrix` gives it.
    pub matrix: FontMatrix,
    /// Whether the platform enlarges the font's small emoji, as Core Text enlarges those of the
    /// installed Apple Color Emoji faces.
    ///
    /// Such an instance has a drawn size larger than its point size below 24 points. That size is
    /// 1.25 times the point size up to 16 points and 20 points plus half of what the point size
    /// adds past 16 up to 24 points. Each advance with a width grows by the tracking of the font's
    /// `trak` table at the point size, which shaping applies to no other font without a `STAT`
    /// table, and both scale with the drawn size before the advance rounds to a whole point. The
    /// instance draws images at the drawn size and outlines at the point size, and moves both down
    /// by half of what the drawn size adds plus an eighth of the point size.
    ///
    /// Core Text does this for the installed faces and, on the iOS 27.2 simulator, for faces that
    /// it creates from their data, but on macOS 27.0.1 a face that it creates from the same file
    /// advances by its `hmtx` table alone, so the platform tells it rather than the font's tables.
    /// The thumbs-up with a medium skin tone at 17 points takes glyph 1139 of the
    /// system's emoji face, which Core Text draws 20.5 points wide. Its 800 units and 112 units of
    /// tracking at 800 units to the em at that size advance 23 points, as on macOS 27.0.1 and the
    /// iOS 26.5 and 27.2 simulators (2026-12-18).
    pub enlarges_small_emoji: bool,
}

impl FontInstance {
    /// Returns the font at `point_size` points, with no feature settings and the identity matrix.
    #[must_use]
    pub const fn with_point_size(font: Font, point_size: f32) -> Self {
        Self {
            font,
            point_size,
            features: Vec::new(),
            matrix: FontMatrix::IDENTITY,
            enlarges_small_emoji: false,
        }
    }

    /// Returns the size in points at which the instance draws its images and scales its advances,
    /// from the point size as [`decimal`] reads it.
    ///
    /// That is the point size, unless [`Self::enlarges_small_emoji`] sets a larger drawn size.
    /// The drawn sizes and the arithmetic in `f64` give the advances of both Apple Color Emoji
    /// faces in Core Text at every half point from 6 to 80 points, at sizes 0.03 points apart in
    /// that range, and at sizes such as 51.2 points where the tracking comes out whole, as on
    /// macOS 27.0.1 (2026-12-18).
    #[must_use]
    pub(crate) fn drawn_size(&self) -> f64 {
        let size = decimal(self.point_size);
        if !self.enlarges_small_emoji || size >= 24.0 {
            size
        } else if size <= 16.0 {
            size * 1.25
        } else {
            (size - 16.0).mul_add(0.5, 20.0)
        }
    }

    /// Returns the tracking in font units that each advance of an instance that enlarges small
    /// emoji grows by, and 0 for any other instance. It is 0 too for a font with a `STAT` table,
    /// whose `trak` table HarfRust 0.16.2 applies at the point size itself.
    ///
    /// The tracking comes from the horizontal data of the font's `trak` table, from the track
    /// whose value is 0, or the track nearest to 0 when the table has none, as Apple Color Emoji
    /// has only a track of -1. Its values are interpolated between the two sizes of the table
    /// around the point size, hold beyond the first and the last size, and lose their fraction,
    /// which the advances of Apple Color Emoji at 55, 66.5 and 78.5 points tell.
    #[must_use]
    pub(crate) fn emoji_tracking(&self) -> i32 {
        let tables = self.font.model().tables();
        if !self.enlarges_small_emoji || tables.stat().is_ok() {
            return 0;
        }
        let Ok(trak) = tables.trak() else {
            return 0;
        };
        let Some(Ok(data)) = trak.horiz() else {
            return 0;
        };
        let offsets = trak.offset_data();
        let values = data
            .track_table()
            .iter()
            .min_by_key(|track| track.track().to_bits().unsigned_abs())
            .and_then(|track| track.per_size_values(offsets, data.n_sizes()));
        let (Some(sizes), Some(values)) = (data.size_table(offsets), values) else {
            return 0;
        };
        let size = decimal(self.point_size);
        let at = |index: usize| (sizes[index].get().to_f64(), f64::from(values[index].get()));
        let tracking = match sizes.iter().position(|edge| edge.get().to_f64() >= size) {
            None if sizes.is_empty() => 0.0,
            None => at(sizes.len() - 1).1,
            Some(0) => at(0).1,
            Some(index) => {
                let ((below, from), (above, to)) = (at(index - 1), at(index));
                if above > below {
                    (to - from).mul_add((size - below) / (above - below), from)
                } else {
                    to
                }
            }
        };
        whole_units(tracking)
    }

    /// Returns where the instance draws a glyph whose box reaches from `bottom` to `top` in font
    /// units, in font units at the point size, with `image` telling whether it draws the glyph's
    /// image rather than its outline.
    ///
    /// An instance that enlarges small emoji scales an image by its drawn size over its point
    /// size and moves every glyph down, as [`Self::enlarges_small_emoji`] describes. Core Text
    /// draws the image of 😀 at 12 points from 3 points below the baseline to 12 points above it,
    /// and the outline of 🇦 3 points below where its `glyf` table puts it, as on macOS 27.0.1
    /// (2026-12-18).
    #[must_use]
    pub(crate) fn drawn_heights(&self, heights: [f32; 2], image: bool) -> [f32; 2] {
        if !self.enlarges_small_emoji || self.point_size <= 0.0 {
            return heights;
        }
        let enlarged = self.drawn_size() / decimal(self.point_size);
        let units_per_em = f64::from(self.font.model().units_per_em().max(1));
        let drop = (enlarged - 1.0).mul_add(0.5, 0.125) * units_per_em;
        let scale = if image { enlarged } else { 1.0 };
        heights.map(|height| narrow(f64::from(height).mul_add(scale, -drop)))
    }
}

/// Converts a position or a length to the `f32` that the display list holds.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a value past f32's range becomes infinite, which the layout reports as an error"
)]
pub(crate) fn narrow(value: f64) -> f32 {
    value as f32
}

/// Returns the `f64` nearest the shortest decimal that rounds to `value`, or `value` itself when no
/// decimal with at most 15 digits after the point does.
///
/// A host holds a font's size and matrix as `CGFloat`, and the C ABI narrows them to `f32`. The
/// shortest decimal is the value that the host most likely set, such as 0.9 for a d of 0.9.
pub(crate) fn decimal(value: f32) -> f64 {
    let wide = f64::from(value);
    POWERS_OF_TEN
        .iter()
        .map(|scale| (wide * scale).round() / scale)
        .find(|candidate| narrow(*candidate).to_bits() == value.to_bits())
        .unwrap_or(wide)
}

const POWERS_OF_TEN: [f64; 16] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
];

/// Returns `value` without its fraction, held to the range of an `i16`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the value lies between two values of a font's `trak` table, which are 16-bit"
)]
fn whole_units(value: f64) -> i32 {
    value
        .trunc()
        .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i32
}

/// The setting of one OpenType feature, such as `tnum` at 1 for tabular digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FeatureSetting {
    /// The feature's tag, such as `*b"tnum"`.
    pub tag: [u8; 4],
    /// The feature's value, which is 0 for off and 1 for on. For a feature with alternates, such
    /// as `salt`, it is the number of the alternate, from 1. HarfRust keeps eight bits of a
    /// feature's value, so the alternates past the 255th cannot be chosen.
    pub value: u8,
}

/// The matrix that transforms a font's glyphs, which maps a point (x, y) of a glyph to
/// (a × x + c × y, b × x + d × y), as `CGAffineTransform` does.
///
/// Shaping places glyphs with it as Core Text does, as the checks in
/// `docs/TextEngineMeasurements.md` record for the iOS 27.2 simulator on 2026-12-17. Advances and
/// offsets along the baseline scale by a, and what positioning features such as `kern`, `palt`
/// and `mark` add to them scales by a + c. A mark that they attach to a base keeps its distance
/// from the base's origin scaled by a + c, and an offset across the baseline scales by d. The
/// typesetter transforms each glyph's ink as `CTFontDrawGlyphs` draws the glyph, and it scales
/// the font's ascent, descent and line gap by the magnitude of d. A mark that starts a line moves
/// until the box that the matrix makes of its bounding box starts at the pen, as Core Text
/// measures it, so a slanted mark can move further than its outline needs.
///
/// Shaping cannot see which glyphs the font's `GPOS` or `kerx` table attaches, so it takes a
/// mark that one of them moves to be attached, and a mark attached exactly where it would sit
/// unattached keeps its place scaled by a. It also measures each attached mark from its base,
/// where Core Text measures a mark attached to an unattached mark from that mark. In two more
/// cases Core Text places slanted glyphs where shaping does not, as the checks record. In a font
/// with neither table, such as Bodoni 72 or Helvetica Neue, it keeps the center of each mark's
/// ink where it is in upright text. In a font that joins letters through cursive attachment, such
/// as Noto Nastaliq Urdu, it scales every distance within a joined word by a + c, where shaping
/// scales only what `GPOS` changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontMatrix {
    /// The factor that x contributes to the new x.
    pub a: f32,
    /// The factor that x contributes to the new y.
    pub b: f32,
    /// The factor that y contributes to the new x, which slants the glyphs.
    pub c: f32,
    /// The factor that y contributes to the new y.
    pub d: f32,
}

impl FontMatrix {
    /// The matrix that leaves glyphs as they are.
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
    };

    /// Returns the point that the matrix maps (x, y) to.
    #[must_use]
    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (self.a.mul_add(x, self.c * y), self.b.mul_add(x, self.d * y))
    }

    /// Returns whether shaping supports the matrix, which needs every value to be finite, a to be
    /// positive and b to be 0.
    ///
    /// A matrix whose a is not positive would run text backward or stack its glyphs. One whose b
    /// is not 0 tilts each glyph while Core Text keeps the baseline level, and Core Text then
    /// moves a mark by where it sits along its base, which shaping does not report.
    #[must_use]
    pub fn is_supported(&self) -> bool {
        [self.a, self.c, self.d]
            .iter()
            .all(|value| value.is_finite())
            && self.a > 0.0
            && self.b == 0.0
    }
}

impl Default for FontMatrix {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// The direction, script and language of the text that one call shapes, which HarfRust calls the
/// segment properties, and where the runs of its font and style start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SegmentProperties<'a> {
    /// The direction of the text, which is the direction of its bidi level.
    pub direction: WritingDirection,
    /// The script's ISO 15924 code, such as `*b"Latn"` or `*b"Arab"`. A code that HarfRust does
    /// not know, `*b"Zyyy"` for common characters included, shapes with only the features that
    /// every script gets.
    pub script: [u8; 4],
    /// The language as a BCP 47 tag, such as `"en"` or `"zh-Hans"`, or `None` when it is not
    /// known.
    pub language: Option<&'a str>,
    /// The byte offset in the text where the shaped range's font run starts, at or before the
    /// range. A font run ends where the font instance changes, so text shaped in one font from
    /// its start passes 0.
    pub font_run_start: usize,
    /// The byte offset in the text where the shaped range's style run starts, at or before the
    /// range. A style run ends where the font instance or the text style changes, so a change
    /// of font moves both offsets and a change of style alone moves only this one. Text shaped
    /// in one font and style from its start passes 0.
    pub style_run_start: usize,
    /// Whether a mark that starts the font run stays in place because of the text before the
    /// run, which is what [`TextBeforeFontRun::ends_with_mark`] returns for that text. It holds
    /// when the text ends with a mark and at most 255 characters that shaping hides, as Core Text
    /// then keeps the mark in place, and when it ends with more than 255 such characters, after
    /// which no mark starts a line. A font run that starts the text has no text before it, so
    /// [`text_starts_line`](Self::text_starts_line) decides for it instead.
    pub font_run_follows_mark: bool,
    /// Whether the start of the text starts a line, as the start of a paragraph does. A mark that
    /// opens a font run at the start of the text moves as one at the start of a line only when
    /// this holds. A caller that shapes part of a line on its own, such as the hyphen at a line's
    /// end, passes `false`, and such a mark then stays where the font puts it. A character inside
    /// the text that ends a line, such as a line feed, starts a line after it either way.
    pub text_starts_line: bool,
}

/// The line that holds the text that one call to [`shape_line`] shapes, which decides whether a
/// mark that starts the line moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct LineProperties {
    /// The direction of the paragraph that holds the line, which is the line's base direction.
    pub(crate) paragraph_direction: WritingDirection,
    /// The byte offset in the text where the line starts inside a grapheme cluster, at or before
    /// the shaped range's start, so that a mark there starts the line. It is `None` for a line
    /// that starts at a grapheme cluster boundary and for text that is not broken into lines yet,
    /// where a mark starts a line only after a character that ends one or at its font run's start.
    pub(crate) line_start: Option<usize>,
    /// The byte offset in the text where the line ends, at or after the shaped range's end, or
    /// `None` for text that is not broken into lines yet, which runs on to the next character that
    /// ends a line.
    pub(crate) line_end: Option<usize>,
    /// Whether the line draws the soft hyphen right before `line_end` as a hyphen, which can move
    /// a mark that starts the line. Shaping does not add the hyphen's glyphs, which the caller
    /// draws after the line. Without a line end, this does not count.
    pub(crate) hyphenated: bool,
}

/// A glyph that shaping placed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShapedGlyph {
    /// The glyph id in the font.
    pub id: u16,
    /// The start of the glyph's cluster, as a byte offset in the paragraph's text.
    pub cluster: u32,
    /// How far the glyph moves the pen, in points. It stays in `f64`, as in Core Text, because
    /// a sum of advances rounded to `f32` can land on the other side of a tab stop or the width,
    /// as observed against TextKit 2 on macOS 27.0.1 (2026-12-18).
    pub x_advance: f64,
    /// How far the glyph is drawn to the right of the pen, in points.
    pub x_offset: f32,
    /// How far the glyph is drawn above the baseline, in points.
    pub y_offset: f32,
    /// Whether a line break at the start of this glyph's cluster, which is a position in the
    /// text's logical order, can shape the text on either side of it differently, so that the text
    /// must be shaped again to break there. A set flag means that the glyphs can change, not that
    /// they do.
    pub unsafe_to_break: bool,
    /// Whether a change to the text on one side of the start of this glyph's cluster can change
    /// the glyphs on the other side, which HarfRust calls unsafe to concatenate. A clear flag
    /// alone does not make it safe to join glyphs from two shapings there. As in HarfBuzz, they
    /// join safely only where the glyph at the join has a clear flag in both shapings.
    pub unsafe_to_concat: bool,
}

/// Why text cannot be shaped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The range does not lie inside the text on character boundaries, a run start in the
    /// segment properties comes after the range's start or not on a character boundary, or the
    /// text is longer than a 32-bit byte offset can reach.
    InvalidRange,
    /// The point size is negative or not finite, or it scales a glyph's position past the
    /// largest `f32`.
    InvalidPointSize,
    /// The matrix is one that [`FontMatrix::is_supported`] rejects.
    InvalidMatrix,
    /// HarfRust could not shape the text with this font, such as when the font's lookups nest
    /// deeper or run longer than HarfRust allows, or give a glyph an id above 65,535, which the
    /// display list cannot hold.
    Shaping,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidRange => {
                "the range does not lie inside the text on character boundaries, a run start \
                 comes after it or off a character boundary, or the text is 4 GiB or longer"
            }
            Self::InvalidPointSize => {
                "the point size is negative or not finite, or too large for finite glyph positions"
            }
            Self::InvalidMatrix => "shaping does not support the font's matrix",
            Self::Shaping => "the text could not be shaped with this font",
        })
    }
}

impl std::error::Error for Error {}

/// Shapes the text in `range` of a paragraph's `text` with one font instance, and appends its
/// glyphs to `glyphs` in visual order.
///
/// `range` counts bytes of `text`, and it should start and end on grapheme cluster boundaries,
/// as every range in the layout does. A range that splits a cluster shapes each part on its own.
///
/// The text before and after the range is context, the way a line is shaped within its
/// paragraph, so an Arabic letter at the start of the range joins the letter before it. HarfRust
/// reads at most five characters of context on each side, as HarfBuzz does. A letter at the start
/// of the range therefore stays unjoined when five or more marks come before it, even though the
/// letter before those marks, shaped in its own range, still takes its joining form. A font with
/// an AAT `morx` table is shaped without context, as HarfBuzz shapes it, so in such a font that
/// letter stays unjoined.
///
/// The range's glyphs match the whole text's glyphs when each end of the range is an end of
/// `text` or the start of a cluster in the whole text's glyphs that is not
/// [unsafe to break](ShapedGlyph::unsafe_to_break), except where HarfRust leaves unmarked a
/// boundary that a rule of the font crosses. As in HarfBuzz, that happens to a rule that looks
/// past the five characters of context, such as the form of a Syriac alaph after a dalath and five
/// marks, and to a rule that spans more than 255 glyphs, such as Arabic joining across hundreds of
/// marks. It also happens to the dotted circle that HarfRust adds inside a sequence that Unicode
/// forbids, such as र् before इ with a zero-width space between them. HarfBuzz marks that circle
/// and the इ unsafe to break, but HarfRust does not, and Core Text adds no circle. HarfRust
/// reverses a run whose direction is not its script's own, such as Arabic under a left-to-right
/// override, but not the run's context, so the text before the run acts as the text after it.
///
/// Shaping leaves out two things that HarfBuzz does and Core Text does not. It adds no dotted
/// circle before a mark just because the mark starts the paragraph, and it leaves the digits
/// around a fraction slash, U+2044, as they are. A script's own rules can still add a dotted
/// circle, as they do before a Devanagari vowel sign that follows no consonant, where Core Text
/// adds one too.
///
/// Instead, as Core Text and TextKit 2 do, a nonspacing or enclosing mark that starts a line moves
/// right with its cluster until its ink starts at the pen, and the cluster's advance grows by how
/// far the mark's ink reaches left of the cluster's start, less the advances of the cluster's
/// glyphs after it. A spacing mark, such as the Tibetan visarga in Kokonor, keeps its advance after
/// the moved mark instead, so a cluster that holds one grows by the whole reach. An acute accent
/// before `a` in Arial at 17 points takes 3.15 points, and the line is 12.61 points wide.
///
/// Only a mark that comes first in `range`, after nothing but characters that shaping hides, moves,
/// and only when it starts a line. It starts a line when at most 255 characters that shaping hides,
/// and nothing else, come between it and either a character that ends a line, such as a line feed
/// or U+2028, or the start of its font run, which `properties` gives. The start of the font run
/// counts only when `properties` says that the text before the run does not end with a mark, as
/// [`TextBeforeFontRun`] works out, because Core Text keeps a mark in place after another mark.
/// For a font run that starts `text`, it counts only when `properties` says that the text starts
/// a line, so text shaped on its own, which starts no line, keeps such a mark in place. A
/// mark stays in place, too, when its style run, which `properties` also gives, starts at or after
/// that point and opens with the mark or with a hidden nonspacing mark other than a variation
/// selector, such as U+034F. The exception is a style run that starts `text` or follows a line
/// feed, a carriage return or U+2029, where TextKit 2 starts a paragraph. Core Text and TextKit 2
/// decide by these runs on macOS 27.0.1 (2026-12-17), as these lines in Arial and Arial Bold at 17
/// points show.
///
/// - In `a` followed by U+200B, U+0301 and `a` in bold, the bold font run starts at U+200B, so the
///   mark moves.
/// - In U+200B followed by U+0301 and `a` in bold, the bold style run opens with the mark, so the
///   mark stays in place.
/// - In `a` followed by U+200B, U+0301 and `a` in another color, the font run starts at the first
///   `a`, so the mark does not start a line and stays in place.
/// - In `1` and U+0301 followed by U+200B, U+0301 and `a` in bold, the bold font run follows the
///   first mark, so the second mark stays in place.
///
/// TextKit 2 looks at the first style run after the line's start rather than at the mark's own. So
/// when two style runs start among the hidden characters before the mark, as with U+200B, then
/// U+034F in another color, then U+200B and U+0301, TextKit 2 keeps the mark in place and the
/// layout moves it. When the font attaches the mark before a font run to its base, as Arial
/// attaches U+0301 to `a`, Core Text moves a mark that starts the run, and it does the same after
/// most marks of Indic scripts, such as U+093E or U+0941 after क in Kohinoor Devanagari. The layout
/// keeps the mark in place in both cases. After U+0085, TextKit 2 moves a mark that opens a style
/// run when the paragraph's direction is natural and the first letters before and after U+0085 run
/// in opposite directions, as in `a`, U+0085, U+0301 and א with the mark in another color. The
/// layout keeps the mark in place there.
///
/// A mark that starts a later line of `range` stays in place, and the glyphs from that line's start
/// to the mark are unsafe to break, so shaping from the line's start places it.
///
/// Shaping hides the default-ignorable characters, such as a zero-width space or a joiner, apart
/// from these, which it draws as HarfBuzz does.
///
/// - The Hangul fillers U+115F, U+1160, U+3164 and U+FFA0.
/// - The shorthand format controls from U+1BCA0 to U+1BCA3.
///
/// A variation selector that the font maps keeps a mark after it in place, though shaping hides it,
/// because Core Text draws its glyph there, as it does U+FE0E in Lucida Grande. So do U+034F,
/// U+200C and U+200D that the font maps when it has neither a `GSUB` nor a `morx` table, as in
/// Bodoni 72, where U+200B still lets the mark move.
///
/// Shaping still takes a hidden character as the mark's base, so a mark that keeps its advance
/// without a base, such as U+031B in Lucida Grande, loses it after a zero-width space, where Core
/// Text keeps it. A mark that the font positions against that character stays where the font puts
/// it. After a zero-width space in Georgia, shaping puts U+0323 at 12.92 points from the line's
/// start, where Core Text puts it at 5.49, as it does without the space. A hidden character in the
/// mark's cluster that the font's substitutions replace with a glyph of their own, which shaping
/// draws, moves with the mark. The ink that counts is that of the first mark in the text, even when
/// shaping puts another mark of the cluster first or attaches this mark to another, which moves the
/// cluster but does not widen it. When shaping decomposes the mark, as it does U+0340 before
/// another mark, the cluster moves until the decomposed glyph's ink starts at the pen, and the
/// advance grows by the ink of the glyph that the font maps the mark to, which Core Text draws. A
/// mark whose ink starts at or right of its origin does not move.
///
/// In a range of Thai, Lao, Khmer or one of the nine Indic scripts from Devanagari to Malayalam, no
/// mark moves whatever its own script, as in Core Text. A mark that the font's substitutions
/// replace or that the script's rules give a dotted circle as a base never moves, and neither does
/// a mark whose cluster holds visible text or the font's missing glyph, which would move into the
/// text after it.
///
/// In a right-to-left range, a mark moves only when visible text follows it within 255 characters
/// and before the next character that ends a line, as TextKit 2 leaves a right-to-left line that
/// holds only a mark zero points wide. TextKit 2 also ends the search where the mark's line ends,
/// and it moves a right-to-left mark that starts a line of a left-to-right paragraph whatever
/// follows it. The typesetter gives shaping the line's end and the paragraph's direction, which
/// `shape` does not see.
///
/// The search skips whitespace, control characters, marks and characters that shaping hides. It
/// does count a mark after whitespace as visible text, as TextKit 2 does, unless shaping hides the
/// mark. In Arial at 17 points, U+0591, U+202F and U+05B0 are 4.97 points wide, because U+05B0
/// moves U+0591. U+0591, U+202F and U+034F are 3.40 points wide, the width of U+202F alone,
/// because shaping hides U+034F. The search also skips a default-ignorable character that shaping
/// draws when the font does not map it, such as U+1BCA0 in Arial, which TextKit 2 does not count
/// either. It reads the font of `range` for that, even for a character after `range` in another
/// font, which `shape` does not see.
///
/// Core Text decides some cases by the font of the text after the mark, which `shape` does not see.
/// It moves a mark before Thai text in another font, which the layout keeps in place. After U+2028
/// and text in another script, or after U+061C, which Tahoma lacks, Core Text keeps some marks in
/// place in Tahoma, such as U+0488 after Latin text or U+0591 after Arabic text, and moves them in
/// Arial, while the layout moves them in both. The font's tables do not decide it, as Core Text
/// keeps those marks in place in Arial too when the font is created from the file's data rather
/// than by name.
///
/// For a right-to-left mark, Core Text also decides by the line's bidi levels, which `shape` does
/// not see either. A mark after U+202A U+200F stays in place before `a`, which the layout moves.
///
/// Core Text keeps marks without a base in the order of the text, while shaping sorts them by
/// combining class. Al Bayan thus forms no ligature of kasratan and shadda when sorting puts
/// fathatan between them, and the kasratan moves where Core Text's ligature stays. Shaping also
/// keeps an advance that Core Text drops for some marks, such as the cedilla in Cochin, so such a
/// mark that starts a line takes its overhang on top of that advance, and such a mark after it in
/// the cluster, such as U+0301 after U+0323, moves into the text after the cluster. Core Text also
/// places each later mark of the cluster by rules of its own, centering U+0323 under U+0301 but
/// putting U+0301 after U+0323, while the layout moves those marks with the first.
///
/// The glyphs of `range` up to and including the cluster of a nonspacing or enclosing mark that
/// starts it, after any characters that shaping hides, are always [unsafe to
/// concatenate](ShapedGlyph::unsafe_to_concat), because the text before the range decides where
/// they go. When that mark starts a right-to-left line, so are the glyphs of `range` after it up to
/// and including the character that decides whether it moves. When it moves, those of them after
/// its cluster are also [unsafe to break](ShapedGlyph::unsafe_to_break), because a line that ends
/// before that character keeps the mark in place. When it stays in place, so are the glyphs right
/// after a soft hyphen at or before that character, because a line that ends at the soft hyphen can
/// draw a hyphen, which moves the mark. When a nonspacing or enclosing mark follows a character
/// inside `range` that ends a line, after at most 255 characters that shaping hides, the glyphs
/// whose clusters start from that line's start up to and including the mark's cluster are also
/// [unsafe to break](ShapedGlyph::unsafe_to_break), because shaping from that line's start would
/// move the mark. After more hidden characters, the layout leaves the mark in place, which
/// TextKit 2 still moves. When shaping folds the line's start into the cluster of the character
/// that ends the line, breaking there splits that cluster, which needs shaping again anyway.
///
/// Apart from those rules, the glyphs of the characters that shaping hides at the start of `range`
/// are unsafe to concatenate when the first of them is itself a mark, such as a variation selector
/// or U+034F, and no visible mark follows them. The character before the range can take a
/// variation selector as its own, and shaping decomposes a character that a mark follows, as it
/// decomposes U+2126 into U+03A9 before U+034F. Such a hidden mark alone extends the flag no
/// further, even in a right-to-left range.
///
/// Each glyph's cluster counts bytes from the start of `text`, not of `range`. An empty range
/// appends nothing, and so can a range of characters that HarfRust hides, such as a zero-width
/// non-joiner in a font without a space glyph.
///
/// # Errors
///
/// Returns [`Error::InvalidRange`] when `range` does not lie inside `text` on character
/// boundaries, a run start in `properties` comes after the range's start or not on a character
/// boundary, or `text` is 4 GiB or longer, and [`Error::InvalidPointSize`] when the point size is
/// negative or not finite, or so large that a glyph's position is not finite. Returns
/// [`Error::InvalidMatrix`] when shaping does not support the font's matrix, and
/// [`Error::Shaping`] when HarfRust cannot shape the text with the font, such as when the font's
/// lookups go past HarfRust's limits. `glyphs` is unchanged after an error.
///
/// # Examples
///
/// A font with only a character map shapes each character to its glyph and gives it half an
/// em, because the font has no widths.
///
/// ```
/// use rork_markdown_layout::display_list::WritingDirection;
/// use rork_markdown_layout::font::{Font, TableData};
/// use rork_markdown_layout::shape::{FontInstance, SegmentProperties, shape};
///
/// let cmap = TableData::from_owner(vec![0_u8, 0, 0, 0]);
/// let font = Font::from_tables(move |tag| (&tag == b"cmap").then(|| cmap.clone()))?;
/// let instance = FontInstance::with_point_size(font, 20.0);
/// let properties = SegmentProperties {
///     direction: WritingDirection::LeftToRight,
///     script: *b"Latn",
///     language: Some("en"),
///     font_run_start: 0,
///     style_run_start: 0,
///     font_run_follows_mark: false,
///     text_starts_line: true,
/// };
/// let mut glyphs = Vec::new();
/// shape(&instance, "an apple", 3..8, &properties, &mut glyphs)?;
/// assert_eq!(glyphs.len(), 5);
/// assert_eq!(glyphs[0].cluster, 3);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn shape(
    instance: &FontInstance,
    text: &str,
    range: Range<usize>,
    properties: &SegmentProperties<'_>,
    glyphs: &mut Vec<ShapedGlyph>,
) -> Result<(), Error> {
    let line = LineProperties {
        paragraph_direction: properties.direction,
        line_start: None,
        line_end: None,
        hyphenated: false,
    };
    shape_line(instance, text, range, properties, &line, glyphs)
}

/// Shapes `range` of `text` as [`shape`] does, on the line that `line` describes.
///
/// A mark also starts a line when [`leading_mark`] finds it in the text from `line.line_start`,
/// as after a break between a space and the mark.
///
/// In a right-to-left range of a right-to-left paragraph, a mark that starts a line moves only
/// when visible text follows it on that line, which ends at `line.line_end`, or else at the next
/// character that ends a line. So U+0591 before U+05D0 in Arial at 17 points moves on a line 11.14
/// points wide, and stays in place on a line of its own, which a width of 10 points gives it. In a
/// left-to-right paragraph, a right-to-left mark that starts a line moves whatever follows it, as
/// in TextKit 2, so no glyph after it decides that.
///
/// A mark after whitespace counts as visible text even when it comes right after the line end, so
/// U+0591, U+202F and U+200B on a line that ends before U+05B0 still take 4.97 points. A character
/// that shaping hides between the line end and the mark keeps it from counting, as U+200D does. A
/// soft hyphen right before the line end counts as visible text when the line draws it as a
/// hyphen, though shaping leaves the hyphen's glyphs to the caller. So U+0591 and U+00AD before
/// U+05D0 take 1.57 points on a line 10 points wide, which the hyphen widens to 7.23, and 0 on a
/// line 7 points wide, where the hyphen does not fit.
///
/// TextKit 2 chooses where a line ends with the mark placed as the text after the line decides, and
/// the layout does the same by shaping without a line end until it has chosen one, unless the line
/// draws a hyphen at its end. When the character that decides it lies after `range`, no glyph of
/// `range` can say that a line end changes it, so the layout shapes the part of a line from such a
/// mark to the end of its range again with the line's end.
///
/// # Errors
///
/// Returns the errors of [`shape`], and [`Error::InvalidRange`] when the line end comes before the
/// end of `range`, or lies past `text` or off a character boundary.
pub(crate) fn shape_line(
    instance: &FontInstance,
    text: &str,
    range: Range<usize>,
    properties: &SegmentProperties<'_>,
    line: &LineProperties,
    glyphs: &mut Vec<ShapedGlyph>,
) -> Result<(), Error> {
    let shaped = text.get(range.clone()).ok_or(Error::InvalidRange)?;
    for run_start in [properties.font_run_start, properties.style_run_start] {
        if run_start > range.start || !text.is_char_boundary(run_start) {
            return Err(Error::InvalidRange);
        }
    }
    if let Some(line_end) = line.line_end
        && (line_end < range.end || !text.is_char_boundary(line_end))
    {
        return Err(Error::InvalidRange);
    }
    u32::try_from(text.len()).map_err(|_| Error::InvalidRange)?;
    if !instance.point_size.is_finite() || instance.point_size < 0.0 {
        return Err(Error::InvalidPointSize);
    }
    let matrix = instance.matrix;
    if !matrix.is_supported() {
        return Err(Error::InvalidMatrix);
    }
    let script = Script::from_iso15924_tag(Tag::new(&properties.script)).unwrap_or(Script::UNKNOWN);
    if shaped.is_empty() {
        return Ok(());
    }

    let character_map = CharacterMap(&instance.font);
    let units_per_em = instance.font.model().units_per_em().max(1);
    let font = ShaperFont::new(instance.font.model())
        .with_font_funcs(Some(&character_map))
        .with_scale(i32::from(units_per_em) * SUBUNITS);
    let mut features: Vec<Feature> = [b"frac", b"numr", b"dnom"]
        .map(|tag| Feature::new(Tag::new(tag), 0, ..))
        .into_iter()
        .chain(
            instance
                .features
                .iter()
                .filter(|setting| !IGNORED_FEATURES.contains(&setting.tag))
                .map(|setting| Feature::new(Tag::new(&setting.tag), u32::from(setting.value), ..)),
        )
        .collect();
    let input = Input {
        text,
        range,
        properties,
        script,
    };
    let shaped = shape_buffer(&font, &input, instance.point_size, &features)?;
    let unpositioned = if matrix.c == 0.0 {
        None
    } else {
        let font = ShaperFont::new(
            instance
                .font
                .unpositioned()
                .unwrap_or_else(|| instance.font.model()),
        )
        .with_font_funcs(Some(&character_map))
        .with_scale(i32::from(units_per_em) * SUBUNITS);
        features.push(Feature::new(Tag::new(b"kern"), 0, ..));
        Some(shape_buffer(&font, &input, instance.point_size, &features)?).filter(|unpositioned| {
            unpositioned.glyph_infos().len() == shaped.glyph_infos().len()
                && unpositioned
                    .glyph_infos()
                    .iter()
                    .zip(shaped.glyph_infos())
                    .all(|(plain, shaped)| plain.glyph_id == shaped.glyph_id)
        })
    };
    let start = glyphs.len();
    let placement = Placement::of(instance, properties.direction);
    let appended = placement.place(&shaped, unpositioned.as_ref(), glyphs);
    if appended.is_err() {
        glyphs.truncate(start);
        return appended;
    }
    if properties.direction == WritingDirection::LeftToRight
        && !give_kerning_to_first_glyph(&instance.font, text, &mut glyphs[start..])
    {
        glyphs.truncate(start);
        return Err(Error::InvalidPointSize);
    }
    mark_inner_line_starts(
        &instance.font,
        text,
        input.range.clone(),
        &mut glyphs[start..],
    );
    mark_leading_cluster(
        instance,
        text,
        input.range,
        (properties, line),
        keeps_leading_marks(script),
        glyphs,
        start,
    )
}

/// The features that Core Text ignores in horizontal text even when a setting turns them on, which
/// are `falt` and the features for vertical text only apart from `vchw` and `vrtr`, as the checks
/// in `docs/TextEngineMeasurements.md` record for the iOS 27.2 simulator on 2026-12-17.
const IGNORED_FEATURES: [[u8; 4]; 8] = [
    *b"falt", *b"valt", *b"vert", *b"vhal", *b"vkna", *b"vkrn", *b"vpal", *b"vrt2",
];

/// The text that one call to [`shape`] shapes, with what HarfRust needs to know about it.
struct Input<'a> {
    text: &'a str,
    range: Range<usize>,
    properties: &'a SegmentProperties<'a>,
    script: Script,
}

/// Shapes `input` with `font` at `point_size` points and with `features`, and returns the buffer
/// that holds the glyphs.
///
/// # Errors
///
/// [`Error::InvalidRange`] when an offset in the text does not fit in 32 bits, and
/// [`Error::Shaping`] when HarfRust cannot shape the text.
fn shape_buffer(
    font: &ShaperFont<'_, '_>,
    input: &Input<'_>,
    point_size: f32,
    features: &[Feature],
) -> Result<Buffer, Error> {
    let Input {
        text,
        range,
        properties,
        script,
    } = input;
    let base = u32::try_from(range.start).map_err(|_| Error::InvalidRange)?;
    let mut buffer = Buffer::new();
    for (offset, character) in text[range.clone()].char_indices() {
        let offset = u32::try_from(offset).map_err(|_| Error::InvalidRange)?;
        buffer.push(u32::from(character), base + offset);
    }
    buffer.set_pre_context(&text[..range.start]);
    buffer.set_post_context(&text[range.end..]);
    buffer.set_direction(match properties.direction {
        WritingDirection::LeftToRight => Direction::LeftToRight,
        WritingDirection::RightToLeft => Direction::RightToLeft,
    });
    buffer.set_script(Some(*script));
    buffer.set_language(
        properties
            .language
            .and_then(|tag| Language::from_str(tag).ok()),
    );
    buffer.set_flags(BufferFlags::PRODUCE_UNSAFE_TO_CONCAT);
    let options = ShapeOptions::new()
        .point_size(Some(point_size))
        .features(features);
    harfrust::shape(font, &mut buffer, options).map_err(|_| Error::Shaping)?;
    if !buffer.allocation_successful() {
        return Err(Error::Shaping);
    }
    Ok(buffer)
}

/// How [`shape`] turns HarfRust's positions into points after the font's matrix.
struct Placement {
    matrix: FontMatrix,
    /// Points to a font unit.
    scale: f64,
    /// The subunits that each advance with a width grows by.
    tracking: i32,
    /// The drawn size in points and the subunits to an em, when each advance rounds to a whole
    /// point.
    whole_points: Option<(f64, f64)>,
    direction: WritingDirection,
}

impl Placement {
    /// Returns how the glyphs that `instance` shapes in `direction` take their places.
    fn of(instance: &FontInstance, direction: WritingDirection) -> Self {
        let units_per_em = instance.font.model().units_per_em().max(1);
        let drawn_size = instance.drawn_size();
        Self {
            matrix: instance.matrix,
            scale: drawn_size / f64::from(units_per_em),
            tracking: instance.emoji_tracking() * SUBUNITS,
            whole_points: instance
                .enlarges_small_emoji
                .then(|| (drawn_size, f64::from(units_per_em) * f64::from(SUBUNITS))),
            direction,
        }
    }

    /// Appends the glyphs of `shaped` to `glyphs`, from their positions with every feature and,
    /// in `unpositioned`, without what the font's `GPOS` and `kerx` tables add and with kerning
    /// off.
    ///
    /// As Core Text places glyphs, an advance and an offset along the baseline scale by a, and
    /// what those tables and kerning add to them scales by a + c. A mark that one of the tables
    /// attaches to a base in its cluster keeps its distance from the base's origin scaled by
    /// a + c. An offset
    /// across the baseline scales by d. `unpositioned` is `None` when the matrix does not slant,
    /// or when its glyphs differ, and then every position scales by a.
    ///
    /// On a face whose emoji Core Text enlarges, a glyph with an advance that HarfRust offsets
    /// back over the glyph before it in its cluster starts at that glyph's origin instead, and the
    /// glyph before it gives up the advance that the offset took back. Core Text places the two
    /// people of `"\u{1FAF1}\u{1F3FB}\u{200D}\u{1FAF2}\u{1F3FE}"` so, and the pair then advances
    /// and takes the tracking once (macOS 27.0.1, 2026-12-18). In a right-to-left run, whose
    /// glyphs come in visual order, HarfRust 0.16.2 offsets the first of the two forward over the
    /// second instead, so that glyph starts at its own origin and gives up the advance that its
    /// offset adds.
    ///
    /// # Errors
    ///
    /// [`Error::Shaping`] when a glyph's id does not fit in 16 bits, and
    /// [`Error::InvalidPointSize`] when an advance or an offset is not finite. `glyphs` can hold
    /// some of the glyphs after an error.
    fn place(
        &self,
        shaped: &Buffer,
        unpositioned: Option<&Buffer>,
        glyphs: &mut Vec<ShapedGlyph>,
    ) -> Result<(), Error> {
        let FontMatrix { a, c, d, .. } = self.matrix;
        let infos = shaped.glyph_infos();
        let positions = shaped.glyph_positions();
        let plain_positions = unpositioned.map_or(positions, Buffer::glyph_positions);
        let overlay = |index: usize| {
            let position = positions.get(index)?;
            let neighbor = match position.x_offset.signum() {
                -1 => index.checked_sub(1)?,
                1 => index + 1,
                _ => return None,
            };
            let overlaid = self.whole_points.is_some()
                && position.x_advance != 0
                && infos.get(neighbor)?.cluster == infos[index].cluster;
            overlaid.then_some(position.x_offset)
        };
        let start = glyphs.len();
        for (index, ((info, position), plain)) in
            infos.iter().zip(positions).zip(plain_positions).enumerate()
        {
            let tracked = |advance: i32| {
                if advance == 0 {
                    0
                } else {
                    advance.saturating_add(self.tracking)
                }
            };
            let back = overlay(index + 1).filter(|&offset| offset < 0);
            let forward = overlay(index).filter(|&offset| offset > 0);
            let given_up = back.unwrap_or(0).saturating_sub(forward.unwrap_or(0));
            let (advance, plain_advance) = (
                tracked(position.x_advance.saturating_add(given_up)),
                tracked(plain.x_advance.saturating_add(given_up)),
            );
            let (x, plain_x) = if overlay(index).is_some() {
                (0.0, 0.0)
            } else {
                (
                    narrow(self.points(position.x_offset)),
                    narrow(self.points(plain.x_offset)),
                )
            };
            let x_advance = if let Some((drawn_size, subunits_per_em)) = self.whole_points {
                let subunits = f64::from(a).mul_add(
                    f64::from(plain_advance),
                    f64::from(a + c) * (f64::from(advance) - f64::from(plain_advance)),
                );
                (drawn_size * subunits / subunits_per_em).round()
            } else {
                let (advance, plain_advance) = (self.points(advance), self.points(plain_advance));
                f64::from(a).mul_add(plain_advance, f64::from(a + c) * (advance - plain_advance))
            };
            glyphs.push(ShapedGlyph {
                id: u16::try_from(info.glyph_id).map_err(|_| Error::Shaping)?,
                cluster: info.cluster,
                x_advance,
                x_offset: a.mul_add(plain_x, (a + c) * (x - plain_x)),
                y_offset: d * narrow(self.points(position.y_offset)),
                unsafe_to_break: info.unsafe_to_break(),
                unsafe_to_concat: info.unsafe_to_concat(),
            });
        }
        let placed = &mut glyphs[start..];
        if unpositioned.is_some() && self.direction == WritingDirection::LeftToRight {
            self.attach_marks(infos, positions, plain_positions, placed);
        }
        let finite = placed.iter().all(|glyph| {
            narrow(glyph.x_advance).is_finite()
                && glyph.x_offset.is_finite()
                && glyph.y_offset.is_finite()
        });
        if finite {
            Ok(())
        } else {
            Err(Error::InvalidPointSize)
        }
    }

    /// Moves each mark that positioning attached to a base in its cluster to the base's origin
    /// plus the mark's distance from it, scaled by a + c, in left-to-right text.
    ///
    /// A mark's base is the nearest glyph before it in its cluster that has an advance without
    /// positioning. The distances add up only the advances between the base and the mark, so the
    /// text before the cluster does not change them. Right-to-left text needs no move, because a
    /// mark there comes before its base and starts at the base's origin.
    fn attach_marks(
        &self,
        infos: &[GlyphInfo],
        positions: &[GlyphPosition],
        plain: &[GlyphPosition],
        placed: &mut [ShapedGlyph],
    ) {
        let slant = self.matrix.a + self.matrix.c;
        let mut base: Option<(usize, i32, f64)> = None;
        for index in 0..placed.len() {
            let (position, plain) = (&positions[index], &plain[index]);
            if base.is_some_and(|(start, ..)| infos[start].cluster != infos[index].cluster) {
                base = None;
            }
            if plain.x_advance != 0 {
                base = Some((index, position.x_advance, placed[index].x_advance));
                continue;
            }
            let Some((start, pen, placed_pen)) = base.as_mut() else {
                continue;
            };
            if position.x_offset != plain.x_offset || position.y_offset != plain.y_offset {
                let distance = pen
                    .saturating_add(position.x_offset)
                    .saturating_sub(positions[*start].x_offset);
                placed[index].x_offset = narrow(
                    f64::from(slant)
                        .mul_add(self.points(distance), f64::from(placed[*start].x_offset))
                        - *placed_pen,
                );
            }
            *pen = pen.saturating_add(position.x_advance);
            *placed_pen += placed[index].x_advance;
        }
    }

    /// Converts a distance in subunits, [`SUBUNITS`] to a font unit, to points.
    fn points(&self, subunits: i32) -> f64 {
        points(subunits, self.scale)
    }
}

/// Moves the part of each kerning adjustment that HarfRust gives the second glyph of a pair in
/// left-to-right `text`, as an offset and the same change to its advance, onto the first glyph's
/// advance, where Core Text puts the whole adjustment. Every glyph still draws where it did, so
/// only a line that ends between the two glyphs measures differently, as in Core Text. Returns
/// false when an advance or an offset stops being finite.
///
/// The move happens only in a font where [`Font::offsets_only_from_kern_table`] holds, so that
/// such an offset on a glyph that starts a cluster comes from kerning. The first glyph of the pair
/// is the glyph of the last cluster before that has one glyph with an advance, as long as every
/// cluster between them is one that kerning passes over. Kerning passes over a cluster whose
/// glyphs shaping hid and whose characters all [`passes_kerning`]. HarfRust hides a character by
/// drawing it as the font's glyph for a space with no advance, and it hides none that a
/// substitution has replaced (harfrust 0.16.2, read 2026-12-18). Any other cluster leaves
/// the adjustment split, as a cluster where a mark follows the glyph does, because Core Text does
/// not kern across a mark.
fn give_kerning_to_first_glyph(font: &Font, text: &str, glyphs: &mut [ShapedGlyph]) -> bool {
    let kerned = |glyph: &ShapedGlyph| glyph.x_advance != 0.0 && glyph.x_offset != 0.0;
    let starts_kerned =
        |pair: &[ShapedGlyph]| pair[0].cluster != pair[1].cluster && kerned(&pair[1]);
    if !glyphs.windows(2).any(starts_kerned) || !font.offsets_only_from_kern_table() {
        return true;
    }
    let hidden = font.glyph(' ');
    let mut before: Option<usize> = None;
    let mut start = 0;
    while start < glyphs.len() {
        let end = (start + 1..glyphs.len())
            .find(|&end| glyphs[end].cluster != glyphs[start].cluster)
            .unwrap_or(glyphs.len());
        if let Some(first) = before
            && kerned(&glyphs[start])
        {
            let shift = glyphs[start].x_offset;
            glyphs[first].x_advance += f64::from(shift);
            for glyph in &mut glyphs[first + 1..start] {
                glyph.x_offset -= shift;
            }
            glyphs[start].x_advance -= f64::from(shift);
            glyphs[start].x_offset = 0.0;
        }
        let Some(next) = glyphs.get(end) else {
            break;
        };
        let characters = usize::try_from(glyphs[start].cluster)
            .ok()
            .zip(usize::try_from(next.cluster).ok())
            .and_then(|(cluster, next)| text.get(cluster..next))
            .unwrap_or_default();
        let passed_over = glyphs[start..end]
            .iter()
            .all(|glyph| Some(glyph.id) == hidden && glyph.x_advance == 0.0)
            && characters.chars().all(passes_kerning);
        if !passed_over {
            before = (end == start + 1 && glyphs[start].x_advance != 0.0).then_some(start);
        }
        start = end;
    }
    glyphs
        .iter()
        .all(|glyph| narrow(glyph.x_advance).is_finite() && glyph.x_offset.is_finite())
}

/// Returns whether Core Text kerns the glyphs on either side of `character` as a pair, which it
/// does for a character that shaping hides, apart from U+200C, U+200D, U+034F and U+FE0F. Times New
/// Roman showed this on macOS 27.0.1 (2026-12-18) between L and a space for U+00AD, U+200B, U+2060,
/// U+2061 and U+FEFF, which it kerned across, and for U+200C, U+200D, U+034F, U+FE0F and U+0301,
/// which it did not.
fn passes_kerning(character: char) -> bool {
    shaping_hides(character)
        && !matches!(character, '\u{200C}' | '\u{200D}' | '\u{034F}' | '\u{FE0F}')
}

/// Whether Core Text keeps a mark that starts a line in place when the mark is shaped with text
/// of `script` after it.
///
/// These are the scripts where Core Text and TextKit 2 were seen to keep such a mark in place.
fn keeps_leading_marks(script: Script) -> bool {
    matches!(
        script,
        Script::DEVANAGARI
            | Script::BENGALI
            | Script::GURMUKHI
            | Script::GUJARATI
            | Script::ORIYA
            | Script::TAMIL
            | Script::TELUGU
            | Script::KANNADA
            | Script::MALAYALAM
            | Script::THAI
            | Script::LAO
            | Script::KHMER
    )
}

/// Marks the glyphs of `range` that shaping appended to `glyphs` from `start` as unsafe to
/// concatenate up to and including the cluster of the mark that starts the range after characters
/// that [`shaping_hides`], or up to the first other character when the range starts with a mark
/// that shaping hides, and moves the cluster of the mark that [`leading_mark`] finds as
/// [`place_leading_mark`] describes when that mark starts a line and `keeps` is not set. In a
/// right-to-left range of a right-to-left paragraph, it moves only when [`visible_text_follows`]
/// the mark on its line, and [`mark_deciding_glyphs`] marks the glyphs that decide it.
fn mark_leading_cluster(
    instance: &FontInstance,
    text: &str,
    range: Range<usize>,
    (properties, line): (&SegmentProperties<'_>, &LineProperties),
    keeps: bool,
    glyphs: &mut Vec<ShapedGlyph>,
    start: usize,
) -> Result<(), Error> {
    let base = range.start;
    let font = &instance.font;
    let direction = properties.direction;
    let shaped = &text[range.clone()];
    let starts_with_mark = shaped.chars().next().is_some_and(is_mark);
    let prefix_end = match shaped
        .char_indices()
        .find(|&(_, character)| !shaping_hides(character))
    {
        Some((offset, character)) if is_mark(character) => offset + character.len_utf8(),
        None => shaped.len(),
        _ if !starts_with_mark => 0,
        Some((offset, _)) => offset,
    };
    let prefix_end = u32::try_from(base + prefix_end).map_err(|_| Error::InvalidRange)?;
    for glyph in &mut glyphs[start..] {
        if glyph.cluster < prefix_end {
            glyph.unsafe_to_concat = true;
        }
    }
    let Some((offset, mark, hidden)) = leading_mark(font, shaped) else {
        return Ok(());
    };
    let mark_offset = base + offset;
    let style_start = properties.style_run_start;
    let starts_line =
        line_start(font, text, (properties, line), base, hidden).is_some_and(|line_start| {
            line_start > style_start
                || starts_paragraph(text, style_start)
                || !text[style_start..].chars().next().is_some_and(|first| {
                    is_mark(first) && !CodePointSetData::new::<VariationSelector>().contains(first)
                })
        });
    let mark_cluster = u32::try_from(mark_offset).map_err(|_| Error::InvalidRange)?;
    let leading = &mut glyphs[start..];
    let cluster_start = leading
        .iter()
        .map(|glyph| glyph.cluster)
        .filter(|&cluster| cluster <= mark_cluster)
        .max()
        .unwrap_or(mark_cluster);
    let end = leading
        .iter()
        .map(|glyph| glyph.cluster)
        .filter(|&cluster| cluster > cluster_start)
        .min()
        .map_or(range.end, |next| next as usize);
    let first = leading
        .iter()
        .position(|glyph| glyph.cluster == cluster_start);
    let count = first.map_or(0, |first| {
        leading[first..]
            .iter()
            .take_while(|glyph| glyph.cluster == cluster_start)
            .count()
    });
    let moves = starts_line
        && !keeps
        && match (direction, line.paragraph_direction) {
            (WritingDirection::LeftToRight, _) | (_, WritingDirection::LeftToRight) => true,
            (WritingDirection::RightToLeft, WritingDirection::RightToLeft) => {
                let decision = visible_text_follows(
                    font,
                    text,
                    mark_offset + mark.len_utf8(),
                    line.line_end,
                    line.hyphenated,
                );
                mark_deciding_glyphs(leading, text, cluster_start, decision);
                decision.0
            }
        };
    for glyph in leading.iter_mut() {
        if glyph.cluster <= cluster_start {
            glyph.unsafe_to_concat = true;
        }
    }
    let cluster = &mut leading[first.unwrap_or(0)..][..count];
    if moves {
        let cluster_offset = usize::try_from(cluster_start).map_err(|_| Error::InvalidRange)?;
        let before_mark = text[cluster_offset..mark_offset].chars().count();
        let source = &text[cluster_offset..end];
        place_leading_mark(instance, cluster, source, before_mark, direction);
    }
    if cluster
        .iter()
        .any(|glyph| !(narrow(glyph.x_advance).is_finite() && glyph.x_offset.is_finite()))
    {
        glyphs.truncate(start);
        return Err(Error::InvalidPointSize);
    }
    Ok(())
}

/// Marks the glyphs of `glyphs` whose clusters start at or before byte `decided_by` of `text`,
/// which holds the character that decided whether a mark that starts a right-to-left line `moves`,
/// as unsafe to concatenate. Of the glyphs after the mark's cluster, which starts at
/// `cluster_start`, it marks each one before which a line end would change that decision as unsafe
/// to break. When the mark moves, those are all of them up to `decided_by`. When it stays in place,
/// those are the ones right after a soft hyphen at or before `decided_by`, because a line that ends
/// at the soft hyphen can draw a hyphen, which moves the mark.
fn mark_deciding_glyphs(
    glyphs: &mut [ShapedGlyph],
    text: &str,
    cluster_start: u32,
    (moves, decided_by): (bool, usize),
) {
    for glyph in glyphs {
        let cluster = usize::try_from(glyph.cluster).unwrap_or(usize::MAX);
        if cluster <= decided_by {
            glyph.unsafe_to_concat = true;
        }
        let changes_decision = if moves {
            cluster <= decided_by
        } else {
            cluster <= decided_by + SOFT_HYPHEN.len_utf8()
                && text
                    .get(..cluster)
                    .is_some_and(|before| before.ends_with(SOFT_HYPHEN))
        };
        glyph.unsafe_to_break |= glyph.cluster > cluster_start && changes_decision;
    }
}

/// How many characters after a mark that starts a right-to-left line [`visible_text_follows`]
/// reads at most, so that shaping a range costs no more than its own length.
pub(crate) const VISIBLE_TEXT_REACH: usize = 255;

/// How many characters that [`shaping_hides`] can come before a mark that starts a line. Shaping a
/// range skips at most that many before it and reads one more to find where the line starts, so
/// the range's start does not change whether the mark starts a line.
const HIDDEN_REACH: usize = 255;

/// Returns whether shaping hides `character`, which holds for the default-ignorable characters
/// apart from the Hangul fillers and the shorthand format controls, as [`shape`] describes.
pub(crate) fn shaping_hides(character: char) -> bool {
    CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(character)
        && !matches!(
            character,
            '\u{115F}' | '\u{1160}' | '\u{3164}' | '\u{FFA0}' | '\u{1BCA0}'..='\u{1BCA3}'
        )
}

/// Returns whether `character` leaves a mark after it at the start of a line. That holds for the
/// characters that [`shaping_hides`], apart from two kinds that `font` maps, whose glyphs Core
/// Text draws and so keeps the mark in place. These are a variation selector, and U+034F, U+200C
/// or U+200D in a font with neither a `GSUB` nor a `morx` table.
fn hidden_before_mark(font: &Font, character: char) -> bool {
    shaping_hides(character)
        && !((CodePointSetData::new::<VariationSelector>().contains(character)
            || (matches!(character, '\u{034F}' | '\u{200C}' | '\u{200D}')
                && !substitutes_glyphs(font)))
            && font.glyph(character).is_some())
}

/// Returns whether `font` has a `GSUB` or a `morx` table.
fn substitutes_glyphs(font: &Font) -> bool {
    let tables = font.model().tables();
    tables.gsub().is_ok() || tables.morx().is_ok()
}

/// Returns the byte offset in `text` of a nonspacing or enclosing mark that follows nothing but
/// characters that are [`hidden_before_mark`] in `font`, at most [`HIDDEN_REACH`] of them, with
/// the mark and how many such characters come before it. A mark that [`shaping_hides`], such as a
/// variation selector that the font maps, ends the search and is no such mark.
pub(crate) fn leading_mark(font: &Font, text: &str) -> Option<(usize, char, usize)> {
    let (hidden, (offset, character)) = text
        .char_indices()
        .take(HIDDEN_REACH + 1)
        .enumerate()
        .find(|&(_, (_, character))| !hidden_before_mark(font, character))?;
    (is_mark(character) && !shaping_hides(character)).then_some((offset, character, hidden))
}

/// Returns whether `character` is a nonspacing or enclosing mark.
fn is_mark(character: char) -> bool {
    matches!(
        CodePointMapData::<GeneralCategory>::new().get(character),
        GeneralCategory::NonspacingMark | GeneralCategory::EnclosingMark
    )
}

/// Marks the glyphs from each line start inside `range` up to and including the cluster of a mark
/// that [`leading_mark`] finds there in `font`, within [`HIDDEN_REACH`], as unsafe to break and to
/// concatenate. Shaping gives `glyphs` clusters that only grow or only shrink, so one walk over
/// them in the order of their clusters visits the line starts in order.
fn mark_inner_line_starts(
    font: &Font,
    text: &str,
    range: Range<usize>,
    glyphs: &mut [ShapedGlyph],
) {
    let shaped = &text[range.clone()];
    let mut starts = Vec::new();
    let mut characters = shaped.char_indices().peekable();
    while let Some((_, character)) = characters.next() {
        let Some(&(line_start, next)) = characters.peek() else {
            break;
        };
        if !ends_line(character, Some(next)) {
            continue;
        }
        let Some((offset, _, _)) = leading_mark(font, &shaped[line_start..]) else {
            continue;
        };
        let first = u32::try_from(range.start + line_start).unwrap_or(u32::MAX);
        let last = u32::try_from(range.start + line_start + offset).unwrap_or(u32::MAX);
        starts.push((first, last));
    }
    if starts.is_empty() {
        return;
    }
    let mut next = 0;
    let mut mark = |glyph: &mut ShapedGlyph| {
        while starts
            .get(next)
            .is_some_and(|&(_, last)| last < glyph.cluster)
        {
            next += 1;
        }
        if starts
            .get(next)
            .is_some_and(|&(first, _)| first <= glyph.cluster)
        {
            glyph.unsafe_to_break = true;
            glyph.unsafe_to_concat = true;
        }
    };
    let growing = glyphs
        .first()
        .zip(glyphs.last())
        .is_none_or(|(first, last)| first.cluster <= last.cluster);
    if growing {
        glyphs.iter_mut().for_each(&mut mark);
    } else {
        glyphs.iter_mut().rev().for_each(&mut mark);
    }
}

/// Returns the byte offset in `text` where the line of a mark that follows byte `base` starts for
/// [`shape`]. The search goes back from `base` to the start of the mark's font run, which
/// `properties` gives, and no further, so it does not see a start of `line` before that. It stops
/// at the start of `line` or at the end of a character that ends a line, whichever it meets first,
/// and else at the font run's start. Only characters that are [`hidden_before_mark`] in `font` may
/// come between that point and `base`, at most [`HIDDEN_REACH`] together with the `hidden` ones
/// after `base`, or else this returns `None`. The font run's start counts when the line starts
/// there or the text before it does not end with a mark's glyph, or, for a font run that starts
/// `text`, when `properties` says that the text starts a line.
fn line_start(
    font: &Font,
    text: &str,
    (properties, line): (&SegmentProperties<'_>, &LineProperties),
    base: usize,
    hidden: usize,
) -> Option<usize> {
    let font_run_start = properties.font_run_start;
    let mut after = None;
    let mut count = hidden;
    for (offset, character) in text[font_run_start..base].char_indices().rev() {
        let end = font_run_start + offset + character.len_utf8();
        if line.line_start == Some(end) {
            return Some(end);
        }
        if !hidden_before_mark(font, character) {
            return ends_line(character, after).then_some(end);
        }
        count += 1;
        if count > HIDDEN_REACH {
            return None;
        }
        after = Some(character);
    }
    let counts = if line.line_start == Some(font_run_start) {
        true
    } else if font_run_start == 0 {
        properties.text_starts_line
    } else {
        !properties.font_run_follows_mark
    };
    counts.then_some(font_run_start)
}

/// How the text before a font run ends, which decides
/// [`SegmentProperties::font_run_follows_mark`]. Core Text keeps a mark that starts a font run in
/// place when the text before the run ends with a mark, after the characters that shaping hides
/// and Core Text does not draw, as [`shape`] describes, and moves it after any other character.
///
/// These lines show the rule on macOS 27.0.1 (2026-12-17), with U+200B, U+0301 and `a` in Arial
/// Bold at 17 points after text in Arial at 17 points. After `1` and U+0301, the whole line is
/// 18.91 points wide, and after `1` alone 22.42, because the mark moves. The mark stays in place
/// after `1` and U+0301 in Verdana, whose `GDEF` table classes the acute's glyph as a base, after
/// U+0F40 and the spacing mark U+0F7F in Arial Unicode MS, and after `1` and U+FE0E in Lucida
/// Grande, which maps U+FE0E. It moves after the same text in Arial, which does not map U+FE0E, and
/// after the letter U+02CA in Tahoma, whose `GDEF` table classes its glyph as a mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextBeforeFontRun {
    hidden: usize,
    ends_with_mark: bool,
}

impl TextBeforeFontRun {
    /// Creates the state of empty text, for [`TextBeforeFontRun::push_run`] to add font runs to.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `text`, which `font` draws, to the end of the text. Adding each font run in turn
    /// costs no more than the text's length in all, because this reads `text` from its end and
    /// stops at the first character that shaping does not hide, or after 256 that it does.
    pub fn push_run(&mut self, font: &Font, text: &str) {
        for (count, character) in text.chars().rev().enumerate() {
            if !hidden_before_mark(font, character) {
                *self = Self {
                    hidden: count,
                    ends_with_mark: GeneralCategoryGroup::Mark
                        .contains(CodePointMapData::<GeneralCategory>::new().get(character)),
                };
                return;
            }
            if count >= HIDDEN_REACH {
                self.hidden = HIDDEN_REACH + 1;
                return;
            }
        }
        self.hidden = (self.hidden + text.chars().count()).min(HIDDEN_REACH + 1);
    }

    /// Returns whether a mark that starts the next font run stays in place. That holds when the
    /// text ends with a mark and at most 255 characters that shaping hides, or with more than 255
    /// such characters, after which no mark starts a line.
    #[must_use]
    pub fn ends_with_mark(&self) -> bool {
        self.hidden > HIDDEN_REACH || self.ends_with_mark
    }
}

/// Returns whether byte `offset` of `text` starts a paragraph, as the start of the text or after a
/// line feed, a carriage return or U+2029, where TextKit 2 starts one.
fn starts_paragraph(text: &str, offset: usize) -> bool {
    offset == 0 || text[..offset].ends_with(['\n', '\r', '\u{2029}'])
}

/// The soft hyphen, which a line that breaks right after it draws as a hyphen.
const SOFT_HYPHEN: char = '\u{AD}';

/// Returns the offset in `text` of the last character that can decide whether a right-to-left
/// mark that ends at byte `mark_end` and starts a line of a right-to-left paragraph moves, which
/// is where [`visible_text_follows`] stops without a line end. A line end at or before that
/// character can change the decision, and so can a line end right after a soft hyphen at or
/// before it when the line draws the hyphen. No other line end can.
pub(crate) fn line_end_reach(font: &Font, text: &str, mark_end: usize) -> usize {
    visible_text_follows(font, text, mark_end, None, false).1
}

/// Returns whether visible text starts at or after byte `offset` of `text`, within
/// [`VISIBLE_TEXT_REACH`] characters, before a mandatory line break and before `line_end` when
/// there is one, with the offset of the last character read to decide it.
///
/// Visible text is any character that [`is_visible`] accepts in `font`, and a mark after
/// whitespace that shaping does not hide, which TextKit 2 counts as visible even when it comes
/// right after the line end. So is a soft hyphen right before `line_end` when the line is
/// `hyphenated`, which draws it as a hyphen.
fn visible_text_follows(
    font: &Font,
    text: &str,
    offset: usize,
    line_end: Option<usize>,
    hyphenated: bool,
) -> (bool, usize) {
    let hyphen_end = line_end.filter(|_| hyphenated);
    let line_end = line_end.unwrap_or(text.len());
    let mut last = offset;
    let mut after_whitespace = false;
    let mut characters = text[offset..].char_indices().peekable();
    for _ in 0..VISIBLE_TEXT_REACH {
        let Some((index, character)) = characters.next() else {
            break;
        };
        last = offset + index;
        let mark = GeneralCategoryGroup::Mark
            .contains(CodePointMapData::<GeneralCategory>::new().get(character))
            && !shaping_hides(character);
        if last >= line_end {
            return (after_whitespace && mark, last);
        }
        let next = characters.peek().map(|&(_, next)| next);
        if ends_line(character, next) {
            return (false, last);
        }
        let hyphen = character == SOFT_HYPHEN && hyphen_end == Some(last + SOFT_HYPHEN.len_utf8());
        if is_visible(font, character) || (after_whitespace && mark) || hyphen {
            return (true, last);
        }
        after_whitespace |= CodePointSetData::new::<WhiteSpace>().contains(character);
    }
    (false, last)
}

/// Returns whether `character` is visible text. Whitespace, control characters, marks and the
/// characters that [`shaping_hides`] are not. Nor is a default-ignorable character that shaping
/// draws when `font` does not map it, because TextKit 2 does not draw it either.
fn is_visible(font: &Font, character: char) -> bool {
    let category = CodePointMapData::<GeneralCategory>::new().get(character);
    !(CodePointSetData::new::<WhiteSpace>().contains(character)
        || shaping_hides(character)
        || (CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(character)
            && font.glyph(character).is_none())
        || category == GeneralCategory::Control
        || GeneralCategoryGroup::Mark.contains(category))
}

/// Moves the glyphs of `cluster`, which are in visual order, right until the ink of the first
/// mark's glyph starts at the pen, and adds to the advance of the cluster's last glyph how far the
/// ink of the glyph that the font maps the mark to would reach left of the cluster's start without
/// the offset that shaping gave the glyph.
///
/// The distance that the glyphs move counts that offset, such as from attaching the glyph to
/// another mark, and the advances of the glyphs before it. The advance grows only by the part of
/// that reach that the advances of the cluster's glyphs after it leave, as Core Text and TextKit 2
/// measure it, unless `source` holds a spacing mark, whose advance Core Text keeps after the moved
/// mark.
///
/// The mark is the character of `source`, the cluster's text, after the first `hidden` ones, which
/// shaping hides and which are there because shaping folds them into the mark's cluster. Shaping
/// normalizes the mark in the context of those characters too. Shaping can put the cluster's
/// marks in another order than the text's, so the glyph of the mark is looked for in the cluster,
/// and the first one in logical order counts. Shaping can also decompose the mark, so the glyph
/// looked for is the first that [`nominal_glyphs`] gives it. Core Text draws the glyph that the
/// font maps the mark to instead, so the advance follows that glyph's ink. Nothing moves when the
/// cluster holds a different number of such glyphs than [`nominal_glyphs`] gives the mark and the
/// characters after it, as when the font's substitutions replaced the mark and the first such glyph
/// left comes from a later copy. Nothing moves either when the cluster holds a dotted circle that
/// the script's rules added as a base for the mark, the font's missing glyph, or visible text, as
/// when shaping a run of right-to-left script in the other direction put the mark after the next
/// character and merged their clusters.
fn place_leading_mark(
    instance: &FontInstance,
    cluster: &mut [ShapedGlyph],
    source: &str,
    hidden: usize,
    direction: WritingDirection,
) {
    let nominal = nominal_glyphs(&instance.font, source);
    let glyphs = nominal.get(hidden..).unwrap_or_default();
    let (Some(mark), Some(&id)) = (
        source.chars().nth(hidden),
        glyphs.first().and_then(|first| first.first()),
    ) else {
        return;
    };
    let ink = instance.font.glyph(mark).unwrap_or(id);
    let dotted_circle = instance.font.glyph('\u{25CC}');
    if cluster
        .iter()
        .any(|glyph| glyph.id == 0 || Some(glyph.id) == dotted_circle)
        || source
            .chars()
            .any(|character| is_visible(&instance.font, character))
    {
        return;
    }
    let mapped = glyphs
        .iter()
        .flatten()
        .filter(|&&glyph| glyph == id)
        .count();
    if cluster.iter().filter(|glyph| glyph.id == id).count() != mapped {
        return;
    }
    let found = match direction {
        WritingDirection::LeftToRight => cluster.iter().position(|glyph| glyph.id == id),
        WritingDirection::RightToLeft => cluster.iter().rposition(|glyph| glyph.id == id),
    };
    let Some(index) = found else {
        return;
    };
    let pen: f64 = cluster[..index].iter().map(|glyph| glyph.x_advance).sum();
    if let Some(drawn) = overhang(instance, id) {
        let shift = narrow((f64::from(drawn) - pen - f64::from(cluster[index].x_offset)).max(0.0));
        for glyph in cluster.iter_mut() {
            glyph.x_offset += shift;
        }
    }
    if let Some(measured) = overhang(instance, ink) {
        let spacing = source.chars().any(|character| {
            CodePointMapData::<GeneralCategory>::new().get(character)
                == GeneralCategory::SpacingMark
        });
        let after: f64 = if spacing {
            0.0
        } else {
            cluster[index + 1..]
                .iter()
                .map(|glyph| glyph.x_advance)
                .sum()
        };
        if let Some(last) = cluster.last_mut() {
            last.x_advance += (f64::from(measured) - pen - after).max(0.0);
        }
    }
}

/// Returns how far, in points, the ink of `glyph` reaches left of its origin where Core Text draws
/// it, or `None` when it reaches no further left than the origin.
///
/// Under the instance's matrix, the ink is the box around the four corners of the glyph's bounding
/// box after the matrix, as `CTFontGetBoundingRectsForGlyphs` gives it, not the bounds of the
/// transformed outline.
///
/// read-fonts moves a TrueType outline so that it starts at the side bearing in `hmtx`, as
/// HarfBuzz does, while Core Text draws the outline's points where they are. In Skia on macOS
/// 27.0.1 (2026-12-17), the side bearing of the acute accent is 901 units left of its origin, and
/// its outline starts 241 units right of it.
fn overhang(instance: &FontInstance, glyph: u16) -> Option<f32> {
    let model = instance.font.model();
    let id = GlyphId::from(glyph);
    let extents = instance
        .font
        .extents(glyph)
        .filter(|extents| extents.width > 0.0)?;
    let tables = model.tables();
    let moved = tables
        .glyf()
        .ok()
        .zip(tables.loca(None).ok())
        .zip(tables.hmtx().ok())
        .and_then(|((glyf, loca), hmtx)| {
            let outline = loca.get_glyf(id, &glyf).ok().flatten()?;
            Some(f32::from(outline.x_min()) - f32::from(hmtx.side_bearing(id)?))
        })
        .unwrap_or(0.0);
    let FontMatrix { a, c, .. } = instance.matrix;
    let bottom = extents.y_bearing - extents.height;
    let left = a.mul_add(
        extents.x_bearing + moved,
        (c * bottom).min(c * extents.y_bearing),
    );
    let scale = narrow(instance.drawn_size()) / f32::from(model.units_per_em().max(1));
    Some(-left * scale).filter(|&overhang| overhang > 0.0)
}

/// Returns the glyphs that shaping starts from for each character of `source`, the text of a
/// cluster at the start of a range.
///
/// HarfRust's normalization keeps a character that the font maps unless a mark follows it or it
/// belongs to the marks that follow such a character. There it takes the canonical decomposition
/// whenever the font maps every part of it, so U+0341 before another mark becomes U+0301 even in a
/// font that maps both. It keeps every character of such a run as it is when the run holds a
/// variation selector.
fn nominal_glyphs(font: &Font, source: &str) -> Vec<Vec<u16>> {
    let is_mark = |character: char| {
        GeneralCategoryGroup::Mark
            .contains(CodePointMapData::<GeneralCategory>::new().get(character))
    };
    let characters: Vec<char> = source.chars().collect();
    let mut glyphs = Vec::with_capacity(characters.len());
    let mut start = 0;
    while let Some(rest) = characters.get(start + 1..) {
        let end = start + 1 + rest.iter().take_while(|&&next| is_mark(next)).count();
        let run = &characters[start..end];
        let selected = run.iter().any(
            |&character| matches!(u32::from(character), 0xFE00..=0xFE0F | 0xE_0100..=0xE_01EF),
        );
        for &character in run {
            glyphs.push(if selected {
                font.glyph(character).into_iter().collect()
            } else {
                character_glyphs(font, character, run.len() > 1)
            });
        }
        start = end;
    }
    glyphs
}

/// Returns the glyphs that shaping starts from for `character`, decomposing it first when
/// `decomposing`, as [`nominal_glyphs`] describes.
fn character_glyphs(font: &Font, character: char, decomposing: bool) -> Vec<u16> {
    if !decomposing && let Some(glyph) = font.glyph(character) {
        return vec![glyph];
    }
    let decomposed = match CanonicalDecompositionBorrowed::new().decompose(character) {
        Decomposed::Default => Vec::new(),
        Decomposed::Singleton(single) => character_glyphs(font, single, decomposing),
        Decomposed::Expansion(first, second) => match font.glyph(second) {
            Some(last) => {
                let mut glyphs = character_glyphs(font, first, decomposing);
                if !glyphs.is_empty() {
                    glyphs.push(last);
                }
                glyphs
            }
            None => Vec::new(),
        },
    };
    if decomposed.is_empty() {
        font.glyph(character).into_iter().collect()
    } else {
        decomposed
    }
}

/// The parts of a font unit that HarfRust's positions count, so that the fractional advances of
/// a variable font are not rounded to whole font units.
const SUBUNITS: i32 = 256;

/// Converts a distance in subunits, [`SUBUNITS`] to a font unit, to points, with `scale` points
/// to a font unit.
fn points(subunits: i32, scale: f64) -> f64 {
    f64::from(subunits) / f64::from(SUBUNITS) * scale
}

/// The character map that shaping reads, which is the one that [`Font::glyph`] reads.
struct CharacterMap<'a>(&'a Font);

impl FontFuncs for CharacterMap<'_> {
    fn nominal_glyph(&self, _: &ShaperFont<'_, '_>, character: u32) -> Option<GlyphId> {
        let glyph = self.0.glyph(char::from_u32(character)?)?;
        Some(GlyphId::from(glyph))
    }

    fn variation_glyph(
        &self,
        _: &ShaperFont<'_, '_>,
        character: u32,
        selector: u32,
    ) -> Option<GlyphId> {
        let glyph = self
            .0
            .variation_glyph(char::from_u32(character)?, char::from_u32(selector)?)?;
        Some(GlyphId::from(glyph))
    }

    fn glyph_extents(&self, font: &ShaperFont<'_, '_>, glyph: GlyphId) -> Option<GlyphExtents> {
        let sources = self.0.extents_sources(u16::try_from(glyph.to_u32()).ok()?);
        let extents = self
            .0
            .model()
            .glyph_metrics()
            .scaled(font.scale())
            .with_extents_source_order(sources)
            .extents(glyph)?;
        Some(GlyphExtents {
            x_bearing: extents.x_bearing,
            y_bearing: extents.y_bearing,
            width: extents.width,
            height: extents.height.saturating_neg(),
        })
    }
}
