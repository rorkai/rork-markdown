//! Blocks to lay out for a host that places them itself.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::TextMetrics;

use super::request::{BlockRequest, Limit, TableMeasuring, TableRequest};
use super::{
    BlockLayoutResult, BlockValues, CardInsets, DocumentStyle, FragmentMetrics,
    LARGEST_FRAME_ELEMENT, LayoutElements, MeasuredTable, TextElement,
};
use crate::table::{AvailableTableWidth, CellMetrics, TableMeasures};

/// Some elements of a block to lay out for a host that keeps the places of its blocks itself.
///
/// A [`DocumentLayout`](super::DocumentLayout) needs none of this.
#[derive(Clone, Debug)]
pub struct BlockWork {
    /// The width of the document.
    pub width: f64,
    /// The space between the block and the edge of the document that the lines of the lists and the
    /// quotes around it start at.
    pub inset: f64,
    /// Whether that edge is the right one.
    pub is_right_to_left: bool,
    /// The formulas that show their source, by the offsets of their opening delimiters in ascending
    /// order.
    pub source_formulas: Arc<Vec<u32>>,
    /// The elements in `range`, or every row of a table.
    pub elements: Vec<Arc<TextElement>>,
    /// The indexes in the block of the elements to lay out.
    pub range: Range<usize>,
    /// Whether every element has time, however long it is, and a table every row.
    pub has_time: bool,
    /// Whether the layout asks the host between two elements, and before each row that it measures,
    /// whether to go on.
    ///
    /// The caller asks before the first element, because a layout that goes down has one in any
    /// case.
    pub asks_host: bool,
    /// Where the elements go, which decides where the layout stops.
    pub placement: BlockPlacement,
    /// What the rows of a table need, or `None` for another block.
    pub table: Option<TableWork>,
}

/// Where the elements of a [`BlockWork`] go.
#[derive(Clone, Debug, Default)]
pub struct BlockPlacement {
    /// Whether the layout goes from the last element up instead of from the first one down.
    pub goes_up: bool,
    /// The fragment above the elements, or the one below them if the layout goes up.
    pub neighbor: Option<FragmentMetrics>,
    /// The place that the heights of the fragments count from.
    pub start: f64,
    /// The layout goes on while its fragments end above this place, if it has one.
    pub end: Option<f64>,
    /// The number of rows of the table that the frame laid out before.
    pub frame_rows: usize,
}

/// What laying out some rows of a table needs besides the rows.
#[derive(Clone, Debug)]
pub struct TableWork {
    /// The part of the width of the document that the table can take.
    pub room: AvailableTableWidth,
    /// The size of the text and the space beside it.
    pub metrics: CellMetrics,
    /// The height of a row with one line of text.
    pub row_height: f64,
    /// The measures from the latest layout of the table in the same style.
    pub measured: Option<MeasuredTable>,
    /// The measures of the rows above the first one to lay out, or `None` to start there in any
    /// columns.
    pub shown: Option<Arc<TableMeasures>>,
    /// The heights of the rows that the table shows, from `first_shown_row` on.
    pub shown_heights: Vec<f64>,
    /// The index of the first row that the table shows.
    pub first_shown_row: usize,
    /// Which rows the layout measures before it fits the columns.
    pub measuring: MeasuredRows,
}

/// Which changed rows of a table a layout measures.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum MeasuredRows {
    /// Every one.
    #[default]
    Every,
    /// Every one if a frame has time for them, and otherwise some of those that fill this height.
    Filling(f64),
    /// Every one if a frame has time for them, and otherwise none, which leaves the table to a
    /// later layout.
    Short,
}

impl BlockWork {
    /// Lays out the elements until the end of the placement or until the host stops the layout.
    ///
    /// `index` tells the block apart from the others of a job. The result knows nothing of the
    /// elements outside `range`, so the host decides whether the block is complete.
    pub fn run<T>(&self, index: usize, host: &mut dyn LayoutElements<T>) -> BlockLayoutResult<T> {
        let placement = &self.placement;
        let request = self.request(index);
        if placement.goes_up {
            request.layout_up(placement.frame_rows, placement.neighbor.as_ref(), host)
        } else {
            request.layout_down(placement.frame_rows, placement.neighbor.as_ref(), host)
        }
    }

    fn request(&self, index: usize) -> BlockRequest<'_> {
        let measuring = self.table.as_ref().map(|table| match table.measuring {
            MeasuredRows::Every => TableMeasuring::EveryRow,
            MeasuredRows::Filling(height) => TableMeasuring::Rows { height },
            MeasuredRows::Short => TableMeasuring::Later,
        });
        BlockRequest {
            block: index as u64,
            version: 0,
            width: self.width,
            style: Arc::new(self.style()),
            card_insets: CardInsets {
                leading: self.inset,
                quote_rules: Vec::new(),
                is_right_to_left: self.is_right_to_left,
            },
            source_formulas: Arc::clone(&self.source_formulas),
            is_in_job: self.has_time,
            revision: 0,
            earlier_revision: None,
            elements: Cow::Borrowed(&self.elements),
            elements_start: if self.table.is_some() {
                0
            } else {
                self.range.start
            },
            element_count: self.range.end,
            range: self.range.clone(),
            keeps_fragments_after: false,
            limit: Limit {
                start: self.placement.start,
                end: self.placement.end,
                asks_host: self.asks_host,
            },
            longest_element: LARGEST_FRAME_ELEMENT,
            measuring: measuring.unwrap_or(TableMeasuring::EveryRow),
            joins_rows: false,
            table: self.table.as_ref().map(|table| TableRequest {
                room: table.room,
                measured: table.measured.clone(),
                shown: table.shown.clone(),
                shown_heights: table.shown_heights.clone(),
                first_shown_row: table.first_shown_row,
            }),
        }
    }

    /// Returns a style with the sizes of a table, which is all that the layout reads of it.
    fn style(&self) -> DocumentStyle {
        let nothing = TextMetrics {
            point_size: 0.0,
            line_height: 0.0,
            paragraph_spacing: 0.0,
            block_spacing: 0.0,
        };
        let metrics = self.table.as_ref().map(|table| table.metrics);
        let metrics = metrics.unwrap_or_default();
        let table = TextMetrics {
            point_size: metrics.point_size,
            line_height: self.table.as_ref().map_or(0.0, |table| table.row_height),
            ..nothing
        };
        DocumentStyle {
            body: nothing,
            table,
            quoted_table: table,
            cell_left_padding: metrics.left_padding,
            cell_right_padding: metrics.right_padding,
            code: nothing,
            letter_height: 0.0,
            thematic_break_height: 0.0,
            text_size: 0,
            spacing: BlockValues::default(),
            padding: BlockValues::default(),
            has_background: BlockValues::default(),
            code_header_baseline: None,
            drawing_shift: 0.0,
            point_length: metrics.point_length,
        }
    }
}
