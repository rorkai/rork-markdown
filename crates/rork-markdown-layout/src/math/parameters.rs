//! The parameters and glyph data that the math font's `MATH` table gives.

use std::fmt;

use read_fonts::TableProvider;
use read_fonts::tables::math::{MathConstant, PartFlags, StretchAxis};
use read_fonts::types::GlyphId;

use super::{Error, MathSize};
use crate::font::Font;

/// A math font, with the constants of its `MATH` table read once.
///
/// # Examples
///
/// A font whose `MATH` table holds only constants, all of them zero, typesets a quad as one em
/// at any point size, because the width of a quad does not depend on the font. A formula without
/// text needs no text fonts.
///
/// ```
/// use rork_markdown_layout::font::{Font, TableData};
/// use rork_markdown_layout::math::{MathFont, TextFonts};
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
/// let formula = Formula::parse(r"\quad", Mode::Inline)?;
/// let layout = font.layout(&formula, 20.0, &[], TextFonts::default(), None)?;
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

/// How the `MATH` table grows a glyph along one axis, with lengths in font units.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct GlyphConstruction {
    /// The variants of the glyph with their lengths along the axis, from the glyph itself to the
    /// largest.
    pub(super) variants: Vec<(u16, f64)>,
    /// The parts of the glyph assembly, from the bottom or the left, which are empty when the
    /// table gives no assembly.
    pub(super) parts: Vec<GlyphPart>,
    /// The italic correction of the glyph assembly.
    pub(super) italic_correction: f64,
}

/// One part of a glyph assembly, with lengths in font units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct GlyphPart {
    pub(super) glyph: u16,
    /// The length of the connector at the start of the part, which may overlap the part before.
    pub(super) start_connector: f64,
    /// The length of the connector at the end of the part, which may overlap the part after.
    pub(super) end_connector: f64,
    /// The length of the part along the axis.
    pub(super) full_advance: f64,
    /// Whether the assembly may repeat the part as many times as it needs.
    pub(super) extender: bool,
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
            .extents(glyph)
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

    /// Returns how the table grows a glyph along `axis`, or `None` when it gives the glyph neither
    /// variants nor an assembly.
    pub(super) fn construction(&self, glyph: u16, axis: StretchAxis) -> Option<GlyphConstruction> {
        let model = self.font.model();
        let math = model.tables().math().ok()?;
        let variants = math.math_variants().ok()?;
        let construction = variants.glyph_construction(GlyphId::from(glyph), axis)?;
        let assembly = construction.glyph_assembly().and_then(Result::ok);
        Some(GlyphConstruction {
            variants: construction
                .math_glyph_variant_records()
                .iter()
                .map(|record| {
                    (
                        record.variant_glyph().to_u16(),
                        f64::from(record.advance_measurement().to_u16()),
                    )
                })
                .collect(),
            parts: assembly.as_ref().map_or_default(|assembly| {
                assembly
                    .part_records()
                    .iter()
                    .map(|part| GlyphPart {
                        glyph: part.glyph_id().to_u16(),
                        start_connector: f64::from(part.start_connector_length().to_u16()),
                        end_connector: f64::from(part.end_connector_length().to_u16()),
                        full_advance: f64::from(part.full_advance().to_u16()),
                        extender: part.part_flags().contains(PartFlags::EXTENDER_FLAG),
                    })
                    .collect()
            }),
            italic_correction: assembly.map_or(0.0, |assembly| {
                f64::from(assembly.italics_correction().value.get().to_i16())
            }),
        })
    }

    /// Returns the least overlap of two connected parts of a glyph assembly in font units.
    pub(super) fn min_connector_overlap(&self) -> f64 {
        self.font
            .model()
            .tables()
            .math()
            .ok()
            .and_then(|math| math.math_variants().ok())
            .map_or(0.0, |variants| {
                f64::from(variants.min_connector_overlap().to_u16())
            })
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
