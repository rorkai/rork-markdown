//! The parts of the text of an element as the C ABI gives them.

use std::ffi::c_void;

use rork_markdown_layout::block_text::CellText;
use rork_markdown_layout::font_state::FormulaFonts;
use rork_markdown_layout::table::{CellAlignment, MeasuredWords};

use super::{RmdParagraphStyle, RmdTextFonts};

/// A stretch of a text whose paragraphs have one style.
#[derive(Debug)]
#[repr(C)]
pub struct RmdStyledParagraphs {
    /// The style of the paragraphs.
    pub style: RmdParagraphStyle,
    /// The offset in UTF-16 code units where the stretch ends. It starts where the one before it
    /// ends.
    pub end: u32,
}

/// The fonts that formulas typeset with, by the indices that `rmd_font_state_add_font` gave them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdFormulaFonts {
    /// The math font, a font with a `MATH` table, at the point size of display and text style.
    pub math: u16,
    /// The fonts of text inside the formulas.
    pub text: RmdTextFonts,
}

/// A formula in the text of an element, which lies there as `rmd_display_list_create` describes.
///
/// A line break inside a formula is U+2028.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdTextFormula {
    /// The offset in UTF-16 code units where the formula starts.
    pub start: u32,
    /// The offset where the formula ends.
    pub end: u32,
    /// The formula's identity, as `RmdFormula` gives it.
    pub identity: u32,
    /// The index of the font that the formula's source takes when it shows, in place of the font of
    /// its runs. A display formula at the start of a paragraph gives it to the whole paragraph.
    pub source_font: u16,
    /// Whether the formula's closing delimiter has arrived.
    pub is_closed: bool,
    /// Whether the formula is a display formula rather than an inline one.
    pub is_display: bool,
    /// Whether the formula shows its source without the core reading it, as `shows_source` of
    /// `RmdFormula` does.
    pub shows_source: bool,
}

/// A box in the text of an element where the host shows a picture, as `RmdAttachment` describes it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdTextAttachment {
    /// The offset in UTF-16 code units of the attachment's U+FFFC.
    pub offset: u32,
    /// The attachment's identity, which its inline box in the display list keeps.
    pub identity: u32,
    /// The width of the box in points, at least 0.
    pub width: f32,
    /// The height of the box above the baseline in points.
    pub height: f32,
    /// The depth of the box below the baseline in points, which can be negative but not below the
    /// negative of the height.
    pub depth: f32,
}

/// A shape that the host draws over a stretch of text, such as the bullet of a list item.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdTextShape {
    /// The distance in points from the baseline up to the top of the shape.
    pub ascent: f64,
    /// The offset in UTF-16 code units where the text starts.
    pub start: u32,
}

/// Tells whether the host's own text engine starts a glyph at a change of attributes, as Core Text
/// does where it splits a ligature.
///
/// The core calls it for a glyph whose characters differ in attributes. `font` is the index of the
/// font that draws the glyph. `text` holds `length` UTF-16 code units, which are the glyph's
/// characters and the letters around them, up to a space, the end of a line or 16 code units on
/// each side. The form of an Arabic ligature can depend on those letters. `offset` is where the
/// attributes change in `text`. When the callback returns true, the core shapes the letters on both
/// sides apart, and otherwise the glyph stays whole with the attributes of its first character. The
/// text is valid only during the call, and the core holds no lock of the state while the callback
/// runs.
pub type RmdSplitsLigatureCallback = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        font: u16,
        text: *const u16,
        length: usize,
        offset: usize,
    ) -> bool,
>;

/// Where the lines of a table cell lie in the column of the cell.
pub type RmdCellAlignment = u32;

/// The lines lie at the side where the table starts.
pub const RMD_CELL_ALIGNMENT_START: RmdCellAlignment = 0_u32;

/// The lines lie at the left side.
pub const RMD_CELL_ALIGNMENT_LEFT: RmdCellAlignment = 1_u32;

/// The lines lie in the middle.
pub const RMD_CELL_ALIGNMENT_CENTER: RmdCellAlignment = 2_u32;

/// The lines lie at the right side.
pub const RMD_CELL_ALIGNMENT_RIGHT: RmdCellAlignment = 3_u32;

/// The text of a cell in the text of a table row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdCellText {
    /// The offset in UTF-16 code units where the text starts.
    pub start: u32,
    /// The offset where the text ends, which is `start` for a cell without text beside other cells.
    /// In a row of one cell, `rmd_attributed_text_create` gives a zero-width space to a cell
    /// without text.
    pub end: u32,
    /// The color of the line of a cell without text.
    pub color: u32,
    /// Where the lines of the cell lie in its column.
    pub alignment: RmdCellAlignment,
    /// The index of the font that decides how high the line of a cell without text is.
    pub font: u16,
    /// Whether the column should be wide enough for every word of the cell, as for one of the
    /// header row, and not only for the first one with the text before it on its line.
    pub measures_every_word: bool,
}

impl From<&RmdFormulaFonts> for FormulaFonts {
    fn from(fonts: &RmdFormulaFonts) -> Self {
        Self {
            math: fonts.math,
            text: fonts.text.into(),
        }
    }
}

impl From<&CellText> for RmdCellText {
    fn from(cell: &CellText) -> Self {
        Self {
            start: cell.range.start,
            end: cell.range.end,
            color: cell.run.color,
            alignment: match cell.alignment {
                CellAlignment::Start => RMD_CELL_ALIGNMENT_START,
                CellAlignment::Left => RMD_CELL_ALIGNMENT_LEFT,
                CellAlignment::Center => RMD_CELL_ALIGNMENT_CENTER,
                CellAlignment::Right => RMD_CELL_ALIGNMENT_RIGHT,
            },
            font: cell.run.font,
            measures_every_word: cell.measured_words == MeasuredWords::Every,
        }
    }
}
