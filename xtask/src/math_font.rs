//! Reads a math font from an OpenType file for the commands that lay out formulas.

use std::collections::HashMap;
use std::fs;

use read_fonts::model;
use read_fonts::{FontRef, TableProvider as _};
use rork_markdown_layout::font::{Font, TableData};
use rork_markdown_layout::math::MathFont;

/// A math font, read once by the math module and once for the ink and outlines of its glyphs.
pub struct MathFontFile {
    /// The font as the math module reads it.
    pub math: MathFont,
    /// The font as read-fonts reads it, for glyph outlines and ink.
    pub model: model::Font,
    /// The number of font units in an em.
    pub units_per_em: f64,
}

/// Reads the OpenType file at `path`.
pub fn read(path: &str) -> Result<MathFontFile, String> {
    let bytes = fs::read(path).map_err(|error| format!("{path} cannot be read: {error}"))?;
    let font =
        FontRef::new(&bytes).map_err(|error| format!("{path} is not an OpenType font: {error}"))?;
    let tables: HashMap<[u8; 4], TableData> = font
        .table_directory()
        .table_records()
        .iter()
        .filter_map(|record| {
            let data = font.table_data(record.tag())?;
            Some((
                record.tag().to_be_bytes(),
                TableData::from_owner(data.as_bytes().to_vec()),
            ))
        })
        .collect();
    let units_per_em = font
        .head()
        .map_err(|error| format!("{path} has no head table: {error}"))?
        .units_per_em();
    let font = Font::from_tables(move |tag| tables.get(&tag).cloned())
        .map_err(|error| format!("{path} cannot be read as a font: {error}"))?;
    let math = MathFont::try_from(font).map_err(|error| format!("{path}: {error}"))?;
    let model =
        model::Font::new(bytes, 0).ok_or_else(|| format!("{path} cannot be read as a font"))?;
    Ok(MathFontFile {
        math,
        model,
        units_per_em: f64::from(units_per_em),
    })
}
