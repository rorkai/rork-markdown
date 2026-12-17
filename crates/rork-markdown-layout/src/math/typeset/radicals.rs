//! Radicals, which rule 11 of Appendix G typesets.

use std::ops::Range;

use read_fonts::tables::math::{MathConstant, StretchAxis};
use rork_markdown_math::{Radical, Style};

use super::stretch::Fit;
use super::{MathStyle, Typesetter};
use crate::math::Error;
use crate::math::boxes::MathBox;

/// The radical sign, whose vertical variants the `MATH` table gives.
const RADICAL_SIGN: char = '\u{221A}';

impl Typesetter<'_> {
    /// Typesets a radical, whose source `range` gives, as rule 11 of Appendix G does with the
    /// parameters of the `MATH` table.
    ///
    /// The sign is the first variant that reaches the radicand's height and depth with the gap
    /// and the rule, or the sign's glyph assembly built to that size, and the radicand sits in
    /// the middle of any extra height, as in TeX. A degree follows the OpenType specification,
    /// which places it with the table's kerns and raises its bottom above the sign's bottom by
    /// `RadicalDegreeBottomRaisePercent` of the sign's height and depth, because TeX sets the
    /// degree with a macro whose distances have no counterpart in the table.
    pub(super) fn radical(
        &mut self,
        radical: &Radical,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let radicand = self.items(&radical.radicand.items, style.cramped())?;
        let thickness = self.length(MathConstant::RadicalRuleThickness, style);
        let gap = self.length(
            if style.style == Style::Display {
                MathConstant::RadicalDisplayStyleVerticalGap
            } else {
                MathConstant::RadicalVerticalGap
            },
            style,
        );
        let target = radicand.height + radicand.depth + gap + thickness;
        let sign = self.mapped_character(RADICAL_SIGN, range.clone(), style.size())?;
        let sign = self.grow(sign, target, StretchAxis::Vertical, Fit::Cover, style)?;
        let excess = sign.height + sign.depth - target;
        let clearance = if excess > 0.0 {
            gap + excess / 2.0
        } else {
            gap
        };
        let top = radicand.height + clearance + thickness;
        let sign_width = sign.width;
        let sign_length = sign.height + sign.depth;
        let sign_bottom = sign.height - top + sign.depth;
        let radicand_width = radicand.width;
        let mut root = MathBox::kern(sign_width + radicand_width);
        self.produce(1)?;
        root.add_rule(sign_width, -top, radicand_width, thickness);
        let sign_shift = sign.height - top;
        root.place(sign, 0.0, sign_shift);
        root.place(radicand, sign_width, 0.0);
        root.height = root
            .height
            .max(top + self.length(MathConstant::RadicalExtraAscender, style));
        let Some(degree) = &radical.degree else {
            return Ok(root);
        };
        let index = self.items(
            &degree.items,
            MathStyle {
                style: Style::ScriptScript,
                cramped: false,
            },
        )?;
        let before = self
            .length(MathConstant::RadicalKernBeforeDegree, style)
            .max(0.0);
        let after = self
            .length(MathConstant::RadicalKernAfterDegree, style)
            .max(-index.width);
        let raise_percent = f64::from(
            self.font
                .constant(MathConstant::RadicalDegreeBottomRaisePercent),
        ) / 100.0;
        let bottom = raise_percent * sign_length - sign_bottom;
        let index_shift = -(bottom + index.depth);
        let index_width = index.width;
        let mut rooted = MathBox::kern(before + index_width + after + root.width);
        rooted.place(root, before + index_width + after, 0.0);
        rooted.place(index, before, index_shift);
        Ok(rooted)
    }
}
