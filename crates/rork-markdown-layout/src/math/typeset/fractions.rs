//! Generalized fractions, which rule 15 of Appendix G typesets.

use std::ops::Range;

use read_fonts::tables::math::MathConstant;
use rork_markdown_math::{Fraction, Style};

use super::{MathStyle, Typesetter, script_style};
use crate::math::Error;
use crate::math::boxes::MathBox;

/// TeX's `\nulldelimiterspace`, 1.2 points at its text size of 10 points, in ems of the
/// fraction's style, as KaTeX 0.19.1 sets it (read 2026-12-17).
const NULL_DELIMITER_SPACE: f64 = 0.12;

impl Typesetter<'_> {
    /// Typesets a fraction without delimiters, whose source `range` gives, as rule 15 of
    /// Appendix G does with the parameters that MathML Core maps from the `MATH` table.
    ///
    /// The numerator and the denominator are centered over each other, with TeX's null
    /// delimiter space on each side. A fraction with a rule puts its bar on the math axis and
    /// keeps each part at least the minimum gap from it. A fraction without a rule keeps the
    /// two parts the minimum gap apart and moves each by half of what is missing.
    pub(super) fn fraction(
        &mut self,
        fraction: &Fraction,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        if fraction.left.is_some() || fraction.right.is_some() {
            return Err(Error::Unsupported(range.clone()));
        }
        let style = fraction.style.map_or(style, |set| MathStyle {
            style: set,
            cramped: false,
        });
        let part = script_style_of_fraction(style.style);
        let numerator = self.items(
            &fraction.numerator.items,
            MathStyle {
                style: part,
                cramped: style.cramped,
            },
        )?;
        let denominator = self.items(
            &fraction.denominator.items,
            MathStyle {
                style: part,
                cramped: true,
            },
        )?;
        let thickness = fraction.thickness.map_or_else(
            || self.length(MathConstant::FractionRuleThickness, style),
            |thickness| self.space(thickness, style).max(0.0),
        );
        let display = style.style == Style::Display;
        let axis = self.length(MathConstant::AxisHeight, style);
        let (up, down) = if thickness > 0.0 {
            let (numerator_shift, numerator_gap, denominator_shift, denominator_gap) = if display {
                (
                    MathConstant::FractionNumeratorDisplayStyleShiftUp,
                    MathConstant::FractionNumDisplayStyleGapMin,
                    MathConstant::FractionDenominatorDisplayStyleShiftDown,
                    MathConstant::FractionDenomDisplayStyleGapMin,
                )
            } else {
                (
                    MathConstant::FractionNumeratorShiftUp,
                    MathConstant::FractionNumeratorGapMin,
                    MathConstant::FractionDenominatorShiftDown,
                    MathConstant::FractionDenominatorGapMin,
                )
            };
            let up = self
                .length(numerator_shift, style)
                .max(axis + thickness / 2.0 + self.length(numerator_gap, style) + numerator.depth);
            let down = self.length(denominator_shift, style).max(
                thickness / 2.0 + self.length(denominator_gap, style) + denominator.height - axis,
            );
            (up, down)
        } else {
            let (top_shift, bottom_shift, minimum) = if display {
                (
                    MathConstant::StackTopDisplayStyleShiftUp,
                    MathConstant::StackBottomDisplayStyleShiftDown,
                    MathConstant::StackDisplayStyleGapMin,
                )
            } else {
                (
                    MathConstant::StackTopShiftUp,
                    MathConstant::StackBottomShiftDown,
                    MathConstant::StackGapMin,
                )
            };
            let mut up = self.length(top_shift, style);
            let mut down = self.length(bottom_shift, style);
            let gap = (up - numerator.depth) - (denominator.height - down);
            let missing = self.length(minimum, style) - gap;
            if missing > 0.0 {
                up += missing / 2.0;
                down += missing / 2.0;
            }
            (up, down)
        };
        let side = NULL_DELIMITER_SPACE * self.points(style.size());
        let width = numerator.width.max(denominator.width);
        let mut stacked = MathBox::kern(width + 2.0 * side);
        if thickness > 0.0 {
            stacked.add_rule(side, -(axis + thickness / 2.0), width, thickness);
        }
        let numerator_x = side + (width - numerator.width) / 2.0;
        let denominator_x = side + (width - denominator.width) / 2.0;
        stacked.place(numerator, numerator_x, -up);
        stacked.place(denominator, denominator_x, down);
        Ok(stacked)
    }
}

/// Returns the style of the numerator and the denominator of a fraction in `style`, which is
/// text style in display style and the style of scripts otherwise.
fn script_style_of_fraction(style: Style) -> Style {
    match style {
        Style::Display => Style::Text,
        other => script_style(other),
    }
}
