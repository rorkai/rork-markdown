//! The text of a table cell as an element of its own.

use std::ops::Range;

use crate::attributed_text::{StyledParagraphs, is_boundary};
use crate::block_text::{Attachment, CellText};
use crate::font_state::element::{ElementText, TextFormula, part, take_before};
use crate::fragment::TextRun;
use crate::table::MeasuredWords;

/// The text of a cell, whose lines do not wrap at first.
///
/// A cell without text holds a zero-width space, whose line is as high as one of text. Plain text
/// would show that as a question mark, so the cell holds a space there. Neither counts as text of
/// the cell, so its widths are 0.
pub(super) struct Cell<'a> {
    row: &'a ElementText<'a>,
    text: &'a [u16],
    runs: Vec<TextRun>,
    styles: Vec<StyledParagraphs<'a>>,
    formulas: Vec<TextFormula>,
    attachments: Vec<Attachment>,
    measured_words: Option<MeasuredWords>,
}

impl<'a> Cell<'a> {
    /// Returns the cells of a row, or `None` when the styles do not cover the text in order, when
    /// the cells do not lie in it in order, and when something other than text lies outside of
    /// them. Text with an unpaired surrogate gives `None` as well.
    pub(super) fn all(row: &'a ElementText<'a>) -> Option<Vec<Self>> {
        let length = u32::try_from(row.text.len()).ok()?;
        let mut position = 0;
        let is_in_order = row.cells.iter().all(|cell| {
            let follows = position <= cell.range.start && cell.range.start <= cell.range.end;
            position = cell.range.end;
            follows
                && is_boundary(row.text, cell.range.start)
                && is_boundary(row.text, cell.range.end)
        });
        if !is_in_order
            || position > length
            || !is_utf16(row.text)
            || row.cells.is_empty() && length > 0
            || row.styles.last().map_or(0, |style| style.end) != length
            || row.styles.windows(2).any(|pair| pair[1].end < pair[0].end)
            || !row.shapes.is_empty()
        {
            return None;
        }
        let (mut formulas, mut attachments) = (row.formulas, row.attachments);
        let cells = row
            .cells
            .iter()
            .map(|cell| {
                let end = cell.range.end;
                let formulas = take_before(&mut formulas, |formula| formula.range.start < end);
                let attachments = take_before(&mut attachments, |image| image.offset < end);
                Self::new(row, cell, formulas, attachments)
            })
            .collect::<Option<_>>()?;
        (formulas.is_empty() && attachments.is_empty()).then_some(cells)
    }

    /// Returns a cell with its formulas and attachments, or `None` when one of them does not lie in
    /// it.
    fn new(
        row: &'a ElementText<'a>,
        cell: &CellText,
        formulas: &[TextFormula],
        attachments: &[Attachment],
    ) -> Option<Self> {
        let Range { start, end } = cell.range;
        let own_formulas = formulas.iter().map(|formula| {
            let range = &formula.range;
            let is_inside = range.start >= start && range.end <= end;
            is_inside.then(|| TextFormula {
                range: range.start - start..range.end - start,
                ..formula.clone()
            })
        });
        let own_formulas = own_formulas.collect::<Option<Vec<_>>>()?;
        let own_attachments = attachments.iter().map(|attachment| {
            (attachment.offset >= start).then(|| Attachment {
                offset: attachment.offset - start,
                ..*attachment
            })
        });
        let own_attachments = own_attachments.collect::<Option<Vec<_>>>()?;
        let first_style = row.styles.partition_point(|style| style.end <= start);
        let first_style = first_style.min(row.styles.len().checked_sub(1)?);
        let (text, runs) = if cell.range.is_empty() {
            let text: &[u16] = if row.is_plain_text {
                &[0x20]
            } else {
                &[0x200B]
            };
            let run = TextRun { end: 1, ..cell.run };
            (text, vec![run])
        } else {
            let first = row.runs.partition_point(|run| run.end <= start);
            let runs = row.runs[first..].iter();
            let runs = runs.scan(start, |position, run| {
                let is_inside = *position < end;
                *position = run.end;
                is_inside.then(|| TextRun {
                    end: run.end.min(end) - start,
                    ..*run
                })
            });
            (part(row.text, &cell.range), runs.collect())
        };
        let length = u32::try_from(text.len()).ok()?;
        let mut styles: Vec<_> = row.styles[first_style..]
            .iter()
            .take_while(|style| style.end < end)
            .map(|style| StyledParagraphs {
                end: style.end - start,
                style: style.style,
            })
            .collect();
        styles.push(StyledParagraphs {
            end: length,
            style: row.styles[(first_style + styles.len()).min(row.styles.len() - 1)].style,
        });
        let mut cell = Self {
            row,
            text,
            runs,
            styles,
            formulas: own_formulas,
            attachments: own_attachments,
            measured_words: (!cell.range.is_empty()).then_some(cell.measured_words),
        };
        cell.wrap(f64::INFINITY);
        Some(cell)
    }

    /// Returns the text of the cell as that of an element.
    pub(super) fn text(&self) -> ElementText<'_> {
        ElementText {
            text: self.text,
            runs: &self.runs,
            styles: &self.styles,
            formulas: &self.formulas,
            attachments: &self.attachments,
            shapes: &[],
            cells: &[],
            scrolls_formulas: false,
            ..*self.row
        }
    }

    /// Returns the words to measure in the cell on lines that do not wrap.
    pub(super) fn measured_words(&self) -> Option<MeasuredWords> {
        self.measured_words
    }

    /// Ends the lines at a width instead of a distance from their start.
    pub(super) fn wrap(&mut self, width: f64) {
        for paragraphs in &mut self.styles {
            paragraphs.style.width = width;
            if paragraphs.style.tail_indent > 0.0 {
                paragraphs.style.tail_indent = 0.0;
            }
        }
    }
}

/// Returns whether every surrogate in the text has its other half beside it.
fn is_utf16(text: &[u16]) -> bool {
    char::decode_utf16(text.iter().copied()).all(|character| character.is_ok())
}
