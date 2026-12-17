//! Scripts above and below a nucleus, which rule 13a of Appendix G typesets.

use read_fonts::tables::math::MathConstant;
use rork_markdown_math::MathList;

use super::{MathStyle, Typesetter};
use crate::math::Error;
use crate::math::boxes::MathBox;

impl Typesetter<'_> {
    /// Places a subscript below a nucleus and a superscript above it, as rule 13a of Appendix G
    /// does with the `MATH` table's limit parameters.
    ///
    /// The nucleus and its scripts are centered over each other. The scripts of an operator
    /// character, which `operator` marks, move apart by its italic correction, the superscript
    /// right by half of it and the subscript left by half, and its width leaves the correction
    /// out, as `XeTeX` sets an OpenType font. Any other nucleus keeps its correction in its width
    /// and its scripts in the middle, as the base of `\overset` does, which amsmath sets as a
    /// list. The table has no counterpart of the extra space that
    /// TeX's font parameter ξ13 puts above and below the limits, so there is none, as in MathML
    /// Core.
    pub(super) fn limits(
        &mut self,
        nucleus: MathBox,
        operator: bool,
        subscript: Option<&MathList>,
        superscript: Option<&MathList>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let mut nucleus = nucleus;
        let italic_correction = if operator {
            nucleus.italic_correction
        } else {
            nucleus.width += nucleus.italic_correction;
            0.0
        };
        nucleus.italic_correction = 0.0;
        let subscript = subscript
            .map(|list| self.items(&list.items, style.subscript()))
            .transpose()?;
        let superscript = superscript
            .map(|list| self.items(&list.items, style.superscript()))
            .transpose()?;
        let width = [&subscript, &superscript]
            .into_iter()
            .flatten()
            .fold(nucleus.width, |width, script| width.max(script.width));
        let nucleus_height = nucleus.height;
        let nucleus_depth = nucleus.depth;
        let mut stack = MathBox::kern(width);
        let nucleus_x = (width - nucleus.width) / 2.0;
        stack.place(nucleus, nucleus_x, 0.0);
        if let Some(subscript) = subscript {
            let gap = self.length(MathConstant::LowerLimitGapMin, style).max(
                self.length(MathConstant::LowerLimitBaselineDropMin, style) - subscript.height,
            );
            let x = (width - subscript.width) / 2.0 - italic_correction / 2.0;
            let shift = nucleus_depth + gap + subscript.height;
            stack.place(subscript, x, shift);
        }
        if let Some(superscript) = superscript {
            let gap = self.length(MathConstant::UpperLimitGapMin, style).max(
                self.length(MathConstant::UpperLimitBaselineRiseMin, style) - superscript.depth,
            );
            let x = (width - superscript.width) / 2.0 + italic_correction / 2.0;
            let shift = nucleus_height + gap + superscript.depth;
            stack.place(superscript, x, -shift);
        }
        Ok(stack)
    }
}
