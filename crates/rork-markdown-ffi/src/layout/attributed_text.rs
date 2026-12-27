//! The text of an input as the host gives it, and its way through the typesetter.

use std::borrow::Cow;
use std::ffi::c_void;
use std::ops::Range;
use std::ptr;
use std::sync::{Arc, PoisonError};

use rork_markdown_layout::analysis::Analysis;
use rork_markdown_layout::attributed_text::{
    self, Paragraph, SplitGlyph, StyledParagraphs, TextFont, TextShape, Utf8Offsets,
};
use rork_markdown_layout::block_text::CellText;
use rork_markdown_layout::display_list::{LineGroupContents, WritingDirection};
use rork_markdown_layout::fragment::{Shape, TextRun};
use rork_markdown_layout::table::{CellAlignment, MeasuredWords};
use rork_markdown_layout::typesetter::{ParagraphStyle, StyleRun};

use super::formulas::{Formulas, Typeset};
use super::{
    LayoutFonts, ParagraphText, RMD_NO_INDEX, RmdAttachment, RmdDisplayList, RmdFontState,
    RmdFormula, RmdFormulas, RmdParagraphStyle, RmdSizedFontCallback, RmdTextFonts, RmdTextRun,
    values,
};
use crate::{RMD_INVALID_ARGUMENT, RmdStatus};

/// The most times that a paragraph looks for glyphs to divide, which bounds the work for a
/// paragraph where each one divided joins letters in another.
const MAX_DIVISION_PASSES: usize = 4;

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
        then: impl FnOnce(&AttributedText<'_>) -> Result<T, RmdStatus>,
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
        let attributed_text =
            // SAFETY: The caller guarantees that the arrays of the input are readable until the call
            // returns.
            unsafe { AttributedText::new(self, styles) }.ok_or(RMD_INVALID_ARGUMENT)?;
        then(&attributed_text)
    }
}

/// An input's text and all that lies in it, read from the pointers of an [`RmdLayoutInput`].
pub(super) struct AttributedText<'a> {
    pub(super) text: &'a [u16],
    pub(super) runs: Vec<TextRun>,
    pub(super) styles: Vec<StyledParagraphs<'a>>,
    pub(super) formulas: Cow<'a, [RmdTextFormula]>,
    pub(super) formula_fonts: &'a [RmdFormulaFonts],
    pub(super) attachments: &'a [RmdTextAttachment],
    pub(super) shapes: Vec<TextShape>,
    pub(super) cells: Vec<CellText>,
    /// The space left and right of the text.
    pub(super) padding: (f64, f64),
    pub(super) context: *mut c_void,
    pub(super) sized_font: RmdSizedFontCallback,
    pub(super) splits_ligature: RmdSplitsLigatureCallback,
    /// The words to measure in the text of a cell on lines that do not wrap.
    pub(super) measured_words: Option<MeasuredWords>,
    pub(super) scrolls_formulas: bool,
    pub(super) is_plain_text: bool,
}

/// The formulas and the attachments of one paragraph, and the changes of attributes inside it.
#[derive(Clone, Copy)]
struct Contents<'a> {
    formulas: &'a [RmdTextFormula],
    attachments: &'a [RmdTextAttachment],
    changes: &'a [u32],
}

/// The paragraphs of an input after the typesetter, with the fonts that their text took.
#[derive(Default)]
pub(super) struct TypesetParagraphs {
    pub(super) paragraphs: Vec<ParagraphLayout>,
    pub(super) fonts: Vec<TextFont>,
    pub(super) split_glyphs: Vec<SplitGlyph>,
    pub(super) formulas_shown_as_source: Vec<u32>,
    /// The offsets of the words that the input measures.
    pub(super) words: Vec<Range<u32>>,
}

/// A paragraph of an input, with the offsets of its text.
#[derive(Debug)]
pub(super) struct ParagraphLayout {
    pub(super) display_list: Arc<RmdDisplayList>,
    pub(super) range: Range<u32>,
}

impl<'a> AttributedText<'a> {
    /// Reads the arrays of an input, or returns `None` when one is null with a nonzero count or a
    /// cell has an unknown alignment.
    ///
    /// # Safety
    ///
    /// Each array of `input` points to as many readable values as its count tells, unless that is
    /// 0, and they stay unchanged for `'a`.
    unsafe fn new(input: &RmdLayoutInput, styles: Vec<StyledParagraphs<'a>>) -> Option<Self> {
        // SAFETY: The caller guarantees what `values` asks for, and `values` checks the null
        // pointers.
        let (text, runs, formulas, formula_fonts, attachments, shapes, cells) = unsafe {
            (
                values(input.text, input.text_length)?,
                values(input.runs, input.run_count)?,
                values(input.formulas, input.formula_count)?,
                values(input.formula_fonts, input.formula_font_count)?,
                values(input.attachments, input.attachment_count)?,
                values(input.shapes, input.shape_count)?,
                values(input.cells, input.cell_count)?,
            )
        };
        Some(Self {
            text,
            runs: runs.iter().map(TextRun::from).collect(),
            styles,
            formulas: Cow::Borrowed(formulas),
            formula_fonts,
            attachments,
            shapes: shapes
                .iter()
                .map(|shape| TextShape {
                    range: shape.start..shape.end,
                    shape: Shape {
                        ascent: shape.ascent,
                        height: shape.height,
                        is_aligned: shape.is_aligned,
                    },
                })
                .collect(),
            cells: cells.iter().map(cell_text).collect::<Option<_>>()?,
            padding: (input.left_padding, input.right_padding),
            context: input.context,
            sized_font: input.sized_font,
            splits_ligature: input.splits_ligature,
            measured_words: None,
            scrolls_formulas: input.scrolls_formulas,
            is_plain_text: input.is_plain_text,
        })
    }

    /// Returns whether everything that names an offset or a font names one that exists, in the
    /// order of the text. `font_count` is the number of fonts in the state.
    ///
    /// The formulas of a paragraph are checked against its text when it lays out.
    fn is_valid(&self, font_count: usize) -> bool {
        let is_font = |font: u16| usize::from(font) < font_count;
        let is_boundary = |offset: u32| attributed_text::is_boundary(self.text, offset);
        let length = u32::try_from(self.text.len()).ok();
        let mut formula_end = 0;
        let mut next_attachment = 0;
        let mut shape_start = 0;
        Some(self.runs.last().map_or(0, |run| run.end)) == length
            && self.runs.windows(2).all(|pair| pair[0].end <= pair[1].end)
            && self
                .runs
                .iter()
                .all(|run| is_font(run.font) && is_boundary(run.end))
            && self.cells.iter().all(|cell| is_font(cell.run.font))
            && self.formula_fonts.iter().all(|fonts| {
                let text = &fonts.text;
                [
                    fonts.math,
                    text.regular,
                    text.bold,
                    text.italic,
                    text.bold_italic,
                    text.sans_serif,
                    text.monospace,
                ]
                .into_iter()
                .all(is_font)
            })
            && self.formulas.iter().all(|formula| {
                let follows = formula_end <= formula.start && formula.start <= formula.end;
                formula_end = formula.end;
                follows
                    && is_boundary(formula.start)
                    && is_boundary(formula.end)
                    && is_font(formula.source_font)
                    && (formula.fonts == RMD_NO_INDEX || self.fonts_of(formula).is_some())
            })
            && self.attachments.iter().all(|attachment| {
                let follows = next_attachment <= attachment.offset;
                next_attachment = attachment.offset.saturating_add(1);
                follows && Some(attachment.offset) < length
            })
            && self.shapes.iter().all(|shape| {
                let follows = shape_start <= shape.range.start;
                shape_start = shape.range.start;
                follows
                    && !shape.range.is_empty()
                    && Some(shape.range.end) <= length
                    && is_boundary(shape.range.start)
                    && is_boundary(shape.range.end)
                    && shape.shape.ascent.is_finite()
                    && shape.shape.height.is_finite()
            })
    }

    /// Returns the text of each cell as an attributed text of its own whose lines do not wrap, or
    /// `None` when the styles do not cover the text in order, when the cells do not lie in it in
    /// order, and when something other than text lies outside of them. Text with an unpaired
    /// surrogate gives `None` as well.
    ///
    /// A cell without text holds a zero-width space, whose line is as high as one of text. Plain
    /// text would show that as a question mark, so the cell holds a space there. Neither counts as
    /// text of the cell, so its widths are 0.
    fn cells(&self) -> Option<Vec<AttributedText<'a>>> {
        let length = u32::try_from(self.text.len()).ok()?;
        let mut position = 0;
        let is_in_order = self.cells.iter().all(|cell| {
            let follows = position <= cell.range.start && cell.range.start <= cell.range.end;
            position = cell.range.end;
            let is_boundary = |offset| attributed_text::is_boundary(self.text, offset);
            follows && is_boundary(cell.range.start) && is_boundary(cell.range.end)
        });
        if !is_in_order
            || position > length
            || !is_utf16(self.text)
            || self.cells.is_empty() && length > 0
            || self.styles.last().map_or(0, |style| style.end) != length
            || self.styles.windows(2).any(|pair| pair[1].end < pair[0].end)
            || !self.attachments.is_empty()
            || !self.shapes.is_empty()
        {
            return None;
        }
        let mut formulas = &*self.formulas;
        let cells = self
            .cells
            .iter()
            .map(|cell| {
                let own = take_before(&mut formulas, |formula| formula.start < cell.range.end);
                self.cell(cell, own)
            })
            .collect::<Option<_>>()?;
        formulas.is_empty().then_some(cells)
    }

    /// Returns the text of a cell with its formulas, or `None` when one reaches out of the cell.
    fn cell(&self, cell: &CellText, formulas: &[RmdTextFormula]) -> Option<AttributedText<'a>> {
        let Range { start, end } = cell.range;
        let own_formulas = formulas.iter().map(|formula| {
            let is_inside = formula.start >= start && formula.end <= end;
            is_inside.then(|| RmdTextFormula {
                start: formula.start - start,
                end: formula.end - start,
                ..*formula
            })
        });
        let own_formulas = own_formulas.collect::<Option<Vec<_>>>()?;
        let first_style = self.styles.partition_point(|style| style.end <= start);
        let first_style = first_style.min(self.styles.len().checked_sub(1)?);
        let (text, runs) = if cell.range.is_empty() {
            let text: &[u16] = if self.is_plain_text {
                &[0x20]
            } else {
                &[0x200B]
            };
            (text, vec![TextRun { end: 1, ..cell.run }])
        } else {
            let first = self.runs.partition_point(|run| run.end <= start);
            let runs = self.runs[first..].iter();
            let runs = runs.scan(start, |position, run| {
                let is_inside = *position < end;
                *position = run.end;
                is_inside.then(|| TextRun {
                    end: run.end.min(end) - start,
                    ..*run
                })
            });
            (part(self.text, &cell.range), runs.collect())
        };
        let length = u32::try_from(text.len()).ok()?;
        let mut styles: Vec<_> = self.styles[first_style..]
            .iter()
            .take_while(|style| style.end < end)
            .map(|style| StyledParagraphs {
                end: style.end - start,
                style: style.style,
            })
            .collect();
        styles.push(StyledParagraphs {
            end: length,
            style: self.styles[(first_style + styles.len()).min(self.styles.len() - 1)].style,
        });
        let mut attributed_text = AttributedText {
            text,
            runs,
            styles,
            formulas: Cow::Owned(own_formulas),
            attachments: &[],
            shapes: Vec::new(),
            cells: Vec::new(),
            measured_words: (!cell.range.is_empty()).then_some(cell.measured_words),
            scrolls_formulas: false,
            ..*self
        };
        attributed_text.set_width(f64::INFINITY);
        Some(attributed_text)
    }

    /// Wraps the lines at a width, on which the text measures no words.
    pub(super) fn wrap(&mut self, width: f64) {
        self.set_width(width);
        self.measured_words = None;
    }

    /// Ends the lines at a width instead of a distance from their start.
    fn set_width(&mut self, width: f64) {
        for paragraphs in &mut self.styles {
            paragraphs.style.width = width;
            if paragraphs.style.tail_indent > 0.0 {
                paragraphs.style.tail_indent = 0.0;
            }
        }
    }

    fn fonts_of(&self, formula: &RmdTextFormula) -> Option<&RmdFormulaFonts> {
        self.formula_fonts.get(usize::try_from(formula.fonts).ok()?)
    }

    /// Returns the formulas of a paragraph with their fonts, or an error when they do not fit its
    /// text.
    fn formulas<'l>(
        &self,
        fonts: &RmdFormulaFonts,
        list: &'l [RmdFormula],
        text: &str,
    ) -> Result<Formulas<'l>, RmdStatus> {
        let input = RmdFormulas {
            formulas: list.as_ptr(),
            formula_count: list.len(),
            math_font: fonts.math,
            text_fonts: fonts.text,
            style: 0,
            error_style: 0,
            rule_color: 0,
            context: self.context,
            sized_font: self.sized_font,
        };
        Formulas::new(&input, list, text).ok_or(RMD_INVALID_ARGUMENT)
    }

    /// Returns the changes of attributes where the core divides the glyphs of `glyphs`, apart from
    /// those in `known`.
    fn divisions(&self, glyphs: &[SplitGlyph], known: &[u32]) -> Vec<u32> {
        let Some(callback) = self.splits_ligature else {
            return Vec::new();
        };
        let is_divided = |glyph: &&SplitGlyph| {
            let word = attributed_text::word_around(self.text, &glyph.range);
            let text = part(self.text, &word);
            let change = (glyph.change - word.start) as usize;
            // SAFETY: `rmd_layout_fragment_create` requires the callback to keep the promises of
            // `RmdSplitsLigatureCallback` with its context during the call. The text is readable
            // until the call returns, and no lock of the state is held.
            unsafe { callback(self.context, glyph.font, text.as_ptr(), text.len(), change) }
        };
        glyphs
            .iter()
            .filter(|glyph| known.binary_search(&glyph.change).is_err())
            .filter(is_divided)
            .map(|glyph| glyph.change)
            .collect()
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

impl RmdFontState {
    /// Returns an error when a text names an offset or a font that does not exist.
    pub(super) fn check(&self, attributed_text: &AttributedText<'_>) -> Result<(), RmdStatus> {
        let font_count = self
            .fonts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len();
        if attributed_text.is_valid(font_count) {
            Ok(())
        } else {
            Err(RMD_INVALID_ARGUMENT)
        }
    }

    /// Returns the text of each cell of a row as an attributed text of its own whose lines do not
    /// wrap.
    ///
    /// The row passes [`Self::check`] here, so its cells need no check of their own.
    pub(super) fn cell_texts<'a>(
        &self,
        attributed_text: &AttributedText<'a>,
    ) -> Result<Vec<AttributedText<'a>>, RmdStatus> {
        self.check(attributed_text)?;
        attributed_text.cells().ok_or(RMD_INVALID_ARGUMENT)
    }

    /// Lays out the paragraphs of a text one by one. `formulas` hold the offsets of its formulas.
    pub(super) fn layout_paragraphs(
        &self,
        attributed_text: &AttributedText<'_>,
        formulas: &[Range<u32>],
    ) -> Result<TypesetParagraphs, RmdStatus> {
        let provider = self.provider();
        let mut fonts = self.layout_fonts(provider.as_deref());
        let paragraphs =
            attributed_text::paragraphs(attributed_text.text, &attributed_text.styles, formulas)
                .ok_or(RMD_INVALID_ARGUMENT)?;
        let changes = attributed_text::attribute_changes(&attributed_text.runs);
        let mut typeset = TypesetParagraphs::default();
        let (mut formulas, mut attachments) =
            (&*attributed_text.formulas, attributed_text.attachments);
        let mut changes = changes.as_slice();
        for paragraph in &paragraphs {
            let contents = Contents {
                formulas: take_before(&mut formulas, |formula| formula.start < paragraph.range.end),
                attachments: take_before(&mut attachments, |attachment| {
                    attachment.offset < paragraph.range.end
                }),
                changes: take_before(&mut changes, |&change| change < paragraph.range.end),
            };
            if contents
                .formulas
                .last()
                .is_some_and(|formula| formula.end > paragraph.range.end)
            {
                return Err(RMD_INVALID_ARGUMENT);
            }
            self.layout_paragraph(
                attributed_text,
                paragraph,
                contents,
                &mut fonts,
                &mut typeset,
            )?;
        }
        if formulas.is_empty() {
            Ok(typeset)
        } else {
            Err(RMD_INVALID_ARGUMENT)
        }
    }

    /// Lays out a paragraph and adds it to `typeset`.
    ///
    /// Each run of the typesetter's text has one font, whatever the attributes of the text, so that
    /// a change of color alone keeps the kerning and the ligatures across it.
    fn layout_paragraph(
        &self,
        attributed_text: &AttributedText<'_>,
        paragraph: &Paragraph,
        contents: Contents<'_>,
        fonts: &mut LayoutFonts<'_>,
        typeset: &mut TypesetParagraphs,
    ) -> Result<(), RmdStatus> {
        let start = paragraph.range.start;
        let styled = attributed_text.styles[paragraph.style].style;
        let typeset_text = self.typeset_formulas(attributed_text, paragraph, contents, fonts)?;
        let text = &typeset_text.text;
        let fills = |formula: &RmdTextFormula| formula.is_display && formula.start == start;
        let shown_as_source = || {
            let formulas = contents.formulas.iter().enumerate();
            formulas
                .filter_map(|(index, formula)| typeset_text.shows_source(index).then_some(formula))
        };
        let source_fonts: Vec<(Range<u32>, u16)> = shown_as_source()
            .map(|formula| {
                let range = if fills(formula) {
                    paragraph.range.clone()
                } else {
                    formula.start..formula.end
                };
                (range, formula.source_font)
            })
            .collect();
        let text_fonts =
            attributed_text::fonts(&attributed_text.runs, &source_fonts, &paragraph.range);
        let prepared = PreparedParagraph {
            state: self,
            start,
            text,
            runs: text.runs(&text_fonts, start),
            formulas: match &typeset_text.formula_fonts {
                Some(fonts) => {
                    Some(attributed_text.formulas(fonts, &typeset_text.list, &text.utf8)?)
                }
                None => None,
            },
            boxes: typeset_text.boxes.as_deref(),
            attachments: text.attachments(contents.attachments, start),
        };
        if !Formulas::lie_inside_runs(&typeset_text.list, &prepared.runs) {
            return Err(RMD_INVALID_ARGUMENT);
        }
        let mut style = styled;
        let measured = attributed_text
            .measured_words
            .filter(|&words| words == MeasuredWords::Every || typeset.words.is_empty());
        let (mut line_groups, words) = prepared.layout_reading(&[], &style, fonts, |analysis| {
            measured.map(|words| words.ranges(&text.utf8, analysis))
        })?;
        let words = words.into_iter().flatten();
        typeset
            .words
            .extend(words.map(|word| start + word.start..start + word.end));
        let mut tab_stops = Vec::new();
        let is_indented = styled.first_line_head_indent != 0.0
            || styled.head_indent != 0.0
            || styled.tail_indent != 0.0;
        if is_indented && styled.direction.is_none() && runs_right_to_left(&line_groups) {
            style =
                attributed_text::right_to_left(&styled, attributed_text.padding, &mut tab_stops);
            line_groups = prepared.layout(&[], &style, fonts)?;
        }
        if !contents.changes.is_empty() {
            let split_glyphs = prepared.divide_ligatures(
                attributed_text,
                contents.changes,
                &style,
                fonts,
                &mut line_groups,
            )?;
            typeset.split_glyphs.extend(split_glyphs);
        }
        let shown_as_source: Box<[u32]> =
            shown_as_source().map(|formula| formula.identity).collect();
        typeset
            .formulas_shown_as_source
            .extend_from_slice(&shown_as_source);
        typeset.fonts.extend(text_fonts);
        let text = text.utf16.as_ref().into();
        typeset.paragraphs.push(ParagraphLayout {
            display_list: Arc::new(RmdDisplayList::new(
                &line_groups,
                text,
                &style,
                shown_as_source,
            )?),
            range: paragraph.range.clone(),
        });
        Ok(())
    }

    /// Typesets the formulas of a paragraph.
    ///
    /// A display formula beside a marker that shows its source gets its U+2028 back, so that the
    /// lines after the first start where the item's text does.
    fn typeset_formulas<'a>(
        &self,
        attributed_text: &AttributedText<'a>,
        paragraph: &Paragraph,
        contents: Contents<'_>,
        fonts: &mut LayoutFonts<'_>,
    ) -> Result<TypesetText<'a>, RmdStatus> {
        let start = paragraph.range.start;
        let source = part(attributed_text.text, &paragraph.range);
        let ranges: Vec<Range<u32>> = contents
            .formulas
            .iter()
            .map(|formula| formula.start - start..formula.end - start)
            .collect();
        let mut typeset = TypesetText {
            text: Text::new(source, &ranges, attributed_text.is_plain_text)?,
            list: Vec::new(),
            formula_fonts: contents
                .formulas
                .first()
                .filter(|_| !attributed_text.is_plain_text)
                .and_then(|first| attributed_text.fonts_of(first))
                .copied(),
            boxes: None,
        };
        let Some(first) = contents.formulas.first() else {
            return Ok(typeset);
        };
        if let Some(formula_fonts) = &typeset.formula_fonts {
            let text = &typeset.text;
            typeset.list = text.formulas(contents.formulas, start);
            let formulas = attributed_text.formulas(formula_fonts, &typeset.list, &text.utf8)?;
            let language = attributed_text.styles[paragraph.style].style.language;
            typeset.boxes = Some(self.typeset(&text.utf8, &formulas, fonts, language)?);
        }
        if first.is_display && first.start > start && typeset.shows_source(0) {
            typeset.text = Text::new(source, &ranges[1..], attributed_text.is_plain_text)?;
            if typeset.boxes.is_some() {
                typeset.list = typeset.text.formulas(contents.formulas, start);
            }
        }
        Ok(typeset)
    }
}

/// A paragraph with the fonts of its text, which can lay out more than once.
struct PreparedParagraph<'a> {
    state: &'a RmdFontState,
    start: u32,
    text: &'a Text<'a>,
    runs: Vec<StyleRun>,
    formulas: Option<Formulas<'a>>,
    boxes: Option<&'a [Option<Arc<Typeset>>]>,
    attachments: Vec<RmdAttachment>,
}

impl PreparedParagraph<'_> {
    /// Lays out the paragraph with no ligature across the offsets in `divided`.
    fn layout(
        &self,
        divided: &[u32],
        style: &ParagraphStyle<'_>,
        fonts: &mut LayoutFonts<'_>,
    ) -> Result<Vec<LineGroupContents>, RmdStatus> {
        let (line_groups, ()) = self.layout_reading(divided, style, fonts, |_| ())?;
        Ok(line_groups)
    }

    /// Lays out the paragraph as [`Self::layout`] does, and also returns what `read` finds in the
    /// analysis of its text.
    fn layout_reading<T>(
        &self,
        divided: &[u32],
        style: &ParagraphStyle<'_>,
        fonts: &mut LayoutFonts<'_>,
        read: impl FnOnce(&Analysis) -> T,
    ) -> Result<(Vec<LineGroupContents>, T), RmdStatus> {
        let mut offsets = Utf8Offsets::new(&self.text.utf16);
        let divided: Vec<u32> = divided
            .iter()
            .map(|&offset| offsets.at(offset - self.start))
            .collect();
        let parts = (!divided.is_empty()).then(|| attributed_text::divide(&self.runs, &divided));
        let paragraph = ParagraphText {
            text: &self.text.utf8,
            runs: parts.as_ref().unwrap_or(&self.runs),
            formulas: self.formulas.as_ref().zip(self.boxes),
            attachments: &self.attachments,
        };
        self.state
            .line_groups_reading(fonts, &paragraph, style, read)
    }

    /// Lays out the paragraph again without the ligatures that the host's text engine splits at
    /// one of `changes`, and returns the glyphs that a change still lies inside.
    ///
    /// Dividing one ligature can join letters in another, as in
    /// `Schif[f](https://example.com)fahrt` or where the line breaks move. A paragraph with a
    /// ligature to divide therefore also lays out without wrapping, which shows most of them at
    /// once, and the core looks again until it finds no other or has looked [`MAX_DIVISION_PASSES`]
    /// times.
    fn divide_ligatures(
        &self,
        attributed_text: &AttributedText<'_>,
        changes: &[u32],
        style: &ParagraphStyle<'_>,
        fonts: &mut LayoutFonts<'_>,
        line_groups: &mut Vec<LineGroupContents>,
    ) -> Result<Vec<SplitGlyph>, RmdStatus> {
        let endless = ParagraphStyle {
            width: f64::INFINITY,
            ..*style
        };
        let mut divided = Vec::new();
        let mut split_glyphs = attributed_text::split_glyphs(line_groups, self.start, changes);
        for _ in 0..MAX_DIVISION_PASSES {
            let found = attributed_text.divisions(&split_glyphs, &divided);
            if found.is_empty() {
                break;
            }
            merge(&mut divided, found);
            let long_lines = self.layout(&divided, &endless, fonts)?;
            let split_in_long_lines =
                attributed_text::split_glyphs(&long_lines, self.start, changes);
            let found = attributed_text.divisions(&split_in_long_lines, &divided);
            merge(&mut divided, found);
            *line_groups = self.layout(&divided, style, fonts)?;
            split_glyphs = attributed_text::split_glyphs(line_groups, self.start, changes);
        }
        Ok(split_glyphs)
    }
}

/// The text of a paragraph as the typesetter takes it, with the boxes of its formulas.
struct TypesetText<'a> {
    text: Text<'a>,
    /// The formulas, or nothing when the paragraph has no fonts for them.
    list: Vec<RmdFormula>,
    formula_fonts: Option<RmdFormulaFonts>,
    boxes: Option<Vec<Option<Arc<Typeset>>>>,
}

impl TypesetText<'_> {
    /// Returns whether the formula at an index lays out as its source.
    fn shows_source(&self, formula: usize) -> bool {
        self.boxes
            .as_ref()
            .is_none_or(|boxes| boxes[formula].is_none())
    }
}

/// The text of a paragraph in UTF-16 and in UTF-8.
struct Text<'a> {
    utf16: Cow<'a, [u16]>,
    utf8: String,
}

impl<'a> Text<'a> {
    /// Returns the typesetter's text for `source`, or an error when that is not valid UTF-16.
    fn new(
        source: &'a [u16],
        formulas: &[Range<u32>],
        is_plain_text: bool,
    ) -> Result<Self, RmdStatus> {
        if is_plain_text && char::decode_utf16(source.iter().copied()).any(|unit| unit.is_err()) {
            return Err(RMD_INVALID_ARGUMENT);
        }
        let utf16 = attributed_text::typesetter_text(source, formulas, is_plain_text);
        let utf8 = String::from_utf16(&utf16).map_err(|_| RMD_INVALID_ARGUMENT)?;
        Ok(Self { utf16, utf8 })
    }

    /// Returns the runs of the text, whose paragraph starts at `start` in the input.
    fn runs(&self, fonts: &[TextFont], start: u32) -> Vec<StyleRun> {
        let mut offsets = Utf8Offsets::new(&self.utf16);
        let mut run_start = 0;
        fonts
            .iter()
            .map(|font| {
                let range = run_start..offsets.at(font.end - start);
                run_start = range.end;
                StyleRun {
                    range,
                    font: font.font,
                    style: 0,
                }
            })
            .collect()
    }

    fn formulas(&self, formulas: &[RmdTextFormula], start: u32) -> Vec<RmdFormula> {
        let mut offsets = Utf8Offsets::new(&self.utf16);
        formulas
            .iter()
            .map(|formula| RmdFormula {
                start: offsets.at(formula.start - start),
                end: offsets.at(formula.end - start),
                identity: formula.identity,
                closed: formula.is_closed,
                display: formula.is_display,
                shows_source: formula.shows_source,
            })
            .collect()
    }

    fn attachments(&self, attachments: &[RmdTextAttachment], start: u32) -> Vec<RmdAttachment> {
        let mut offsets = Utf8Offsets::new(&self.utf16);
        attachments
            .iter()
            .map(|attachment| RmdAttachment {
                start: offsets.at(attachment.offset - start),
                identity: attachment.identity,
                width: attachment.width,
                height: attachment.height,
                depth: attachment.depth,
            })
            .collect()
    }
}

/// Returns whether the first line of a paragraph runs from right to left.
fn runs_right_to_left(line_groups: &[LineGroupContents]) -> bool {
    line_groups
        .first()
        .and_then(|group| group.lines.first())
        .is_some_and(|line| line.direction == WritingDirection::RightToLeft)
}

/// Adds some offsets to others and keeps them all in order.
fn merge(offsets: &mut Vec<u32>, others: Vec<u32>) {
    offsets.extend(others);
    offsets.sort_unstable();
    offsets.dedup();
}

/// Returns the code units of a text in a range that lies inside it.
fn part<'a>(text: &'a [u16], range: &Range<u32>) -> &'a [u16] {
    &text[range.start as usize..range.end as usize]
}

/// Returns whether every surrogate in the text has its other half beside it.
fn is_utf16(text: &[u16]) -> bool {
    char::decode_utf16(text.iter().copied()).all(|character| character.is_ok())
}

/// Returns the values at the start of `values` that `is_before` holds for, and leaves the others.
fn take_before<'a, T>(values: &mut &'a [T], is_before: impl FnMut(&T) -> bool) -> &'a [T] {
    let (before, rest) = values.split_at(values.partition_point(is_before));
    *values = rest;
    before
}
