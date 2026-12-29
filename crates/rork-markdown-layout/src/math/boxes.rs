//! The boxes that typesetting builds, each with its glyphs and rules placed from its own origin.

use super::{GlyphFont, MathGlyph, MathRule, narrow};

/// A box of TeX, with a width, a height above its baseline and a depth below it, holding glyphs
/// and rules placed from its origin on the baseline at its left edge.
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
    /// The rules, each before the rules of the parts it holds, in the order of the elements
    /// that the math crate's MathML writes for them.
    pub(super) rules: Vec<PlacedRule>,
    /// How far below this box's baseline the small letters of its lowest row under another part
    /// start, or `None` without such a row.
    ///
    /// A denominator, a limit below its nucleus and the second row of a matrix are such rows. A
    /// subscript is none, because it stands beside its nucleus.
    pub(super) lower_row: Option<f64>,
}

/// A glyph with its position in `f64`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct PlacedGlyph {
    pub(super) glyph: MathGlyph,
    pub(super) x: f64,
    pub(super) y: f64,
}

/// A rule with its left edge at `x`, its top edge at `y` and its size, in `f64`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PlacedRule {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) width: f64,
    pub(super) height: f64,
}

impl MathBox {
    /// Returns an empty box of `width`, as a kern or a space makes.
    pub(super) fn kern(width: f64) -> Self {
        Self {
            width,
            ..Self::default()
        }
    }

    /// Returns the box's glyph when it holds one glyph and that glyph is in the math font, whose
    /// `MATH` table then describes it.
    pub(super) fn math_glyph(&self) -> Option<&PlacedGlyph> {
        match self.glyphs.as_slice() {
            [placed] if placed.glyph.font == GlyphFont::Math => Some(placed),
            _ => None,
        }
    }

    /// Places `other` at the end of this box, which grows by its width, as TeX's `hpack` sets
    /// one box after another.
    pub(super) fn append(&mut self, other: Self) {
        let x = self.width;
        self.width += other.width;
        self.place(other, x, 0.0);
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
        self.rules.extend(other.rules.into_iter().map(|mut placed| {
            placed.x += x;
            placed.y += shift;
            placed
        }));
        if let Some(top) = other.lower_row {
            self.add_lower_row(top + shift);
        }
    }

    /// Places `other` as [`Self::place`] does, as a row under another part of this box, whose small
    /// letters are `x_height` high. A row that draws nothing does not count as one.
    pub(super) fn place_lower_row(&mut self, other: Self, x: f64, shift: f64, x_height: f64) {
        if !(other.glyphs.is_empty() && other.rules.is_empty()) {
            self.add_lower_row(shift - x_height);
        }
        self.place(other, x, shift);
    }

    /// Notes that something under another part of this box starts `top` below its baseline.
    pub(super) fn add_lower_row(&mut self, top: f64) {
        self.lower_row = Some(self.lower_row.map_or(top, |lowest| lowest.max(top)));
    }

    /// Returns the leftmost and the rightmost x that the box reaches from `x` to its width, with
    /// the glyphs from index `glyphs` on and the rules from index `rules` on, each glyph from its
    /// origin to its advance.
    pub(super) fn extent(&self, (glyphs, rules): (usize, usize), x: f64) -> (f64, f64) {
        let glyphs = self.glyphs[glyphs..]
            .iter()
            .map(|placed| (placed.x, placed.x + f64::from(placed.glyph.advance)));
        let rules = self.rules[rules..]
            .iter()
            .map(|placed| (placed.x, placed.x + placed.width));
        glyphs.chain(rules).fold(
            (x.min(self.width), x.max(self.width)),
            |(low, high), (left, right)| (low.min(left).min(right), high.max(left).max(right)),
        )
    }

    /// Adds a rule of `width` and `thickness` whose top edge lies `top` below this box's
    /// baseline, and grows this box's height and depth to hold it. A rule that a negative space
    /// leaves no width or thickness keeps its place in the box and draws nothing, as in TeX.
    pub(super) fn add_rule(&mut self, x: f64, top: f64, width: f64, thickness: f64) {
        self.height = self.height.max(-top);
        self.depth = self.depth.max(top + thickness);
        if width <= 0.0 || thickness <= 0.0 {
            return;
        }
        self.rules.push(PlacedRule {
            x,
            y: top,
            width,
            height: thickness,
        });
    }

    /// Returns the glyphs and rules with their positions narrowed to `f32`.
    pub(super) fn into_parts(self) -> (Vec<MathGlyph>, Vec<MathRule>) {
        let glyphs = self
            .glyphs
            .into_iter()
            .map(|placed| MathGlyph {
                x: narrow(placed.x),
                y: narrow(placed.y),
                ..placed.glyph
            })
            .collect();
        let rules = self
            .rules
            .into_iter()
            .map(|placed| MathRule {
                x: narrow(placed.x),
                y: narrow(placed.y),
                width: narrow(placed.width),
                height: narrow(placed.height),
            })
            .collect();
        (glyphs, rules)
    }
}
