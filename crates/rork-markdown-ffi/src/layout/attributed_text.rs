//! The text of an input as the host gives it, and its way through the typesetter.

use std::ffi::c_void;
use std::ptr;

use rork_markdown_layout::attributed_text::{StyledParagraphs, TextShape};
use rork_markdown_layout::block_text::{Attachment, CellText};
use rork_markdown_layout::font_state::{ElementText, FormulaFonts, TextFormula};
use rork_markdown_layout::fragment::{Shape, TextRun};
use rork_markdown_layout::table::{CellAlignment, MeasuredWords};

use super::{
    Callbacks, RMD_NO_INDEX, RmdParagraphStyle, RmdSizedFontCallback, RmdTextFonts, RmdTextRun,
    values,
};
use crate::{RMD_INVALID_ARGUMENT, RmdStatus};

/// A stretch of an input's text whose paragraphs have one style.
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

/// A formula in the text of an input, which lies there as `rmd_display_list_create` describes.
///
/// A line break inside a formula is U+2028, which the core reads as a line feed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdTextFormula {
    /// The offset in UTF-16 code units where the formula starts.
    pub start: u32,
    /// The offset where the formula ends.
    pub end: u32,
    /// The formula's identity, as `RmdFormula` gives it.
    pub identity: u32,
    /// The index of the formula's fonts in `formula_fonts` of the input, or `RMD_NO_INDEX` to lay
    /// out its source as text that wraps. The formulas of a paragraph take the fonts of its first
    /// one.
    pub fonts: u32,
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

/// A box in the text of an input where the host shows a picture, as `RmdAttachment` describes it.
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

/// A shape that the host draws over a stretch of text, such as the bullet of a list item, which the
/// lines around stay clear of.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdTextShape {
    /// The distance in points from the baseline up to the top of the shape.
    pub ascent: f64,
    /// The height of the shape in points.
    pub height: f64,
    /// The offset in UTF-16 code units where the text starts.
    pub start: u32,
    /// The offset where the text ends, which exceeds `start`.
    pub end: u32,
    /// Whether the top of the shape moves to the nearest whole point of the fragment.
    pub is_aligned: bool,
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

/// The text of a block with everything that decides its layout.
///
/// The paragraphs share one text, in which each of them holds the separator that ends it, a line
/// feed or U+2029. Offsets count from the start of that text.
#[derive(Debug)]
#[repr(C)]
pub struct RmdLayoutInput {
    /// The text in UTF-16.
    pub text: *const u16,
    /// The number of code units of `text`.
    pub text_length: usize,
    /// The runs, which cover the text in order.
    pub runs: *const RmdTextRun,
    /// The number of `runs`.
    pub run_count: usize,
    /// The styles of the paragraphs, which cover the text in order. A paragraph takes the style of
    /// its first character.
    pub styled_paragraphs: *const RmdStyledParagraphs,
    /// The number of `styled_paragraphs`.
    pub styled_paragraph_count: usize,
    /// The formulas in the order of the text, each inside one paragraph.
    pub formulas: *const RmdTextFormula,
    /// The number of `formulas`.
    pub formula_count: usize,
    /// The fonts that `formulas` name.
    pub formula_fonts: *const RmdFormulaFonts,
    /// The number of `formula_fonts`.
    pub formula_font_count: usize,
    /// The attachments in the order of the text.
    pub attachments: *const RmdTextAttachment,
    /// The number of `attachments`.
    pub attachment_count: usize,
    /// The shapes in the order of the text, which can lie over one another.
    pub shapes: *const RmdTextShape,
    /// The number of `shapes`.
    pub shape_count: usize,
    /// The cells of a table row in the order of the text, or null for any other text.
    ///
    /// A character between two cells, such as the tab that `rmd_attributed_text_create` puts there,
    /// lays out in neither. A row has no attachments and no shapes.
    pub cells: *const RmdCellText,
    /// The number of `cells`.
    pub cell_count: usize,
    /// The space in points left of the text that the indents of the styles hold.
    pub left_padding: f64,
    /// The space in points right of the text that the tail indents of the styles hold.
    pub right_padding: f64,
    /// What `sized_font` and `splits_ligature` work with, such as an object of the host. The caller
    /// keeps it valid until the call returns, and the core never retains or releases it.
    pub context: *mut c_void,
    /// Gives a font of the formulas at another point size, or is null when the host has none to
    /// give.
    pub sized_font: RmdSizedFontCallback,
    /// Tells which ligatures the core divides, or is null to divide none.
    pub splits_ligature: RmdSplitsLigatureCallback,
    /// Whether a part of a formula that is wider than its line scrolls on a card of its own, so
    /// that the ink of the fragment leaves that line out. In a table row none does.
    pub scrolls_formulas: bool,
    /// Whether each character that starts outside ASCII lays out as a question mark and each
    /// formula as its source, which a host asks for when the core cannot lay out the text itself.
    pub is_plain_text: bool,
}

impl RmdLayoutInput {
    /// Returns an input without text and callbacks.
    pub(super) const fn empty() -> Self {
        Self {
            text: ptr::null(),
            text_length: 0,
            runs: ptr::null(),
            run_count: 0,
            styled_paragraphs: ptr::null(),
            styled_paragraph_count: 0,
            formulas: ptr::null(),
            formula_count: 0,
            formula_fonts: ptr::null(),
            formula_font_count: 0,
            attachments: ptr::null(),
            attachment_count: 0,
            shapes: ptr::null(),
            shape_count: 0,
            cells: ptr::null(),
            cell_count: 0,
            left_padding: 0.0,
            right_padding: 0.0,
            context: ptr::null_mut(),
            sized_font: None,
            splits_ligature: None,
            scrolls_formulas: false,
            is_plain_text: false,
        }
    }

    /// Reads the input and passes it to `then`, or returns `RMD_INVALID_ARGUMENT` when an array is
    /// null with a nonzero count, when a style has an unknown direction or tab stop or a language
    /// that is not UTF-8, and when a cell has an unknown alignment.
    ///
    /// # Safety
    ///
    /// Each array of the input points to as many readable values as its count tells, unless that is
    /// 0, and so do the tab stops and the language of each style. They all stay unchanged until the
    /// call returns.
    pub(super) unsafe fn read<T>(
        &self,
        then: impl FnOnce(&ElementText<'_>, &Callbacks) -> Result<T, RmdStatus>,
    ) -> Result<T, RmdStatus> {
        // SAFETY: The caller guarantees that `styled_paragraphs` points to
        // `styled_paragraph_count` readable values unless that is 0, and `values` checks the null
        // pointer.
        let paragraphs = unsafe { values(self.styled_paragraphs, self.styled_paragraph_count) }
            .ok_or(RMD_INVALID_ARGUMENT)?;
        // SAFETY: The caller guarantees that the tab stops of each style are readable.
        let tab_stops = unsafe {
            paragraphs
                .iter()
                .map(|paragraphs| paragraphs.style.checked_tab_stops())
                .collect::<Option<Vec<_>>>()
        };
        let tab_stops = tab_stops.ok_or(RMD_INVALID_ARGUMENT)?;
        let styles = paragraphs
            .iter()
            .zip(&tab_stops)
            .map(|(paragraphs, tab_stops)| {
                Some(StyledParagraphs {
                    end: paragraphs.end,
                    // SAFETY: The caller guarantees that the language of each style is readable
                    // until the call returns.
                    style: unsafe { paragraphs.style.checked(tab_stops) }?,
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(RMD_INVALID_ARGUMENT)?;
        // SAFETY: The caller guarantees that each array of the input is readable until the call
        // returns, and `values` checks the null pointers.
        let arrays = unsafe {
            (
                values(self.text, self.text_length),
                values(self.runs, self.run_count),
                values(self.formulas, self.formula_count),
                values(self.formula_fonts, self.formula_font_count),
                values(self.attachments, self.attachment_count),
                values(self.shapes, self.shape_count),
                values(self.cells, self.cell_count),
            )
        };
        let (
            Some(text),
            Some(runs),
            Some(formulas),
            Some(formula_fonts),
            Some(attachments),
            Some(shapes),
            Some(cells),
        ) = arrays
        else {
            return Err(RMD_INVALID_ARGUMENT);
        };
        let runs: Vec<_> = runs.iter().map(TextRun::from).collect();
        let formulas: Vec<_> = formulas.iter().map(TextFormula::from).collect();
        let formula_fonts: Vec<_> = formula_fonts.iter().map(FormulaFonts::from).collect();
        let attachments: Vec<_> = attachments.iter().map(Attachment::from).collect();
        let shapes: Vec<_> = shapes.iter().map(TextShape::from).collect();
        let cells: Option<Vec<_>> = cells.iter().map(cell_text).collect();
        let element = ElementText {
            text,
            runs: &runs,
            styles: &styles,
            formulas: &formulas,
            formula_fonts: &formula_fonts,
            attachments: &attachments,
            shapes: &shapes,
            cells: &cells.ok_or(RMD_INVALID_ARGUMENT)?,
            left_padding: self.left_padding,
            right_padding: self.right_padding,
            scrolls_formulas: self.scrolls_formulas,
            is_plain_text: self.is_plain_text,
        };
        let callbacks = Callbacks {
            context: self.context,
            sized_font: self.sized_font,
            splits_ligature: self.splits_ligature,
        };
        then(&element, &callbacks)
    }
}

impl From<&RmdTextFormula> for TextFormula {
    fn from(formula: &RmdTextFormula) -> Self {
        Self {
            range: formula.start..formula.end,
            identity: formula.identity,
            fonts: (formula.fonts != RMD_NO_INDEX).then_some(formula.fonts),
            source_font: formula.source_font,
            is_closed: formula.is_closed,
            is_display: formula.is_display,
            shows_source: formula.shows_source,
        }
    }
}

impl From<&RmdFormulaFonts> for FormulaFonts {
    fn from(fonts: &RmdFormulaFonts) -> Self {
        Self {
            math: fonts.math,
            text: fonts.text.into(),
        }
    }
}

impl From<&FormulaFonts> for RmdFormulaFonts {
    fn from(fonts: &FormulaFonts) -> Self {
        Self {
            math: fonts.math,
            text: fonts.text.into(),
        }
    }
}

impl From<&RmdTextAttachment> for Attachment {
    fn from(attachment: &RmdTextAttachment) -> Self {
        Self {
            offset: attachment.offset,
            identity: attachment.identity,
            width: attachment.width,
            height: attachment.height,
            depth: attachment.depth,
        }
    }
}

impl From<&RmdTextShape> for TextShape {
    fn from(shape: &RmdTextShape) -> Self {
        Self {
            range: shape.start..shape.end,
            shape: Shape {
                ascent: shape.ascent,
                height: shape.height,
                is_aligned: shape.is_aligned,
            },
        }
    }
}

/// Returns the text of a cell, or `None` when its alignment is unknown.
fn cell_text(cell: &RmdCellText) -> Option<CellText> {
    Some(CellText {
        range: cell.start..cell.end,
        run: TextRun {
            font: cell.font,
            color: cell.color,
            ..TextRun::default()
        },
        alignment: match cell.alignment {
            RMD_CELL_ALIGNMENT_START => CellAlignment::Start,
            RMD_CELL_ALIGNMENT_LEFT => CellAlignment::Left,
            RMD_CELL_ALIGNMENT_CENTER => CellAlignment::Center,
            RMD_CELL_ALIGNMENT_RIGHT => CellAlignment::Right,
            _ => return None,
        },
        measured_words: if cell.measures_every_word {
            MeasuredWords::Every
        } else {
            MeasuredWords::First
        },
    })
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
