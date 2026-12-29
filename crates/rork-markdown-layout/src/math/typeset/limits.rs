//! Scripts above and below a nucleus, which rule 13a of Appendix G typesets, and the arrows
//! with labels above and below that amsmath's `\xrightarrow` and its relatives make.

use std::ops::Range;

use read_fonts::tables::math::{MathConstant, StretchAxis};
use rork_markdown_math::{Accent, Atom, MathList};

use super::stretch::{Fit, ROUNDING};
use super::{MathStyle, Typesetter};
use crate::math::Error;
use crate::math::boxes::MathBox;

/// How far mathtools 1.32 moves each harpoon of `\xrightleftharpoons` up or down, in x-heights.
const HARPOON_SHIFT: f64 = 0.22;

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
            let x_height = self.length(MathConstant::AccentBaseHeight, style.subscript());
            stack.place_lower_row(subscript, x, shift, x_height);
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
    /// The arrow is as wide as the wider label with the padding of [`LabelSpacing`] around it, and
    /// at least as wide as its glyph. Each label that is not empty sits centered above or below it
    /// as a limit, with the kerns around it. The labels are measured in the style of the scripts,
    /// where amsmath measures them in script style.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Unsupported`] when nothing makes the arrow as wide as its labels, as
    /// [`Self::arrow`] describes.
    pub(super) fn extensible_arrow(
        &mut self,
        atom: &Atom,
        accent: &Accent,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let (upper, lower) =
            harpoons(accent.character).unwrap_or((accent.character, accent.character));
        let (upper, lower) = (LabelSpacing::of(upper), LabelSpacing::of(lower));
        let superscript =
            self.label(atom.superscript.as_ref(), style.superscript(), upper.kerns)?;
        let subscript = self.label(atom.subscript.as_ref(), style.subscript(), lower.kerns)?;
        let widest = [&superscript, &subscript]
            .into_iter()
            .flatten()
            .fold(0.0_f64, |widest, (_, width)| widest.max(*width));
        let width = widest + self.mu(upper.padding, style.superscript());
        let arrow = self.arrow(accent.character, width, range, style)?;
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

    /// Typesets the arrow of an extensible arrow, `width` points wide or as wide as its glyph when
    /// that is wider.
    ///
    /// The `MATH` table grows most arrows. Where it does not, as in STIX Two Math, a longer equals
    /// sign is a row of equals signs that overlap, as amsmath's `\arrowfill@` fills one, and a pair
    /// of harpoons is its two harpoons, each grown by itself and moved apart, as mathtools builds
    /// one.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Unsupported`] when the glyph of another arrow, or of one of the harpoons,
    /// is narrower than `width` and the font cannot grow it.
    fn arrow(
        &mut self,
        character: char,
        width: f64,
        range: &Range<usize>,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let glyph = self.mark_glyph(character, None, true, range, style)?;
        if self.grows(&glyph) || glyph.width >= width {
            return self.grow(glyph, width, StretchAxis::Horizontal, Fit::Cover, style);
        }
        if character == '=' {
            return self.repeated_across(&glyph, width, style);
        }
        let Some((upper, lower)) = harpoons(character) else {
            return Err(Error::Unsupported(range.clone()));
        };
        let upper = self.arrow(upper, width, range, style)?;
        let lower = self.arrow(lower, width, range, style)?;
        let shift = HARPOON_SHIFT * self.font.x_height(self.points(style.size()));
        let mut pair = MathBox::kern(upper.width.max(lower.width));
        for (harpoon, shift) in [(upper, -shift), (lower, shift)] {
            let x = (pair.width - harpoon.width) / 2.0;
            pair.place(harpoon, x, shift);
        }
        Ok(pair)
    }

    /// Returns `width` points of copies of a box that is narrower than that, each of which overlaps
    /// the one before it by at least the 4 mu that amsmath's `\arrowfill@` takes off a part.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TooLarge`] when the copies would pass the formula's bound.
    fn repeated_across(
        &mut self,
        part: &MathBox,
        width: f64,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let rest = width - part.width;
        let points = self.points(style.size());
        let longest_step = self.font.units(part.width - self.mu(4, style), points);
        let target = self.font.units(rest, points) - ROUNDING;
        let mut copies = 0_u32;
        while f64::from(copies) * longest_step < target {
            self.produce(part.glyphs.len().max(1))?;
            copies += 1;
        }
        let mut row = part.clone();
        row.width = width;
        for copy in 1..=copies {
            let x = rest * f64::from(copy) / f64::from(copies);
            row.place(part.clone(), x, 0.0);
        }
        Ok(row)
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

/// The spacing around the labels of an extensible arrow, in mu of the labels' style.
struct LabelSpacing {
    /// The space that the arrow takes besides its wider label.
    padding: u8,
    /// The kerns before and after each label.
    kerns: (u8, u8),
}

impl LabelSpacing {
    /// Returns the spacing that amsmath gives an arrow with one head, 14 mu of padding and a kern
    /// of 3 mu on the side of the head, or that extarrows 1.2.0 gives an equals sign, 18 mu and no
    /// kern.
    fn of(arrow: char) -> Self {
        let (padding, kerns) = match arrow {
            '=' => (18, (0, 0)),
            '\u{2190}' | '\u{21D0}' | '\u{21A9}' | '\u{219E}' | '\u{21BC}' | '\u{21BD}' => {
                (14, (3, 0))
            }
            _ => (14, (0, 3)),
        };
        Self { padding, kerns }
    }
}

/// Returns the upper and the lower harpoon of the arrow of `\xrightleftharpoons` or
/// `\xleftrightharpoons`.
fn harpoons(arrow: char) -> Option<(char, char)> {
    match arrow {
        '\u{21CC}' => Some(('\u{21C0}', '\u{21BD}')),
        '\u{21CB}' => Some(('\u{21BC}', '\u{21C1}')),
        _ => None,
    }
}
