//! Delimiters that grow with the subformula between them, which rule 19 of Appendix G
//! typesets, and delimiters of a fixed size.

use std::ops::Range;

use read_fonts::tables::math::{MathConstant, StretchAxis};
use rork_markdown_math::{BigDelimiter, Class, Delimited};

use super::stretch::Fit;
use super::{Delimiter, MathStyle, Piece, Typesetter};
use crate::math::Error;
use crate::math::boxes::MathBox;

/// TeX's `\nulldelimiterspace`, 1.2 points at its text size of 10 points, in ems of the
/// delimiter's style, as KaTeX 0.19.1 sets it (read 2026-12-17).
pub(super) const NULL_DELIMITER_SPACE: f64 = 0.12;

/// TeX's `\delimiterfactor` of plain TeX and LaTeX, the share of a subformula's height and depth
/// that its delimiters cover at least.
const DELIMITER_FACTOR: f64 = 0.901;

/// TeX's `\delimitershortfall` of plain TeX and LaTeX, 5 points at its text size of 10 points,
/// in ems of the delimiter's style, which is how far delimiters may fall short of a subformula's
/// height and depth.
const DELIMITER_SHORTFALL: f64 = 0.5;

/// The sizes of `\big`, `\Big`, `\bigg` and `\Bigg` in ems of the delimiter's style, which are
/// those that the math crate's MathML gives them.
const BIG_SIZES: [f64; 4] = [1.2, 1.8, 2.4, 3.0];

impl Typesetter<'_> {
    /// Typesets a subformula between `\left` and `\right`, whose source `range` gives, with the
    /// delimiters of its `\middle` items grown to the same size.
    ///
    /// Every delimiter takes the style around the subformula, even after a change of style inside
    /// it, as TeX's `make_left_right` sizes and spaces it.
    pub(super) fn delimited(
        &mut self,
        delimited: &Delimited,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let inner = self.pieces(&delimited.list.items, style)?;
        let mut pieces = Vec::with_capacity(inner.len() + 2);
        pieces.push(Piece::Delimiter(Delimiter {
            character: delimited.left,
            before: Class::Open,
            after: Class::Open,
            source: range,
            style,
        }));
        pieces.extend(inner);
        pieces.push(Piece::Delimiter(Delimiter {
            character: delimited.right,
            before: Class::Close,
            after: Class::Close,
            source: range,
            style,
        }));
        self.join(pieces)
    }

    /// Typesets a delimiter of a fixed size, whose source `range` gives.
    pub(super) fn big_delimiter(
        &mut self,
        big: BigDelimiter,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let index = usize::from(big.size.clamp(1, 4)) - 1;
        let size = BIG_SIZES[index] * self.points(style.size());
        self.delimiter(big.character, size, range, style)
    }

    /// Returns the size of the delimiters around a subformula of `height` and `depth`, as rule 19
    /// of Appendix G works it out from the distance of the subformula's farther edge from the
    /// math axis.
    pub(super) fn delimiter_size(&self, height: f64, depth: f64, style: MathStyle) -> f64 {
        let axis = self.length(MathConstant::AxisHeight, style);
        let distance = (height - axis).max(depth + axis);
        let shortfall = DELIMITER_SHORTFALL * self.points(style.size());
        (2.0 * distance * DELIMITER_FACTOR).max(2.0 * distance - shortfall)
    }

    /// Typesets a delimiter grown to `size` points and centered on the math axis, as `XeTeX`'s
    /// `var_delimiter` does, or the null delimiter space for the null delimiter `.`.
    pub(super) fn delimiter(
        &mut self,
        character: Option<char>,
        size: f64,
        source: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let Some(character) = character else {
            return Ok(MathBox::kern(
                NULL_DELIMITER_SPACE * self.points(style.size()),
            ));
        };
        let glyph = self.mapped_character(character, source.clone(), style.size())?;
        let grown = self.grow(glyph, size, StretchAxis::Vertical, Fit::Cover, style)?;
        let mut centered = self.center_on_axis(grown, style);
        centered.italic_correction = 0.0;
        Ok(centered)
    }
}
