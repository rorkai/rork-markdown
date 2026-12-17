//! The boxes that typesetting builds, each with its glyphs placed from its own origin.

use super::{MathGlyph, narrow};

/// A box of TeX, with a width, a height above its baseline and a depth below it, holding glyphs
/// placed from its origin on the baseline at its left edge.
///
/// Positions grow rightward and downward, as in the display list, and are kept in `f64` until
/// the formula's layout narrows them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct MathBox {
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) depth: f64,
    /// The italic correction of a box that holds one character, which typesetting adds after it
    /// or uses to place a superscript.
    pub(super) italic_correction: f64,
    /// Whether the box is the nucleus of an atom that is a single character, which rules 13, 17
    /// and 18 of Appendix G treat differently from a subformula.
    pub(super) is_character: bool,
    pub(super) glyphs: Vec<PlacedGlyph>,
}

/// A glyph with its position in `f64`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct PlacedGlyph {
    pub(super) glyph: MathGlyph,
    pub(super) x: f64,
    pub(super) y: f64,
}

impl MathBox {
    /// Returns an empty box of `width`, as a kern or a space makes.
    pub(super) fn kern(width: f64) -> Self {
        Self {
            width,
            ..Self::default()
        }
    }

    /// Places `other` with its origin at `x` and `shift` below this box's baseline, and grows
    /// this box's height and depth to hold it, as TeX's `hpack` does. The width stays as it is.
    pub(super) fn place(&mut self, other: Self, x: f64, shift: f64) {
        self.height = self.height.max(other.height - shift);
        self.depth = self.depth.max(other.depth + shift);
        self.glyphs
            .extend(other.glyphs.into_iter().map(|mut placed| {
                placed.x += x;
                placed.y += shift;
                placed
            }));
    }

    /// Returns the glyphs with their positions narrowed to `f32`.
    pub(super) fn into_glyphs(self) -> Vec<MathGlyph> {
        self.glyphs
            .into_iter()
            .map(|placed| MathGlyph {
                x: narrow(placed.x),
                y: narrow(placed.y),
                ..placed.glyph
            })
            .collect()
    }
}
