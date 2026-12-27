//! Reads the math font, the faces of the text font and the fallback font from OpenType files for
//! the commands that lay out formulas.

use std::collections::HashMap;
use std::fs;

use read_fonts::model;
use read_fonts::{FontRef, TableProvider as _};
use rork_markdown_layout::fallback::{BaseCoverage, FallbackCache, FallbackProvider};
use rork_markdown_layout::font::{Font, TableData};
use rork_markdown_layout::math::{Error, FormulaLayout, GlyphFont, MathFont, MathGlyph, TextFonts};
use rork_markdown_layout::shape::FontInstance;
use rork_markdown_math::Formula;

/// The options that name the faces of the text font, in the order of [`TEXT_FONTS`].
pub const TEXT_FONT_OPTIONS: [&str; 4] = [
    "--text-font",
    "--bold-text-font",
    "--italic-text-font",
    "--bold-italic-text-font",
];

/// The option that names the font that a cluster falls back to when neither the math font nor
/// the text font can show it.
pub const FALLBACK_FONT_OPTION: &str = "--fallback-font";

/// The faces of the text font that set each style of text, by their order in
/// [`TEXT_FONT_OPTIONS`], which leaves sans serif and monospace text in the regular face.
const TEXT_FONTS: TextFonts = TextFonts {
    regular: 0,
    bold: 1,
    italic: 2,
    bold_italic: 3,
    sans_serif: 0,
    monospace: 0,
};

/// The point size of the text around a formula as a share of the formula's, as the x-heights of
/// the system font of iOS, 0.526 em, and of STIX Two Math, 0.473 em, make it. The math test of the
/// layout crate sets its text at the same share.
pub const TEXT_SCALE: f32 = 0.9;

/// A font, read once by the layout crate and once for the ink and outlines of its glyphs.
pub struct FontFile {
    /// The font as the layout crate reads it.
    pub font: Font,
    /// The font as read-fonts reads it, for glyph outlines and ink.
    pub model: model::Font,
    /// The number of font units in an em.
    pub units_per_em: f64,
}

/// The math font, and the faces of the text font and the fallback font that set the formulas'
/// text.
pub struct MathFontFile {
    /// The math font as the math module reads it.
    pub math: MathFont,
    /// The math font's file.
    pub file: FontFile,
    /// The faces of the text font, in the order of [`TEXT_FONT_OPTIONS`], and then the fallback
    /// font.
    pub text: Vec<FontFile>,
}

/// The instances of the text font's faces and the fallback font after them, which every cluster
/// that the text font cannot show falls back to.
struct PinnedFonts(Vec<FontInstance>);

impl FallbackProvider for PinnedFonts {
    fn fonts(&self) -> &[FontInstance] {
        &self.0
    }

    fn fallback_font(&mut self, _: u16, _: Option<&str>, _: &str) -> Option<u16> {
        u16::try_from(self.0.len().checked_sub(1)?).ok()
    }

    fn cascade_font(&mut self, _: u16, _: Option<&str>, _: usize) -> Option<u16> {
        None
    }

    fn keeps_fallback_font(&self, _: &str, _: BaseCoverage) -> bool {
        false
    }
}

impl MathFontFile {
    /// Returns the file of the font that draws `glyph`.
    pub fn face(&self, glyph: &MathGlyph) -> &FontFile {
        match glyph.font {
            GlyphFont::Math => &self.file,
            GlyphFont::Text(index) => self.text.get(usize::from(index)).unwrap_or(&self.file),
        }
    }

    /// Lays out `formula` at `point_size`, with its text in the text font at [`TEXT_SCALE`] of
    /// that size and the fallback font after it.
    pub fn layout(&self, formula: &Formula, point_size: f32) -> Result<FormulaLayout, Error> {
        let mut provider = PinnedFonts(
            self.text
                .iter()
                .map(|face| {
                    FontInstance::with_point_size(face.font.clone(), point_size * TEXT_SCALE)
                })
                .collect(),
        );
        self.math.layout_with_fallback(
            formula,
            point_size,
            &mut provider,
            &FallbackCache::new(),
            TEXT_FONTS,
            None,
        )
    }
}

/// Reads the math font that `--font` names, the faces of the text font that the options of
/// [`TEXT_FONT_OPTIONS`] name and the fallback font that [`FALLBACK_FONT_OPTION`] names. A font
/// that no option names is the math font, which then takes its place.
pub fn read(options: &HashMap<String, String>) -> Result<MathFontFile, String> {
    let path = options.get("--font").ok_or(crate::USAGE)?;
    let file = read_file(path)?;
    let math = MathFont::try_from(file.font.clone()).map_err(|error| format!("{path}: {error}"))?;
    let text = TEXT_FONT_OPTIONS
        .iter()
        .chain([&FALLBACK_FONT_OPTION])
        .map(|option| read_file(options.get(*option).unwrap_or(path)))
        .collect::<Result<_, _>>()?;
    Ok(MathFontFile { math, file, text })
}

/// Reads the OpenType file at `path`.
fn read_file(path: &str) -> Result<FontFile, String> {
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
    let model =
        model::Font::new(bytes, 0).ok_or_else(|| format!("{path} cannot be read as a font"))?;
    Ok(FontFile {
        font,
        model,
        units_per_em: f64::from(units_per_em),
    })
}
