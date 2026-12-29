//! Math typesetting, which turns the math list of a formula into placed glyphs and rules by the
//! rules of Appendix G of The `TeXbook`.
//!
//! [`MathFont`] reads a math font's OpenType `MATH` table once when it converts from a
//! [`Font`], and [`MathFont::layout`] typesets one [`Formula`] at a point size into a
//! [`FormulaLayout`]. The table supplies the font parameters that TeX reads from its math fonts,
//! the italic corrections and the larger variants of operators. Each glyph names its font and its
//! point size, so a renderer draws it with that font's instance at that size. A glyph of the math
//! font sits at the size of text, script or scriptscript style. The script sizes come from the
//! table's `ScriptPercentScaleDown` and `ScriptScriptPercentScaleDown` and stop at the
//! scriptscript size, as TeX's do. Script style shapes with the first alternates of the font's
//! `ssty` feature and scriptscript style with the second, as `XeTeX` with unicode-math does.
//!
//! The space between two atoms is TeX's table in chapter 18 of The `TeXbook`, which
//! [`Class::spacing`](rork_markdown_math::Class::spacing) gives, at the size of the second atom. A
//! change of style such as `\displaystyle` leaves the style uncramped, as in TeX. A character that
//! has no subscript is followed by its italic correction, which TeX adds as a kern, and a
//! superscript after a character with a subscript moves right by that correction instead. Scripts
//! follow rule 18 with the table's parameters in place of TeX's, and they shift by the baseline
//! drops, taken at the size of the scripts, only when the nucleus is not a single character. An
//! operator from a single character grows in display style to the larger of
//! `DisplayOperatorMinHeight` and 1.25 times its own height and depth, as `XeTeX` grows it, and is
//! centered on the math axis in every style, as rule 13 asks, which also makes it a box whose
//! scripts shift by the drops. It takes no italic correction after it, as `XeTeX` sets an operator
//! of an OpenType font, so its subscript moves left by the correction and a superscript over a
//! subscript stays right of it by the correction. Primes at the start of a superscript beside the
//! nucleus stay on the baseline after it, because Unicode's prime characters already sit high, and
//! the rest of the superscript and the subscript attach to the nucleus and its primes together, as
//! the math crate's MathML writes them, so the subscript of an operator with primes keeps its place
//! after them. The name of an operator shapes each run of letters as one text with the font's
//! `math` script. The module reads no math kerning. An item that the math list marks as misplaced
//! or undefined shows its source in upright letters of the math font, which a renderer draws in the
//! error style.
//!
//! A delimiter or a radical sign that grows takes the first of the font's variants that reaches its
//! size, or else the font's glyph assembly, or else the largest variant, as `XeTeX`'s
//! `var_delimiter` does. An assembly repeats its extenders the fewest times that reach the size and
//! overlaps its parts by no more than their connectors allow, as `XeTeX` builds it, so it can come
//! out larger than the size.
//!
//! A fraction follows rule 15 with the table's fraction and stack parameters and puts its bar on
//! the math axis. A side of it without a delimiter has TeX's null delimiter space, and the
//! delimiters of a fraction such as `\binom` grow to the `delim1` of Computer Modern in display
//! style and to its `delim2` otherwise, which the table has no counterpart of. A radical follows
//! rule 11 with the table's radical parameters. Its sign grows to the radicand, the gap and the
//! rule together, and the radicand sits in the middle of the room that a taller sign leaves, as
//! `XeTeX` does. Its degree sits at `RadicalDegreeBottomRaisePercent` of the sign.
//!
//! An accent follows rule 12 with `AccentBaseHeight` in place of the x-height and puts its top
//! accent attachment over that of a character it accents. A spacing accent such as U+005E draws as
//! its combining mark, such as U+0302, and the arrow of `\overrightarrow` as the combining arrow
//! U+20D7, as unicode-math draws them, because a math font gives its combining marks attachment
//! points. A wide accent such as `\widehat` takes the widest variant of its mark that is no wider
//! than its base, or the glyph assembly when every variant is narrower, as `XeTeX`'s
//! `make_math_accent` does. A stretchy accent whose combining mark the font cannot grow keeps its
//! own character, as `\underleftrightarrow` keeps U+2194. An accent under its base, such as
//! `\underrightarrow`, sits right below the base. A mark that the font does not design to sit over
//! or under a base, such as the double arrow of `\Overrightarrow`, sits right on the base as
//! amsmath's `\overarrow@` stacks an arrow. A character with an accent over it takes its `dtls`
//! form, so `\dot{i}` has one dot, and an accent that does not stretch over a base taller than
//! `FlattenedAccentBaseHeight` takes its `flac` form. The scripts of an accented character attach
//! to the character before the accent, as in `XeTeX`, also when a group holds the accent, as in
//! `{\hat{a}}^2`. Rules 9 and 10 draw overlines and underlines with the table's overbar and
//! underbar parameters.
//!
//! Rule 13a puts limits above and below their nucleus with the table's limit parameters, for an op
//! atom and for the base of `\overset`, `\underset` and `\stackrel` alike, and primes go into the
//! limit above with the rest of the superscript. `\overbrace` and `\underbrace` are op atoms with
//! limits around a wide accent, as unicode-math makes them. An extensible arrow such as
//! `\xrightarrow` grows to its wider label with amsmath's padding and carries its labels as limits.
//!
//! The delimiters of `\left`, `\middle` and `\right` follow rule 19 and grow to twice the
//! subformula's larger extent from the math axis, less the smaller of 9.9% of that and half an
//! em, as plain TeX's `\delimiterfactor` and `\delimitershortfall` set them. `\big` and its
//! relatives grow to 1.2, 1.8, 2.4 and 3 ems, the sizes that plain TeX gives them in a 10 point
//! font. Every delimiter is centered on the math axis.
//!
//! An alignment follows LaTeX's `array` and the environments of amsmath. Each cell is a list of its
//! own at the text size, or at the script size in `smallmatrix` and `subarray`, even when the
//! alignment sits in a script, as TeX sets the cells of `\halign`, and the alignment is centered on
//! the math axis, as `\vcenter` centers it. Each column is as wide as its widest cell, and the
//! columns sit as far apart as the environment's preamble puts them. The rows stack as TeX stacks
//! boxes, with the environment's `\baselineskip`, `\lineskip` and `\lineskiplimit`, and each row is
//! at least as tall and as deep as the environment's strut. The rules of an `array` take no width
//! between columns and their own thickness between rows, as LaTeX's `|` and `\hline` do. LaTeX's
//! preamble puts a vertical rule in the template of the cell before it, or of the first cell for a
//! rule before the first column, so a row draws the rule only when it has that cell. `\boxed` sets
//! its subformula in display style inside a frame of `\fboxrule` at `\fboxsep` from it, as
//! amsmath's `\fbox` draws it.
//!
//! The text of `\text` and its relatives takes the fonts of the paragraph around the formula,
//! which [`TextFonts`] names, so it reads like the words around it. Each stretch of the text
//! between the formulas inside it lays out as a paragraph of its own on one line, as the
//! [`Typesetter`](crate::typesetter::Typesetter) lays out text, so it shapes and falls back as
//! that text does and takes its direction from its first strong character. A grapheme cluster
//! that two styles share, such as a mark at the start of `\textbf`, takes the font of its first
//! character. The text sits at the paragraph's point size, scaled down in a script as the math
//! font is, as TeX sets `\text`. Its box is as tall and as deep as its ink, as TeX's `\hbox` of
//! the text is, and its spaces take their advance and no glyph. A formula inside the text, between
//! dollar signs, sets in text style, or in the style of the text when that is smaller, as
//! amsmath's `\text` starts a formula of its own at the size of its text.
//!
//! A character that the math font lacks sets in the regular font that [`TextFonts`] names, and a
//! cluster that this font cannot show either takes the font that fallback gives it, as a browser
//! falls back from the math font for the characters of a token element. It sits at the math
//! font's point size in its style, as such a token does, and the math font shapes the characters
//! on either side of it apart from it. Its box is as tall and as deep as its ink, it has no italic
//! correction, and an accent over it attaches at its middle.
//!
//! The tag of a display formula sets as text in the regular font that [`TextFonts`] names at the
//! paragraph's point size, in parentheses unless it comes from `\tag*`, as amsmath sets `\tag` in
//! `\normalfont`. So does the tag of a row of `align`, `gather` and the other alignments of lines
//! when the alignment is the whole formula. The layout of the paragraph places the tags, because
//! where amsmath puts them depends on the width of the line, as [`FormulaRow`] describes.
//!
//! [`MathFont::layout`] returns [`Error::Unsupported`] for a formula that holds something that the
//! module does not typeset yet.
//!
//! - An extensible arrow that the font cannot make as wide as its labels with their padding, as
//!   STIX Two Math has no longer form of the two-headed arrow of `\xtwoheadrightarrow{n}`
//! - The tag of a row of an alignment that is not the whole formula, holds a horizontal rule or
//!   is not one of lines, such as an `array`, because LaTeX allows no tag there
//! - Text that holds a character that ends a line, such as U+2028
//! - A delimiter, a radical sign or an accent that the math font lacks, because its place in the
//!   formula comes from the `MATH` table's entries for its glyph
//! - A character that the math font lacks whose grapheme cluster goes on into a symbol beside it,
//!   such as a Devanagari consonant and the vowel sign after it, because each symbol sets apart
//!   from the others and the text font would show the cluster in pieces

mod boxes;
mod parameters;
mod typeset;

use std::fmt;
use std::ops::Range;

use rork_markdown_math::Formula;

use crate::fallback::{Fallback, FallbackCache, FallbackProvider, FixedFonts};
use crate::font::Font;
use crate::shape::{self, FontInstance};
use crate::typesetter;

pub use parameters::MathFont;

/// The size of a glyph of the math font, which follows the style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum MathSize {
    /// The size of display and text style, which is the point size that
    /// [`MathFont::layout`] takes.
    #[default]
    Text,
    /// The size of script style.
    Script,
    /// The size of scriptscript style.
    ScriptScript,
}

/// A formula that [`MathFont::layout`] typeset.
///
/// Its box lies on the baseline with its left edge at x 0. Every position is in the unit of the
/// [`FormulaSize`], with y growing downward from the baseline as in the display list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FormulaLayout {
    /// The advance of the box, which counts the formula's spacing and is negative for a formula
    /// such as `\!`. Ink can reach past either edge, as the ink of `\mathcal{A}` starts left of
    /// x 0 and half of an outer vertical rule of an `array` hangs past its edge as in LaTeX, so
    /// the width is no bound for clipping.
    pub width: f32,
    /// The height of the box above the baseline.
    pub height: f32,
    /// The depth of the box below the baseline.
    pub depth: f32,
    /// The glyphs, in the order of the elements that the math crate's MathML writes for them, so
    /// each base comes before its subscript and its superscript. The glyphs of the tags follow all
    /// others, where MathML writes the tag of a row before the next row.
    pub glyphs: Vec<MathGlyph>,
    /// The rules, such as fraction bars, in the order of the elements that the math crate's
    /// MathML writes for them, so a fraction's bar comes before the rules of its numerator. The
    /// rules of the tags follow all others.
    pub rules: Vec<MathRule>,
    /// The parts of the formula between the places where a line can break inside it, from left
    /// to right, which together hold all of its glyphs and rules but those of its tags.
    ///
    /// A line can break after a bin or rel atom at the top level of an inline formula, unless a
    /// rel atom follows or nothing does, as TeX inserts `\binoppenalty` and `\relpenalty` there.
    /// It breaks only where the glyphs before the break show source before it and those after
    /// show source after it, at a grapheme cluster boundary of the source, so neither `\pmod{b=c}`
    /// nor `=` followed by U+20D2 splits. It also breaks only where nothing after the break, no
    /// box and no glyph or rule inside one, lies further left than what comes before it reaches,
    /// and only where the part after it ends no further left than it starts, so pieces never
    /// overlap, even after a negative kern such as the one in `x+\kern-3em y` or `x=y\kern-1em`.
    /// A piece after the first starts at the leftmost of its boxes, glyphs and rules, and a
    /// piece's right edge is where its content ends, as a formula's width is. A display formula
    /// has one piece.
    pub pieces: Vec<FormulaPiece>,
    /// The rows of a display formula with a tag, from `\tag` or `\tag*`, from top to bottom, which
    /// together hold the glyphs and rules of its one piece. It is empty without a tag. A formula
    /// has one row unless it is an alignment. The glyphs and rules of the tags follow those of the
    /// piece, row by row.
    pub rows: Vec<FormulaRow>,
    /// Whether the formula has a row under another part of it whose small letters start below the
    /// baseline, such as a denominator, a limit below its nucleus or the second row of a matrix.
    ///
    /// An underline at the height of the text around would run between the two parts, where it
    /// looks like a fraction bar. A subscript is no such row, because it stands beside its nucleus.
    pub has_lower_row: bool,
}

/// A row of a display formula with a tag, which the layout of the paragraph places with its tag
/// for the width of the formula's line.
///
/// A tag sits at the right edge of the line, on its row's baseline when the line has room for it
/// there and at [`shifted_baseline`](FormulaTag::shifted_baseline) below the row otherwise, and
/// then the rows below move down by [`shift`](FormulaTag::shift). That is where amsmath 2.18f puts
/// the tag of an `equation`, a `gather` and an `align`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FormulaRow {
    /// The row's glyphs among the formula's glyphs.
    pub glyphs: Range<usize>,
    /// The row's rules among the formula's rules.
    pub rules: Range<usize>,
    /// The x of the row's left edge from the left edge of the formula's box.
    pub left: f32,
    /// The x of the row's right edge from the left edge of the formula's box, at or right of its
    /// left edge. In an `align`, it is the right edge of the last cell that is not empty.
    pub right: f32,
    /// The y of the row's baseline below the formula's.
    pub baseline: f32,
    /// Whether the row centers on the line by itself, as an `equation` and each row of a `gather`
    /// do. The rows of an `align` move together instead, so their columns stay aligned.
    pub centers: bool,
    /// The row's tag.
    pub tag: Option<FormulaTag>,
}

/// The tag of a [`FormulaRow`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FormulaTag {
    /// The tag's glyphs among the formula's glyphs, after those of the piece, with their x from
    /// the tag's left edge and their y below the tag's baseline.
    pub glyphs: Range<usize>,
    /// The tag's rules among the formula's rules, after those of the piece, with their x from
    /// the tag's left edge and their y below the tag's baseline.
    pub rules: Range<usize>,
    /// The advance of the tag's box.
    pub width: f32,
    /// The height of the tag's box above its baseline.
    pub height: f32,
    /// The depth of the tag's box below its baseline.
    pub depth: f32,
    /// The separation between the row and its tag that amsmath's `\mintagsep` sets, half an em of
    /// the math font. The tag stays beside the row only on a line that holds the row, the tag and
    /// twice this separation.
    pub separation: f32,
    /// The y of the tag's baseline below the row's when the tag moves below the row. It is one
    /// `\baselineskip` of 1.2 ems, or the row's depth, the tag's height and a `\lineskip` of 0.1 em
    /// when the depth and the height pass the `\baselineskip`, as TeX's interline glue with
    /// LaTeX's `\normalbaselines` sets the line that TeX moves an `\eqno` to.
    pub shifted_baseline: f32,
    /// How far the rows below move down when the tag moves below its row, as TeX's interline glue
    /// sets them below the deeper row. It is 0 for the last row.
    pub shift: f32,
}

/// The part of a typeset formula between two places where a line can break, which a line holds
/// whole.
///
/// The space that TeX puts between the bin or rel atom that ends a piece and the atom that starts
/// the next lies between the two pieces, and a line that breaks there drops it, as TeX discards
/// glue after a break.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FormulaPiece {
    /// The byte offset in the formula's source where the piece's source starts, which is 0 for the
    /// first piece and the end of the bin or rel atom before the break for any other.
    pub source_start: usize,
    /// The piece's glyphs among the formula's glyphs.
    pub glyphs: Range<usize>,
    /// The piece's rules among the formula's rules.
    pub rules: Range<usize>,
    /// The x of the piece's left edge from the left edge of the formula's box.
    pub left: f32,
    /// The x of the piece's right edge from the left edge of the formula's box, at or right of its
    /// left edge.
    pub right: f32,
    /// The height of the piece above the baseline.
    pub height: f32,
    /// The depth of the piece below the baseline.
    pub depth: f32,
}

/// A glyph of a typeset formula.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MathGlyph {
    /// The glyph id in its font.
    pub id: u16,
    /// The font that draws the glyph.
    pub font: GlyphFont,
    /// The point size of the font's instance that draws the glyph.
    pub point_size: f32,
    /// The x of the glyph's origin from the left edge of the formula's box, or of the tag's box
    /// for a glyph of the tag.
    pub x: f32,
    /// The y of the glyph's origin below the formula's baseline, or the tag's for a glyph of the
    /// tag, which is negative above it.
    pub y: f32,
    /// How far the glyph moves the pen in its text, which a superscript or the italic correction
    /// after it can exceed.
    pub advance: f32,
    /// Whether the glyph shows source that could not be typeset, which draws in the error style.
    pub error: bool,
    /// The range of the formula's source, in bytes, of the item that the glyph shows.
    pub source: Range<usize>,
}

/// The font that draws a [`MathGlyph`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GlyphFont {
    /// The math font.
    #[default]
    Math,
    /// The font instance at this index of the fonts that set the formula's text, which
    /// [`MathFont::layout`] takes or the provider of [`MathFont::layout_with_fallback`] holds. The
    /// glyph's point size can differ from the instance's, because the text of a script is smaller
    /// and a character that the math font lacks sets at the math font's size.
    Text(u16),
}

/// The fonts of the paragraph around a formula that set the formula's text, by their indices
/// among the font instances that [`MathFont::layout`] takes or the provider of
/// [`MathFont::layout_with_fallback`] holds.
///
/// Each instance is at the paragraph's point size and has the paragraph's shaping features. The
/// text of a script shapes with a copy of the instance at the smaller size, which keeps the
/// instance's point on the variation axes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextFonts {
    /// The font of upright text, which `\text`, `\textrm` and `\mbox` take.
    pub regular: u16,
    /// The font of `\textbf`.
    pub bold: u16,
    /// The font of `\textit` and `\emph`.
    pub italic: u16,
    /// The font of `\textbf` inside `\textit`, and of `\textit` inside `\textbf`.
    pub bold_italic: u16,
    /// The font of `\textsf`.
    pub sans_serif: u16,
    /// The font of `\texttt`.
    pub monospace: u16,
}

/// The size that a formula is typeset at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FormulaSize {
    /// The point size of the math font in display and text style.
    pub point_size: f32,
    /// The length of a point in the units of the point size, which is 1 when it counts points.
    ///
    /// It scales the lengths that a formula gives in points, inches or other absolute units.
    pub point_length: f64,
}

impl From<f32> for FormulaSize {
    /// Returns the size of a font whose size counts points.
    fn from(point_size: f32) -> Self {
        Self {
            point_size,
            point_length: 1.0,
        }
    }
}

/// A rule of a typeset formula, such as a fraction bar, the bar of a radical or a side of a frame,
/// which a renderer fills as a rectangle of the rule kind.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MathRule {
    /// The x of the left edge from the left edge of the formula's box, or of the tag's box for a
    /// rule of the tag.
    pub x: f32,
    /// The y of the top edge below the formula's baseline, or the tag's for a rule of the tag,
    /// which is negative above it.
    pub y: f32,
    /// The width, at least 0, which is the thickness of a vertical rule.
    pub width: f32,
    /// The height, at least 0, which is the thickness of a horizontal rule.
    pub height: f32,
}

/// Why a formula cannot be typeset.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The font has no `MATH` table that can be read.
    MissingMathTable,
    /// The point size is negative or not finite, or so large that a length of the layout
    /// overflows `f32`, or the length of a point is not finite and above 0.
    InvalidPointSize,
    /// The formula holds an item that this module does not typeset yet, whose range of the source
    /// in bytes this gives.
    Unsupported(Range<usize>),
    /// The math font could not shape a character, as [`shape::shape`] describes.
    Shaping(shape::Error),
    /// Typesetting the formula would produce more than 65,536 boxes, glyphs and rules, the bound
    /// on the work of one formula, so the formula shows as its source as a formula past one of
    /// the math crate's bounds does. The count takes a box for each item of a math list and each
    /// cell of an alignment, even an empty one, and it includes the glyphs that a phantom hides
    /// and those that the typesetter tries and drops, such as an accent's mark that the font
    /// cannot grow.
    TooLarge,
    /// The text fonts could not lay out the formula's text or a character that the math font lacks,
    /// as [`Typesetter::layout`](crate::typesetter::Typesetter::layout) describes, such as when
    /// [`TextFonts`] names a font that is missing.
    Text(typesetter::Error),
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
            Self::TooLarge => formatter
                .write_str("typesetting would produce more than 65,536 boxes, glyphs and rules"),
            Self::Text(error) => {
                write!(
                    formatter,
                    "the text fonts cannot lay out the formula's text: {error}"
                )
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Shaping(error) => Some(error),
            Self::Text(error) => Some(error),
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
    /// Typesets `formula` with its text style at `point_size`, which is the size of display and
    /// text style, and sets its text and the characters that the math font lacks with the fonts
    /// among `fonts` that `text` names.
    ///
    /// A display formula starts in display style and an inline one in text style. An empty
    /// formula gives an empty box. Each character of the formula's text keeps the font that
    /// `text` gives its style, as [`Typesetter::layout`](crate::typesetter::Typesetter::layout)
    /// keeps the font of a style run. The text takes the letter forms of `language`, the
    /// paragraph's language as a BCP 47 tag, or `None` when it is not known.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidPointSize`] when the point size is negative, when the length of a
    /// point is not above 0, when one of them is not finite or a length of the layout overflows
    /// `f32`,
    /// [`Error::Unsupported`] when the formula holds an item that this module does not typeset
    /// yet, [`Error::Shaping`] when the math font cannot shape one of its characters,
    /// [`Error::TooLarge`] when typesetting would produce more than 65,536 boxes, glyphs and
    /// rules, and [`Error::Text`] when the text fonts cannot lay out the formula's text or a
    /// character that the math font lacks.
    pub fn layout(
        &self,
        formula: &Formula,
        size: impl Into<FormulaSize>,
        fonts: &[FontInstance],
        text: TextFonts,
        language: Option<&str>,
    ) -> Result<FormulaLayout, Error> {
        let mut fonts = FixedFonts(fonts);
        let fallback = Fallback {
            provider: &mut fonts,
            cache: None,
            language,
        };
        self.layout_text(formula, size.into(), fallback, text)
    }

    /// Typesets `formula` as [`Self::layout`] does, but gives each grapheme cluster of its text,
    /// and of the characters that the math font lacks, that the text font cannot show a font
    /// that `provider` picks, as
    /// [`Typesetter::layout_with_fallback`](crate::typesetter::Typesetter::layout_with_fallback)
    /// does for a paragraph with `cache`. Fallback gives `language` to `provider`, too.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Self::layout`], for the fonts that the clusters of the text took.
    pub fn layout_with_fallback(
        &self,
        formula: &Formula,
        size: impl Into<FormulaSize>,
        provider: &mut dyn FallbackProvider,
        cache: &FallbackCache,
        text: TextFonts,
        language: Option<&str>,
    ) -> Result<FormulaLayout, Error> {
        let fallback = Fallback {
            provider,
            cache: Some(cache),
            language,
        };
        self.layout_text(formula, size.into(), fallback, text)
    }

    /// Typesets `formula` with the fonts of `fallback`, which set its text.
    fn layout_text<'a>(
        &'a self,
        formula: &'a Formula,
        size: FormulaSize,
        fallback: Fallback<'a>,
        text: TextFonts,
    ) -> Result<FormulaLayout, Error> {
        let has_point_size = size.point_size.is_finite() && size.point_size >= 0.0;
        if !has_point_size || !size.point_length.is_finite() || size.point_length <= 0.0 {
            return Err(Error::InvalidPointSize);
        }
        typeset::typeset(self, formula, size, fallback, text)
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
