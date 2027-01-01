//! The text of an element for a reader that needs its characters and no lines.

use std::sync::LazyLock;

use super::{BlockText, BlockTextOptions, Bounds, Host, ImageRequest, MarkerWidths, MeasuredLine};
use crate::content::TextElement;
use crate::font_state::FormulaFonts;
use crate::style::{FontTraits, LayoutStyle, StyleFont};

/// A style without sizes and colors.
static STYLE: LazyLock<LayoutStyle> = LazyLock::new(LayoutStyle::default);

/// The widths of the markers in a font without a size, which every text without fonts shares.
///
/// Finding them takes longer than the rest of the text of a list.
static WIDTHS: LazyLock<MarkerWidths> = LazyLock::new(MarkerWidths::default);

/// A host whose font has no size, so that no text has to wait for the fonts of a platform.
struct NoFonts;

impl Host for NoFonts {
    fn font(&mut self, _: u32, _: FontTraits) -> Option<StyleFont> {
        Some(StyleFont::default())
    }

    fn formula_fonts(&mut self, _: u32) -> Option<FormulaFonts> {
        None
    }

    fn image_size(&mut self, _: &ImageRequest) -> Option<(f64, f64)> {
        None
    }

    fn measure(&mut self, _: &str, _: u16) -> Option<MeasuredLine> {
        Some(MeasuredLine::default())
    }

    fn bullet_bounds(&mut self, _: u32) -> Bounds {
        Bounds::default()
    }
}

impl BlockText {
    /// Builds the text of an element with the characters that a reader sees and without its looks.
    ///
    /// A formula shows its source and an image its alternative text, as both do on the clipboard. The
    /// call asks no platform, so any thread can build the text at any time. The fonts, the colors and
    /// the styles of the paragraphs mean nothing.
    ///
    /// Returns `None` for an element whose text the host builds, as [`BlockText::is_built`] tells.
    pub(crate) fn without_fonts(element: &TextElement) -> Option<Self> {
        let options = BlockTextOptions {
            cell: None,
            width: f64::INFINITY,
            wrapping_width: f64::INFINITY,
            inset: 0.0,
            code_colors: &[],
            source_formulas: &[],
            shows_images: false,
            cell_room: None,
            is_plain_text: true,
            locates_records: true,
            marker_widths: &WIDTHS,
        };
        Self::new(element, &STYLE, &options, &mut NoFonts)
    }
}
