//! The parameters and glyph data that the math font's `MATH` table gives.

use std::fmt;

use read_fonts::TableProvider;
use read_fonts::tables::math::{MathConstant, StretchAxis};
use read_fonts::types::GlyphId;

use super::{Error, MathSize};
use crate::font::Font;

/// How many font units a length may fall short of the table's whole units and still reach them.
const ROUNDING: f64 = 1.0 / 1024.0;

/// A math font, with the constants of its `MATH` table read once.
///
/// # Examples
///
/// A font whose `MATH` table holds only constants, all of them zero, typesets a quad as one em
/// at any point size, because the width of a quad does not depend on the font.
///
/// ```
/// use rork_markdown_layout::font::{Font, TableData};
/// use rork_markdown_layout::math::MathFont;
/// use rork_markdown_math::{Formula, Mode};
///
/// let mut math = vec![0_u8, 1, 0, 0, 0, 10, 0, 0, 0, 0];
/// math.resize(224, 0);
/// let math = TableData::from_owner(math);
/// let cmap = TableData::from_owner(vec![0_u8, 0, 0, 0]);
/// let font = Font::from_tables(move |tag| match &tag {
///     b"MATH" => Some(math.clone()),
///     b"cmap" => Some(cmap.clone()),
///     _ => None,
/// })?;
/// let font = MathFont::try_from(font)?;
/// let layout = font.lay_out(&Formula::parse(r"\quad", Mode::Inline)?, 20.0)?;
/// assert_eq!(layout.width, 20.0);
/// assert!(layout.glyphs.is_empty());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone)]
pub struct MathFont {
    font: Font,
    constants: Vec<i32>,
    units_per_em: f64,
    x_height: f64,
}

/// The ink of a glyph from its origin, in font units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Ink {
    pub(super) left: f64,
    pub(super) right: f64,
    pub(super) height: f64,
    pub(super) depth: f64,
}

impl MathFont {
    pub(super) fn read(font: Font) -> Result<Self, Error> {
        let model = font.model();
        let math = model.tables().math().map_err(|_| Error::MissingMathTable)?;
        let constants = math.math_constants().map_err(|_| Error::MissingMathTable)?;
        let constants = MathConstant::ALL
            .iter()
            .map(|constant| constants.constant(*constant))
            .collect();
        let units_per_em = f64::from(model.units_per_em().max(1));
        let x_height = model
            .metrics()
            .x_height
            .map_or(units_per_em / 2.0, read_fonts::types::F48Dot16::to_f64);
        Ok(Self {
            font,
            constants,
            units_per_em,
            x_height,
        })
    }

    /// Returns the font that the formulas take their glyphs from.
    pub(super) fn font(&self) -> &Font {
        &self.font
    }

    /// Returns the factor that scales the text size to `size`.
    pub(super) fn scale_down(&self, size: MathSize) -> f64 {
        let percent = match size {
            MathSize::Text => return 1.0,
            MathSize::Script => self.constant(MathConstant::ScriptPercentScaleDown),
            MathSize::ScriptScript => self.constant(MathConstant::ScriptScriptPercentScaleDown),
        };
        if percent > 0 {
            f64::from(percent) / 100.0
        } else {
            1.0
        }
    }

    /// Returns a constant of the table in font units.
    pub(super) fn constant(&self, constant: MathConstant) -> i32 {
        self.constants
            .get(constant as usize)
            .copied()
            .unwrap_or_default()
    }

    /// Returns a constant of the table in points at a font size of `points`.
    pub(super) fn length(&self, constant: MathConstant, points: f64) -> f64 {
        self.points(f64::from(self.constant(constant)), points)
    }

    /// Converts `units` of the font to points at a font size of `points`.
    pub(super) fn points(&self, units: f64, points: f64) -> f64 {
        units * points / self.units_per_em
    }

    /// Converts a length in points at a font size of `points` to units of the font.
    pub(super) fn units(&self, length: f64, points: f64) -> f64 {
        if points > 0.0 {
            length * self.units_per_em / points
        } else {
            0.0
        }
    }

    /// Returns the x-height in points at a font size of `points`.
    pub(super) fn x_height(&self, points: f64) -> f64 {
        self.points(self.x_height, points)
    }

    /// Returns the ink of a glyph, or none for a glyph without outlines.
    pub(super) fn ink(&self, glyph: u16) -> Ink {
        self.font
            .model()
            .glyph_metrics()
            .extents(GlyphId::from(glyph))
            .map_or_else(Ink::default, |extents| Ink {
                left: f64::from(extents.x_bearing),
                right: f64::from(extents.x_bearing + extents.width),
                height: f64::from(extents.y_bearing),
                depth: f64::from(extents.height - extents.y_bearing),
            })
    }

    /// Returns the advance of a glyph in font units.
    pub(super) fn advance(&self, glyph: u16) -> f64 {
        f64::from(
            self.font
                .model()
                .glyph_metrics()
                .h_advance(GlyphId::from(glyph)),
        )
    }

    /// Returns the italic correction of a glyph in font units, which is 0 when the table gives
    /// none.
    pub(super) fn italic_correction(&self, glyph: u16) -> f64 {
        self.font
            .model()
            .tables()
            .math()
            .ok()
            .and_then(|math| math.math_glyph_info().ok())
            .and_then(|info| info.math_italics_correction_info())
            .and_then(Result::ok)
            .and_then(|info| info.correction(GlyphId::from(glyph)))
            .map_or(0.0, f64::from)
    }

    /// Returns the horizontal position of a glyph's top accent attachment in font units, or
    /// `None` when the table gives none.
    pub(super) fn top_accent_attachment(&self, glyph: u16) -> Option<f64> {
        self.font
            .model()
            .tables()
            .math()
            .ok()
            .and_then(|math| math.math_glyph_info().ok())
            .and_then(|info| info.math_top_accent_attachment())
            .and_then(Result::ok)
            .and_then(|attachment| attachment.attachment(GlyphId::from(glyph)))
            .map(f64::from)
    }

    /// Returns the first vertical variant of a glyph whose height and depth together reach
    /// `minimum` font units, or its largest variant when none does, or `None` when the table
    /// gives the glyph no variants.
    ///
    /// A variant within [`ROUNDING`] of `minimum` reaches it, because a length that comes back
    /// from points is a little off the whole units that the table holds.
    pub(super) fn vertical_variant(&self, glyph: u16, minimum: f64) -> Option<u16> {
        let model = self.font.model();
        let math = model.tables().math().ok()?;
        let variants = math.math_variants().ok()?;
        let construction =
            variants.glyph_construction(GlyphId::from(glyph), StretchAxis::Vertical)?;
        let records = construction.math_glyph_variant_records();
        records
            .iter()
            .find(|record| f64::from(record.advance_measurement().to_u16()) >= minimum - ROUNDING)
            .or_else(|| records.last())
            .map(|record| record.variant_glyph().to_u16())
    }
}

impl fmt::Debug for MathFont {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MathFont")
            .field("font", &self.font)
            .finish_non_exhaustive()
    }
}
