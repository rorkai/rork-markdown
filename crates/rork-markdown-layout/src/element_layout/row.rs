//! The rows of a table before and in its columns.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use super::{
    ElementHost, ElementLayouts, LaidOutElement, Simplification, TextArea, with_element_text,
};
use crate::block_text::{BlockText, children};
use crate::document::ElementRequest;
use crate::font_state::{CellPlacement, MeasuredRow, RowPlacement};
use crate::table::{CellWidths, RowWidths, TableColumns, TableMeasures};

/// The index of the row among the records of an element of a table.
const ROW: usize = 1;

/// The least width in em of a column that a table estimated from other rows, in which text may
/// wrap.
///
/// A column can hold only narrow letters in the rows that the estimate looked at. A wide character
/// in another row would then lie over the next column.
const LEAST_ESTIMATED_EMS: f64 = 2.0;

/// What is known of the rows of one table.
#[derive(Debug, Default)]
pub(super) struct MeasuredRows {
    /// The id and the version of the block that the rows belong to.
    block: Option<(u64, u64)>,
    /// The rows on lines that do not wrap, by their indexes in the table.
    unwrapped: HashMap<usize, (BlockText, MeasuredRow)>,
    /// The rows that were found to have room in some columns, unless they are in a simpler style.
    placed: HashMap<usize, (TableColumns, LaidOutElement)>,
}

impl MeasuredRows {
    /// Drops the rows of another table than that of a request.
    fn follow(&mut self, request: &ElementRequest<'_>) {
        let block = Some((request.block.block, request.block.version));
        if self.block != block {
            *self = Self {
                block,
                ..Self::default()
            };
        }
    }
}

/// What placing a row in columns gives.
enum Placement {
    Placed(Box<LaidOutElement>),
    /// A column is too narrow for its cell.
    TooNarrow,
    /// The state refuses the row in every style.
    Refused,
}

/// Cells lie on lines that do not wrap until they are in their columns.
const fn unwrapped(cell: Option<usize>) -> TextArea {
    TextArea {
        cell,
        width: 0.0,
        line_width: f64::INFINITY,
        inset: 0.0,
    }
}

impl<H: ElementHost> ElementLayouts<'_, H> {
    /// Lays out the cells of a row on lines that do not wrap and returns their widths.
    ///
    /// The row keeps these lines unless it is in a simpler style, because such a style has a font
    /// state of its own and a long table would keep one for each row.
    pub(super) fn measure_row(&mut self, request: &ElementRequest<'_>) -> Option<RowWidths> {
        self.rows.follow(request);
        let (text, row, simplification) = self.lay_out(
            request,
            |_| unwrapped(None),
            |sources, _, input| sources.fonts.measure_row(input, sources.layout),
        )?;
        let widths = row.widths();
        if simplification == Simplification::None {
            self.rows.unwrapped.insert(request.index, (text, row));
        }
        Some(widths)
    }

    /// Lays out one cell on lines that do not wrap and returns its widths.
    pub(super) fn measure_cell(
        &mut self,
        request: &ElementRequest<'_>,
        column: usize,
    ) -> Option<CellWidths> {
        let cell = children(&request.element.records, ROW).nth(column)?;
        let (_, row, _) = self.lay_out(
            request,
            |_| unwrapped(Some(cell)),
            |sources, _, input| sources.fonts.measure_row(input, sources.layout),
        )?;
        let cell = row.widths().cells.into_iter().next()?;
        Some(CellWidths { column, ..cell })
    }

    /// Returns whether columns that were estimated from other rows have room for a row, which keeps
    /// its lines in these columns if they do.
    pub(super) fn row_fits(&mut self, request: &ElementRequest<'_>, table: &TableMeasures) -> bool {
        self.rows.follow(request);
        if self.host.cell_places(request, table).is_some() || self.is_placed(request, table) {
            return true;
        }
        let least = LEAST_ESTIMATED_EMS * request.block.table_text().point_size;
        match self.place_row(request, table, least) {
            Placement::Placed(row) => {
                if row.simplification == Simplification::None {
                    let row = (table.columns().clone(), *row);
                    self.rows.placed.insert(request.index, row);
                }
                true
            }
            Placement::TooNarrow => false,
            Placement::Refused => true,
        }
    }

    /// Lays out a row in the columns of its table, or returns `None` when the state refuses it in
    /// every style.
    pub(super) fn row_in_columns(
        &mut self,
        request: &ElementRequest<'_>,
        table: &TableMeasures,
    ) -> Option<LaidOutElement> {
        self.rows.follow(request);
        if self.is_placed(request, table) {
            return self.rows.placed.remove(&request.index).map(|(_, row)| row);
        }
        match self.place_row(request, table, 0.0) {
            Placement::Placed(row) => Some(*row),
            Placement::TooNarrow | Placement::Refused => None,
        }
    }

    fn is_placed(&self, request: &ElementRequest<'_>, table: &TableMeasures) -> bool {
        let placed = self.rows.placed.get(&request.index);
        placed.is_some_and(|(columns, _)| columns == table.columns())
    }

    /// Places the cells of a row in their columns.
    ///
    /// A cell whose text fits its column keeps the lines that it was measured on.
    fn place_row(
        &mut self,
        request: &ElementRequest<'_>,
        table: &TableMeasures,
        least_wrapping_width: f64,
    ) -> Placement {
        let cells = self.host.cell_places(request, table);
        let count = children(&request.element.records, ROW).count();
        let cells = cells.unwrap_or_else(|| places(table, request.index, count));
        let metrics = self.host.row_metrics(request, table);
        let placement = |text: &BlockText| RowPlacement {
            cells: &cells[..text.cells.len().min(cells.len())],
            metrics,
            least_wrapping_width,
        };
        let placed = |text, layout: Option<_>, simplification| {
            layout.map_or(Placement::TooNarrow, |layout| {
                Placement::Placed(Box::new(LaidOutElement {
                    text,
                    layout,
                    simplification,
                    cells: Arc::clone(&cells),
                }))
            })
        };
        if let Some((text, measured)) = self.rows.unwrapped.remove(&request.index) {
            let layout = catch_unwind(AssertUnwindSafe(|| {
                let sources = self.host.sources(request, Simplification::None)?;
                let height = sources.style.thematic_break_height;
                with_element_text(&text, height, false, |input| {
                    let placement = placement(&text);
                    let (fonts, host) = (sources.fonts, sources.layout);
                    let layout = fonts.layout_row(input, Some(&measured), &placement, host);
                    layout.ok()
                })
            }));
            if let Ok(Some(layout)) = layout {
                return placed(text, layout, Simplification::None);
            }
        }
        let laid_out = self.lay_out(
            request,
            |_| unwrapped(None),
            |sources, text, input| {
                let placement = placement(text);
                sources
                    .fonts
                    .layout_row(input, None, &placement, sources.layout)
            },
        );
        laid_out.map_or(Placement::Refused, |(text, layout, simplification)| {
            placed(text, layout, simplification)
        })
    }
}

/// Returns the places of the cells of a row in the first columns of its table, with the widths of
/// their text where the table knows them.
fn places(table: &TableMeasures, row: usize, count: usize) -> Arc<[CellPlacement]> {
    let widths = table.cells(row).unwrap_or_default();
    let columns = table.columns().columns.iter().take(count).enumerate();
    columns
        .map(|(index, column)| CellPlacement {
            left: column.left,
            width: column.width,
            text_width: widths
                .get(index)
                .map_or(f64::INFINITY, |cell| f64::from(cell.text)),
        })
        .collect()
}
