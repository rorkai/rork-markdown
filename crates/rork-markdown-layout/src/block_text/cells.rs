//! The text of a row of a table and of its cells.

use std::ops::Range;

use super::inline::{Inline, ParagraphAttributes, Place};
use super::{BlockText, Builder, Context, LINE_SEPARATOR, ROW};
use super::{add_run, children, descendants, to_u32};
use crate::fragment::TextRun;
use crate::style::{FontTraits, Padding};
use crate::table::{CellAlignment, MeasuredWords};

/// U+0009, which stands between the texts of two cells.
const TAB: u16 = 0x09;

/// The text of a cell in the text of its row.
#[derive(Clone, Debug, PartialEq)]
pub struct CellText {
    /// The offsets of the text, which are equal for a cell without text beside other cells.
    pub range: Range<u32>,
    /// The attributes of the line of a cell without text.
    pub run: TextRun,
    /// Where the lines lie in the column.
    pub alignment: CellAlignment,
    /// The words that the column should be wide enough for.
    pub measured_words: MeasuredWords,
}

impl Builder<'_> {
    /// Adds the text of a table row, with a tab between the texts of two cells.
    pub(super) fn add_row(&mut self) -> Option<()> {
        let (context, inline) = self.cell_context()?;
        let run = self.run(Inline::default(), &context.text)?;
        let cells: Vec<usize> = children(&self.element.records, ROW).collect();
        for (column, &cell) in cells.iter().enumerate() {
            if column > 0 {
                self.block.separate_cells(run);
            }
            self.add_cell_paragraph(cell, &context, inline, run, cells.len() == 1)?;
        }
        self.locate(ROW, 0);
        self.locate(0, 0);
        Some(())
    }

    /// Adds the text of a table cell.
    pub(super) fn add_cell(&mut self, cell: usize) -> Option<()> {
        let (context, inline) = self.cell_context()?;
        let run = self.run(Inline::default(), &context.text)?;
        self.add_cell_paragraph(cell, &context, inline, run, true)
    }

    /// Returns the context and the inline elements of the text in the cells of the row.
    fn cell_context(&mut self) -> Option<(Context, Inline)> {
        let style = self.style;
        let is_header = self.is_header_row()?;
        let text = if is_header {
            style.table_header
        } else {
            style.table
        };
        let inline = Inline {
            traits: FontTraits {
                is_bold: is_header && style.is_table_header_bold,
                ..FontTraits::default()
            },
            place: Place::Cell,
            ..Inline::default()
        };
        Some((self.context(text, Padding::default()), inline))
    }

    fn is_header_row(&self) -> Option<bool> {
        Some(self.element.records.get(ROW)?.flags & 1 != 0)
    }

    /// Adds the text of a cell as a paragraph and notes where it lies.
    ///
    /// `fills_empty_text` tells whether a cell without text holds a zero-width space.
    fn add_cell_paragraph(
        &mut self,
        cell: usize,
        context: &Context,
        inline: Inline,
        run: TextRun,
        fills_empty_text: bool,
    ) -> Option<()> {
        let start = self.block.len();
        self.add_paragraph_text(context, fills_empty_text, |builder, attributes, _| {
            builder.add_cell_text(cell, context, inline, attributes)
        })?;
        self.block.cells.push(CellText {
            range: start..self.block.len(),
            run,
            alignment: match self.element.records.get(cell)?.values[0] {
                1 => CellAlignment::Left,
                2 => CellAlignment::Center,
                3 => CellAlignment::Right,
                _ => CellAlignment::Start,
            },
            measured_words: if self.is_header_row()? {
                MeasuredWords::Every
            } else {
                MeasuredWords::First
            },
        });
        Some(())
    }

    /// Adds the text of the records of a cell.
    ///
    /// Line breaks at the end of the cell are left out, as in a browser. They would add an empty
    /// line, on which a tap finds the start of the cell.
    fn add_cell_text(
        &mut self,
        cell: usize,
        context: &Context,
        inline: Inline,
        attributes: &mut ParagraphAttributes,
    ) -> Option<()> {
        let start = self.block.text.len();
        self.add_inlines(cell, inline, &context.text, attributes)?;
        let block = &mut self.block;
        let formulas = block
            .formulas
            .last()
            .map_or(0, |last| last.range.end as usize)
            .max(start);
        let breaks = block.text[formulas..].iter().rev();
        let breaks = breaks.take_while(|unit| **unit == LINE_SEPARATOR).count();
        block.text.truncate(block.text.len() - breaks);
        if breaks > 0 {
            self.end_ranges(descendants(&self.element.records, cell));
        }
        self.locate(cell, to_u32(start));
        Some(())
    }
}

impl BlockText {
    /// Adds the tab between two cells, which belongs to no link.
    fn separate_cells(&mut self, run: TextRun) {
        self.text.push(TAB);
        let end = self.len();
        add_run(&mut self.runs, end, &run);
        if let Some(paragraphs) = self.paragraphs.last_mut() {
            paragraphs.end = end;
        }
    }
}
