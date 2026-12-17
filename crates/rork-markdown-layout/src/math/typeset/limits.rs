//! Scripts above and below a nucleus, which rule 13a of Appendix G typesets, and the arrows
//! with labels above and below that amsmath's `\xrightarrow` and its relatives make.

use std::ops::Range;

use read_fonts::tables::math::{MathConstant, StretchAxis};
use rork_markdown_math::{Accent, Atom, MathList};

use super::stretch::Fit;
use super::{MathStyle, Typesetter};
use crate::math::Error;
use crate::math::boxes::MathBox;

impl Typesetter<'_> {
    /// Places a typeset subscript below a nucleus and a typeset superscript above it, as rule 13a
    /// of Appendix G does with the `MATH` table's limit parameters.
    ///
    /// The nucleus and its scripts are centered over each other. The scripts of an operator
    /// character, which `operator` marks, move apart by its italic correction, the superscript
    /// right by half of it and the subscript left by half, and its width leaves the correction out,
    /// as `XeTeX` sets an OpenType font. Any other nucleus keeps its correction in its width and
    /// its scripts in the middle, as the base of `\overset` does, which amsmath sets as a list. The
    /// table has no counterpart of the extra space that TeX's font parameter ξ13 puts above and
    /// below the limits, so there is none, as in MathML Core.
    pub(super) fn limits(
        &mut self,
        nucleus: MathBox,
        operator: bool,
        subscript: Option<MathBox>,
        superscript: Option<MathBox>,
        style: MathStyle,
    ) -> MathBox {
        let mut nucleus = nucleus;
        let italic_correction = if operator {
            nucleus.italic_correction
        } else {
            nucleus.width += nucleus.italic_correction;
            0.0
        };
        nucleus.italic_correction = 0.0;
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
        stack
    }

    /// Typesets an arrow that stretches under or over its labels, as amsmath's `\ext@arrow`
    /// does.
    ///
    /// The arrow is as wide as the wider label with 5 mu before it and 9 mu after it, the other
    /// way around for an arrow that points left, and at least as wide as its glyph. Each label
    /// that is not empty sits centered above or below it as a limit, with a kern of 3 mu after
    /// it, or before it for an arrow that points left. The labels are measured in the style of
    /// the scripts, where amsmath measures them in script style.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Unsupported`] when the font cannot grow the arrow's glyph and the glyph is
    /// narrower than its labels with their padding, as STIX Two Math cannot grow the equals sign
    /// of `\xlongequal{n}`, because amsmath's fill from parts comes in a later step.
    pub(super) fn extensible_arrow(
        &mut self,
        atom: &Atom,
        accent: &Accent,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let points_left = matches!(
            accent.character,
            '\u{2190}' | '\u{21D0}' | '\u{21A9}' | '\u{219E}' | '\u{21BC}' | '\u{21BD}'
        );
        let (padding, kerns) = if points_left {
            ((9, 5), (3, 0))
        } else {
            ((5, 9), (0, 3))
        };
        let superscript = self.label(atom.superscript.as_ref(), style.superscript(), kerns)?;
        let subscript = self.label(atom.subscript.as_ref(), style.subscript(), kerns)?;
        let widest = [&superscript, &subscript]
            .into_iter()
            .flatten()
            .fold(0.0_f64, |widest, (_, width)| widest.max(*width));
        let width = widest + self.mu(padding.0 + padding.1, style.superscript());
        let glyph = self.mark_glyph(accent.character, None, true, range, style)?;
        if !self.grows(&glyph) && glyph.width < width {
            return Err(Error::Unsupported(range.clone()));
        }
        let arrow = self.grow(glyph, width, StretchAxis::Horizontal, Fit::Cover, style)?;
        let mut nucleus = MathBox::kern(width.max(arrow.width));
        let x = (nucleus.width - arrow.width) / 2.0;
        nucleus.place(arrow, x, 0.0);
        Ok(self.limits(
            nucleus,
            false,
            subscript.map(|(label, _)| label),
            superscript.map(|(label, _)| label),
            style,
        ))
    }

    /// Typesets the label of an extensible arrow in `style` with the kerns in mu before and after
    /// it, and returns it with the width of the label alone, or `None` for an empty label.
    fn label(
        &mut self,
        list: Option<&MathList>,
        style: MathStyle,
        kerns: (u8, u8),
    ) -> Result<Option<(MathBox, f64)>, Error> {
        let Some(list) = list.filter(|list| !list.items.is_empty()) else {
            return Ok(None);
        };
        let label = self.items(&list.items, style)?;
        let width = label.width;
        let before = self.mu(kerns.0, style);
        let mut kerned = MathBox::kern(before + width + self.mu(kerns.1, style));
        kerned.place(label, before, 0.0);
        Ok(Some((kerned, width)))
    }
}
