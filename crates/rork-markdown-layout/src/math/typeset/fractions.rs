//! Generalized fractions, which rule 15 of Appendix G typesets.

use std::ops::Range;

use read_fonts::tables::math::MathConstant;
use rork_markdown_math::{Fraction, Style};

use super::{MathStyle, Typesetter, script_style};
use crate::math::Error;
use crate::math::boxes::MathBox;

/// TeX's `delim1`, the size of the delimiters of a fraction in display style, in ems of the
/// fraction's style. The `MATH` table has no counterpart of it, so this is Computer Modern's
/// 23.9 points at 10 points.
const FRACTION_DELIMITER_DISPLAY_SIZE: f64 = 2.39;

/// TeX's `delim2`, the size of the delimiters of a fraction in the other styles, in ems of the
/// fraction's style, which is Computer Modern's 10.1 points at 10 points.
const FRACTION_DELIMITER_SIZE: f64 = 1.01;

impl Typesetter<'_> {
    /// Typesets a fraction, whose source `range` gives, as rule 15 of Appendix G does with the
    /// parameters that MathML Core maps from the `MATH` table.
    ///
    /// The numerator and the denominator are centered over each other, between the fraction's
    /// delimiters grown to TeX's `delim1` or `delim2` and centered on the math axis, or TeX's
    /// null delimiter space where it has none. A fraction with a rule puts its bar on the math
    /// axis and keeps each part at least the minimum gap from it. A fraction without a rule keeps
    /// the two parts the minimum gap apart and moves each by half of what is missing.
    pub(super) fn fraction(
        &mut self,
        fraction: &Fraction,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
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
        let denominator_style = MathStyle {
            style: part,
            cramped: true,
        };
        let denominator = self.items(&fraction.denominator.items, denominator_style)?;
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
        let delimiter_size = self.points(style.size())
            * if display {
                FRACTION_DELIMITER_DISPLAY_SIZE
            } else {
                FRACTION_DELIMITER_SIZE
            };
        let left = self.delimiter(fraction.left, delimiter_size, range, style)?;
        let right = self.delimiter(fraction.right, delimiter_size, range, style)?;
        let side = left.width;
        let width = numerator.width.max(denominator.width);
        let mut stacked = MathBox::kern(side + width + right.width);
        stacked.place(left, 0.0, 0.0);
        if thickness > 0.0 {
            self.produce(1)?;
            stacked.add_rule(side, -(axis + thickness / 2.0), width, thickness);
        }
        let numerator_x = side + (width - numerator.width) / 2.0;
        let denominator_x = side + (width - denominator.width) / 2.0;
        stacked.place(numerator, numerator_x, -up);
        let x_height = self.length(MathConstant::AccentBaseHeight, denominator_style);
        stacked.place_lower_row(denominator, denominator_x, down, x_height);
        stacked.place(right, side + width, 0.0);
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
