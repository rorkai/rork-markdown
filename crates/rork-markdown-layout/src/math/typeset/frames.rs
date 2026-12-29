//! Frames, which `\boxed` draws around a subformula.

use rork_markdown_math::{MathList, Style};

use super::{MathStyle, Typesetter};
use crate::math::boxes::MathBox;
use crate::math::{Error, MathSize};

/// LaTeX's `\fboxsep`, the space between a frame and what it holds, 3 points in ems of the text
/// size.
const FRAME_SPACE: f64 = 0.3;

/// LaTeX's `\fboxrule`, the thickness of a frame, 0.4 points in ems of the text size.
const FRAME_THICKNESS: f64 = 0.04;

impl Typesetter<'_> {
    /// Typesets the subformula of `\boxed` in display style inside a frame, as amsmath's
    /// `\fbox` draws it, with the subformula's baseline as the box's.
    ///
    /// The top and bottom rules span the frame, and the side rules the room between them, in the
    /// order that LaTeX's box holds them, which is top, left, right and bottom. The room inside the
    /// side rules is never narrower than nothing, because `\fbox` packs it as a vertical box.
    ///
    /// # Errors
    ///
    /// Returns any error of typesetting the subformula, and [`Error::TooLarge`] when the frame's
    /// rules would pass the formula's bound.
    pub(super) fn boxed(&mut self, list: &MathList) -> Result<MathBox, Error> {
        let content = self.items(
            &list.items,
            MathStyle {
                style: Style::Display,
                cramped: false,
            },
        )?;
        let em = self.points(MathSize::Text);
        let space = FRAME_SPACE * em;
        let thickness = FRAME_THICKNESS * em;
        let width = (content.width + 2.0 * space).max(0.0) + 2.0 * thickness;
        let inner_top = -(content.height + space);
        let inner = content.height + content.depth + 2.0 * space;
        let mut framed = MathBox::kern(width);
        self.produce(4)?;
        framed.add_rule(0.0, inner_top - thickness, width, thickness);
        framed.add_rule(0.0, inner_top, thickness, inner);
        framed.add_rule(width - thickness, inner_top, thickness, inner);
        framed.add_rule(0.0, inner_top + inner, width, thickness);
        framed.add_lower_row(inner_top + inner);
        framed.place(content, space + thickness, 0.0);
        Ok(framed)
    }
}
