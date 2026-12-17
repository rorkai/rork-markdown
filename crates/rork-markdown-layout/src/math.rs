//! Math typesetting, which turns the math list of a formula into placed glyphs and rules by the
//! rules of Appendix G of The `TeXbook`.
//!
//! [`MathFont`] reads a math font's OpenType `MATH` table once when it converts from a
//! [`Font`], and [`MathFont::lay_out`] typesets one [`Formula`] at a point size into a
//! [`FormulaLayout`]. The table supplies the font parameters that TeX reads from its math fonts,
//! the italic corrections and the larger variants of operators. Each glyph sits at one of three
//! sizes, which [`MathSize`] names, so a renderer draws it with the math font's instance at that
//! size, whose point size [`MathFont::point_size`] gives. The script sizes come from the table's
//! `ScriptPercentScaleDown` and `ScriptScriptPercentScaleDown` and stop at the scriptscript size,
//! as TeX's do. Script style shapes with the first alternates of the font's `ssty` feature and
//! scriptscript style with the second, as `XeTeX` with unicode-math does.
//!
//! The space between two atoms is TeX's table in chapter 18 of The `TeXbook`, which
//! [`Class::spacing`](rork_markdown_math::Class::spacing) gives, at the size of the second atom. A
//! change of style such as `\displaystyle` leaves the style uncramped, as in TeX. A character that
//! has no subscript is followed by its italic correction, which TeX adds as a kern, and a
//! superscript after a character with a subscript moves right by that correction instead. Scripts
//! follow rule 18 with the table's parameters in place of TeX's, and they shift by the baseline
//! drops, taken at the size of the scripts, only when the nucleus is not a single character. An
//! operator from a single character takes its first variant at least as tall as
//! `DisplayOperatorMinHeight`, or its largest when none is, in display style and is centered on the
//! math axis in every style, as rule 13 asks, which also makes it a box whose scripts shift by the
//! drops. It takes no italic correction after it, as `XeTeX` sets an operator of an OpenType font,
//! so its subscript moves left by the correction and a superscript over a subscript stays right of
//! it by the correction. Primes at the start of a superscript beside the nucleus stay on the
//! baseline after it, because Unicode's prime characters already sit high, and the rest of the
//! superscript and the subscript attach to the nucleus and its primes together, as the math crate's
//! MathML writes them, so the subscript of an operator with primes keeps its place after them. The
//! name of an operator shapes each run of letters as one text with the font's `math` script. The
//! module reads no math kerning. An item that the math list marks as misplaced or undefined shows
//! its source in upright letters of the math font, which a renderer draws in the error style.
//!
//! A fraction follows rule 15 with the table's fraction and stack parameters, puts its bar on the
//! math axis and has TeX's null delimiter space on each side. A radical follows rule 11 with the
//! table's radical parameters. It takes the first variant of the radical sign that is as tall as
//! the radicand, the gap and the rule together, or the largest one, and puts the radicand in the
//! middle of the room that a taller sign leaves, as `XeTeX` does. Its degree sits at
//! `RadicalDegreeBottomRaisePercent` of the sign. An accent follows rule 12 with `AccentBaseHeight`
//! in place of the x-height and puts its top accent attachment over that of a character it accents.
//! A spacing accent such as U+005E draws as its combining mark, such as U+0302, as unicode-math
//! draws it, because a math font gives its combining marks attachment points. An accented character
//! takes its `dtls` form, so `\dot{i}` has one dot, and an accent over a base taller than
//! `FlattenedAccentBaseHeight` takes its `flac` form. The scripts of an accented character attach
//! to the character before the accent, as in TeX, also when a group holds the accent, as in
//! `{\hat{a}}^2`. Rules 9 and 10 draw overlines and underlines with the table's overbar and
//! underbar parameters. Rule 13a puts limits above and below their nucleus with the table's limit
//! parameters, for an op atom and for the base of `\overset`, `\underset` and `\stackrel` alike,
//! and primes go into the limit above with the rest of the superscript.
//!
//! [`MathFont::lay_out`] returns [`Error::Unsupported`] for a formula that holds something that
//! the module does not typeset yet.
//!
//! - Fractions between delimiters, such as `\binom`
//! - Accents that stretch and accents under a subformula
//! - Delimiters that grow
//! - Text, frames, alignments and tags
//! - A character that the math font lacks, which needs fallback to other fonts

mod boxes;
mod parameters;
mod typeset;

use std::fmt;
use std::ops::Range;

use rork_markdown_math::Formula;

use crate::font::Font;
use crate::shape;

pub use parameters::MathFont;

/// The size of a math glyph, which names the instance of the math font that draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MathSize {
    /// The size of display and text style, which is the point size that
    /// [`MathFont::lay_out`] takes.
    #[default]
    Text,
    /// The size of script style.
    Script,
    /// The size of scriptscript style.
    ScriptScript,
}

/// A formula that [`MathFont::lay_out`] typeset.
///
/// Its box lies on the baseline with its left edge at x 0, and every position counts points, with
/// y growing downward from the baseline as in the display list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FormulaLayout {
    /// The advance of the box, which counts the formula's spacing and is negative for a formula
    /// such as `\!`. Ink can reach past either edge, as the ink of `\mathcal{A}` starts left of
    /// x 0, so the width is no bound for clipping.
    pub width: f32,
    /// The height of the box above the baseline.
    pub height: f32,
    /// The depth of the box below the baseline.
    pub depth: f32,
    /// The glyphs, in the order of the elements that the math crate's MathML writes for them, so
    /// each base comes before its subscript and its superscript.
    pub glyphs: Vec<MathGlyph>,
    /// The rules, such as fraction bars, in the order of the elements that the math crate's
    /// MathML writes for them, so a fraction's bar comes before the rules of its numerator.
    pub rules: Vec<MathRule>,
}

/// A glyph of a typeset formula.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MathGlyph {
    /// The glyph id in the math font.
    pub id: u16,
    /// The size of the instance of the math font that draws the glyph.
    pub size: MathSize,
    /// The x of the glyph's origin from the left edge of the formula's box.
    pub x: f32,
    /// The y of the glyph's origin below the formula's baseline, which is negative above it.
    pub y: f32,
    /// How far the glyph moves the pen in its text, which a superscript or the italic correction
    /// after it can exceed.
    pub advance: f32,
    /// Whether the glyph shows source that could not be typeset, which draws in the error style.
    pub error: bool,
    /// The range of the formula's source, in bytes, of the item that the glyph shows.
    pub source: Range<usize>,
}

/// A rule of a typeset formula, such as a fraction bar or the bar of a radical, which a renderer
/// fills as a rectangle of the rule kind.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MathRule {
    /// The x of the left edge from the left edge of the formula's box.
    pub x: f32,
    /// The y of the top edge below the formula's baseline, which is negative above it.
    pub y: f32,
    /// The width, at least 0.
    pub width: f32,
    /// The height, which is the rule's thickness, at least 0.
    pub height: f32,
}

/// Why a formula cannot be typeset.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The font has no `MATH` table that can be read.
    MissingMathTable,
    /// The point size is negative or not finite, or so large that a length of the layout
    /// overflows `f32`.
    InvalidPointSize,
    /// The formula holds an item that this module does not typeset yet, whose range of the source
    /// in bytes this gives. A tag gives the range of the whole formula, because the math list
    /// keeps no range for it.
    Unsupported(Range<usize>),
    /// The math font could not shape a character, as [`shape::shape`] describes.
    Shaping(shape::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingMathTable => formatter.write_str("the font has no MATH table"),
            Self::InvalidPointSize => formatter.write_str("the point size cannot be typeset"),
            Self::Unsupported(range) => write!(
                formatter,
                "the source from byte {} to byte {} is not typeset yet",
                range.start, range.end
            ),
            Self::Shaping(error) => write!(formatter, "the math font cannot shape text: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Shaping(error) => Some(error),
            _ => None,
        }
    }
}

impl From<shape::Error> for Error {
    fn from(error: shape::Error) -> Self {
        match error {
            shape::Error::InvalidPointSize => Self::InvalidPointSize,
            error => Self::Shaping(error),
        }
    }
}

impl TryFrom<Font> for MathFont {
    type Error = Error;

    /// Reads the `MATH` table of `font`, which every formula that the math font typesets uses.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingMathTable`] when the font has no `MATH` table or its constants
    /// cannot be read.
    fn try_from(font: Font) -> Result<Self, Error> {
        Self::read(font)
    }
}

impl MathFont {
    /// Returns the point size of the instance of the math font that draws glyphs of `size`, for
    /// formulas that [`MathFont::lay_out`] typesets at `point_size`.
    #[must_use]
    pub fn point_size(&self, point_size: f32, size: MathSize) -> f32 {
        narrow(self.scale_down(size) * f64::from(point_size))
    }

    /// Typesets `formula` with its text style at `point_size`, which is the size of display and
    /// text style.
    ///
    /// A display formula starts in display style and an inline one in text style. An empty
    /// formula gives an empty box.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidPointSize`] when `point_size` is negative or not finite, or a
    /// length of the layout overflows `f32`,
    /// [`Error::Unsupported`] when the formula holds an item that this module does not typeset
    /// yet, and [`Error::Shaping`] when the math font cannot shape one of its characters.
    pub fn lay_out(&self, formula: &Formula, point_size: f32) -> Result<FormulaLayout, Error> {
        if !point_size.is_finite() || point_size < 0.0 {
            return Err(Error::InvalidPointSize);
        }
        typeset::typeset(self, formula, f64::from(point_size))
    }
}

/// Converts a length in points to the `f32` that the display list holds.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a length past f32's range becomes infinite, as the typesetter's lengths do"
)]
fn narrow(value: f64) -> f32 {
    value as f32
}
