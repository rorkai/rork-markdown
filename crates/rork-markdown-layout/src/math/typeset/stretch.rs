//! Glyphs that grow along an axis, which the `MATH` table gives as variants and glyph assemblies,
//! picked and built as `XeTeX` picks and builds them.

use read_fonts::tables::math::StretchAxis;

use super::{MathStyle, Typesetter};
use crate::math::Error;
use crate::math::boxes::{MathBox, PlacedGlyph};
use crate::math::narrow;
use crate::math::parameters::{GlyphConstruction, GlyphPart};

/// How many font units a variant or an assembly may fall short of a size that comes back from
/// points and still reach it, because such a size is a little off the whole units that the table
/// holds.
pub(super) const ROUNDING: f64 = 1.0 / 1024.0;

/// Which glyph of a construction meets a size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fit {
    /// The first variant that covers the size, then the glyph assembly, then the largest
    /// variant, as `XeTeX`'s `var_delimiter` picks a delimiter.
    Cover,
    /// The widest variant that does not pass the size, or the glyph assembly when every variant
    /// falls short of it, as `XeTeX` picks a growing accent.
    Within,
}

/// The glyph that a construction gives for a size.
enum Choice {
    /// The glyph that was shaped.
    Shaped,
    /// A variant.
    Variant(u16),
    /// The glyph assembly.
    Assembly,
}

impl Typesetter<'_> {
    /// Grows the glyph of a character box along `axis` to `size` points by the `MATH` table's
    /// construction for it, which `fit` picks from. A box that holds other than one glyph, or
    /// whose glyph has no construction, stays as it is.
    ///
    /// A variant's box is its ink with its own italic correction. A vertical glyph assembly
    /// stands on the baseline, and a horizontal one keeps the parts on it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TooLarge`] when the assembly would pass the formula's bound.
    pub(super) fn grow(
        &mut self,
        character: MathBox,
        size: f64,
        axis: StretchAxis,
        fit: Fit,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        let Some(placed) = character.math_glyph() else {
            return Ok(character);
        };
        let Some(construction) = self.font.construction(placed.glyph.id, axis) else {
            return Ok(character);
        };
        let points = self.points(style.size());
        let target = self.font.units(size, points);
        let template = placed.clone();
        match choose(&construction, target, fit) {
            Choice::Shaped => Ok(character),
            Choice::Variant(variant) => Ok(self.variant(template, variant, points)),
            Choice::Assembly => self.assembly(&template, &construction, target, axis, points),
        }
    }

    /// Returns the box of one variant of a glyph, which takes the place of `template`.
    fn variant(&self, template: PlacedGlyph, variant: u16, points: f64) -> MathBox {
        let ink = self.font.ink(variant);
        let advance = self.font.points(self.font.advance(variant), points);
        let mut placed = template;
        placed.glyph.id = variant;
        placed.glyph.advance = narrow(advance);
        placed.x = 0.0;
        placed.y = 0.0;
        MathBox {
            width: advance,
            height: self.font.points(ink.height, points),
            depth: self.font.points(ink.depth, points),
            italic_correction: self
                .font
                .points(self.font.italic_correction(variant), points),
            glyphs: vec![placed],
            ..MathBox::default()
        }
    }

    /// Builds the glyph assembly of a construction to `target` font units, as `XeTeX`'s
    /// `build_opentype_assembly` does.
    ///
    /// Each extender repeats as often as the assembly needs to reach the target with the least
    /// overlap that the parts and `MinConnectorOverlap` allow. The parts then overlap as much as
    /// their connectors allow, and every overlap gives up the same share of what it can give up
    /// toward the least overlap until the assembly reaches the target. A vertical part keeps
    /// its ink on its share of the length, and a horizontal part its advance. The repeats count
    /// each part's full advance and the parts stack by their own lengths, as in `XeTeX`.
    ///
    /// The parts take the place of `template`, which the formula's bound already counts.
    fn assembly(
        &mut self,
        template: &PlacedGlyph,
        construction: &GlyphConstruction,
        target: f64,
        axis: StretchAxis,
        points: f64,
    ) -> Result<MathBox, Error> {
        let vertical = axis == StretchAxis::Vertical;
        let least = self.font.min_connector_overlap();
        let sequence = repeated(
            &construction.parts,
            least,
            target,
            self.items_left.saturating_add(1),
        )?;
        let length = |part: &GlyphPart| {
            if vertical {
                let ink = self.font.ink(part.glyph);
                ink.height + ink.depth
            } else {
                self.font.advance(part.glyph)
            }
        };
        let mut natural = 0.0;
        let mut stretch = 0.0;
        let mut previous_end: Option<f64> = None;
        let mut overlaps = Vec::with_capacity(sequence.len());
        for part in &sequence {
            let most = previous_end.map_or(0.0, |end| part.start_connector.min(end));
            let give = most - most.min(least);
            overlaps.push((most, give));
            natural += length(part) - most;
            stretch += give;
            previous_end = Some(part.end_connector);
        }
        self.produce(sequence.len().saturating_sub(1))?;
        let ratio = if target > natural && stretch > 0.0 {
            (target - natural).min(stretch) / stretch
        } else {
            0.0
        };
        let total = natural + stretch * ratio;
        let mut assembled = MathBox {
            italic_correction: self.font.points(construction.italic_correction, points),
            ..MathBox::default()
        };
        let mut position = 0.0;
        for (part, (most, give)) in sequence.iter().zip(overlaps) {
            position -= most - give * ratio;
            let ink = self.font.ink(part.glyph);
            let advance = self.font.advance(part.glyph);
            let mut placed = template.clone();
            placed.glyph.id = part.glyph;
            placed.glyph.advance = narrow(self.font.points(advance, points));
            if vertical {
                placed.x = 0.0;
                placed.y = -self.font.points(position + ink.depth, points);
                assembled.width = assembled.width.max(self.font.points(advance, points));
            } else {
                placed.x = self.font.points(position, points);
                placed.y = 0.0;
                assembled.height = assembled.height.max(self.font.points(ink.height, points));
                assembled.depth = assembled.depth.max(self.font.points(ink.depth, points));
            }
            position += length(part);
            assembled.glyphs.push(placed);
        }
        if vertical {
            assembled.height = self.font.points(total, points);
        } else {
            assembled.width = self.font.points(total, points);
        }
        Ok(assembled)
    }
}

/// Picks the glyph of a construction that meets `target` font units as `fit` asks.
fn choose(construction: &GlyphConstruction, target: f64, fit: Fit) -> Choice {
    let has_assembly = !construction.parts.is_empty();
    match fit {
        Fit::Cover => {
            if let Some((variant, _)) = construction
                .variants
                .iter()
                .find(|(_, measure)| *measure >= target - ROUNDING)
            {
                return Choice::Variant(*variant);
            }
            if has_assembly {
                return Choice::Assembly;
            }
            construction
                .variants
                .iter()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(Choice::Shaped, |(variant, _)| Choice::Variant(*variant))
        }
        Fit::Within => {
            let mut choice = Choice::Shaped;
            for (variant, measure) in &construction.variants {
                if *measure <= target + ROUNDING {
                    choice = Choice::Variant(*variant);
                }
                if *measure >= target - ROUNDING {
                    return choice;
                }
            }
            if has_assembly {
                Choice::Assembly
            } else {
                choice
            }
        }
    }
}

/// Returns the parts of a glyph assembly in order with each extender repeated as often as the
/// assembly needs to reach `target` font units when every overlap is the least that `least` and
/// the connectors allow.
///
/// # Errors
///
/// Returns [`Error::TooLarge`] when the parts would be more than `most` glyphs.
fn repeated(
    parts: &[GlyphPart],
    least: f64,
    target: f64,
    most: usize,
) -> Result<Vec<GlyphPart>, Error> {
    let fixed = parts.iter().filter(|part| !part.extender).count();
    let extenders = parts.len() - fixed;
    if fixed > most {
        return Err(Error::TooLarge);
    }
    let most_repeats = (most - fixed).checked_div(extenders).unwrap_or_default();
    let count = |part: &GlyphPart, repeats: usize| if part.extender { repeats } else { 1 };
    let longest = |repeats: usize| {
        let mut length = 0.0;
        let mut previous_end: Option<f64> = None;
        for part in parts {
            let copies = count(part, repeats);
            if copies == 0 {
                continue;
            }
            let copies = f64::from(u32::try_from(copies).unwrap_or(u32::MAX));
            let joins = previous_end.map_or(0.0, |end| part.start_connector.min(least).min(end));
            let overlaps = (copies - 1.0) * part.start_connector.min(least).min(part.end_connector);
            length += copies * part.full_advance - joins - overlaps;
            previous_end = Some(part.end_connector);
        }
        length
    };
    let reaches = |repeats: usize| longest(repeats) >= target - ROUNDING;
    let (mut low, mut high) = (0, most_repeats);
    if !reaches(high) && extenders > 0 {
        return Err(Error::TooLarge);
    }
    while low < high {
        let middle = low + (high - low) / 2;
        if reaches(middle) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    Ok(parts
        .iter()
        .flat_map(|part| std::iter::repeat_n(*part, count(part, high)))
        .collect())
}
