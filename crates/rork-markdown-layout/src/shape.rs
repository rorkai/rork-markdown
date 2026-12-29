//! Shaping with HarfRust, which turns a range of a paragraph's text into positioned glyphs of one
//! font instance.
//!
//! Shaping looks up each character's glyph the way [`Font::glyph`] and [`Font::variation_glyph`]
//! do, and the font's substitutions can then replace that glyph with others. HarfRust can split
//! a character before that lookup, as it splits the Thai vowel U+0E33 into U+0E4D and U+0E32, so
//! a character that the font maps can still shape to glyph 0, the missing glyph.
//!
//! HarfRust adds a dotted circle, U+25CC, as the base of a mark or vowel sign that has none, such
//! as a vowel sign that starts the text. Core Text adds it only in a font with a `GSUB` table, so
//! shaping adds it only there too.
//!
//! Every behavior that this module describes is that of HarfRust 0.16.2, the HarfBuzz code that it
//! ports, and Core Text and the text system of macOS 27.0.1, which iOS shares, observed from
//! 2026-12-16 to 2026-12-19, apart from the placement under a font matrix, which [`FontMatrix`]
//! dates.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::ops::Range;
use std::str::FromStr;
use std::sync::{Arc, PoisonError, RwLock};

use harfrust::{
    Advances, Buffer, BufferFlags, Direction, Feature, FontFuncs, GlyphExtents, GlyphId, GlyphInfo,
    GlyphPosition, Language, Script, ShapeOptions, ShapePlan, ShapePlanKey, ShaperFont, Tag,
};
use icu_normalizer::properties::{
    CanonicalCompositionBorrowed, CanonicalDecompositionBorrowed, Decomposed,
};
use icu_properties::props::{
    CanonicalCombiningClass, DefaultIgnorableCodePoint, GeneralCategory, GeneralCategoryGroup,
    VariationSelector, WhiteSpace,
};
use icu_properties::{CodePointMapData, CodePointSetData, props};
use read_fonts::TableProvider;
use read_fonts::model::metrics::GlyphExtents as OutlineExtents;
use read_fonts::tables::gdef::ClassDef;

use crate::analysis::ends_line;
use crate::display_list::WritingDirection;
use crate::font::Font;
use crate::language::Languages;
use crate::typesetter::{font_units, vertical_metrics};

/// A font at one point size, with the feature settings and the matrix that shaping applies.
///
/// The font carries its point on the variation axes, which [`Font::with_variation`] sets. On iOS
/// that is the variation that Core Text applies, the optical size of the system font included.
#[derive(Clone, Debug)]
pub struct FontInstance {
    /// The font, at its point on the variation axes.
    pub font: Font,
    /// The size in points, which scales the glyphs.
    pub point_size: f32,
    /// The tracking in font units that the platform adds to the advance of each glyph that has
    /// one, which shaping never takes from the font's `trak` table.
    ///
    /// Shaping adds it to each advance that the font gives before its positioning, as Core Text
    /// does, so kerning adds to the tracked advance and a mark that the font attaches keeps its
    /// place on its base. A mark that shaping gives no advance takes none. Core Text tracks its
    /// hidden system fonts, such as `.SFUI-Regular`, by their `trak` table at the point size
    /// without the fraction, and tracks no public font, such as Helvetica or PingFangSC-Regular,
    /// so the platform tells the tracking rather than the font's tables. In Devanagari at 14
    /// points, Core Text adds 30 units to the vowel signs ा and ि but not to the headstroke, which
    /// has no advance, or to the vowel sign े, which has none in the `hmtx` table and takes one
    /// from kerning (iOS 27.2 simulator, 2026-12-20).
    pub tracking: i32,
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
    /// `trak` table at the point size as well as by [`Self::tracking`], and both scale with the
    /// drawn size before the advance rounds to a whole point. The instance draws images at the
    /// drawn size and outlines at the point size, and moves both down by half of what the drawn
    /// size adds plus an eighth of the point size.
    ///
    /// Core Text does this for the installed faces and, on the iOS 27.2 simulator, for faces that
    /// it creates from their data, but on macOS 27.0.1 a face that it creates from the same file
    /// advances by its `hmtx` table alone, so the platform tells it rather than the font's tables.
    /// The thumbs-up with a medium skin tone at 17 points takes glyph 1139 of the
    /// system's emoji face, which Core Text draws 20.5 points wide. Its 800 units and 112 units of
    /// tracking at 800 units to the em at that size advance 23 points, as on macOS 27.0.1 and the
    /// iOS 26.5 and 27.2 simulators (2026-12-18).
    pub enlarges_small_emoji: bool,
    /// The ascent, descent and leading that the platform gives the instance, which a line box
    /// takes as they are, or `None` for the values of the font's tables.
    ///
    /// A line still holds at least 0 above and below its baseline, and a negative leading counts
    /// as 0, as the typesetter's module docs describe.
    ///
    /// The ascent and the descent from the tables are rounded to whole points, as on macOS 27.0.1,
    /// and the leading is the line gap. They leave out what a platform adds to a font. UIKit gives
    /// the system font's body style at the default size a leading of 1.71 points that the font's
    /// `hhea` table does not hold, and the iOS 27.2 simulator adds it below each line and leaves
    /// the ascent and descent unrounded (2026-12-19).
    pub metrics: Option<FontMetrics>,
    /// The reader's languages that text in the instance takes the letter forms of, after the
    /// language of its paragraph, as the [`language`](crate::language) module describes.
    ///
    /// The typesetter chooses among them. [`shape`] does not read them and takes only the language
    /// of its [`SegmentProperties`].
    ///
    /// The platform tells them for each instance, because it can leave them out for some fonts.
    /// Android gives them to every font. Core Text gives them to the system font and to the fonts
    /// that it falls back to, and to no font that an app picks by its name (iOS 27.2 simulator,
    /// 2026-12-27).
    pub languages: Languages,
}

/// How far a font's lines reach above and below the baseline and the space the font asks for
/// below them, in points, for the font at its size and matrix, as UIKit's `ascender`,
/// `descender` and `leading` give them, with the values that place what the font's text draws
/// besides its glyphs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FontMetrics {
    /// The distance from the baseline up to the top of the font's line, positive for most fonts.
    pub ascent: f64,
    /// The distance from the baseline down to the bottom of the font's line, positive for most
    /// fonts, which is the negated `descender` of UIKit.
    pub descent: f64,
    /// The space below the descent that the font asks for between its lines. A negative leading
    /// counts as 0.
    pub leading: f64,
    /// The distance from the baseline up to the top of the background of the font's text, which
    /// is Core Text's `CTFontGetAscent`.
    ///
    /// It differs from [`Self::ascent`] where a platform makes the lines of a font taller, as
    /// UIKit does for Helvetica.
    pub background_ascent: f64,
    /// The distance from the baseline down to the bottom of the background of the font's text,
    /// which is Core Text's `CTFontGetDescent`.
    pub background_descent: f64,
    /// The height of the font's lowercase letters, or 0 when the font gives none.
    pub x_height: f64,
    /// The distance from the baseline up to the center of an underline, negative for most fonts.
    pub underline_position: f64,
    /// The thickness of an underline.
    pub underline_thickness: f64,
}

impl FontMetrics {
    /// Returns whether every value is finite, which a layout requires of the metrics of each font
    /// that it uses.
    #[must_use]
    pub const fn is_finite(self) -> bool {
        self.ascent.is_finite()
            && self.descent.is_finite()
            && self.leading.is_finite()
            && self.background_ascent.is_finite()
            && self.background_descent.is_finite()
            && self.x_height.is_finite()
            && self.underline_position.is_finite()
            && self.underline_thickness.is_finite()
    }
}

/// Where the strikethroughs and the underlines of a font's text lie, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DecorationMetrics {
    /// The height of the lowercase letters, more than 0 for a font with a positive size.
    pub(crate) x_height: f64,
    /// The distance from the baseline up to the center of an underline.
    pub(crate) underline_position: f64,
    pub(crate) underline_thickness: f64,
    /// The distance from the baseline down to the bottom of the background of the text.
    pub(crate) descent: f64,
}

impl FontInstance {
    /// Returns the font at `point_size` points, with no tracking, feature settings or languages, the
    /// identity matrix and the metrics of the font's tables.
    #[must_use]
    pub const fn with_point_size(font: Font, point_size: f32) -> Self {
        Self {
            font,
            point_size,
            tracking: 0,
            features: Vec::new(),
            matrix: FontMatrix::IDENTITY,
            enlarges_small_emoji: false,
            metrics: None,
            languages: Languages::NONE,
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

    /// Returns the points in one font unit at the point size.
    pub(crate) fn points_per_unit(&self) -> f64 {
        decimal(self.point_size) / f64::from(self.font.model().units_per_em().max(1))
    }

    /// Returns the largest box around the ink that a renderer can draw for a glyph from its origin,
    /// or `None` for a glyph without ink.
    ///
    /// A font with color glyphs can draw its outlines away from where its tables put them, so the
    /// box of an outline from such a font is wider by half the size of the font on each side.
    ///
    /// An instance that enlarges small emoji draws its images right of their origin. Core Text
    /// moves them there by half of the tracking in the font's `trak` table, which it takes as
    /// thousandths of the drawn size although such a font has 800 units to the em, and by half a
    /// point when the table gives none (21 sizes from 6 to 160 points of both Apple Color Emoji
    /// faces, iOS 27.2 simulator, 2026-12-25). An image ignores the font's matrix, as it does for
    /// the heights of a line, and a glyph that the font draws from an `SVG ` document covers the
    /// font's bounding box.
    pub(crate) fn drawn_ink(&self, glyph: u16) -> Option<Ink> {
        let scale = self.points_per_unit();
        let is_color_font = self.font.has_color_tables();
        if is_color_font && self.font.is_color_glyph(glyph) {
            let drawn_size = self.drawn_size();
            let shift = match self.emoji_tracking() {
                _ if !self.enlarges_small_emoji => 0.0,
                0 => 0.5,
                tracking => f64::from(tracking) / 2000.0 * drawn_size,
            };
            let matrix = if self.font.has_bitmap(glyph) {
                FontMatrix::IDENTITY
            } else {
                self.matrix
            };
            let scale = scale * drawn_size / decimal(self.point_size);
            let extents = if self.font.has_svg_document(glyph) {
                bounding_box(&self.font)
            } else {
                drawn_extents(&self.font, glyph)?
            };
            return Some(Ink::under(matrix, extents, scale).upright())
                .filter(Ink::has_height)
                .map(|ink| ink.moved(shift, 0.0));
        }
        let ink = Ink::of(self, glyph, scale)
            .map(Ink::upright)
            .filter(Ink::has_height)?;
        if !is_color_font {
            return Some(ink);
        }
        let FontMatrix { a, b, c, d } = self.matrix;
        let step = decimal(self.point_size) * f64::from(a.hypot(b).max(c.hypot(d))) / 2.0;
        Some(Ink {
            left: ink.left - step,
            right: ink.right + step,
            bottom: ink.bottom - step,
            top: ink.top + step,
        })
    }

    /// Returns how far the background of the instance's text reaches above and below the baseline.
    pub(crate) fn background_heights(&self) -> (f64, f64) {
        if let Some(metrics) = self.metrics {
            return (metrics.background_ascent, metrics.background_descent);
        }
        let scale = self.points_per_unit() * f64::from(self.matrix.d.abs());
        let (ascender, descender, _) = vertical_metrics(self.font.model());
        (ascender * scale, -descender * scale)
    }

    /// Returns where the strikethroughs and the underlines of the instance's text lie.
    pub(crate) fn decoration_metrics(&self) -> DecorationMetrics {
        let half_size = decimal(self.point_size) / 2.0;
        let (_, descent) = self.background_heights();
        if let Some(metrics) = self.metrics {
            return DecorationMetrics {
                x_height: if metrics.x_height > 0.0 {
                    metrics.x_height
                } else {
                    half_size
                },
                underline_position: metrics.underline_position,
                underline_thickness: metrics.underline_thickness,
                descent,
            };
        }
        let scale = self.points_per_unit() * f64::from(self.matrix.d.abs());
        let underline = self.font.model().style_metrics().underline;
        let (top, thickness) = underline.map_or((0.0, 0.0), |line| {
            (line.position.to_f64(), line.thickness.to_f64())
        });
        DecorationMetrics {
            x_height: self.font.x_height() * scale,
            underline_position: (top - thickness / 2.0) * scale,
            underline_thickness: thickness * scale,
            descent,
        }
    }

    /// Returns the tracking in font units that each advance of an instance that enlarges small
    /// emoji grows by apart from [`Self::tracking`], which is that of the font's `trak` table at
    /// the point size, and 0 for any other instance.
    #[must_use]
    pub(crate) fn emoji_tracking(&self) -> i32 {
        if self.enlarges_small_emoji {
            self.font.table_tracking(decimal(self.point_size))
        } else {
            0
        }
    }

    /// Returns the instance at `point_size` points, with the tracking that the platform would
    /// apply at that size.
    ///
    /// When the instance's tracking is what the font's `trak` table gives at its point size, as
    /// for a font that Core Text tracks, the new instance takes what the table gives at the new
    /// size. Any other tracking stays as it is, and so does the tracking of an instance that
    /// enlarges small emoji, which takes the table's tracking at each size on top of it.
    #[must_use]
    pub(crate) fn at_point_size(&self, point_size: f32) -> Self {
        let tracking = if !self.enlarges_small_emoji
            && self.tracking == self.font.table_tracking(decimal(self.point_size))
        {
            self.font.table_tracking(decimal(point_size))
        } else {
            self.tracking
        };
        Self {
            point_size,
            tracking,
            ..self.clone()
        }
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
/// typesetter transforms each glyph's ink as `CTFontDrawGlyphs` draws the glyph. It scales the
/// ascent, descent and line gap from the font's tables by the magnitude of d, but it takes
/// [`FontInstance::metrics`] as they are. A mark that starts a line moves
/// until the box that the matrix makes of its bounding box starts at the pen, as Core Text
/// measures it, so a slanted mark can move further than its outline needs.
///
/// Shaping cannot see which glyphs the font's `GPOS` or `kerx` table attaches, so it takes a mark
/// that one of them moves to be attached. A mark that one of them attaches exactly where it would
/// sit unattached counts as unattached and moves as such a mark does, where Core Text keeps it in
/// place. Of 166,495 attachments of a mark from U+0300 to U+036F to a Latin, Greek or Cyrillic
/// letter or a digit in 180 system fonts with a `GPOS` table, 90 are such, all in STIX Two Text and
/// STIX Two Text Italic (macOS 27.0.1, 2026-12-19). It also measures each attached mark from its
/// base, where Core Text measures a mark attached to an unattached mark from that mark. Shaping
/// centers the slanted ink of a mark that neither table attaches where its upright ink would
/// center, as Core Text draws the marks of Bodoni 72 and Helvetica Neue, which have neither table.
/// In 3,635 cases of `b` and a mark in 281 system fonts at 17 points, the layout puts every glyph
/// where Core Text does, under the run's text matrix, in 3,603 with a c of 0.25 and in as many with
/// a c of −0.25, against 767 without this centering (macOS 27.0.1, 2026-12-19). In one more case
/// Core Text places slanted glyphs where shaping does not, as the checks record. In a font that
/// joins letters through cursive attachment, such as Noto Nastaliq Urdu, it scales every distance
/// within a joined word by a + c, where shaping scales only what `GPOS` changes.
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
    /// How far the glyph moves the pen, in points. It stays in `f64`, as in Core Text, because a
    /// sum of advances rounded to `f32` can land on the other side of a tab stop or the width, as
    /// observed on macOS 27.0.1 (2026-12-18).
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
/// Instead, as in Core Text, a mark that starts a line moves right with its cluster until its ink
/// starts at the pen, and the cluster's advance grows by how far the mark's ink reaches left of the
/// cluster's start. An acute accent before `a` in Arial at 17 points takes 3.15 points, and the
/// line is 12.61 points wide. The spacing mark U+1715 before U+1703 in Noto Sans Tagalog moves 5.44
/// points and keeps its advance of 3.33, so the line is 25.5 points wide. The cluster's glyphs
/// after the mark keep their advances too, so U+0C00 and U+0C3E before U+0C15 in Telugu Sangam MN
/// make a line 29.83 points wide.
///
/// The exception is a later mark that Core Text stacks on the moved one. Such a mark has a
/// combining class of 200 or more or of 1, encloses its base, or is a Hebrew point. The advance of
/// its glyph then counts toward the reach, so two horns before `a` in Lucida Grande make a line
/// 12.05 points wide, and U+0338 and U+20D2 before `a` in Arial Unicode MS 20.98. Stacking ends at
/// the first later spacing mark, and from there on every mark keeps its advance, so U+0300, U+0F7F,
/// U+20DD and `a` make a line 41.21 points wide in Arial Unicode MS. A mark whose glyph the font's
/// `GDEF` table classes as a base keeps its advance too, so U+0332 and U+0300 before `a` make a
/// line 32.2 points wide in Courier New Bold Italic. A moved nonspacing mark that shaping
/// decomposes, as it decomposes U+0340 before another mark, takes no advance of its own, because
/// Core Text draws the font's own glyph for it instead, unless the font's `GDEF` table classes that
/// glyph as a base. Core Text draws the decomposition with its advances instead for a mark of the
/// Tibetan script, and for another mark in a font that has a `morx` table and gives that glyph an
/// advance. A later mark that shaping decomposes stacks as one mark or keeps the advances of all
/// its parts, as its own combining class and the class of its own glyph decide, or of its first
/// part's glyph when the font does not map it. Core Text draws its own glyph instead of the parts,
/// as it draws U+0340 after U+0300 in Georgia, where the grave accent does not move, so U+0300,
/// U+0340 and `a` make a line 17.07 points wide in Core Text and 25.57 in the layout (macOS 27.0.1,
/// 2026-12-18).
///
/// In a left-to-right line, Core Text draws the glyphs of a cluster in the text's order, apart from
/// an order that the font chose for a left-to-right script. HarfRust sorts the marks by combining
/// class, and it reverses the glyphs of a right-to-left script unless the range holds a digit or a
/// regional indicator and no letter, so the layout puts them back in the text's order before it
/// moves the mark. U+0300, U+06DB and U+0300 thus make a cluster 12.6 points wide in Arial Unicode
/// MS whether or not a digit follows them, so they make a line 12.6 points wide alone and one 22.06
/// points wide before the digit 1. U+0340, U+0326 and `a` make a line 23.66 points wide in Georgia,
/// which gives the glyph of U+0326 an advance (macOS 27.0.1, 2026-12-18).
///
/// The marks of a script that runs left to right keep the order of shaping, though, when every
/// later mark in the cluster up to the first spacing mark is one that Core Text stacks and the font
/// gives the glyph of one of them an advance. Core Text then draws such a mark where that order
/// puts it, so U+0361, U+302C and `a` draw U+302C at 0 points in Arial Unicode MS, in Core Text and
/// in the layout (macOS 27.0.1, 2026-12-18).
///
/// The layout does not follow Core Text in Kailasa, which gives U+0F90 after U+0F7C no advance
/// where shaping gives it 8.62 points, so that line before U+0F40 is 17.6 points wide on macOS and
/// 26.22 in the layout. These widths are from macOS 27.0.1 (2026-12-17).
///
/// Only a mark that comes first in `range`, after nothing but characters that shaping hides, moves,
/// and only when it starts a line. It starts a line when at most 255 characters that shaping hides,
/// and nothing else, come between it and either a character that ends a line, such as a line feed
/// or U+2028, or the start of its font run, which `properties` gives. The start of the font run
/// counts only when `properties` says that the text before the run does not end with a mark, as
/// [`TextBeforeFontRun`] works out, because Core Text keeps a mark in place after another mark. For
/// a font run that starts `text`, it counts only when `properties` says that the text starts a
/// line, so text shaped on its own, which starts no line, keeps such a mark in place. A mark stays
/// in place, too, when its style run, which `properties` also gives, starts at or after that point
/// and opens with the mark or with a hidden nonspacing mark other than a variation selector, such
/// as U+034F. The exception is a style run that starts `text` or follows a line feed, a carriage
/// return or U+2029, where a paragraph starts. macOS 27.0.1 decides by these runs (2026-12-17), as
/// these lines in Arial and Arial Bold at 17 points show.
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
/// iOS looks at the first style run after the line's start rather than at the mark's own. So when
/// two style runs start among the hidden characters before the mark, as with U+200B, then U+034F in
/// another color, then U+200B and U+0301, iOS keeps the mark in place and the layout moves it. When
/// the font attaches the mark before a font run to its base, as Arial attaches U+0301 to `a`, Core
/// Text moves a mark that starts the run, and it does the same after most marks of Indic scripts,
/// such as U+093E or U+0941 after क in Kohinoor Devanagari. The layout keeps the mark in place in
/// both cases. After U+0085, iOS moves a mark that opens a style run when the paragraph's direction
/// is natural and the first letters before and after U+0085 run in opposite directions, as in `a`,
/// U+0085, U+0301 and א with the mark in another color. The layout keeps the mark in place there.
/// iOS also moves a spacing mark with an advance after characters that shaping hides when its style
/// run starts among them inside its font run, as with U+1703, U+200B and U+1715 in Noto Sans
/// Tagalog with U+200B and U+1715 in another color, while the layout keeps it in place as it does a
/// nonspacing mark there.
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
/// Shaping still takes a hidden character as the mark's base. In a font with a `morx` table and no
/// `GPOS` table, the mark keeps its advance after a zero-width space as it does without one, so
/// U+031B and `a` make a line 12.05 points wide in Lucida Grande either way, as in Core Text (macOS
/// 27.0.1, 2026-12-19). A mark that the font positions against that character stays where the font
/// puts it. After a zero-width space in Georgia, shaping puts U+0323 at 12.92 points from the
/// line's start, where Core Text puts it at 5.49, as it does without the space. A hidden character
/// in the mark's cluster that the font's substitutions replace with a glyph of their own, which
/// shaping draws, moves with the mark. The ink that counts is that of the first mark in the text,
/// even when shaping puts another mark of the cluster first or attaches this mark to another, which
/// moves the cluster but does not widen it. Nothing moves, though, when the font's own reordering
/// draws a later character of combining class 0 first, as Gujarati MT draws U+0ABF before U+0AC5
/// after U+200D, or draws the mark before a character that shaping hides, as Devanagari MT draws
/// U+093F before U+200C, which Core Text leaves in place. When shaping decomposes the mark, as it
/// does U+0340 before another mark, the cluster moves until the decomposed glyph's ink starts at
/// the pen, and the advance grows by the ink of the glyph that the font maps the mark to, which
/// Core Text draws. Core Text draws the decomposition instead for some nonspacing marks, and the
/// advance then grows by the ink of the first glyph of the decomposition. It does so when the font
/// does not map the mark, and when the font maps it to a glyph other than the decomposition's first
/// and either the mark is of the Tibetan script or that glyph has an advance in a font with a
/// `morx` table, as Kailasa's glyph for U+0F75 has. For a mark of the Tibetan script, it measures
/// that ink without the slant of the font's matrix, so U+0F75, U+0F87 and U+0F40 make a line 31.21
/// points wide in Kokonor slanted by a `c` of 0.25, as they do upright. The ink of any other mark
/// slants, so U+034F, U+0340 and `a` make a line 16.26 points wide in Times slanted by a `c` of
/// -0.25 and 13.37 upright (macOS 27.0.1, 2026-12-19). A mark whose ink starts at or right of its
/// origin does not move.
///
/// In a range of Thai, Lao, Khmer or one of the nine Indic scripts from Devanagari to Malayalam,
/// no mark moves whatever its own script, as in Core Text. That holds only in a font without a
/// `morx` table. Core Text and HarfRust shape a font that has one with that table, even when it
/// also has a `GSUB` table, and there Core Text moves the mark in those scripts too, as it moves
/// U+0941 in Devanagari MT, U+0E34 in Ayuthaya and U+0C41 in Telugu Sangam MN on macOS 27.0.1
/// (2026-12-17). Core Text keeps the mark in place, though, where its substitutions replace the
/// mark's glyph and shaping's do not. After U+200D in Ayuthaya, it draws U+0E4A with a glyph that
/// does not reach left of its origin, while the layout moves the mark. Core Text also keeps U+0E48
/// in place after U+200C or U+034F when U+0E31 follows, where both draw the same glyphs, and the
/// layout moves it there too. Under a right-to-left override, the layout keeps the mark in place
/// in those scripts whatever the font. Core Text keeps it there too when the font attaches it to
/// the letter before it on the line, as Telugu Sangam MN attaches U+0C56 to U+0C15, and moves it
/// otherwise, as it moves U+0E34 before U+0E01 in Ayuthaya.
///
/// A mark that the font's substitutions replace or that the script's rules give a dotted circle as
/// a base never moves, and neither does a mark whose cluster holds visible text or the font's
/// missing glyph, which would move into the text after it. Nor does a spacing mark, or a mark that
/// composes with the character after it into one, when shaping decomposes it or two characters of
/// its cluster compose, as Core Text leaves U+09C0 in place before U+09C7 and U+09BE in Bangla
/// Sangam MN but moves it before U+09CB, which shaping draws with the same glyphs.
///
/// In a right-to-left range, a mark moves only when visible text follows it within 255 characters
/// and before the next character that ends a line, so a mark that is alone on a right-to-left line
/// stays in its place. The search also ends where the mark's line ends, and a right-to-left mark
/// that starts a line of a left-to-right paragraph moves whatever follows it. The typesetter gives
/// shaping the line's end and the paragraph's direction, which `shape` does not see.
///
/// The search skips whitespace, control characters, marks and characters that shaping hides. It
/// does count a mark after whitespace as visible text, unless shaping hides the mark. In Arial at
/// 17 points, U+0591, U+202F and U+05B0 are 4.97 points wide, because U+05B0 moves U+0591. U+0591,
/// U+202F and U+034F are 3.40 points wide, the width of U+202F alone, because shaping hides U+034F.
/// The search also skips a default-ignorable character that shaping draws when the font does not
/// map it, such as U+1BCA0 in Arial. It reads the font of `range` for that, even for a character
/// after `range` in another font, which `shape` does not see.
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
/// fathatan between them, and the kasratan moves where Core Text's ligature stays. Core Text and
/// the layout stack the later marks of a left-to-right cluster on the first in the order of the
/// text, as on a base. Before `a` in Cochin at 17 points, U+0301 and U+0323 raise the dot 8.54
/// points to hang under the accent, and U+0323 and U+0301 lower the accent by as much to sit over
/// the dot (macOS 27.0.1, 2026-12-19).
///
/// The glyphs of `range` up to and including the cluster of a mark that starts it, after any
/// characters that shaping hides, are always [unsafe to
/// concatenate](ShapedGlyph::unsafe_to_concat), because the text before the range decides where
/// they go. When that mark starts a right-to-left line, so are the glyphs of `range` after it up to
/// and including the character that decides whether it moves. When it moves, those of them after
/// its cluster are also [unsafe to break](ShapedGlyph::unsafe_to_break), because a line that ends
/// before that character keeps the mark in place. When it stays in place, so are the glyphs right
/// after a soft hyphen at or before that character, because a line that ends at the soft hyphen can
/// draw a hyphen, which moves the mark. When a mark that moves starts a left-to-right range of a
/// script that runs right to left, and a digit or regional indicator comes before every letter of
/// the range, the glyphs after its cluster up to and including the first letter, or that digit or
/// indicator when no letter follows, are unsafe to break and to concatenate, because a line that
/// ends before that character shapes the cluster in the other direction. When a mark follows a
/// character inside `range` that ends a line, after at most 255 characters that shaping hides, the
/// glyphs whose clusters start from that line's start up to and including the mark's cluster are
/// also [unsafe to break](ShapedGlyph::unsafe_to_break), because shaping from that line's start
/// would move the mark. After more hidden characters, the layout leaves the mark in place, which
/// iOS still moves. When shaping folds the line's start into the cluster of the character that ends
/// the line, breaking there splits that cluster, which needs shaping again anyway.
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
/// as after a break between a space and the mark. Marks that start a line right after a space stay
/// in place when the font's `mkmk` feature attaches one of them to another and nothing attaches
/// any of them to the space, as [`keeps_attached_marks`] describes.
///
/// In a right-to-left range of a right-to-left paragraph, a mark that starts a line moves only when
/// visible text follows it on that line, which ends at `line.line_end`, or else at the next
/// character that ends a line. So U+0591 before U+05D0 in Arial at 17 points moves on a line 11.14
/// points wide, and stays in place on a line of its own, which a width of 10 points gives it. In a
/// left-to-right paragraph, a right-to-left mark that starts a line moves whatever follows it, so
/// no glyph after it decides that.
///
/// A mark after whitespace counts as visible text even when it comes right after the line end, so
/// U+0591, U+202F and U+200B on a line that ends before U+05B0 still take 4.97 points. A character
/// that shaping hides between the line end and the mark keeps it from counting, as U+200D does. A
/// soft hyphen right before the line end counts as visible text when the line draws it as a
/// hyphen, though shaping leaves the hyphen's glyphs to the caller. So U+0591 and U+00AD before
/// U+05D0 take 1.57 points on a line 10 points wide, which the hyphen widens to 7.23, and 0 on a
/// line 7 points wide, where the hyphen does not fit.
///
/// While the layout chooses where a line ends, the text after the line decides the place of the
/// mark. The layout therefore shapes without a line end until it has chosen one, unless the line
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
    let mut script =
        Script::from_iso15924_tag(Tag::new(&properties.script)).unwrap_or(Script::UNKNOWN);
    if script == Script::HEBREW && instance.font.shapes_hebrew_as_old_italic() {
        script = Script::OLD_ITALIC;
    }
    if shaped.is_empty() {
        return Ok(());
    }

    let functions = FontFunctions::of(instance);
    let units_per_em = instance.font.model().units_per_em().max(1);
    let font = ShaperFont::new(instance.font.model())
        .with_font_funcs(Some(&functions))
        .with_scale(i32::from(units_per_em) * SUBUNITS);
    let features: Vec<Feature> = [b"frac", b"numr", b"dnom"]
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
        font: &instance.font,
        text,
        range,
        properties,
        line,
        script,
        flags: buffer_flags(&instance.font),
    };
    let plans = instance.font.plans();
    let shaped = shape_buffer((&font, plans), &input, instance.point_size, &features)?;
    let unpositioned = if matrix.c == 0.0 {
        None
    } else {
        shape_unpositioned(instance, &input, &features, &shaped)?
    };
    let start = glyphs.len();
    let placement = Placement::of(instance, properties.direction);
    let appended = placement.place(&shaped, unpositioned.as_ref(), glyphs);
    if appended.is_err() {
        glyphs.truncate(start);
        return appended;
    }
    if properties.direction == WritingDirection::LeftToRight
        && !(give_kerning_to_first_glyph(&instance.font, text, &mut glyphs[start..])
            && place_unattached_marks(instance, &input, &mut glyphs[start..]))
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
    let marked = mark_leading_cluster(
        instance,
        &input,
        (&font, plans, &features),
        &mut glyphs[start..],
    );
    if marked.is_err() {
        glyphs.truncate(start);
    }
    marked
}

/// Shapes `input` as [`shape_line`] shaped it into `shaped`, with `features` and kerning off, in
/// the font that [`Font::unpositioned`] gives for the font of `instance`, or in that font itself
/// when it gives none, and returns the buffer, or `None` when its glyphs differ from those of
/// `shaped`.
///
/// # Errors
///
/// The errors of [`shape_buffer`].
fn shape_unpositioned(
    instance: &FontInstance,
    input: &Input<'_>,
    features: &[Feature],
    shaped: &Buffer,
) -> Result<Option<Buffer>, Error> {
    let (model, plans) = instance
        .font
        .unpositioned()
        .unwrap_or_else(|| (instance.font.model(), instance.font.plans()));
    let functions = FontFunctions::of(instance);
    let units_per_em = instance.font.model().units_per_em().max(1);
    let font = ShaperFont::new(model)
        .with_font_funcs(Some(&functions))
        .with_scale(i32::from(units_per_em) * SUBUNITS);
    let unkerned = [features, &[Feature::new(Tag::new(b"kern"), 0, ..)]].concat();
    let unpositioned = shape_buffer((&font, plans), input, instance.point_size, &unkerned)?;
    let same_glyphs = unpositioned.glyph_infos().len() == shaped.glyph_infos().len()
        && unpositioned
            .glyph_infos()
            .iter()
            .zip(shaped.glyph_infos())
            .all(|(plain, shaped)| plain.glyph_id == shaped.glyph_id);
    Ok(same_glyphs.then_some(unpositioned))
}

/// Returns the flags of the buffer that shapes text in `font`, which keep HarfRust from adding a
/// dotted circle as the base of a mark in a font without a `GSUB` table, as Core Text adds none
/// there.
fn buffer_flags(font: &Font) -> BufferFlags {
    if font.model().tables().gsub().is_ok() {
        BufferFlags::PRODUCE_UNSAFE_TO_CONCAT
    } else {
        BufferFlags::PRODUCE_UNSAFE_TO_CONCAT | BufferFlags::DO_NOT_INSERT_DOTTED_CIRCLE
    }
}

/// The features that Core Text ignores in horizontal text even when a setting turns them on, which
/// are `falt` and the features for vertical text only apart from `vchw` and `vrtr`, as the checks
/// in `docs/TextEngineMeasurements.md` record for the iOS 27.2 simulator on 2026-12-17.
const IGNORED_FEATURES: [[u8; 4]; 8] = [
    *b"falt", *b"valt", *b"vert", *b"vhal", *b"vkna", *b"vkrn", *b"vpal", *b"vrt2",
];

/// The shape plans that HarfRust compiled for one face, which a [`Font`] keeps.
///
/// HarfRust compiles a plan for each call that brings none, and leaves keeping plans to its
/// caller, as HarfBuzz keeps them on its face. It keeps at most [`SHAPE_PLAN_LIMIT`] plans and
/// drops the one compiled first beyond that, because each language and set of features that
/// text is shaped with takes a plan of its own.
#[derive(Default)]
pub(crate) struct ShapePlans(RwLock<VecDeque<Arc<ShapePlan>>>);

/// The most plans that [`ShapePlans`] keeps for one face.
const SHAPE_PLAN_LIMIT: usize = 32;

impl ShapePlans {
    /// Returns the plan that shapes `buffer` in `font`, a font of this face, with `features`,
    /// and compiles it when none of the plans it keeps matches.
    fn plan(
        &self,
        font: &ShaperFont<'_, '_>,
        buffer: &Buffer,
        features: &[Feature],
    ) -> Arc<ShapePlan> {
        let (direction, script, language) =
            (buffer.direction(), buffer.script(), buffer.language());
        let key = ShapePlanKey::new(font, script, direction)
            .language(language)
            .features(features);
        let find =
            |plans: &VecDeque<Arc<ShapePlan>>| plans.iter().find(|plan| key.matches(plan)).cloned();
        if let Some(plan) = find(&self.0.read().unwrap_or_else(PoisonError::into_inner)) {
            return plan;
        }
        let compiled = Arc::new(ShapePlan::new(font, direction, script, language, features));
        let mut plans = self.0.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(plan) = find(&plans) {
            return plan;
        }
        if plans.len() == SHAPE_PLAN_LIMIT {
            plans.pop_front();
        }
        plans.push_back(Arc::clone(&compiled));
        compiled
    }
}

/// The text that one call to [`shape`] shapes, with what HarfRust needs to know about it.
struct Input<'a> {
    font: &'a Font,
    text: &'a str,
    range: Range<usize>,
    properties: &'a SegmentProperties<'a>,
    line: &'a LineProperties,
    script: Script,
    flags: BufferFlags,
}

/// Shapes `input` as [`shape_range`] does and takes away the kerning that
/// [`remove_kerning_across_stops`] takes away.
///
/// # Errors
///
/// The errors of [`shape_range`].
fn shape_buffer(
    shaping: (&ShaperFont<'_, '_>, &ShapePlans),
    input: &Input<'_>,
    point_size: f32,
    features: &[Feature],
) -> Result<Buffer, Error> {
    let mut buffer = shape_range(shaping, input, point_size, features)?;
    remove_kerning_across_stops(shaping, input, point_size, features, &mut buffer)?;
    Ok(buffer)
}

/// Shapes `input` with the font and plans of `shaping` at `point_size` points and with
/// `features`, gives the marks the advances that [`set_mark_advances`] sets, and returns the
/// buffer that holds the glyphs.
///
/// # Errors
///
/// [`Error::InvalidRange`] when an offset in the text does not fit in 32 bits, and
/// [`Error::Shaping`] when HarfRust cannot shape the text.
fn shape_range(
    shaping: (&ShaperFont<'_, '_>, &ShapePlans),
    input: &Input<'_>,
    point_size: f32,
    features: &[Feature],
) -> Result<Buffer, Error> {
    let Input { text, range, .. } = input;
    let base = u32::try_from(range.start).map_err(|_| Error::InvalidRange)?;
    let mut buffer = Buffer::new();
    for (offset, character) in text[range.clone()].char_indices() {
        let offset = u32::try_from(offset).map_err(|_| Error::InvalidRange)?;
        buffer.push(u32::from(character), base + offset);
    }
    buffer.set_pre_context(&text[..range.start]);
    buffer.set_post_context(&text[range.end..]);
    shape_in_place(shaping, input, &mut buffer, Some(point_size), features)?;
    set_mark_advances(input, shaping.0, &mut buffer);
    Ok(buffer)
}

/// Takes away the kerning that HarfRust gives two glyphs of `buffer`, which holds the glyphs of
/// `input`, across a glyph where Core Text stops kerning.
///
/// Core Text kerns two glyphs only when nothing lies between them but characters that it
/// deletes, such as U+200B and U+00AD, and, in a font that kerns with its `GPOS` table, glyphs
/// that the font's `GDEF` table classes as marks. HarfRust also kerns across the glyph of any
/// other mark and across the glyphs where Core Text [`stops_kerning`]. So `V`, U+0301 and `A`
/// make 51.39 points in SF Pro at 40 points in Core Text, against 48.26 with HarfRust's
/// kerning, and U+0631, U+200C and U+0627 make 17.50 points in SF Arabic at 30 points, against
/// 16.31 (macOS 27.0.1, 2026-12-21). A mark that a substitution splits off an accented letter
/// stops no kerning, also when marks stand elsewhere in the text. In a test font without a `GDEF`
/// table that splits U+00E9 into an accent and then a letter, Core Text kept the kerning between
/// the accent and the glyph before it (macOS 27.0.1, 2026-12-22).
///
/// In a font where [`Font::offsets_only_from_kern_table`] holds, the kerning of a pair is the
/// offset of its second glyph, which HarfRust also adds to the advances of both glyphs, and the
/// table kerns the glyphs in visual order. HarfRust placed the marks between the two that it
/// gave an offset from the kerned glyphs, so those move with the glyph they sit on, which comes
/// before them in the text. That is the first glyph of the pair in left-to-right text and the
/// second in right-to-left text. A mark without an offset keeps none, so that the layout still
/// places it as a mark that the font does not attach.
///
/// In a font that kerns with its `GPOS` table, the pairs come in the order of the text. The glyphs
/// from the first glyph's cluster up to the second glyph's cluster then take their positions from
/// shaping that text again, from the cluster before it, with the second glyph's cluster after it
/// as context only. They keep their positions when both glyphs belong to one cluster, when the
/// first glyph has the advance that the font gives it and no offset, or when shaping again gives
/// other glyphs.
///
/// # Errors
///
/// The errors of [`shape_range`].
fn remove_kerning_across_stops(
    shaping: (&ShaperFont<'_, '_>, &ShapePlans),
    input: &Input<'_>,
    point_size: f32,
    features: &[Feature],
    buffer: &mut Buffer,
) -> Result<(), Error> {
    let font = input.font;
    let from_kern_table = font.offsets_only_from_kern_table();
    if !from_kern_table && font.model().tables().gpos().is_err() {
        return Ok(());
    }
    let classes = font.glyph_classes();
    let passing = classes.as_ref().filter(|_| !from_kern_table);
    let classed_as_mark = |info: &GlyphInfo| {
        classes
            .as_ref()
            .is_some_and(|classes| classes.get(GlyphId::new(info.glyph_id)) == 3)
    };
    let source = input.text.get(input.range.clone()).unwrap_or_default();
    let stops = (passing.is_none()
        && classes.is_some()
        && buffer.glyph_infos().iter().any(classed_as_mark))
        || (!source.is_ascii()
            && source.chars().any(|character| {
                stops_kerning(font, character, passing)
                    || (classes.is_none() && is_nonspacing_mark(character))
            }));
    if !stops {
        return Ok(());
    }
    let sources = classes.is_none().then(|| separate_marks(input, buffer));
    let is_mark = |index: usize| {
        sources.as_ref().map_or_else(
            || classed_as_mark(&buffer.glyph_infos()[index]),
            |marks| marks[index],
        )
    };
    let pairs = pairs_across_stops(input, buffer, is_mark, (passing, from_kern_table));
    if from_kern_table {
        let backward = buffer.direction() == Direction::RightToLeft;
        let positions = buffer.glyph_positions_mut();
        for (first, second) in pairs {
            let kerning = positions[second].x_offset;
            if kerning != 0 && positions[second].x_advance != 0 {
                positions[first].x_advance = positions[first].x_advance.saturating_sub(kerning);
                positions[second].x_advance = positions[second].x_advance.saturating_sub(kerning);
                positions[second].x_offset = 0;
                let placed = positions[first + 1..second]
                    .iter_mut()
                    .filter(|between| between.x_offset != 0 || between.y_offset != 0);
                for between in placed {
                    between.x_offset = if backward {
                        between.x_offset.saturating_sub(kerning)
                    } else {
                        between.x_offset.saturating_add(kerning)
                    };
                }
            }
        }
        return Ok(());
    }
    for (first, second) in pairs {
        let info = buffer.glyph_infos()[first];
        let position = buffer.glyph_positions()[first];
        let (start, end) = (info.cluster, buffer.glyph_infos()[second].cluster);
        if start == end
            || (position.x_offset == 0
                && position.x_advance == shaping.0.glyph_h_advance(GlyphId::new(info.glyph_id)))
        {
            continue;
        }
        let before = adjacent_cluster(buffer, first, false).unwrap_or(start);
        let window = Input {
            range: usize::try_from(before).map_err(|_| Error::InvalidRange)?
                ..usize::try_from(end).map_err(|_| Error::InvalidRange)?,
            ..*input
        };
        let shaped = shape_range(shaping, &window, point_size, features)?;
        let held = glyphs_of_clusters(buffer, before..end);
        let same = shaped.glyph_infos().len() == held.len()
            && shaped
                .glyph_infos()
                .iter()
                .zip(&buffer.glyph_infos()[held.clone()])
                .all(|(again, kept)| {
                    again.glyph_id == kept.glyph_id && again.cluster == kept.cluster
                });
        if !same {
            continue;
        }
        let positions = &mut buffer.glyph_positions_mut()[held];
        for ((kept, again), info) in positions
            .iter_mut()
            .zip(shaped.glyph_positions())
            .zip(shaped.glyph_infos())
        {
            if info.cluster >= start {
                *kept = *again;
            }
        }
    }
    Ok(())
}

/// Returns whether each glyph of `buffer`, which holds the glyphs of `input`, stands for nonspacing
/// marks in a cluster whose text holds a nonspacing mark as a character of its own.
fn separate_marks(input: &Input<'_>, buffer: &Buffer) -> Vec<bool> {
    let (marks, _) = glyph_sources(
        input.font,
        (input.text, input.range.end),
        buffer,
        None,
        is_nonspacing_mark,
    );
    marks
}

/// Returns the indices in `buffer` of each pair of glyphs that the kerning of HarfRust takes
/// together across a glyph where Core Text stops kerning, with `is_mark` telling which glyphs are
/// marks and `passing` holding the glyph classes of a font that kerns with its `GPOS` table, as
/// [`stops_kerning`] takes them. The pairs come in visual order when `visual` holds, as a `kern`
/// table kerns, and in the order of the text otherwise.
///
/// HarfRust passes over the glyph of a mark and over a glyph that hides a character, as
/// [`shaping_hides`] tells. Core Text stops at the former unless `passing` holds, and at the
/// latter when the text of its cluster holds a character where it [`stops_kerning`].
fn pairs_across_stops(
    input: &Input<'_>,
    buffer: &Buffer,
    is_mark: impl Fn(usize) -> bool,
    (passing, visual): (Option<&ClassDef<'_>>, bool),
) -> Vec<(usize, usize)> {
    let infos = buffer.glyph_infos();
    let positions = buffer.glyph_positions();
    let count = infos.len();
    let reversed = !visual && buffer.direction() == Direction::RightToLeft;
    let at = |step: usize| if reversed { count - 1 - step } else { step };
    let hidden = input.font.glyph(' ').map(u32::from);
    let hides =
        |index: usize| Some(infos[index].glyph_id) == hidden && positions[index].x_advance == 0;
    let passed = |step: &usize| hides(at(*step)) || is_mark(at(*step));
    let mut checked = None;
    let mut cluster_stops = |index: usize| {
        let cluster = infos[index].cluster;
        match checked {
            Some((last, stops)) if last == cluster => stops,
            _ => {
                let stops = cluster_text(input, buffer, index)
                    .chars()
                    .any(|character| stops_kerning(input.font, character, passing));
                checked = Some((cluster, stops));
                stops
            }
        }
    };
    let mut pairs = Vec::new();
    let mut step = 0;
    while step < count {
        let index = at(step);
        let stops = (passing.is_none() && is_mark(index))
            || (hides(index) && !is_mark(index) && cluster_stops(index));
        if !stops {
            step += 1;
            continue;
        }
        let next = (step + 1..count).find(|step| !passed(step));
        if let (Some(first), Some(next)) = ((0..step).rev().find(|step| !passed(step)), next) {
            pairs.push((at(first), at(next)));
        }
        step = next.map_or(count, |next| next + 1);
    }
    pairs
}

/// Returns the text of the cluster of the glyph at `index` in `buffer`, which holds the glyphs
/// of `input`.
fn cluster_text<'a>(input: &Input<'a>, buffer: &Buffer, index: usize) -> &'a str {
    let end = adjacent_cluster(buffer, index, true)
        .and_then(|end| usize::try_from(end).ok())
        .unwrap_or(input.range.end);
    usize::try_from(buffer.glyph_infos()[index].cluster)
        .ok()
        .and_then(|start| input.text.get(start..end))
        .unwrap_or_default()
}

/// Returns the cluster that follows the cluster of the glyph at `index` in the text of `buffer`
/// when `after` holds, and the cluster that comes before it otherwise, in a buffer whose clusters
/// only grow or only shrink.
fn adjacent_cluster(buffer: &Buffer, index: usize, after: bool) -> Option<u32> {
    let infos = buffer.glyph_infos();
    let cluster = infos[index].cluster;
    let other = |info: &GlyphInfo| (info.cluster != cluster).then_some(info.cluster);
    if after == (buffer.direction() == Direction::RightToLeft) {
        infos[..index].iter().rev().find_map(other)
    } else {
        infos[index + 1..].iter().find_map(other)
    }
}

/// Returns the indices of the glyphs of `buffer` whose clusters lie in `clusters`, which follow
/// each other in a buffer whose clusters only grow or only shrink.
fn glyphs_of_clusters(buffer: &Buffer, clusters: Range<u32>) -> Range<usize> {
    let infos = buffer.glyph_infos();
    if buffer.direction() == Direction::RightToLeft {
        infos.partition_point(|info| info.cluster >= clusters.end)
            ..infos.partition_point(|info| info.cluster >= clusters.start)
    } else {
        infos.partition_point(|info| info.cluster < clusters.start)
            ..infos.partition_point(|info| info.cluster < clusters.end)
    }
}

/// Shapes the characters of `buffer` with `font` and `features` in the direction, script and
/// language of `input`, at `point_size` points when there is one, with the plan for them that
/// `plans` keeps.
///
/// # Errors
///
/// [`Error::Shaping`] when HarfRust cannot shape the text.
fn shape_in_place(
    (font, plans): (&ShaperFont<'_, '_>, &ShapePlans),
    input: &Input<'_>,
    buffer: &mut Buffer,
    point_size: Option<f32>,
    features: &[Feature],
) -> Result<(), Error> {
    let properties = input.properties;
    buffer.set_direction(match properties.direction {
        WritingDirection::LeftToRight => Direction::LeftToRight,
        WritingDirection::RightToLeft => Direction::RightToLeft,
    });
    buffer.set_script(Some(input.script));
    buffer.set_language(
        properties
            .language
            .and_then(|tag| Language::from_str(tag).ok()),
    );
    buffer.set_flags(input.flags);
    let plan = plans.plan(font, buffer, features);
    let options = ShapeOptions::new()
        .plan(Some(&plan))
        .point_size(point_size)
        .features(features);
    harfrust::shape(font, buffer, options).map_err(|_| Error::Shaping)?;
    if buffer.allocation_successful() {
        Ok(())
    } else {
        Err(Error::Shaping)
    }
}

/// The scripts in which Core Text keeps the `hmtx` advances of marks in the fonts that
/// [`set_mark_advances`] covers.
///
/// Core Text kept those advances in 844 cases of text in the Brahmic scripts of this list in such
/// system fonts, and the layout gives its width in 824. The other 20 are Tibetan in Kailasa, which
/// has a `GPOS` table. It kept them in 12 cases of Miao text in Geneva as well. Keeping the
/// advances gave Core Text's width in 76 of 216 cases of Mongolian text against 26 without them.
/// Hebrew text matched Core Text in as many cases either way, so it is left out (macOS 27.0.1,
/// 2026-12-19).
const KEEPS_MARK_ADVANCES: [Script; 10] = [
    Script::DEVANAGARI,
    Script::GUJARATI,
    Script::GURMUKHI,
    Script::LAO,
    Script::MIAO,
    Script::MONGOLIAN,
    Script::SINHALA,
    Script::TAMIL,
    Script::THAI,
    Script::TIBETAN,
];

/// What [`set_mark_advances`] does with the advance of a glyph.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MarkAdvance {
    /// A glyph that stands for nonspacing marks, which takes the advance of a mark.
    Mark,
    /// The glyph of a nonspacing mark that starts a line, as [`mark_starts_line`] decides, which
    /// keeps its `hmtx` advance.
    Leading,
    /// A glyph that the font's `GDEF` table classes as a mark but that stands for other
    /// characters, which keeps its `hmtx` advance as Core Text keeps it.
    Classed,
    /// Any other glyph, which keeps the advance that HarfRust gives it.
    Shaped,
}

/// Gives the glyphs of `buffer` the advances that Core Text gives marks when the font of `input`
/// has a `morx` or `mort` table and no `kerx` table, as [`mark_advances`] tells them apart. A mark
/// keeps the advance that `shaper` gives it from the `hmtx` table in a script of
/// [`KEEPS_MARK_ADVANCES`]. Elsewhere it has none, apart from a mark that starts a line, as
/// [`mark_starts_line`] decides, in a font without a `GPOS` table, which keeps that advance
/// wherever shaping moved it among the marks after it. A glyph that the font classes as a mark but
/// that stands for no mark keeps its advance too. Apple Color Emoji classes the second hand of
/// `"\u{1FAF1}\u{1F3FB}\u{200D}\u{1FAF2}\u{1F3FE}"` as a mark, and Core Text draws it over the
/// first with its advance (macOS 27.0.1, 2026-12-19).
///
/// HarfRust 0.16.2 takes these advances away only in a build with link-time optimization, where it
/// picks its default shaper for such a font, and keeps them in other builds
/// ([harfrust#736](https://github.com/harfbuzz/harfrust/issues/736), read 2026-12-19). It also
/// picks its default shaper for a script of [`KEEPS_MARK_ADVANCES`] when the font's `GSUB` table
/// lacks that script. Setting the advances here gives the same glyphs in every build. In 13,262
/// cases of text with marks in 199 system fonts with a `morx` table, the layout gives Core Text's
/// width in 11,427, against 9,976 with HarfRust's advances in a release build and 9,984 in a debug
/// build, and it gives it in every case where either of those did (macOS 27.0.1, 2026-12-19).
///
/// Marks in Arabic text keep the advances that HarfRust gives them, which it gives in every build.
/// That matched Core Text's width in 198 of 264 cases, against 176 without advances. Core Text
/// takes the advance of a mark after its base away as HarfRust's fallback positioning does, so
/// U+0628 and U+06E3 make 9.38 points in Damascus, and it keeps what a state table of the font's
/// `kern` table moves onto a mark, so U+0628 and U+0670 make 10.87 points in Geeza Pro with 1.92
/// of them on the mark (macOS 27.0.1, 2026-12-19).
///
/// HarfRust puts the marks that start a range in the order of their combining classes, while Core
/// Text keeps the order of the text and the advance of the first. In Baskerville Bold Italic,
/// whose U+031B has an advance of 65,368 units, U+0300, U+031B and `a` make a line 16.57 points
/// wide in Core Text (macOS 27.0.1, 2026-12-19).
///
/// Each mark keeps the offset that HarfRust gives it here, and [`place_unattached_marks`] later
/// moves the marks that the font does not attach. A mark that `GPOS` attaches after a mark whose
/// advance changes therefore moves with the pen in a build where HarfRust gave the earlier mark an
/// advance. No system font with a `morx` table showed that, because 78,888 shapings of marks gave
/// the same positions in a debug and a release build (macOS 27.0.1, 2026-12-19).
fn set_mark_advances(input: &Input<'_>, shaper: &ShaperFont<'_, '_>, buffer: &mut Buffer) {
    let tables = input.font.model().tables();
    if !(tables.morx().is_ok() || tables.mort().is_ok())
        || tables.kerx().is_ok()
        || input.script == Script::ARABIC
    {
        return;
    }
    let keeps = KEEPS_MARK_ADVANCES.contains(&input.script);
    let leading = (!keeps && tables.gpos().is_err())
        .then(|| {
            nonspacing_mark_starting_line(
                input.font,
                input.text,
                (input.properties, input.line),
                &input.range,
            )
        })
        .flatten();
    let Some(kinds) = mark_advances(input, buffer, leading) else {
        return;
    };
    let advances: Vec<Option<i32>> = buffer
        .glyph_infos()
        .iter()
        .zip(kinds)
        .map(|(info, kind)| {
            let glyph = GlyphId::from(u16::try_from(info.glyph_id).ok()?);
            match kind {
                MarkAdvance::Shaped => None,
                MarkAdvance::Mark if !keeps => Some(0),
                _ => Some(shaper.glyph_h_advance(glyph)),
            }
        })
        .collect();
    for (position, advance) in buffer.glyph_positions_mut().iter_mut().zip(advances) {
        if let Some(advance) = advance {
            position.x_advance = advance;
        }
    }
}

/// Returns what [`set_mark_advances`] does with each glyph of `buffer`, or `None` when it keeps
/// every advance that HarfRust gives. A glyph stands for characters of the range of `input` as
/// [`glyph_sources`] finds them. The glyph classes of the `GDEF` table of the font decide which
/// glyphs are marks when the font has them, as they do in HarfRust (harfrust 0.16.2, read
/// 2026-12-19), and otherwise a glyph is one when it stands for nonspacing marks. The glyph that
/// stands for the mark at byte `leading` keeps its advance.
fn mark_advances(
    input: &Input<'_>,
    buffer: &Buffer,
    leading: Option<usize>,
) -> Option<Vec<MarkAdvance>> {
    let source = input.text.get(input.range.clone())?;
    let glyph_classes = input.font.glyph_classes();
    let classed: Vec<bool> = buffer
        .glyph_infos()
        .iter()
        .map(|info| {
            glyph_classes
                .as_ref()
                .is_some_and(|classes| classes.get(GlyphId::new(info.glyph_id)) == 3)
        })
        .collect();
    if !source.chars().any(may_stand_for_mark) {
        return classed.contains(&true).then(|| {
            classed
                .iter()
                .map(|&classed| {
                    if classed {
                        MarkAdvance::Classed
                    } else {
                        MarkAdvance::Shaped
                    }
                })
                .collect()
        });
    }
    let (marks, first) = glyph_sources(
        input.font,
        (input.text, input.range.end),
        buffer,
        leading,
        may_stand_for_mark,
    );
    Some(
        marks
            .iter()
            .zip(&classed)
            .enumerate()
            .map(|(index, (&mark, &classed))| match (mark, classed) {
                _ if Some(index) == first => MarkAdvance::Leading,
                (true, true) => MarkAdvance::Mark,
                (true, false) if glyph_classes.is_none() => MarkAdvance::Mark,
                (false, true) => MarkAdvance::Classed,
                _ => MarkAdvance::Shaped,
            })
            .collect(),
    )
}

/// Returns whether a glyph that stands for `character` may stand for a nonspacing mark, because
/// `character` is one or its canonical decomposition holds more than itself.
fn may_stand_for_mark(character: char) -> bool {
    !character.is_ascii()
        && (is_nonspacing_mark(character)
            || CanonicalDecompositionBorrowed::new().decompose(character) != Decomposed::Default)
}

/// Returns whether `character` is a nonspacing mark that is not default ignorable.
fn is_nonspacing_mark(character: char) -> bool {
    CodePointMapData::<GeneralCategory>::new().get(character) == GeneralCategory::NonspacingMark
        && !CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(character)
}

/// Returns whether each glyph of `buffer` stands for nonspacing marks of `text`, as
/// [`ClusterSources`] tells them in the text of its cluster, which ends at the next cluster or at
/// `end`, and the index of the glyph that stands for the character at byte `leading`. The glyphs
/// of a cluster whose text holds no character that `holds_marks` accepts stand for none.
fn glyph_sources(
    font: &Font,
    (text, end): (&str, usize),
    buffer: &Buffer,
    leading: Option<usize>,
    holds_marks: fn(char) -> bool,
) -> (Vec<bool>, Option<usize>) {
    let infos = buffer.glyph_infos();
    let mut order: Vec<usize> = (0..infos.len()).collect();
    if buffer.direction() == Direction::RightToLeft {
        order.reverse();
    }
    order.sort_by_key(|&index| infos[index].cluster);
    let clusters: Vec<&[usize]> = order
        .chunk_by(|&first, &second| infos[first].cluster == infos[second].cluster)
        .collect();
    let start = |glyphs: &&[usize]| {
        glyphs
            .first()
            .and_then(|&index| usize::try_from(infos[index].cluster).ok())
    };
    let mut marks = vec![false; infos.len()];
    let mut first = None;
    let mut sources = ClusterSources::default();
    for (position, glyphs) in clusters.iter().enumerate() {
        let Some(from) = start(glyphs) else {
            continue;
        };
        let to = clusters.get(position + 1).and_then(start).unwrap_or(end);
        let source = text.get(from..to).unwrap_or_default();
        if !source.chars().any(holds_marks) {
            continue;
        }
        let ids = glyphs.iter().map(|&index| infos[index].glyph_id);
        sources.read(font, (source, from), ids, leading);
        for (slot, &index) in glyphs.iter().enumerate() {
            let (mark, leads) = sources.stands_for(slot);
            marks[index] = mark;
            if mark && leads && first.is_none() {
                first = Some(index);
            }
        }
    }
    (marks, first)
}

/// What a glyph of a cluster stands for, as [`ClusterSources`] finds it.
#[derive(Clone, Copy)]
enum Source {
    /// A part of a character's canonical decomposition, by its index among the parts.
    Part(usize),
    /// A whole character, by its index among the characters.
    Character(usize),
    /// The parts that no other glyph stands for.
    Rest,
}

/// A character of a cluster's text.
struct ClusterCharacter {
    offset: usize,
    character: char,
    /// The glyph that the font maps the character to, or 0.
    glyph: u32,
    /// Whether a glyph stands for a part of the character's decomposition.
    has_part_glyph: bool,
    /// Whether a glyph stands for the whole character.
    has_glyph: bool,
}

/// A part of the canonical decomposition of a character of a cluster's text.
struct Part {
    /// The index of the character among the characters.
    owner: usize,
    /// Whether the part comes first in the decomposition.
    first: bool,
    character: char,
    /// The glyph that the font maps the part to, or `u32::MAX`, which no glyph has.
    glyph: u32,
    /// Whether a glyph stands for the part.
    has_glyph: bool,
}

/// Tells which glyphs of a cluster stand for which characters of its text. Each glyph stands for a
/// part of a canonical decomposition that the font maps to it, or else for a character that it maps
/// to it, the first glyph for the first such part or character and so on. A character that the font
/// does not map counts for glyph 0, and a part that it does not map counts for none, because
/// HarfRust decomposes a character only into parts that the font maps (harfrust 0.16.2, read
/// 2026-12-19). Any other glyph, such as one that normalization composed or a substitution put in
/// place, stands for the parts that no other glyph stands for. Times draws U+0308 and U+0301 as the
/// glyph of U+0344 (macOS 27.0.1, 2026-12-19). When the glyphs are the glyphs that the font maps
/// the characters to, one for each in their order, each glyph stands for its character.
///
/// [`glyph_sources`] reads every cluster into one of these, which keeps its storage from one
/// cluster to the next.
#[derive(Default)]
struct ClusterSources {
    characters: Vec<ClusterCharacter>,
    parts: Vec<Part>,
    /// The cluster's glyphs in the order of the text.
    glyphs: Vec<u32>,
    /// What each glyph stands for.
    sources: Vec<Source>,
    /// The byte offset of the character that [`ClusterSources::stands_for`] asks about.
    leading: Option<usize>,
    /// Whether the parts that no glyph stands for are all nonspacing marks, with at least one.
    rest_marks: bool,
    /// Whether the parts that no glyph stands for hold the first part of the character at
    /// `leading`.
    rest_leads: bool,
    /// The canonical decomposition of one character.
    decomposition: Vec<char>,
    /// The glyphs that [`ClusterSources::pair_with_characters`] pairs, by their index.
    slots: Vec<usize>,
    /// The ids of the glyphs in `slots`.
    keys: Vec<u32>,
    /// The characters that those glyphs may stand for, by their index.
    candidates: Vec<usize>,
    /// The glyphs that the font maps the parts or the characters that [`pair_by_glyph`] pairs to.
    candidate_keys: Vec<u32>,
    /// What [`pair_by_glyph`] paired each glyph with.
    paired: Vec<Option<usize>>,
}

impl ClusterSources {
    /// Reads the cluster whose text `source` starts at byte `from` of the text, with `glyphs` in
    /// the order of the text, as `font` draws it, and the character at byte `leading`.
    fn read(
        &mut self,
        font: &Font,
        (source, from): (&str, usize),
        glyphs: impl Iterator<Item = u32>,
        leading: Option<usize>,
    ) {
        let nominal = |character: char| u32::from(font.glyph(character).unwrap_or(0));
        self.glyphs.clear();
        self.glyphs.extend(glyphs);
        self.characters.clear();
        self.characters.extend(
            source
                .char_indices()
                .map(|(offset, character)| ClusterCharacter {
                    offset: from + offset,
                    character,
                    glyph: nominal(character),
                    has_part_glyph: false,
                    has_glyph: false,
                }),
        );
        self.sources.clear();
        self.parts.clear();
        self.leading = leading;
        self.rest_marks = false;
        self.rest_leads = false;
        if self.glyphs.len() == self.characters.len()
            && self
                .glyphs
                .iter()
                .zip(&self.characters)
                .all(|(&glyph, character)| glyph != 0 && glyph == character.glyph)
        {
            self.sources
                .extend((0..self.characters.len()).map(Source::Character));
            return;
        }
        for (owner, character) in self.characters.iter().enumerate() {
            self.decomposition.clear();
            extend_canonical_decomposition(character.character, &mut self.decomposition);
            self.parts.extend(
                self.decomposition
                    .iter()
                    .enumerate()
                    .map(|(index, &part)| Part {
                        owner,
                        first: index == 0,
                        character: part,
                        glyph: font.glyph(part).map_or(u32::MAX, u32::from),
                        has_glyph: false,
                    }),
            );
        }
        self.pair_with_parts();
        self.pair_with_characters();
        let mut any = false;
        let mut all_marks = true;
        for part in &self.parts {
            if part.has_glyph || self.characters[part.owner].has_glyph {
                continue;
            }
            any = true;
            all_marks &= is_nonspacing_mark(part.character);
            self.rest_leads |= part.first && Some(self.characters[part.owner].offset) == leading;
        }
        self.rest_marks = any && all_marks;
    }

    /// Pairs the glyphs with the parts that the font maps to them.
    fn pair_with_parts(&mut self) {
        self.candidate_keys.clear();
        self.candidate_keys
            .extend(self.parts.iter().map(|part| part.glyph));
        pair_by_glyph(&self.glyphs, &self.candidate_keys, &mut self.paired);
        for &paired in &self.paired {
            self.sources.push(paired.map_or(Source::Rest, Source::Part));
            if let Some(part) = paired {
                self.parts[part].has_glyph = true;
                let owner = self.parts[part].owner;
                self.characters[owner].has_part_glyph = true;
            }
        }
    }

    /// Pairs the glyphs that stand for no part with the characters that the font maps to them and
    /// that no glyph stands for a part of.
    fn pair_with_characters(&mut self) {
        self.slots.clear();
        self.slots.extend(
            self.sources
                .iter()
                .enumerate()
                .filter(|&(_, source)| matches!(source, Source::Rest))
                .map(|(slot, _)| slot),
        );
        self.keys.clear();
        self.keys
            .extend(self.slots.iter().map(|&slot| self.glyphs[slot]));
        self.candidates.clear();
        self.candidates.extend(
            self.characters
                .iter()
                .enumerate()
                .filter(|(_, character)| !character.has_part_glyph)
                .map(|(index, _)| index),
        );
        self.candidate_keys.clear();
        self.candidate_keys.extend(
            self.candidates
                .iter()
                .map(|&index| self.characters[index].glyph),
        );
        pair_by_glyph(&self.keys, &self.candidate_keys, &mut self.paired);
        for (&slot, &paired) in self.slots.iter().zip(&self.paired) {
            if let Some(paired) = paired {
                let owner = self.candidates[paired];
                self.sources[slot] = Source::Character(owner);
                self.characters[owner].has_glyph = true;
            }
        }
    }

    /// Returns whether the glyph at `slot` of the cluster stands for nonspacing marks, and whether
    /// it stands for the character at the byte `leading` that [`ClusterSources::read`] took or for
    /// the first part of its decomposition.
    fn stands_for(&self, slot: usize) -> (bool, bool) {
        let leads = |owner: usize| Some(self.characters[owner].offset) == self.leading;
        match self.sources.get(slot) {
            Some(&Source::Part(part)) => {
                let part = &self.parts[part];
                (
                    is_nonspacing_mark(part.character),
                    part.first && leads(part.owner),
                )
            }
            Some(&Source::Character(owner)) => (
                is_nonspacing_mark(self.characters[owner].character),
                leads(owner),
            ),
            Some(Source::Rest) => (self.rest_marks, self.rest_leads),
            None => (false, false),
        }
    }

    /// Returns the character or the part of a decomposition that the glyph at `slot` stands for,
    /// after a key that sorts the glyphs of the cluster in the order of the text. Returns `None`
    /// for a glyph that stands for the parts that no other glyph stands for.
    fn character(&self, slot: usize) -> Option<((usize, usize), char)> {
        match *self.sources.get(slot)? {
            Source::Part(part) => {
                let part_of = &self.parts[part];
                Some(((part_of.owner, part), part_of.character))
            }
            Source::Character(owner) => Some(((owner, 0), self.characters[owner].character)),
            Source::Rest => None,
        }
    }

    /// Returns the character at `owner`, the first index of a key that
    /// [`ClusterSources::character`] gives, with the glyph that the font maps it to, or 0.
    fn owner(&self, owner: usize) -> Option<(char, u32)> {
        let owner = self.characters.get(owner)?;
        Some((owner.character, owner.glyph))
    }
}

/// Puts in `paired`, for each of `glyphs`, the index of an entry of `candidates` with the same
/// glyph, the first glyph with that id taking the first such entry and so on, in time that grows
/// linearly with the number of both.
fn pair_by_glyph(glyphs: &[u32], candidates: &[u32], paired: &mut Vec<Option<usize>>) {
    paired.clear();
    if candidates.len() <= 64 {
        let mut taken = 0_u64;
        paired.extend(glyphs.iter().map(|&glyph| {
            let candidate = (0..candidates.len())
                .find(|&index| taken & (1 << index) == 0 && candidates[index] == glyph)?;
            taken |= 1 << candidate;
            Some(candidate)
        }));
        return;
    }
    let mut heads: HashMap<u32, usize> = HashMap::with_capacity(candidates.len());
    let mut next = vec![usize::MAX; candidates.len()];
    for (index, &glyph) in candidates.iter().enumerate().rev() {
        if let Some(later) = heads.insert(glyph, index) {
            next[index] = later;
        }
    }
    paired.extend(glyphs.iter().map(|glyph| {
        let head = heads.get_mut(glyph)?;
        let candidate = *head;
        *head = *next.get(candidate)?;
        Some(candidate)
    }));
}

/// Appends the characters of the full canonical decomposition of `character` to `characters`.
fn extend_canonical_decomposition(character: char, characters: &mut Vec<char>) {
    match CanonicalDecompositionBorrowed::new().decompose(character) {
        Decomposed::Default => characters.push(character),
        Decomposed::Singleton(single) => extend_canonical_decomposition(single, characters),
        Decomposed::Expansion(first, second) => {
            extend_canonical_decomposition(first, characters);
            extend_canonical_decomposition(second, characters);
        }
    }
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
/// the adjustment split. No kerning across a mark is left by then, as
/// [`remove_kerning_across_stops`] takes it away.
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
            && characters
                .chars()
                .all(|character| passes_kerning(font, character));
        if !passed_over {
            before = (end == start + 1 && glyphs[start].x_advance != 0.0).then_some(start);
        }
        start = end;
    }
    glyphs
        .iter()
        .all(|glyph| narrow(glyph.x_advance).is_finite() && glyph.x_offset.is_finite())
}

/// Returns whether Core Text kerns the glyphs on either side of `character` as a pair in `font`,
/// a font that kerns with its `kern` table, which it does for a character that shaping hides
/// unless it [`stops_kerning`] there. Times New Roman showed this on macOS 27.0.1 (2026-12-18)
/// between L and a space for U+00AD, U+200B, U+2060, U+2061 and U+FEFF, which it kerned across,
/// and for U+200C, U+200D, U+034F, U+FE0F and U+0301, which it did not.
fn passes_kerning(font: &Font, character: char) -> bool {
    shaping_hides(character) && !stops_kerning(font, character, None)
}

/// Returns whether Core Text keeps a glyph for `character` in `font` that its kerning does not
/// pass over. It keeps one for U+200C, U+200D and U+FE0F, and one for U+034F when the font maps
/// it. Its kerning passes over that glyph only when `passing` holds the glyph classes of a font
/// that kerns with its `GPOS` table and they class the glyph as a mark. Avenir Next and Helvetica
/// stopped kerning `A` and `V` at U+034F, while SF Pro and Optima, which do not map it, kerned
/// them, and so did Arial, which classes its glyph as a mark (macOS 27.0.1, 2026-12-21).
fn stops_kerning(font: &Font, character: char, passing: Option<&ClassDef<'_>>) -> bool {
    let kept = match character {
        '\u{200C}' | '\u{200D}' | '\u{FE0F}' => true,
        '\u{034F}' => font.glyph(character).is_some(),
        _ => false,
    };
    kept && passing
        .zip(font.glyph(character))
        .is_none_or(|(classes, glyph)| classes.get(GlyphId::new(u32::from(glyph))) != 3)
}

/// The scripts in which the layout moves the marks that the font does not attach, as
/// [`place_unattached_marks`] and [`stack_leading_marks`] describe.
///
/// A script is here when Core Text moved such marks in every font that the layout was compared
/// with in text of that script. Devanagari is not, because Core Text left the marks where Arial
/// Unicode MS put them and moved them in Devanagari MT. Thai is not for the same reason, with Arial
/// Unicode MS against Thonburi. Tibetan is not, because Core Text left them in Kailasa and Kokonor
/// and moved them in Arial Unicode MS. In Bengali text in Arial Unicode MS and in Tamil text in
/// Arial Unicode MS and Tamil Sangam MN, Core Text left them where the font put them (macOS 27.0.1,
/// 2026-12-19).
///
/// Old Italic is here for the Hebrew text that [`Font::shapes_hebrew_as_old_italic`] holds for,
/// which has only characters of the Common and Inherited scripts. Core Text centered U+0338 over a
/// zero in such text in the system font, as it does in Common text. Noto Sans Old Italic maps no
/// mark (macOS 27.0.1, 2026-12-21).
const MOVES_UNATTACHED_MARKS: [Script; 14] = [
    Script::ARMENIAN,
    Script::CHEROKEE,
    Script::COMMON,
    Script::CYRILLIC,
    Script::ETHIOPIC,
    Script::GEORGIAN,
    Script::GREEK,
    Script::HAN,
    Script::HANGUL,
    Script::HIRAGANA,
    Script::INHERITED,
    Script::KATAKANA,
    Script::LATIN,
    Script::OLD_ITALIC,
];

/// Moves each nonspacing mark of `glyphs`, which shaping gave the left-to-right range of `input`,
/// that the font does not attach to its base to where Core Text draws it, and returns false when an
/// offset stops being finite.
///
/// Core Text stacks such marks on the cluster's first glyph in the order of the text, each by the
/// rule of its combining class that [`MarkStack::place`] gives, and centers them over that glyph's
/// advance. Over a base without ink, such as a space, the first mark centers but stays on the
/// baseline, and the marks after it stack on its ink. A cluster that starts with a mark or with a
/// character that shaping hides keeps its marks where shaping put them, apart from those that
/// [`stack_leading_marks`] stacks after a mark that starts a line. So does a cluster that holds
/// glyph 0, which stands for a character that the font lacks, as [`place_leading_mark`] leaves it.
///
/// A mark counts as attached when the font has a `GPOS` or a `kerx` table and shaping gave the
/// mark's glyph an offset, and Core Text then leaves every mark of the cluster where the font puts
/// it. Any other mark counts as unattached, also one that HarfRust's fallback positioning placed a
/// 16th of an em from its base in a font without either table. The stack stops at a mark of a
/// class that the layout does not place, at a mark with an advance, and at a mark whose glyph the
/// font's `GDEF` table classes as a base and gives no advance, as STIX Two Math and Verdana do
/// with their combining marks. In a font without either table, Core Text draws a mark whose glyph `GDEF` classes as
/// a base with the glyph's advance, as Georgia draws its combining grave. That glyph is the one
/// that the font maps the mark to, so U+0344 takes no advance in Georgia, which classes its glyph
/// for U+0344 as no base, though shaping draws it as the glyphs of U+0308 and U+0301. The acute
/// that shaping takes from the decomposition of Á before U+0323 takes none either, because Core
/// Text draws it as part of the letter.
///
/// HarfRust keeps the advances of marks in Hangul text, where Core Text gives none to a mark that
/// it stacks. Apple SD Gothic Neo has an advance for U+0336, and Core Text draws 한 and U+0336 as
/// wide as 한 alone. The stack takes that advance away and does not stop at the mark, so a mark
/// that it does not reach keeps its advance. Core Text keeps it too after an old syllable that the
/// font draws with several glyphs, such as ᄒᆞᆫ (iOS 27.2 simulator and macOS 27.0.1,
/// 2026-12-25).
///
/// In 3,635 cases of `b` and a mark in 281 system fonts, the layout puts every glyph where Core
/// Text does in 3,603, against 1,006 without these moves. In 7,591 cases of `b` or `x` and two
/// marks in 254 fonts, it does in 7,371, against 695 (macOS 27.0.1, 2026-12-19).
fn place_unattached_marks(
    instance: &FontInstance,
    input: &Input<'_>,
    glyphs: &mut [ShapedGlyph],
) -> bool {
    if !MOVES_UNATTACHED_MARKS.contains(&input.script)
        || !glyphs
            .windows(2)
            .any(|pair| pair[0].cluster == pair[1].cluster)
    {
        return true;
    }
    let marks = MarkFont::of(instance);
    let mut sources = ClusterSources::default();
    let mut finite = true;
    let mut start = 0;
    while start < glyphs.len() {
        let end = (start + 1..glyphs.len())
            .find(|&end| glyphs[end].cluster != glyphs[start].cluster)
            .unwrap_or(glyphs.len());
        let from = usize::try_from(glyphs[start].cluster).unwrap_or(usize::MAX);
        let to = glyphs.get(end).map_or(input.range.end, |next| {
            usize::try_from(next.cluster).unwrap_or(usize::MAX)
        });
        let source = input.text.get(from..to).unwrap_or_default();
        let base = end - start > 1
            && source
                .chars()
                .next()
                .is_some_and(|first| !is_mark(first) && !shaping_hides(first));
        let missing = glyphs[start..end].iter().any(|glyph| glyph.id == 0);
        if base && !missing && source.chars().any(may_stand_for_mark) {
            let cluster = &mut glyphs[start..end];
            let ids = cluster.iter().map(|glyph| u32::from(glyph.id));
            sources.read(&instance.font, (source, from), ids, None);
            finite &= marks.place_on_base(&sources, cluster, input.script);
        }
        start = end;
    }
    finite
}

/// Stacks the marks of `cluster`, the glyphs of a range's first cluster in the order that Core
/// Text draws them, on the mark that starts the line, whose glyph is at `index`, after
/// [`place_leading_mark`] moved the cluster. `source` is the cluster's text in `script`, `stacked`
/// tells which glyphs Core Text stacks on that mark, and `shaped` holds the glyphs as shaping gave
/// them.
///
/// Core Text stacks each such mark that the font does not attach on the ink of the mark that starts
/// the line, in the order of the text, as [`place_unattached_marks`] stacks marks on a base. It
/// centers the mark over the cluster's advance without the advances that shaping gave the glyphs
/// that it does not stack, or over the ink of the first mark when that leaves no advance. The marks
/// of a cluster that [`stack_later_glyphs`] holds back for a decomposition stay where shaping put
/// them. In 14,688 cases of two marks and `a` in 254 system fonts, the layout puts every glyph
/// where Core Text does in 14,388, against 780 without these moves (macOS 27.0.1, 2026-12-19).
fn stack_leading_marks(
    instance: &FontInstance,
    cluster: &mut [ShapedGlyph],
    source: &str,
    script: Script,
    index: usize,
    stacked: &[bool],
    shaped: &[ShapedGlyph],
) {
    if !MOVES_UNATTACHED_MARKS.contains(&script) {
        return;
    }
    let marks = MarkFont::of(instance);
    let stacks = |slot: usize| slot == index || stacked[slot];
    if (0..cluster.len()).any(|slot| stacks(slot) && marks.is_attached(&shaped[slot])) {
        return;
    }
    let mut sources = ClusterSources::default();
    let ids = cluster.iter().map(|glyph| u32::from(glyph.id));
    sources.read(&instance.font, (source, 0), ids, None);
    let mut later: Vec<((usize, usize), usize, char)> = (0..cluster.len())
        .filter(|&slot| slot != index && stacked[slot])
        .filter_map(|slot| {
            let (key, character) = sources.character(slot)?;
            Some((key, slot, character))
        })
        .collect();
    later.sort_unstable_by_key(|&(key, ..)| key);
    let Some(base) = marks.ink(cluster[index].id) else {
        return;
    };
    let pens = pens(cluster, 0.0);
    let base = base.moved(
        pens[index] + f64::from(cluster[index].x_offset),
        cluster[index].y_offset,
    );
    let unstacked: f64 = (0..cluster.len())
        .filter(|&slot| !stacks(slot))
        .map(|slot| shaped[slot].x_advance)
        .sum();
    let width = cluster.iter().map(|glyph| glyph.x_advance).sum::<f64>() - unstacked;
    let span = if width > 0.0 {
        (0.0, width)
    } else {
        (base.left, base.right)
    };
    let mut stack = marks.stack(span, Some(base));
    for (_, slot, character) in later {
        let Some(placement) = mark_placement(character) else {
            break;
        };
        if shaped[slot].x_advance != 0.0 {
            break;
        }
        if let Some(ink) = marks.ink(cluster[slot].id) {
            let (x, y) = stack.place(ink, placement, pens[slot]);
            cluster[slot].x_offset = narrow(x);
            cluster[slot].y_offset = narrow(y);
        }
    }
}

/// Returns where the pen is at each glyph of `glyphs`, from `pen` at the first.
fn pens(glyphs: &[ShapedGlyph], pen: f64) -> Vec<f64> {
    glyphs
        .iter()
        .scan(pen, |pen, glyph| {
            let at = *pen;
            *pen += glyph.x_advance;
            Some(at)
        })
        .collect()
}

/// How Core Text places a nonspacing mark that the font does not attach, by its combining class,
/// as [`MarkStack::place`] gives it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MarkPlacement {
    Above,
    AboveRight,
    AttachedAboveRight,
    DoubleAbove,
    Below,
    AttachedBelow,
    DoubleBelow,
    Overlay,
    Enclosing,
}

/// Returns how Core Text places `character` when the font does not attach it, or `None` for a
/// character that the layout leaves where shaping puts it. That holds for a character that is not a
/// mark, for a spacing mark, and for a nonspacing mark of another combining class, such as the
/// classes of single scripts, below 200.
///
/// The classes Below and Iota Subscript share a rule, and an enclosing mark has a rule of its own.
fn mark_placement(character: char) -> Option<MarkPlacement> {
    if CodePointMapData::<GeneralCategory>::new().get(character) == GeneralCategory::EnclosingMark {
        return Some(MarkPlacement::Enclosing);
    }
    if !is_nonspacing_mark(character) {
        return None;
    }
    let class = CodePointMapData::<CanonicalCombiningClass>::new().get(character);
    [
        (CanonicalCombiningClass::Above, MarkPlacement::Above),
        (
            CanonicalCombiningClass::AboveRight,
            MarkPlacement::AboveRight,
        ),
        (
            CanonicalCombiningClass::AttachedAboveRight,
            MarkPlacement::AttachedAboveRight,
        ),
        (
            CanonicalCombiningClass::DoubleAbove,
            MarkPlacement::DoubleAbove,
        ),
        (CanonicalCombiningClass::Below, MarkPlacement::Below),
        (CanonicalCombiningClass::IotaSubscript, MarkPlacement::Below),
        (
            CanonicalCombiningClass::AttachedBelow,
            MarkPlacement::AttachedBelow,
        ),
        (
            CanonicalCombiningClass::DoubleBelow,
            MarkPlacement::DoubleBelow,
        ),
        (CanonicalCombiningClass::Overlay, MarkPlacement::Overlay),
    ]
    .into_iter()
    .find(|&(placed, _)| placed == class)
    .map(|(_, placement)| placement)
}

/// What placing the marks that a font does not attach reads from the font.
struct MarkFont<'a> {
    instance: &'a FontInstance,
    /// Points to a font unit.
    scale: f64,
    /// Whether the font has a `GPOS` or a `kerx` table, either of which can attach a mark.
    attaches: bool,
    classes: Option<ClassDef<'a>>,
    /// The x-height and the cap height of the font in points, read once a mark needs them.
    heights: OnceCell<(f64, f64)>,
}

impl<'a> MarkFont<'a> {
    fn of(instance: &'a FontInstance) -> Self {
        let tables = instance.font.model().tables();
        Self {
            instance,
            scale: instance.drawn_size() / f64::from(instance.font.model().units_per_em().max(1)),
            attaches: tables.gpos().is_ok() || tables.kerx().is_ok(),
            classes: instance.font.glyph_classes(),
            heights: OnceCell::new(),
        }
    }

    /// Returns the ink of `glyph` from its origin, or `None` when it draws none.
    fn ink(&self, glyph: u16) -> Option<Ink> {
        Ink::of(self.instance, glyph, self.scale)
    }

    /// Returns whether the font's `GDEF` table classes `glyph` as a base.
    fn is_base(&self, glyph: u16) -> bool {
        self.classes
            .as_ref()
            .is_some_and(|classes| classes.get(GlyphId::from(glyph)) == 1)
    }

    /// Returns the advance of `glyph` in points from the font's `hmtx` table, scaled by the `a`
    /// of the font's matrix.
    fn advance(&self, glyph: u16) -> f64 {
        let advance = self
            .instance
            .font
            .model()
            .glyph_metrics()
            .h_advance(GlyphId::from(glyph));
        f64::from(advance) * self.scale * f64::from(self.instance.matrix.a)
    }

    /// Returns whether the font attached `glyph`, which it can only do with a `GPOS` or a `kerx`
    /// table, so that shaping gave the glyph an offset.
    fn is_attached(&self, glyph: &ShapedGlyph) -> bool {
        self.attaches && (glyph.x_offset != 0.0 || glyph.y_offset != 0.0)
    }

    /// Returns the x-height and the cap height of the font in points.
    fn heights(&self) -> (f64, f64) {
        *self.heights.get_or_init(|| {
            let font = &self.instance.font;
            let d = f64::from(self.instance.matrix.d);
            (
                d * font.x_height() * self.scale,
                d * font.cap_height() * self.scale,
            )
        })
    }

    /// Returns the stack on `base`, the ink of a base or `None` for a base that draws none, with
    /// `span` as the box that marks center over.
    fn stack(&self, span: (f64, f64), base: Option<Ink>) -> MarkStack {
        let ink = base.unwrap_or(Ink {
            left: span.0,
            right: span.1,
            bottom: 0.0,
            top: 0.0,
        });
        MarkStack {
            span,
            base: ink,
            top: ink.top,
            bottom: ink.bottom,
            empty: base.is_none(),
            heights: self.heights(),
        }
    }

    /// Places the marks of `cluster`, a cluster whose glyphs `sources` has read, as
    /// [`place_unattached_marks`] describes, and returns false when an offset stops being finite.
    /// It measures from the cluster's own pen, so that the text before the cluster cannot change
    /// how the offsets round. `script` is the script of the text.
    fn place_on_base(
        &self,
        sources: &ClusterSources,
        cluster: &mut [ShapedGlyph],
        script: Script,
    ) -> bool {
        let first = cluster[0];
        let Some(mut later) = (1..cluster.len())
            .map(|slot| {
                let (key, character) = sources.character(slot)?;
                Some((key, slot, character))
            })
            .collect::<Option<Vec<_>>>()
        else {
            return true;
        };
        if later
            .iter()
            .any(|&(_, slot, _)| self.is_attached(&cluster[slot]))
        {
            return true;
        }
        later.sort_unstable_by_key(|&(key, ..)| key);
        if !self.attaches {
            for &((owner, _), slot, _) in &later {
                let Some((character, glyph)) = sources.owner(owner) else {
                    continue;
                };
                let drawn = u16::try_from(glyph)
                    .ok()
                    .filter(|&glyph| glyph != 0)
                    .unwrap_or(cluster[slot].id);
                if is_nonspacing_mark(character) && self.is_base(drawn) {
                    cluster[slot].x_advance = self.advance(cluster[slot].id);
                    cluster[slot].x_offset = 0.0;
                    cluster[slot].y_offset = 0.0;
                }
            }
        }
        if script == Script::HANGUL {
            for &(_, slot, character) in &later {
                let glyph = &mut cluster[slot];
                if !is_nonspacing_mark(character)
                    || mark_placement(character).is_none()
                    || self.is_base(glyph.id)
                {
                    break;
                }
                glyph.x_advance = 0.0;
            }
        }
        let pens = pens(cluster, 0.0);
        let origin = f64::from(first.x_offset);
        let base = self
            .ink(first.id)
            .map(|ink| ink.moved(origin, first.y_offset));
        let mut stack = self.stack((origin, origin + self.advance(first.id)), base);
        for (_, slot, character) in later {
            let glyph = cluster[slot];
            let Some(placement) = mark_placement(character) else {
                break;
            };
            if glyph.x_advance != 0.0 || self.is_base(glyph.id) && self.advance(glyph.id) == 0.0 {
                break;
            }
            if let Some(ink) = self.ink(glyph.id) {
                let (x, y) = stack.place(ink, placement, pens[slot]);
                cluster[slot].x_offset = narrow(x);
                cluster[slot].y_offset = narrow(y);
            }
        }
        cluster.iter().all(|glyph| {
            narrow(glyph.x_advance).is_finite()
                && glyph.x_offset.is_finite()
                && glyph.y_offset.is_finite()
        })
    }
}

/// The box around the ink of a glyph in points, as Core Text draws the glyph under the font's
/// matrix, from the glyph's origin or from the start of the range and the baseline.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ink {
    pub(crate) left: f64,
    pub(crate) right: f64,
    pub(crate) bottom: f64,
    pub(crate) top: f64,
}

impl Ink {
    /// Returns the ink of `glyph` from its origin, with `scale` points to a font unit, or `None`
    /// when the glyph draws no ink. Under the font's matrix, the ink is the box around the four
    /// corners of the glyph's bounding box after the matrix, as [`overhang`] measures it.
    fn of(instance: &FontInstance, glyph: u16, scale: f64) -> Option<Self> {
        drawn_extents(&instance.font, glyph)
            .map(|extents| Self::under(instance.matrix, extents, scale))
    }

    /// Returns the ink that fills `extents` under a matrix, as [`Self::of`] does.
    fn under(matrix: FontMatrix, extents: OutlineExtents<f32>, scale: f64) -> Self {
        let FontMatrix { a, c, d, .. } = matrix;
        let (a, c, d) = (f64::from(a), f64::from(c), f64::from(d));
        let top = f64::from(extents.y_bearing);
        let bottom = top - f64::from(extents.height);
        let left = f64::from(extents.x_bearing);
        let right = left + f64::from(extents.width);
        Self {
            left: a.mul_add(left, (c * bottom).min(c * top)) * scale,
            right: a.mul_add(right, (c * bottom).max(c * top)) * scale,
            bottom: d * bottom * scale,
            top: d * top * scale,
        }
    }

    /// Returns the same ink with its top above its bottom, which a matrix that turns the glyph
    /// upside down exchanges.
    fn upright(self) -> Self {
        Self {
            bottom: self.bottom.min(self.top),
            top: self.bottom.max(self.top),
            ..self
        }
    }

    pub(crate) fn has_height(&self) -> bool {
        self.top > self.bottom
    }

    /// Returns this ink with its origin at `x` along the baseline and `y` above it.
    fn moved(self, x: f64, y: f32) -> Self {
        let y = f64::from(y);
        Self {
            left: self.left + x,
            right: self.right + x,
            bottom: self.bottom + y,
            top: self.top + y,
        }
    }

    fn center(&self) -> f64 {
        f64::midpoint(self.left, self.right)
    }

    fn middle(&self) -> f64 {
        f64::midpoint(self.bottom, self.top)
    }
}

/// The ink of a base and of the marks that Core Text has stacked on it so far, in points from the
/// start of the range and the baseline.
#[derive(Clone, Copy, Debug)]
struct MarkStack {
    /// The left and right ends of the box that marks center over, which is the base's advance or
    /// the ink of a base that has no box of its own.
    span: (f64, f64),
    /// The ink of the base, or its box for a base that draws no ink.
    base: Ink,
    top: f64,
    bottom: f64,
    /// Whether no ink is stacked yet, because the base draws none.
    empty: bool,
    /// The x-height and the cap height of the font in points.
    heights: (f64, f64),
}

impl MarkStack {
    /// Returns the offsets that put a mark whose glyph draws `ink` from its origin, at `pen`, where
    /// Core Text draws it by `placement`, and stacks its ink.
    ///
    /// A mark of the class Above centers its ink over the box and goes above the ink so far by a
    /// gap, and one of the class Below goes below it by that gap. The gap is an eighth of the cap
    /// height when the top of the ink so far reaches the cap height, and a fifth of the x-height
    /// otherwise, from the top even for a mark below. A mark of the class Attached Below touches
    /// the ink below it, and the classes Double Above and Double Below center the ink over the
    /// right end of the box instead. The classes Above Right and Attached Above Right put the right
    /// end of the ink at the right end of the base's ink, above the ink so far by the gap or
    /// touching it. An overlay centers its ink over the box and at half the cap height, and the
    /// marks after it stack on its ink too. An enclosing mark centers its ink on the base's ink.
    /// Under a slanted matrix, the slanted ink is what centers.
    fn place(&mut self, ink: Ink, placement: MarkPlacement, pen: f64) -> (f64, f64) {
        let (x_height, cap_height) = self.heights;
        let gap = if self.top >= cap_height {
            cap_height / 8.0
        } else {
            x_height / 5.0
        };
        let y = match placement {
            _ if self.empty => 0.0,
            MarkPlacement::Above | MarkPlacement::AboveRight | MarkPlacement::DoubleAbove => {
                self.top + gap - ink.bottom
            }
            MarkPlacement::AttachedAboveRight => self.top - ink.bottom,
            MarkPlacement::Below | MarkPlacement::DoubleBelow => self.bottom - gap - ink.top,
            MarkPlacement::AttachedBelow => self.bottom - ink.top,
            MarkPlacement::Overlay => cap_height / 2.0 - ink.middle(),
            MarkPlacement::Enclosing => self.base.middle() - ink.middle(),
        };
        match placement {
            _ if self.empty => {
                (self.top, self.bottom) = (y + ink.top, y + ink.bottom);
                self.empty = false;
            }
            MarkPlacement::Above
            | MarkPlacement::AboveRight
            | MarkPlacement::AttachedAboveRight
            | MarkPlacement::DoubleAbove => self.top = y + ink.top,
            MarkPlacement::Below | MarkPlacement::AttachedBelow | MarkPlacement::DoubleBelow => {
                self.bottom = y + ink.bottom;
            }
            MarkPlacement::Overlay => {
                self.top = self.top.max(y + ink.top);
                self.bottom = self.bottom.min(y + ink.bottom);
            }
            MarkPlacement::Enclosing => {}
        }
        let x = match placement {
            MarkPlacement::Above
            | MarkPlacement::Below
            | MarkPlacement::AttachedBelow
            | MarkPlacement::Overlay => f64::midpoint(self.span.0, self.span.1) - ink.center(),
            MarkPlacement::DoubleAbove | MarkPlacement::DoubleBelow => self.span.1 - ink.center(),
            MarkPlacement::AboveRight | MarkPlacement::AttachedAboveRight => {
                self.base.right - ink.right
            }
            MarkPlacement::Enclosing => self.base.center() - ink.center(),
        };
        (x - pen, y)
    }
}

/// The base of a grapheme cluster whose marks take other fonts than the base, with the marks that
/// Core Text has stacked on it so far, in points from the base's pen and the baseline.
///
/// Core Text places a mark from another font by the rules of [`place_unattached_marks`], in text of
/// every script and direction, with the x-height and the cap height of the mark's own font. It does
/// so only on a base that one glyph draws, and leaves the marks after an emoji or after a letter
/// with a vowel sign, such as กี, at the pen. That held for each mark from U+0300
/// to U+036F, from U+0483 to U+0489 and from U+20D0 to U+20F0 that has no advance and took another
/// font than its letter in the system font, after letters of 10 scripts that run from left to right.
/// A nonspacing mark takes no advance on such a base, whatever its font gives it (iOS 27.2
/// simulator, 2026-12-25).
#[derive(Clone, Copy, Debug)]
pub(crate) struct SplitBase {
    stack: MarkStack,
    /// Where the pen is after the base in the order of the glyphs, which is at the base in
    /// right-to-left text.
    pen: f64,
}

impl SplitBase {
    /// Returns the base that `glyphs` in the font of `instance` draw for `source`, the text of the
    /// grapheme cluster before its marks in other fonts, or `None` when the marks stay at the pen.
    pub(crate) fn of(
        instance: &FontInstance,
        source: &str,
        glyphs: &[ShapedGlyph],
        direction: WritingDirection,
    ) -> Option<Self> {
        let ([glyph], Some(first)) = (glyphs, source.chars().next()) else {
            return None;
        };
        if glyph.id == 0
            || is_mark(first)
            || shaping_hides(first)
            || instance.font.has_color_tables()
            || instance.font.is_last_resort()
        {
            return None;
        }
        let marks = MarkFont::of(instance);
        let origin = f64::from(glyph.x_offset);
        let ink = marks
            .ink(glyph.id)
            .map(|ink| ink.moved(origin, glyph.y_offset));
        Some(Self {
            stack: marks.stack((origin, origin + glyph.x_advance), ink),
            pen: match direction {
                WritingDirection::LeftToRight => glyph.x_advance,
                WritingDirection::RightToLeft => 0.0,
            },
        })
    }

    /// Moves the marks of `glyphs`, which the font of `instance` draws for `source`, the text of
    /// the grapheme cluster that follows in that font, to where Core Text stacks them, and returns
    /// the base with them on it.
    ///
    /// Returns `None` when the marks after them stay at the pen. That starts at the same marks as
    /// in [`place_unattached_marks`], and at a mark that the font lacks.
    pub(crate) fn stack(
        mut self,
        instance: &FontInstance,
        source: &str,
        glyphs: &mut [ShapedGlyph],
        direction: WritingDirection,
    ) -> Option<Self> {
        let marks = MarkFont::of(instance);
        self.stack.heights = marks.heights();
        if direction == WritingDirection::RightToLeft {
            glyphs.reverse();
        }
        let mut sources = ClusterSources::default();
        let ids = glyphs.iter().map(|glyph| u32::from(glyph.id));
        sources.read(&instance.font, (source, 0), ids, None);
        let mut order: Vec<_> = (0..glyphs.len())
            .filter_map(|slot| {
                let (key, character) = sources.character(slot)?;
                Some((key, slot, character))
            })
            .collect();
        order.sort_unstable_by_key(|&(key, ..)| key);
        let mut stacks = order.len() == glyphs.len() && !instance.font.is_last_resort();
        for (_, slot, character) in order {
            let glyph = &mut glyphs[slot];
            let placement = mark_placement(character).filter(|_| {
                stacks
                    && glyph.id != 0
                    && (glyph.x_advance == 0.0 || is_nonspacing_mark(character))
                    && !marks.is_base(glyph.id)
            });
            let Some(placement) = placement else {
                stacks = false;
                break;
            };
            glyph.x_advance = 0.0;
            if let Some(ink) = marks.ink(glyph.id) {
                let (x, y) = self.stack.place(ink, placement, self.pen);
                glyph.x_offset = narrow(x);
                glyph.y_offset = narrow(y);
            }
        }
        if direction == WritingDirection::RightToLeft {
            glyphs.reverse();
        }
        stacks.then_some(self)
    }
}

/// Whether the layout keeps a mark that starts a line in place when `font` shapes the mark in
/// `direction` with text of `script` after it.
///
/// These are the scripts where Core Text was seen to keep such a mark in place, in a font without a
/// `morx` table. In a font with one, Core Text moves the mark in these scripts too, but the layout
/// keeps it in place under a right-to-left override, as [`shape`] describes.
fn keeps_leading_marks(font: &Font, script: Script, direction: WritingDirection) -> bool {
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
    ) && (direction == WritingDirection::RightToLeft || font.model().tables().morx().is_err())
}

/// Marks `glyphs`, which shaping gave the range of `input`, as unsafe to concatenate up to and
/// including the cluster of the mark that starts the range after characters that
/// [`shaping_hides`], or up to the first other character when the range starts with a mark that
/// shaping hides, and moves the cluster of the mark that [`leading_mark`] finds
/// as [`place_leading_mark`] describes when that mark starts a line. It does not move when
/// [`keeps_leading_marks`] holds for the instance's font, the script of `input` and the range's
/// direction, or [`keeps_attached_marks`] holds for the mark with the shaper font and features of
/// `shaping`. In a right-to-left range of a right-to-left paragraph, it moves only when
/// [`visible_text_follows`] the mark on its line, and [`mark_deciding_glyphs`] marks the glyphs
/// that decide it.
fn mark_leading_cluster(
    instance: &FontInstance,
    input: &Input<'_>,
    shaping: (&ShaperFont<'_, '_>, &ShapePlans, &[Feature]),
    glyphs: &mut [ShapedGlyph],
) -> Result<(), Error> {
    let (text, range, script) = (input.text, input.range.clone(), input.script);
    let (properties, line) = (input.properties, input.line);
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
    for glyph in glyphs.iter_mut() {
        if glyph.cluster < prefix_end {
            glyph.unsafe_to_concat = true;
        }
    }
    let Some((offset, mark, hidden)) = leading_mark(font, shaped) else {
        return Ok(());
    };
    let mark_offset = base + offset;
    let starts_line = mark_starts_line(font, text, (properties, line), base, hidden);
    let mark_cluster = u32::try_from(mark_offset).map_err(|_| Error::InvalidRange)?;
    let (cluster_start, end, cluster_glyphs) = mark_cluster_bounds(glyphs, mark_cluster, range.end);
    let moves = starts_line
        && !keeps_leading_marks(font, script, direction)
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
                mark_deciding_glyphs(glyphs, text, cluster_start, decision);
                decision.0
            }
        };
    let moves = moves && !keeps_attached_marks(shaping, input, mark_offset)?;
    for glyph in glyphs.iter_mut() {
        if glyph.cluster <= cluster_start {
            glyph.unsafe_to_concat = true;
        }
    }
    if moves {
        mark_direction_deciding_glyphs(glyphs, shaped, (base, cluster_start), (script, direction));
    }
    let cluster = &mut glyphs[cluster_glyphs];
    if moves {
        let cluster_offset = usize::try_from(cluster_start).map_err(|_| Error::InvalidRange)?;
        let before_mark = text[cluster_offset..mark_offset].chars().count();
        let source = &text[cluster_offset..end];
        place_leading_mark(
            instance,
            cluster,
            source,
            before_mark,
            direction,
            script,
            shapes_right_to_left(script, direction, shaped),
        );
    }
    if cluster.iter().any(|glyph| {
        !(narrow(glyph.x_advance).is_finite()
            && glyph.x_offset.is_finite()
            && glyph.y_offset.is_finite())
    }) {
        return Err(Error::InvalidPointSize);
    }
    Ok(())
}

/// Returns whether Core Text keeps the marks from byte `mark_offset` of the text of `input` in
/// place on a line that starts there, right after a space. It keeps them when the font's `mkmk`
/// feature attaches one of them to another and nothing attaches any of them to the space, as
/// HarfRust shapes U+0020 and the marks up to the first other character in the range of `input`
/// with the shaper font and features of `shaping`, and again without `mkmk`.
///
/// In Arial at 17 points and 24 points wide, `"ab \u{308}\u{301}ab"` breaks after the space, and
/// the second line's `a` lies at 0, because the acute attaches to the dieresis. U+0308 alone moves,
/// and so do U+0323 before U+0308 and both marks at the start of a paragraph. STIX Two Text
/// attaches marks to the space, and there the marks move too. U+200C between the marks keeps Core
/// Text from attaching them, while U+034F, which is a mark, does not. Of 2,304 pairs of 24 Latin
/// marks in Arial, Arial Bold, Times New Roman and Microsoft Sans Serif, macOS kept 880 in place.
/// This rule keeps those 880 and 48 more whose line is as wide either way (macOS 27.0.1,
/// 2026-12-19).
///
/// HarfRust ignores the `GDEF` table of the Tahoma that macOS ships, as HarfBuzz does, so it
/// attaches no mark to another there, and 212 pairs that macOS keeps in place move.
///
/// # Errors
///
/// [`Error::Shaping`] when HarfRust cannot shape the marks.
fn keeps_attached_marks(
    (font, plans, features): (&ShaperFont<'_, '_>, &ShapePlans, &[Feature]),
    input: &Input<'_>,
    mark_offset: usize,
) -> Result<bool, Error> {
    let text = input.text;
    if input.line.line_start != Some(mark_offset) || !text[..mark_offset].ends_with(' ') {
        return Ok(false);
    }
    let marks_end = text[mark_offset..input.range.end]
        .char_indices()
        .find(|&(_, character)| !is_mark(character))
        .map_or(input.range.end, |(offset, _)| mark_offset + offset);
    if text[mark_offset..marks_end].chars().nth(1).is_none() {
        return Ok(false);
    }
    let offsets = |features: &[Feature]| {
        let mut buffer = Buffer::new();
        buffer.push_str(&text[mark_offset - 1..marks_end]);
        shape_in_place((font, plans), input, &mut buffer, None, features).map(|()| {
            buffer
                .glyph_positions()
                .iter()
                .map(|position| (position.x_offset, position.y_offset))
                .collect::<Vec<_>>()
        })
    };
    let unattached = offsets(&[features, &[Feature::new(Tag::new(b"mkmk"), 0, ..)]].concat())?;
    Ok(unattached.iter().all(|&offset| offset == (0, 0)) && offsets(features)? != unattached)
}

/// Returns the start of the cluster of `glyphs` that holds the mark at byte `mark_cluster`, the
/// byte where the next cluster starts, or `range_end` when none does, and the places of that
/// cluster's glyphs in `glyphs`.
fn mark_cluster_bounds(
    glyphs: &[ShapedGlyph],
    mark_cluster: u32,
    range_end: usize,
) -> (u32, usize, Range<usize>) {
    let cluster_start = glyphs
        .iter()
        .map(|glyph| glyph.cluster)
        .filter(|&cluster| cluster <= mark_cluster)
        .max()
        .unwrap_or(mark_cluster);
    let end = glyphs
        .iter()
        .map(|glyph| glyph.cluster)
        .filter(|&cluster| cluster > cluster_start)
        .min()
        .map_or(range_end, |next| next as usize);
    let first = glyphs
        .iter()
        .position(|glyph| glyph.cluster == cluster_start)
        .unwrap_or(0);
    let count = glyphs[first..]
        .iter()
        .take_while(|glyph| glyph.cluster == cluster_start)
        .count();
    (cluster_start, end, first..first + count)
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

/// Marks the glyphs of `glyphs` after the cluster that starts at `cluster_start` as unsafe to break
/// and to concatenate up to and including the character of `shaped` that decides whether
/// [`shapes_right_to_left`] holds for a line of `script` in `direction` that ends before it.
/// `shaped` is the range's text from byte `base` of the paragraph's text on. That decision depends
/// on a later character only in a left-to-right range of a script that runs right to left, where a
/// decimal digit or a regional indicator with no letter before it makes shaping run left to right
/// until a letter follows. The character that decides is then the first letter after it, or the
/// digit or indicator itself when no letter follows. A line that ends before that character shapes
/// the mark's cluster the other way, which can change whether the font reorders the cluster and so
/// whether its mark moves.
fn mark_direction_deciding_glyphs(
    glyphs: &mut [ShapedGlyph],
    shaped: &str,
    (base, cluster_start): (usize, u32),
    (script, direction): (Script, WritingDirection),
) {
    if direction != WritingDirection::LeftToRight || !right_to_left_script(script) {
        return;
    }
    let categories = CodePointMapData::<GeneralCategory>::new();
    let mut digit = None;
    let mut letter = None;
    for (offset, character) in shaped.char_indices() {
        if GeneralCategoryGroup::Letter.contains(categories.get(character)) {
            letter = Some(offset);
            break;
        }
        if categories.get(character) == GeneralCategory::DecimalNumber
            || ('\u{1F1E6}'..='\u{1F1FF}').contains(&character)
        {
            digit = digit.or(Some(offset));
        }
    }
    let Some(digit) = digit else {
        return;
    };
    let decided_by = base + letter.unwrap_or(digit);
    for glyph in glyphs {
        let cluster = usize::try_from(glyph.cluster).unwrap_or(usize::MAX);
        if glyph.cluster > cluster_start && cluster <= decided_by {
            glyph.unsafe_to_break = true;
            glyph.unsafe_to_concat = true;
        }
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

/// Returns the byte offset in `text` of a mark that follows nothing but characters that are
/// [`hidden_before_mark`] in `font`, at most [`HIDDEN_REACH`] of them, with the mark and how many
/// such characters come before it. A mark that [`shaping_hides`], such as a variation selector
/// that the font maps, ends the search and is no such mark.
pub(crate) fn leading_mark(font: &Font, text: &str) -> Option<(usize, char, usize)> {
    let (hidden, (offset, character)) = text
        .char_indices()
        .take(HIDDEN_REACH + 1)
        .enumerate()
        .find(|&(_, (_, character))| !hidden_before_mark(font, character))?;
    (is_mark(character) && !shaping_hides(character)).then_some((offset, character, hidden))
}

/// Returns whether `character` is a mark, which is a nonspacing, an enclosing or a spacing mark.
fn is_mark(character: char) -> bool {
    GeneralCategoryGroup::Mark.contains(CodePointMapData::<GeneralCategory>::new().get(character))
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

/// Returns the byte offset of a nonspacing mark that starts `range` of `text` and a line, as
/// [`leading_mark`] finds it in `font` and [`mark_starts_line`] decides.
fn nonspacing_mark_starting_line(
    font: &Font,
    text: &str,
    (properties, line): (&SegmentProperties<'_>, &LineProperties),
    range: &Range<usize>,
) -> Option<usize> {
    text.get(range.clone())
        .and_then(|shaped| leading_mark(font, shaped))
        .filter(|&(_, mark, hidden)| {
            is_nonspacing_mark(mark)
                && mark_starts_line(font, text, (properties, line), range.start, hidden)
        })
        .map(|(offset, _, _)| range.start + offset)
}

/// Returns whether a mark that follows byte `base` of `text`, after `hidden` characters that
/// shaping hides, starts a line for Core Text, as [`shape`] describes. It does when [`line_start`]
/// finds the start of its line and the mark's style run, which `properties` gives, does not open
/// with it after that start. A style run that opens with a mark other than a variation selector
/// keeps it in place unless the run starts `text` or a paragraph.
fn mark_starts_line(
    font: &Font,
    text: &str,
    (properties, line): (&SegmentProperties<'_>, &LineProperties),
    base: usize,
    hidden: usize,
) -> bool {
    let style_start = properties.style_run_start;
    line_start(font, text, (properties, line), base, hidden).is_some_and(|line_start| {
        line_start > style_start
            || starts_paragraph(text, style_start)
            || !text[style_start..].chars().next().is_some_and(|first| {
                is_mark(first) && !CodePointSetData::new::<VariationSelector>().contains(first)
            })
    })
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
                    ends_with_mark: is_mark(character),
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
/// line feed, a carriage return or U+2029.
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
/// Visible text is any character that [`is_visible`] accepts in `font`, and a mark after whitespace
/// that shaping does not hide, which counts as visible even when it comes right after the line end.
/// So is a soft hyphen right before `line_end` when the line is `hyphenated`, which draws it as a
/// hyphen.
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
/// draws when `font` does not map it, because iOS does not draw it.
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
/// mark's glyph starts at the pen, and widens the cluster by the part of the mark's reach that the
/// cluster does not already cover, as Core Text measures it. The reach is how far the ink of the
/// glyph that the font maps the mark to would reach left of the cluster's start without the offset
/// that shaping gave the mark's glyph. In a left-to-right range, `direction`, the glyphs first go
/// in the order that [`follow_text_order`] gives them. `script` is the range's script, and
/// `reversed` says that shaping reversed the glyphs.
///
/// The glyphs move by the reach of the glyph that shaping drew, less the advances of the glyphs
/// before it and less its offset, such as from attaching it to another mark. The cluster's last
/// glyph then takes the reach less the advances of the glyphs before the mark's glyph, or the
/// advances of the stacked glyphs when those are more.
///
/// Core Text draws some later marks on the moved mark. Their glyphs are those that
/// [`nominal_glyphs`] gives each later character that [`is_stacked`] accepts and [`drawn_as_base`]
/// rejects, up to the first later spacing mark. The moved mark's own glyphs after its first stack
/// too, because Core Text draws that mark with one glyph where shaping decomposes it, unless
/// [`draws_decomposition`] holds. Their advances go to the cluster's last glyph, so the glyphs
/// after them keep their place. The copies of a glyph in the cluster go to the characters in
/// logical order, so a glyph that stacks for one character and not for a later one stacks only
/// once. That order is the reverse of the cluster's when `reversed` still holds, which happens only
/// in a right-to-left range that shaping ran from right to left, and the cluster's own otherwise.
///
/// Core Text keeps the advance of a spacing mark and of every mark after it. In Arial Unicode MS
/// at 17 points, U+0300, U+0F7F, U+20DD and `a` make a line 41.21 points wide. With U+0483 in
/// place of U+20DD, the line is 31.59 points wide. With U+0483 before U+0F7F instead, it is 25.92
/// points wide, as U+0483 then stacks. Core Text also keeps the advance of a mark that
/// [`drawn_as_base`] accepts. In Georgia, whose `GDEF` table classes the glyph of U+0300 as a
/// base, U+0323, U+0300, U+0300 and `a` make a line 31.05 points wide, with the two grave accents
/// 8.5 points apart (macOS 27.0.1, 2026-12-17).
///
/// Other marks before a stacked mark do not end the stack, though Core Text decides some of them by
/// rules that the layout does not follow. In Arial Unicode MS, a Hebrew point after U+0300 and
/// U+0651 stacks, so U+0300, U+0651, U+05BD and `a` make a line 15.71 points wide, but U+0483 there
/// keeps its advance, so U+0300, U+0651, U+0483 and `a` make one 21.39 points wide, where the
/// layout makes it 15.71 (macOS 27.0.1, 2026-12-18).
///
/// The font's substitutions can replace one of those glyphs. When the cluster holds fewer copies
/// of one than the characters need, every glyph after the mark that no character accounts for
/// counts too. That holds only while the cluster holds every copy that the other later characters
/// need, because a replacement of one of them could not be told apart from the others. For the
/// same reason no glyph stacks when the cluster holds fewer copies of a glyph than the characters
/// need and the glyph would stack for one of them but not for another, as when the font replaces
/// the first of two circumflexes on either side of U+0F7F. The characters that [`shaping_hides`]
/// need no glyphs, because shaping does not keep them.
///
/// The mark is the character of `source`, the cluster's text, after the first `hidden` ones, which
/// shaping hides and which are there because shaping folds them into the mark's cluster. Shaping
/// normalizes the mark in the context of those characters too. Shaping can put the cluster's
/// marks in another order than the text's, so the glyph of the mark is looked for in the cluster,
/// and the first one in logical order counts. Shaping can also decompose the mark, so the glyph
/// looked for is the first that [`nominal_glyphs`] gives it. Core Text draws the glyph that the
/// font maps the mark to instead, so the reach follows that glyph's ink, unless
/// [`draws_decomposition`] holds. When Core Text draws that glyph for a nonspacing mark, which has
/// no advance then unless [`drawn_as_base`] accepts the mark, the glyphs that shaping decomposed
/// the mark into take none either, and they do not count as stacked. In Georgia at 17 points,
/// U+0340, U+0301 and `a` make a line 23.66 points wide, though the grave accent that shaping draws
/// for U+0340 has an advance of 8.5 points, and U+0344, U+0300 and `a` make one 24.69 points wide.
/// Courier New Bold Italic classes its glyph for U+0340 as a base, so there U+0340, U+0301 and `a`
/// make a line 30.61 points wide (macOS 27.0.1, 2026-12-18).
///
/// When shaping gave such a decomposition an advance and did not reverse the cluster, the first
/// glyph after it that does not stack, as [`stacked_glyphs`] tells, starts at the reach, where Core
/// Text's glyph for the mark sits, and so do the glyphs after that one. The glyph that shaping
/// draws for a character that [`shaping_hides`] is never that first glyph. The glyph before it
/// takes the reach, and the cluster's last glyph only the part of the advances of the stacked
/// glyphs beyond it. Georgia classes its grave accent as a base, and U+0340, U+0300 and `a` draw
/// the grave accent of U+0300 at 6.59 points, as Core Text does, and not on the grave accent that
/// shaping draws for U+0340. That grave accent keeps its offset when the glyph of the mark moves
/// right to keep its ink in the line, so it is at 9.78 points under a font matrix whose `c` is
/// -0.25, as in Core Text. In Helvetica Neue Medium the acute accent stacks, and U+0340, U+0301 and
/// `a` draw it at 0.99 points, where Core Text draws it. So do U+0340, U+034F, U+0301 and `a`.
/// Times New Roman gives the decomposition no advance, and the acute accent of U+0340, U+0301 and
/// `a` keeps its offset to 3.5 points, near the 3.3 of Core Text.
///
/// Nothing moves when the cluster holds a different number of such glyphs than [`nominal_glyphs`]
/// gives the mark and the characters after it, as when the font's substitutions replaced the mark
/// and the first such glyph left comes from a later copy. Nothing moves either when the cluster
/// holds a dotted circle that the script's rules or the font's substitutions added as a base for
/// the mark, the font's missing glyph, or visible text, as when shaping a run of right-to-left
/// script in the other direction put the mark after the next character and merged their clusters.
/// The glyphs then also keep the order that shaping gave them. The Noto Sans font for the N'Ko
/// script replaces U+07EB with a dotted circle and the mark, and Core Text draws them where shaping
/// does (macOS 27.0.1, 2026-12-18).
///
/// Core Text also leaves the cluster in place when the font's own reordering drew a later
/// character before the mark, or the mark before a character that shaping hides, so nothing moves
/// then either. After U+200D, Gujarati MT draws U+0ABF before U+0AC5 and its ink, so U+200D,
/// U+0AC5, U+0ABF and U+0A95 make a line 11.66 points wide at 17 points (macOS 27.0.1, 2026-12-17).
/// Devanagari MT draws U+093F before U+200C, so U+200C, U+093F and U+0915 make a line 16.77 points
/// wide, upright and slanted by a `c` of -0.25 alike (macOS 27.0.1, 2026-12-19).
///
/// The layout looks for such a reordering only in a left-to-right range. It compares the glyphs in
/// the order of shaping, as [`shapes_right_to_left`] tells it, so a reversal of the whole cluster
/// does not by itself count as the font's reordering. In a left-to-right range of a right-to-left
/// script, shaping reverses the cluster unless the range holds a digit or a regional indicator and
/// no letter.
///
/// Core Text leaves the cluster in place as well when the mark is a spacing mark, or composes with
/// the character after it into one, and [`keeps_spacing_mark`] holds.
fn place_leading_mark(
    instance: &FontInstance,
    cluster: &mut [ShapedGlyph],
    source: &str,
    hidden: usize,
    direction: WritingDirection,
    script: Script,
    reversed: bool,
) {
    let nominal = nominal_glyphs(&instance.font, source);
    let glyphs = nominal.get(hidden..).unwrap_or_default();
    let (Some(mark), Some(&id)) = (
        source.chars().nth(hidden),
        glyphs.first().and_then(|first| first.first()),
    ) else {
        return;
    };
    let decomposition = draws_decomposition(&instance.font, mark, &glyphs[0]);
    let ink = instance
        .font
        .glyph(mark)
        .filter(|_| !decomposition)
        .unwrap_or(id);
    let slant = if decomposition
        && CodePointMapData::<props::Script>::new().get(mark) == props::Script::Tibetan
    {
        0.0
    } else {
        instance.matrix.c
    };
    let dotted_circle = instance.font.glyph('\u{25CC}');
    if cluster
        .iter()
        .any(|glyph| glyph.id == 0 || Some(glyph.id) == dotted_circle)
        || source
            .chars()
            .any(|character| is_visible(&instance.font, character))
        || keeps_spacing_mark(source, hidden, &glyphs[0])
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
    let reversed = if direction == WritingDirection::LeftToRight {
        let Some(reversed) = follow_text_order(
            cluster,
            source,
            &nominal,
            hidden,
            &instance.font,
            script,
            reversed,
        ) else {
            return;
        };
        reversed
    } else {
        reversed
    };
    let found = if reversed {
        cluster.iter().rposition(|glyph| glyph.id == id)
    } else {
        cluster.iter().position(|glyph| glyph.id == id)
    };
    let Some(index) = found else {
        return;
    };
    let decomposed_end = (ink != id
        && CodePointMapData::<GeneralCategory>::new().get(mark) == GeneralCategory::NonspacingMark
        && !drawn_as_base(&instance.font, mark, &nominal[hidden]))
    .then(|| drop_decomposed_advances(cluster, &nominal, hidden, reversed))
    .flatten();
    let measured = overhang(instance, ink, slant);
    let stacked = stacked_glyphs(
        &instance.font,
        cluster,
        source,
        &nominal,
        hidden,
        index,
        reversed,
    );
    let shaped = cluster.to_vec();
    let (after, held) = measured.map_or((0.0, None), |_| {
        let placeholder = instance.font.glyph(' ');
        stack_later_glyphs(cluster, &stacked, index, (decomposed_end, placeholder))
    });
    let pen: f64 = cluster[..index].iter().map(|glyph| glyph.x_advance).sum();
    if let Some(drawn) = overhang(instance, id, slant) {
        let shift = narrow((f64::from(drawn) - pen - f64::from(cluster[index].x_offset)).max(0.0));
        let shifted = held.map_or(cluster.len(), |held| held + 1);
        for glyph in &mut cluster[..shifted] {
            glyph.x_offset += shift;
        }
    }
    if let Some(measured) = measured {
        let preceding = preceding_advance(cluster, index, (&nominal, hidden), &stacked);
        widen(cluster, (f64::from(measured) - preceding, after), held);
    }
    if direction == WritingDirection::LeftToRight && held.is_none() {
        stack_leading_marks(instance, cluster, source, script, index, &stacked, &shaped);
    }
}

/// Returns the advances of the glyphs of `cluster` before the mark's glyph at `index` that count
/// against the mark's reach. Those are the glyphs of the first `hidden` characters, which come
/// before the mark, and the glyphs that stack, as `stacked` tells. A glyph that [`nominal_glyphs`],
/// in `nominal`, gives only characters after the mark and that does not stack keeps its advance on
/// top of the reach, as it does after the mark. Shaping sorts such a glyph before the mark by
/// combining class in a right-to-left range, which stays in the order of shaping, so U+202B,
/// U+0340, U+0326, `a` and U+202C make a line 26.85 points wide in Georgia at 17 points under a
/// font matrix whose `c` is -0.25, as in Core Text and as without the embedding (macOS 27.0.1,
/// 2026-12-19).
fn preceding_advance(
    cluster: &[ShapedGlyph],
    index: usize,
    (nominal, hidden): (&[Vec<u16>], usize),
    stacked: &[bool],
) -> f64 {
    let own: HashSet<u16> = nominal[..=hidden].iter().flatten().copied().collect();
    let later: HashSet<u16> = nominal[hidden + 1..].iter().flatten().copied().collect();
    cluster[..index]
        .iter()
        .zip(stacked)
        .filter(|&(glyph, &stacks)| stacks || own.contains(&glyph.id) || !later.contains(&glyph.id))
        .map(|(glyph, _)| glyph.x_advance)
        .sum()
}

/// Takes the advances off the glyphs of `cluster` after the moved mark's glyph at `index` that
/// stack on it, as `stacked` tells, and returns how much they gave up. Also returns the place of
/// the glyph that takes the mark's reach, the one before the first glyph after `decomposed_end`
/// that does not stack, as [`place_leading_mark`] describes. That glyph is not `placeholder`, the
/// glyph that shaping draws for a character that [`shaping_hides`].
fn stack_later_glyphs(
    cluster: &mut [ShapedGlyph],
    stacked: &[bool],
    index: usize,
    (decomposed_end, placeholder): (Option<usize>, Option<u16>),
) -> (f64, Option<usize>) {
    let mut after = 0.0;
    for (glyph, &stacks) in cluster.iter_mut().zip(stacked).skip(index + 1) {
        if stacks {
            after += glyph.x_advance;
            glyph.x_advance = 0.0;
        }
    }
    let held = decomposed_end.and_then(|end| {
        (end + 1..cluster.len())
            .find(|&position| !stacked[position] && Some(cluster[position].id) != placeholder)
            .map(|position| position - 1)
    });
    (after, held)
}

/// Widens `cluster` by `reach`, how far the moved mark's ink reaches past the advances of the
/// glyphs before it, or by `stacked`, the advances that the stacked glyphs gave up, when those are
/// more. The glyph at `held` takes the reach, so that the glyphs after it start there, and the
/// cluster's last glyph takes the rest.
fn widen(cluster: &mut [ShapedGlyph], (reach, stacked): (f64, f64), held: Option<usize>) {
    let mut growth = reach.max(stacked);
    if let Some(held) = held {
        cluster[held].x_advance += reach.max(0.0);
        growth -= reach.max(0.0);
    }
    if let Some(last) = cluster.last_mut() {
        last.x_advance += growth;
    }
}

/// Takes the advances off the glyphs of `cluster` that shaping decomposed a mark into, the glyphs
/// that `nominal` gives the character at `hidden`. Each of them takes the first copy of its glyph
/// in the order of shaping that no other has taken, and that order is the reverse of the cluster's
/// when `reversed` holds. Returns the place of the last of them, or `None` when there is none,
/// when shaping gave none of them an advance, or when the cluster is reversed. No advance changes
/// when the cluster holds more or fewer copies of one of those glyphs than `nominal` gives the
/// cluster's characters, as when the font's substitutions replace one of them, because a copy
/// could then belong to another character.
fn drop_decomposed_advances(
    cluster: &mut [ShapedGlyph],
    nominal: &[Vec<u16>],
    hidden: usize,
    reversed: bool,
) -> Option<usize> {
    let decomposed = nominal.get(hidden)?;
    let copies = |id: u16| cluster.iter().filter(|glyph| glyph.id == id).count();
    let mapped = |id: u16| {
        nominal
            .iter()
            .flatten()
            .filter(|&&glyph| glyph == id)
            .count()
    };
    if decomposed.iter().any(|&own| copies(own) != mapped(own)) {
        return None;
    }
    let mut taken = vec![false; cluster.len()];
    let mut end = None;
    let mut advanced = false;
    for &own in decomposed {
        let found = shaping_positions(cluster.len(), reversed)
            .find(|&position| cluster[position].id == own && !taken[position]);
        if let Some(position) = found {
            taken[position] = true;
            advanced |= cluster[position].x_advance != 0.0;
            cluster[position].x_advance = 0.0;
            end = end.max(Some(position));
        }
    }
    end.filter(|_| advanced && !reversed)
}

/// Returns whether Core Text leaves a cluster in place whose mark, the character of `source` after
/// its first `hidden` ones, is a spacing mark or composes canonically with the character after it
/// into one. It does when shaping decomposes the mark into more than one glyph, as `decomposed`
/// holds, or when two characters next to each other from the mark on compose canonically, though
/// shaping draws the same glyphs as for the composed character.
///
/// Kannada MN splits its glyph for U+0CC7 into those of U+0CC6 and U+0CD5, and in a font matrix
/// whose `c` is -0.25 at 17 points, Core Text leaves U+0CC7 in place before U+0CBE and U+0C95, and
/// U+0CC6 before U+0CD5 and U+0C95, where U+0CC6 alone moves 2.67 points (macOS 27.0.1,
/// 2026-12-19). In Bangla Sangam MN at 17 points, U+200C, U+09C0, U+09C7, U+09BE and U+0995 make a
/// line 36.69 points wide, while U+09CB in place of U+09C7 and U+09BE moves the mark and makes the
/// line 43.97 points wide. A nonspacing mark moves either way, so U+09C1 in place of U+09C0 makes
/// both lines 38.02 points wide, and in Sinhala MN, U+200D, U+0DD4, U+0DD9, U+0DCF and U+0D9A make
/// a line 44.96 points wide, as with U+0DDC in place of U+0DD9 and U+0DCF (macOS 27.0.1,
/// 2026-12-18).
fn keeps_spacing_mark(source: &str, hidden: usize, decomposed: &[u16]) -> bool {
    let categories = CodePointMapData::<GeneralCategory>::new();
    let mut characters = source.chars().skip(hidden);
    let Some(mark) = characters.next() else {
        return false;
    };
    characters
        .next()
        .and_then(|next| CanonicalCompositionBorrowed::new().compose(mark, next))
        .is_some_and(|composed| categories.get(composed) == GeneralCategory::SpacingMark)
        || categories.get(mark) == GeneralCategory::SpacingMark
            && (decomposed.len() > 1 || composes(source, hidden))
}

/// Returns whether two characters next to each other in `source`, a cluster's text, compose
/// canonically from the mark on, which follows the first `hidden` characters.
fn composes(source: &str, hidden: usize) -> bool {
    let composition = CanonicalCompositionBorrowed::new();
    let characters: Vec<char> = source.chars().skip(hidden).collect();
    characters
        .windows(2)
        .any(|pair| composition.compose(pair[0], pair[1]).is_some())
}

/// Puts the glyphs of `cluster`, a cluster that starts a left-to-right line, in the order in which
/// Core Text draws them, and returns whether they are still in the reverse of the text's order, as
/// `reversed` says shaping put them. Returns `None` when Core Text leaves the cluster in place,
/// because [`reordered_by_font`] holds for the glyphs before and after the first glyph that
/// [`nominal_glyphs`] gives the mark in `nominal`, in the order of shaping. The mark follows the
/// first `hidden` characters of `source`, the cluster's text.
///
/// The glyphs go back in the text's order, as [`put_in_text_order`] describes with the glyph that
/// `font` draws for a space as the placeholder and the places that [`text_ranks`] gives the copies
/// of a glyph that the font attached, when `script` runs right to left, or when
/// [`sorted_by_class`] says that sorting alone moved them. Otherwise they keep the order of
/// shaping. Myanmar MN draws U+103A before U+1037, and Kokonor joins U+0F72 of the first of two
/// U+0F73 with the U+0F7E after it, and Core Text keeps both orders at 17 points.
///
/// Sorted glyphs of a script that runs left to right also keep the order of shaping when each mark
/// after the moved one up to the first spacing mark is one that Core Text stacks and the font draws
/// one of them with an advance, as [`stacks_spacing_marks`] tells. Core Text draws such a glyph so
/// that it ends where the mark before it sits, as the order of shaping puts it, and not on that
/// mark. Arial Unicode MS has no `morx` table and gives U+302C an advance of 17 points, and U+0361,
/// U+302C and `a` draw U+302C at 0 points in Core Text and in the order of shaping, where the
/// text's order would stack it on the moved mark at 17 points. Core Text draws it at 0 points with
/// the spacing mark U+0F7F after it too (macOS 27.0.1, 2026-12-18). Cochin's `hmtx` table gives
/// the cedilla an advance, so U+0323, U+0327 and `g` keep the order of shaping, with the cedilla
/// first. Cochin has a `morx` table, so both marks have no advance, as [`set_mark_advances`] gives
/// them. [`stack_leading_marks`] then puts the cedilla below the dot at 0.48 points, where Core
/// Text draws it (macOS 27.0.1, 2026-12-19).
fn follow_text_order(
    cluster: &mut [ShapedGlyph],
    source: &str,
    nominal: &[Vec<u16>],
    hidden: usize,
    font: &Font,
    script: Script,
    reversed: bool,
) -> Option<bool> {
    let Some(&id) = nominal.get(hidden).and_then(|glyphs| glyphs.first()) else {
        return Some(reversed);
    };
    let order: Vec<u16> = shaping_positions(cluster.len(), reversed)
        .map(|position| cluster[position].id)
        .collect();
    if order
        .iter()
        .position(|&glyph| glyph == id)
        .is_some_and(|step| {
            reordered_by_font(
                (&order[..step], &order[step + 1..]),
                source,
                nominal,
                (hidden, font.glyph(' ')),
            )
        })
    {
        return None;
    }
    let placeholder = font.glyph(' ');
    let ranks = text_ranks(cluster, (source, nominal), reversed, (false, placeholder));
    if right_to_left_script(script)
        || sorted_by_class(source, nominal, &ranks)
            && !stacks_spacing_marks(font, source, nominal, hidden)
    {
        let ranks = text_ranks(cluster, (source, nominal), reversed, (true, placeholder));
        put_in_text_order(cluster, source, nominal, &ranks, reversed, placeholder);
        return Some(false);
    }
    Some(reversed)
}

/// Returns whether each character of `source`, a cluster's text, after the mark that follows its
/// first `hidden` characters and before the first spacing mark after it is a mark that Core Text
/// stacks, and `font` draws one of them with an advance. A character stacks here as in
/// [`stacked_glyphs`]: each part of its canonical decomposition stacks, as [`is_stacked`] tells,
/// and `font` does not class its glyph as a base, as [`drawn_as_base`] tells. It has an advance
/// when `font` gives one to each glyph that [`nominal_glyphs`] gives it in `nominal`. The
/// characters that [`shaping_hides`] do not count.
fn stacks_spacing_marks(font: &Font, source: &str, nominal: &[Vec<u16>], hidden: usize) -> bool {
    let metrics = font.model().glyph_metrics();
    let categories = CodePointMapData::<GeneralCategory>::new();
    let later: Vec<(char, &Vec<u16>)> = source
        .chars()
        .zip(nominal)
        .skip(hidden + 1)
        .filter(|&(character, _)| !shaping_hides(character))
        .take_while(|&(character, _)| categories.get(character) != GeneralCategory::SpacingMark)
        .collect();
    later.iter().all(|&(character, glyphs)| {
        canonical_parts(character).into_iter().all(is_stacked)
            && !drawn_as_base(font, character, glyphs)
    }) && later.iter().any(|&(_, glyphs)| {
        !glyphs.is_empty()
            && glyphs
                .iter()
                .all(|&glyph| metrics.h_advance(GlyphId::from(glyph)) > 0.0)
    })
}

/// Returns whether sorting by combining class explains the order in which shaping put the glyphs of
/// a cluster, so that the layout can undo it. `ranks` holds the place of each glyph, in the order
/// of shaping, among the glyphs that [`nominal_glyphs`] gives the characters of `source`, the
/// cluster's text, in `nominal`, as [`text_ranks`] finds it. Sorting explains the order when those
/// places ascend once each glyph also counts by the run it sorts in and by its class.
///
/// The canonical ordering of Unicode moves a glyph only among the glyphs next to it whose classes
/// are not 0, and it keeps glyphs of one class in the text's order. A character that shaping hides
/// ends such a run too. Shaping sorts the parts of a character that it decomposes apart, so each
/// glyph takes the class of the part of the canonical decomposition that it stands for. HarfRust
/// sorts a few marks in another order than their classes give, as it puts U+0F74 before U+0F72 in
/// Kokonor, and the order then counts as the font's.
///
/// The ranks cannot show that sorting alone moved the glyphs when the font replaced a glyph of a
/// character that shaping keeps, or when more glyphs belong to no character than the text has
/// characters that shaping hides, so the order then counts as the font's too. Kokonor makes glyphs
/// of its own of U+0F80, U+0F7E and the first part of U+0F77, and Telugu Sangam MN draws U+0C48
/// with a glyph of its own, and Core Text keeps the order of shaping in both at 17 points. Georgia
/// draws U+034F with a glyph that belongs to no character, and Core Text puts U+0326 after U+0340
/// there, so U+034F, U+0340, U+0326 and `a` make a line 23.66 points wide (macOS 27.0.1,
/// 2026-12-18).
fn sorted_by_class(source: &str, nominal: &[Vec<u16>], ranks: &[Option<usize>]) -> bool {
    let classes = CodePointMapData::<CanonicalCombiningClass>::new();
    let mut keys = Vec::with_capacity(ranks.len());
    let mut kept = Vec::with_capacity(ranks.len());
    let mut hidden = 0;
    let mut start = 0;
    let mut previous = CanonicalCombiningClass::NotReordered;
    for (character, glyphs) in source.chars().zip(nominal) {
        let parts = canonical_parts(character);
        if shaping_hides(character) {
            hidden += 1;
            previous = CanonicalCombiningClass::NotReordered;
        }
        for index in 0..glyphs.len() {
            let part = if parts.len() == glyphs.len() {
                parts[index]
            } else {
                character
            };
            let class = classes.get(part);
            if class == CanonicalCombiningClass::NotReordered
                || previous == CanonicalCombiningClass::NotReordered
            {
                start = keys.len();
            }
            previous = class;
            keys.push((start, class));
            kept.push(!shaping_hides(character));
        }
    }
    let mut found = vec![false; keys.len()];
    for &rank in ranks.iter().flatten() {
        if let Some(found) = found.get_mut(rank) {
            *found = true;
        }
    }
    if ranks.iter().filter(|rank| rank.is_none()).count() > hidden
        || found
            .iter()
            .zip(&kept)
            .any(|(&found, &kept)| kept && !found)
    {
        return false;
    }
    let mut last = None;
    ranks.iter().flatten().all(|&rank| {
        let key = keys.get(rank).map(|&(start, class)| (start, class, rank));
        let ascending = last.is_none_or(|last| key.is_some_and(|key| last < key));
        last = key;
        ascending
    })
}

/// Returns the characters of the full canonical decomposition of `character`, which is the
/// character alone when it has none.
fn canonical_parts(character: char) -> Vec<char> {
    match CanonicalDecompositionBorrowed::new().decompose(character) {
        Decomposed::Default => vec![character],
        Decomposed::Singleton(single) => canonical_parts(single),
        Decomposed::Expansion(first, second) => {
            let mut parts = canonical_parts(first);
            parts.push(second);
            parts
        }
    }
}

/// Returns whether the font's own reordering moved the mark of `source`, a cluster's text, past
/// another character whose [`leading_class`] is 0. `earlier` and `later` hold the glyphs that
/// shaping put before and after the mark's glyph, in the order of shaping, and the mark follows the
/// first `hidden` characters, which shaping hides. Sorting by combining class never moves a mark
/// past such a character, so only the font can have done it.
///
/// A character after the mark went before it when the first glyph that [`nominal_glyphs`] gives it,
/// in `nominal`, is among `earlier`. The mark went before one of the first `hidden` characters,
/// when there are any, when `later` holds more of their glyphs than the text has characters after
/// the mark that shaping hides. Their glyphs are `placeholder`, which shaping draws for such a
/// character, and those that `nominal` gives them.
fn reordered_by_font(
    (earlier, later): (&[u16], &[u16]),
    source: &str,
    nominal: &[Vec<u16>],
    (hidden, placeholder): (usize, Option<u16>),
) -> bool {
    let earlier: HashSet<u16> = earlier.iter().copied().collect();
    let own: HashSet<u16> = nominal[..=hidden].iter().flatten().copied().collect();
    let skipped: HashSet<u16> = nominal[..hidden]
        .iter()
        .flatten()
        .copied()
        .chain(placeholder)
        .collect();
    let hidden_after = source
        .chars()
        .skip(hidden + 1)
        .filter(|&character| shaping_hides(character))
        .count();
    source
        .chars()
        .zip(nominal)
        .skip(hidden + 1)
        .filter(|&(character, _)| leading_class(character) == CanonicalCombiningClass::NotReordered)
        .filter_map(|(_, glyphs)| glyphs.first())
        .any(|glyph| earlier.contains(glyph) && !own.contains(glyph))
        || hidden > 0 && later.iter().filter(|glyph| skipped.contains(glyph)).count() > hidden_after
}

/// Returns whether Core Text draws `decomposed`, the glyphs that shaping gives `mark` after it
/// decomposes the mark, with their advances, rather than the glyph that the font maps the mark to.
/// It does so only for a nonspacing mark. Of those, it does so for one that the font does not map,
/// and for one that the font maps to a glyph other than the first of `decomposed` when the mark is
/// of the Tibetan script or when that glyph of the mark's own has an advance in a font with a
/// `morx` table.
/// Kailasa's `morx` table splits its glyph for U+0F75 into the glyphs of U+0F71 and U+0F74, which
/// Core Text draws with their advances, so U+0F75, U+0F87 and U+0F40 make a line 27.42 points wide
/// at 17 points. Arial Unicode MS has no `morx` table, and Core Text draws those glyphs with their
/// advances there too, after a dotted circle, so U+0F75, U+0338 and U+0F40 make a line 40.81 points
/// wide in Core Text and, without that circle, 30.61 in the layout. Iowan Old Style has no `morx`
/// table, and though its glyph for U+0344 has an advance, U+0344, U+0301 and `a` make a line only
/// as wide as `a`, 8.18 points (macOS 27.0.1, 2026-12-18).
fn draws_decomposition(font: &Font, mark: char, decomposed: &[u16]) -> bool {
    CodePointMapData::<GeneralCategory>::new().get(mark) == GeneralCategory::NonspacingMark
        && font.glyph(mark).is_none_or(|glyph| {
            decomposed.first() != Some(&glyph)
                && (CodePointMapData::<props::Script>::new().get(mark) == props::Script::Tibetan
                    || font.model().tables().morx().is_ok()
                        && font.model().glyph_metrics().h_advance(GlyphId::from(glyph)) > 0.0)
        })
}

/// Puts the glyphs of `cluster` in the text's order, in which Core Text draws a cluster in a
/// left-to-right line. Shaping sorts the marks by combining class, and it reverses the glyphs when
/// `reversed` says so, so reversing them again would keep that sorting. Instead, the glyphs go in
/// the order of their `ranks` among the glyphs that [`nominal_glyphs`] gives the characters of
/// `source`, the cluster's text, in `nominal`, as [`text_ranks`] finds them. In Arial Unicode MS at
/// 17 points, Core Text draws U+05B0 after U+0300 at 6.26 points, where it draws the moved grave
/// accent, and U+06ED after U+06DB past the advance of U+06DB, at 6.34 points. In Georgia, it draws
/// U+0326 after U+0300 past the advance of U+0300, at 8.5 points.
///
/// A glyph that belongs to no character takes a place that no other glyph of the cluster takes. The
/// search for it starts after the place of the glyph before it in the order of shaping, which is
/// the reverse of the cluster's when `reversed` holds, and starts again at the first place when no
/// place is left after that one. The glyph that shaping draws for a character
/// that [`shaping_hides`], `placeholder`, takes the place of such a character, and the place of
/// another character only when no such place is left. Such a character has a place even when the
/// font does not map it, since shaping draws `placeholder` for it too. Any other such glyph, as one
/// that the font's substitutions made of two marks, takes only the place of a character that
/// shaping keeps. When no place is left for a glyph, it stays right after the glyph before it, or
/// first when no glyph comes before it.
///
/// Core Text places these glyphs as follows on macOS 27.0.1 (2026-12-18). Arial Unicode MS joins
/// U+064B and U+0651 into one glyph, maps U+200D and does not map U+034F.
///
/// - Arial draws U+200D of U+06E3, U+200D and the digit 1 at 3.2 points, where the mark moves to.
/// - Arial Unicode MS draws the joined glyph of U+06DB, U+064B, U+0651 and the digit 1 at 6.34
///   points, after U+06DB.
/// - It draws the joined glyph of U+06DB, U+200D, U+064B, U+0651 and U+06DB at 6.34 points too.
/// - It draws the joined glyph of U+06E7, U+064B, U+0651, U+06DB and the digit 1 at 0 points,
///   before the advance of U+06DB.
/// - It draws the joined glyphs of U+06DB, U+064B, U+0651, U+200D, U+06DB, U+064B, U+0651 and the
///   digit 1 at 6.34 and 12.68 points.
/// - It draws the joined glyphs of U+06DB, U+200D, U+200D, U+064B, U+0651, U+06DB, U+200D, U+064B,
///   U+0651 and the digit 1 at 6.34 and 12.68 points too.
/// - It draws the joined glyph of U+06DB, U+034F, U+064B, U+0651, U+06DB, U+200D and the digit 1
///   at 6.34 points.
/// - It draws the joined glyph of U+0300, U+064B, U+0651, U+06DB, U+06E3 and the digit 1 at 6.26
///   points, with U+06DB, and not after U+06DB, though sorting puts it after U+06DB.
fn put_in_text_order(
    cluster: &mut [ShapedGlyph],
    source: &str,
    nominal: &[Vec<u16>],
    ranks: &[Option<usize>],
    reversed: bool,
    placeholder: Option<u16>,
) {
    let mut hidden_places = Vec::new();
    let mut ranked_places = Vec::new();
    for (character, glyphs) in source.chars().zip(nominal) {
        let hides = shaping_hides(character);
        for _ in glyphs {
            ranked_places.push(hidden_places.len());
            hidden_places.push(hides);
        }
        if hides && glyphs.is_empty() {
            hidden_places.push(true);
        }
    }
    let total = hidden_places.len();
    let mut visible: Vec<usize> = (0..=total).collect();
    let mut hidden: Vec<usize> = (0..=total).collect();
    for (place, &hides) in hidden_places.iter().enumerate() {
        let other = if hides { &mut visible } else { &mut hidden };
        other[place] = place + 1;
    }
    for &rank in ranks.iter().flatten() {
        let place = ranked_places[rank];
        visible[place] = place + 1;
        hidden[place] = place + 1;
    }
    let mut groups = Vec::with_capacity(cluster.len());
    let mut group = 0;
    for position in shaping_positions(cluster.len(), reversed) {
        group = if let Some(rank) = ranks[position] {
            ranked_places[rank] + 1
        } else {
            let take = |places: &mut Vec<usize>| {
                let mut free = first_free(places, group);
                if free >= total {
                    free = first_free(places, 0);
                }
                (free < total).then(|| {
                    places[free] = free + 1;
                    free + 1
                })
            };
            if Some(cluster[position].id) == placeholder {
                take(&mut hidden).or_else(|| take(&mut visible))
            } else {
                take(&mut visible)
            }
            .unwrap_or(group)
        };
        groups.push((position, group));
    }
    let mut starts = vec![
        0;
        groups
            .iter()
            .map(|&(_, group)| group + 1)
            .max()
            .unwrap_or(0)
    ];
    for &(_, group) in &groups {
        starts[group] += 1;
    }
    let mut next = 0;
    for start in &mut starts {
        let count = *start;
        *start = next;
        next += count;
    }
    let mut ordered = cluster.to_vec();
    for (position, group) in groups {
        ordered[starts[group]] = cluster[position];
        starts[group] += 1;
    }
    cluster.copy_from_slice(&ordered);
}

/// Returns the first place from `from` on that no glyph takes yet, or the last entry of `next` when
/// none is left. `next` points from each taken place toward a later one and from each free place
/// to itself, and the lookup shortens the paths it follows, so a run of lookups takes about linear
/// time.
fn first_free(next: &mut [usize], from: usize) -> usize {
    let mut free = from;
    while next[free] != free {
        free = next[free];
    }
    let mut step = from;
    while step != free {
        let following = next[step];
        next[step] = free;
        step = following;
    }
    free
}

/// Returns, for each glyph of `cluster`, its place among the glyphs that [`nominal_glyphs`] gives
/// the characters of the cluster's text, `nominal`, or `None` for a glyph that belongs to no
/// character. The copies of a glyph go to the characters in the order of shaping, which is the
/// reverse of the cluster's when `reversed` holds.
///
/// When `attached` holds and the copies of a glyph have different offsets, as when the font
/// attached one of them to the mark before it, a copy with an offset that follows the same glyph
/// in the order of shaping as a character's glyph follows in the text goes to that character
/// first, so that it stays with that glyph. In Times New Roman at 17 points, shaping sorts U+0651
/// of U+06DB, U+0615, U+0651 and U+06DB first and attaches the U+06DB after it, and Core Text
/// draws the U+06DB that follows U+0651 in the text raised at 7.44 points and the other at 0.91
/// (macOS 27.0.1, 2026-12-18). A copy without an offset was not attached and goes in the order of
/// shaping wherever it stands. Shaping sorts U+0323 of U+0301, U+0323, U+0301 and `a` first and
/// raises the second acute, and Core Text draws the first acute in the text unraised and the
/// second raised (2026-12-19).
///
/// While the glyphs in the order of shaping are those of `nominal` one for one, apart from those of
/// the characters of `source`, the cluster's text, that [`shaping_hides`] and from `placeholder`,
/// which shaping draws for such a character, shaping moved none of them. Each of those glyphs keeps
/// its own place in that order, whatever its offset, and only the glyphs after them go to
/// characters as above. Sorting by combining class keeps the copies of one character in the text's
/// order and moves a character only toward the start, so the glyphs before the first one it moved
/// are those of the text. The four acutes of U+0301 four times, U+034F, U+0302, U+0327 and `a`
/// thus keep their places, though shaping sorts the marks after U+034F. `placeholder` belongs to
/// no character.
fn text_ranks(
    cluster: &[ShapedGlyph],
    (source, nominal): (&str, &[Vec<u16>]),
    reversed: bool,
    (attached, placeholder): (bool, Option<u16>),
) -> Vec<Option<usize>> {
    let order: Vec<usize> = shaping_positions(cluster.len(), reversed).collect();
    let glyphs: Vec<u16> = nominal.iter().flatten().copied().collect();
    let mut ranks = vec![None; cluster.len()];
    let mut start = 0;
    let mut kept = Vec::with_capacity(glyphs.len());
    for (character, own) in source.chars().zip(nominal) {
        if !shaping_hides(character) {
            kept.extend(start..start + own.len());
        }
        start += own.len();
    }
    let drawn: Vec<usize> = order
        .iter()
        .copied()
        .filter(|&position| Some(cluster[position].id) != placeholder)
        .collect();
    let prefix = drawn
        .iter()
        .zip(&kept)
        .take_while(|&(&position, &rank)| cluster[position].id == glyphs[rank])
        .count();
    let mut ranked = vec![false; glyphs.len()];
    for (&position, &rank) in drawn[..prefix].iter().zip(&kept) {
        ranks[position] = Some(rank);
        ranked[rank] = true;
    }
    if prefix == drawn.len() && prefix == kept.len() {
        return ranks;
    }
    let offsets = |glyph: &ShapedGlyph| (glyph.x_offset.to_bits(), glyph.y_offset.to_bits());
    let mut first_offsets = HashMap::new();
    let mut varied = HashSet::new();
    for glyph in cluster.iter().filter(|_| attached) {
        if *first_offsets.entry(glyph.id).or_insert(offsets(glyph)) != offsets(glyph) {
            varied.insert(glyph.id);
        }
    }
    let mut copies: HashMap<u16, VecDeque<usize>> = HashMap::new();
    let mut following: HashMap<(u16, u16), VecDeque<usize>> = HashMap::new();
    for (step, &position) in order.iter().enumerate() {
        if ranks[position].is_some() {
            continue;
        }
        let id = cluster[position].id;
        copies.entry(id).or_default().push_back(position);
        if let Some(&before) = step.checked_sub(1).and_then(|step| order.get(step))
            && varied.contains(&id)
            && (cluster[position].x_offset != 0.0 || cluster[position].y_offset != 0.0)
        {
            following
                .entry((id, cluster[before].id))
                .or_default()
                .push_back(position);
        }
    }
    for rank in 1..glyphs.len() {
        if ranked[rank] {
            continue;
        }
        if let Some(position) = following
            .get_mut(&(glyphs[rank], glyphs[rank - 1]))
            .and_then(VecDeque::pop_front)
        {
            ranks[position] = Some(rank);
            ranked[rank] = true;
        }
    }
    for (rank, id) in glyphs.iter().enumerate() {
        if ranked[rank] {
            continue;
        }
        let Some(queue) = copies.get_mut(id) else {
            continue;
        };
        while let Some(position) = queue.pop_front() {
            if ranks[position].is_none() {
                ranks[position] = Some(rank);
                break;
            }
        }
    }
    ranks
}

/// Returns the positions of a cluster of `count` glyphs in the order of shaping, which is the
/// reverse of the cluster's when `reversed` holds.
fn shaping_positions(count: usize, reversed: bool) -> impl Iterator<Item = usize> {
    (0..count).map(move |position| {
        if reversed {
            count - 1 - position
        } else {
            position
        }
    })
}

/// Returns whether the advance of each glyph of `cluster` counts toward the reach of the mark whose
/// glyph is at `index`, as [`place_leading_mark`] describes. `source` is the cluster's text, whose
/// characters [`nominal_glyphs`] maps to `nominal`, and the mark comes after its first `hidden`
/// characters. `reversed` says that the cluster's glyphs are in the reverse of the text's order.
/// No glyph counts when the cluster holds fewer copies of a glyph than the characters need and the
/// glyph counts for one of them but not for another. A glyph that belongs to no character, as one
/// that the font's substitutions put in place of a character's glyph or added, counts when every
/// glyph that the characters need and the cluster lacks would count, unless it comes in the order
/// of shaping after a glyph of a spacing mark or of a character after one.
fn stacked_glyphs(
    font: &Font,
    cluster: &[ShapedGlyph],
    source: &str,
    nominal: &[Vec<u16>],
    hidden: usize,
    index: usize,
    reversed: bool,
) -> Vec<bool> {
    let mut later: HashMap<u16, VecDeque<(bool, bool)>> = HashMap::new();
    let one_glyph = source
        .chars()
        .nth(hidden)
        .is_none_or(|mark| !draws_decomposition(font, mark, &nominal[hidden]));
    for &glyph in nominal[hidden].iter().skip(1) {
        later
            .entry(glyph)
            .or_default()
            .push_back((one_glyph, false));
    }
    let mut after_spacing = false;
    for (character, glyphs) in source.chars().zip(nominal).skip(hidden + 1) {
        if shaping_hides(character) {
            continue;
        }
        let spacing = CodePointMapData::<GeneralCategory>::new().get(character)
            == GeneralCategory::SpacingMark;
        let counts = !after_spacing
            && !spacing
            && is_stacked(character)
            && !drawn_as_base(font, character, glyphs);
        for &glyph in glyphs {
            later
                .entry(glyph)
                .or_default()
                .push_back((counts, after_spacing || spacing));
        }
        after_spacing |= spacing;
    }
    let mut held: HashMap<u16, usize> = HashMap::new();
    for (position, glyph) in cluster.iter().enumerate() {
        if position != index {
            *held.entry(glyph.id).or_default() += 1;
        }
    }
    if later.iter().any(|(glyph, entries)| {
        held.get(glyph).copied().unwrap_or_default() < entries.len()
            && entries
                .iter()
                .any(|entry| Some(entry.0) != entries.front().map(|front| front.0))
    }) {
        return vec![false; cluster.len()];
    }
    let mut positions: Vec<usize> = (0..cluster.len())
        .filter(|&position| position != index)
        .collect();
    if reversed {
        positions.reverse();
    }
    let mut counted = vec![None; cluster.len()];
    let mut beyond = vec![false; cluster.len()];
    let mut spacing_passed = false;
    for position in positions {
        let entry = later
            .get_mut(&cluster[position].id)
            .and_then(VecDeque::pop_front);
        spacing_passed |= entry.is_some_and(|(_, spacing)| spacing);
        beyond[position] = spacing_passed;
        counted[position] = entry.map(|(counts, _)| counts);
    }
    let replaced = later.values().flatten().any(|&(counts, _)| counts)
        && later.values().flatten().all(|&(counts, _)| counts);
    counted
        .into_iter()
        .zip(beyond)
        .map(|(counts, beyond)| counts.unwrap_or(replaced && !beyond))
        .collect()
}

/// Returns whether HarfRust shapes `text`, a range of `script` in `direction`, from right to left,
/// which puts the glyphs of each cluster in the reverse of the text's order. It does so for a
/// script that [`right_to_left_script`] accepts, unless the range runs left to right and holds a
/// decimal digit or a regional indicator but no letter. HarfRust gives Old Hungarian, Old Italic,
/// Runic and Tifinagh no direction of their own and shapes them in `direction`.
fn shapes_right_to_left(script: Script, direction: WritingDirection, text: &str) -> bool {
    if matches!(
        script,
        Script::OLD_HUNGARIAN | Script::OLD_ITALIC | Script::RUNIC | Script::TIFINAGH
    ) {
        return direction == WritingDirection::RightToLeft;
    }
    let categories = CodePointMapData::<GeneralCategory>::new();
    right_to_left_script(script)
        && (direction == WritingDirection::RightToLeft
            || text
                .chars()
                .any(|character| GeneralCategoryGroup::Letter.contains(categories.get(character)))
            || !text.chars().any(|character| {
                categories.get(character) == GeneralCategory::DecimalNumber
                    || ('\u{1F1E6}'..='\u{1F1FF}').contains(&character)
            }))
}

/// Returns whether HarfRust gives `script` a direction of its own that runs right to left.
fn right_to_left_script(script: Script) -> bool {
    let mut buffer = Buffer::new();
    buffer.set_script(Some(script));
    buffer.guess_segment_properties();
    buffer.direction() == Direction::RightToLeft
}

/// Returns the combining class that shaping sorts the first glyph of `character` by, which is the
/// class of the first character of its canonical decomposition.
fn leading_class(character: char) -> CanonicalCombiningClass {
    match CanonicalDecompositionBorrowed::new().decompose(character) {
        Decomposed::Expansion(first, _) | Decomposed::Singleton(first) => leading_class(first),
        Decomposed::Default => CodePointMapData::<CanonicalCombiningClass>::new().get(character),
    }
}

/// Returns whether the `GDEF` table of `font` classes the glyph of `character`, which
/// [`nominal_glyphs`] maps to `glyphs`, as a base glyph, which Core Text draws with its advance
/// after a mark that starts a line. That glyph is the one that `font` maps `character` to, which
/// Core Text draws, or else the first of `glyphs`.
fn drawn_as_base(font: &Font, character: char, glyphs: &[u16]) -> bool {
    font.glyph(character)
        .or(glyphs.first().copied())
        .is_some_and(|glyph| {
            font.model()
                .tables()
                .gdef()
                .ok()
                .and_then(|gdef| gdef.glyph_class_def()?.ok())
                .is_some_and(|classes| classes.get(GlyphId::from(glyph)) == 1)
        })
}

/// Returns whether Core Text stacks `character` on a mark before it in a cluster that starts a
/// line, as [`place_leading_mark`] measures it. Such a mark has a combining class of 200 or more,
/// which places it around its base, or of 1, which lays it over its base. It can also be a Hebrew
/// point, with a class from 10 to 26, or a mark that encloses its base.
fn is_stacked(character: char) -> bool {
    let class = CodePointMapData::<CanonicalCombiningClass>::new().get(character);
    class >= CanonicalCombiningClass::AttachedBelowLeft
        || class == CanonicalCombiningClass::Overlay
        || (CanonicalCombiningClass::CCC10..=CanonicalCombiningClass::CCC26).contains(&class)
        || CodePointMapData::<GeneralCategory>::new().get(character)
            == GeneralCategory::EnclosingMark
}

/// Returns how far, in points, the ink of `glyph` reaches left of its origin where Core Text draws
/// it, or `None` when it reaches no further left than the origin. The glyph slants by `slant` in
/// place of the `c` of the instance's matrix.
///
/// Under the instance's matrix, the ink is the box around the four corners of the glyph's bounding
/// box after the matrix, as `CTFontGetBoundingRectsForGlyphs` gives it, not the bounds of the
/// transformed outline. The box is where [`drawn_extents`] puts it.
fn overhang(instance: &FontInstance, glyph: u16, slant: f32) -> Option<f32> {
    let extents = drawn_extents(&instance.font, glyph)?;
    let a = instance.matrix.a;
    let bottom = extents.y_bearing - extents.height;
    let left = a.mul_add(
        extents.x_bearing,
        (slant * bottom).min(slant * extents.y_bearing),
    );
    let scale =
        narrow(instance.drawn_size()) / f32::from(instance.font.model().units_per_em().max(1));
    Some(-left * scale).filter(|&overhang| overhang > 0.0)
}

/// Returns the extents of `glyph` in font units where Core Text draws its ink, or `None` when the
/// glyph has no width.
fn drawn_extents(font: &Font, glyph: u16) -> Option<OutlineExtents<f32>> {
    let mut extents = font.extents(glyph).filter(|extents| extents.width > 0.0)?;
    extents.x_bearing += font.outline_shift(glyph);
    Some(extents)
}

/// Returns the extents in font units of the box around every glyph of a font.
fn bounding_box(font: &Font) -> OutlineExtents<f32> {
    let bounds = font.model().metrics().bounds;
    OutlineExtents {
        x_bearing: font_units(bounds.x_min),
        y_bearing: font_units(bounds.y_max),
        width: font_units(bounds.x_max - bounds.x_min),
        height: font_units(bounds.y_max - bounds.y_min),
    }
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

/// The font functions that shaping calls, which read the character map that [`Font::glyph`]
/// reads and add the instance's tracking to each advance that is not 0.
///
/// HarfRust takes the advances before the font's positioning, which then attaches each mark to its
/// base's tracked origin. Core Text draws the vowel sign of `"के"` in `.SFDevanagari-Regular` at
/// 14 points where it draws it without tracking, and it moves the anusvara of `"में"`, which the
/// font moves without attaching it, with the tracking (macOS 27.0.1, 2026-12-20).
struct FontFunctions<'a> {
    font: &'a Font,
    /// The tracking in subunits.
    tracking: i32,
}

impl<'a> FontFunctions<'a> {
    /// Returns the font functions of `instance`.
    fn of(instance: &'a FontInstance) -> Self {
        Self {
            font: &instance.font,
            tracking: instance.tracking.saturating_mul(SUBUNITS),
        }
    }
}

impl FontFuncs for FontFunctions<'_> {
    fn nominal_glyph(&self, _: &ShaperFont<'_, '_>, character: u32) -> Option<GlyphId> {
        let glyph = self.font.glyph(char::from_u32(character)?)?;
        Some(GlyphId::from(glyph))
    }

    fn glyph_h_advance(&self, font: &ShaperFont<'_, '_>, glyph: GlyphId) -> i32 {
        match font.default_glyph_h_advance(glyph) {
            0 => 0,
            advance => advance.saturating_add(self.tracking),
        }
    }

    fn glyph_h_advances(&self, font: &ShaperFont<'_, '_>, advances: Advances<'_>) {
        if self.tracking == 0 {
            font.default_glyph_h_advances(advances);
        } else {
            for (glyph, advance) in advances {
                *advance = self.glyph_h_advance(font, glyph);
            }
        }
    }

    fn variation_glyph(
        &self,
        _: &ShaperFont<'_, '_>,
        character: u32,
        selector: u32,
    ) -> Option<GlyphId> {
        let glyph = self
            .font
            .variation_glyph(char::from_u32(character)?, char::from_u32(selector)?)?;
        Some(GlyphId::from(glyph))
    }

    fn glyph_extents(&self, font: &ShaperFont<'_, '_>, glyph: GlyphId) -> Option<GlyphExtents> {
        let sources = self
            .font
            .extents_sources(u16::try_from(glyph.to_u32()).ok()?);
        let extents = self
            .font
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
