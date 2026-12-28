//! The exports that choose which rows of a table to measure and place its columns.

use std::ffi::c_void;
use std::mem::{self, MaybeUninit};
use std::ptr;
use std::sync::Arc;

use rork_markdown_layout::content::TextElement;
use rork_markdown_layout::display_list::WritingDirection;
use rork_markdown_layout::table::{
    AvailableTableWidth, CellMetrics, CellWidths, MeasureCells, RowWidths, TableMeasures,
    TableOptions,
};

use crate::content::RmdTextElement;
use crate::layout::{
    RMD_NO_INDEX, RMD_WRITING_DIRECTION_LEFT_TO_RIGHT, RMD_WRITING_DIRECTION_NATURAL,
    RMD_WRITING_DIRECTION_RIGHT_TO_LEFT, RmdTableRow, RmdWritingDirection, outputs, values, write,
};
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdStatus, clear, guarded, panic_if_selected,
};

/// The column of a table cell and the widths of its text in points, measured on lines that do not
/// wrap.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdCellWidths {
    /// The index of the cell's column, from 0 for the first one of a row.
    pub column: u32,
    /// The width of the cell's widest line.
    pub text: f32,
    /// The width of the widest word in a cell of the header row. In any other cell, the width of
    /// the text from its start to the end of its first word, so that white space before the word
    /// counts too. The width is 0 for a cell without words. A cell measures the words that its
    /// `RmdCellText` asks for with `measures_every_word`.
    pub word: f32,
    /// The width of the widest piece of a formula in the cell, or 0 for a cell without formulas. A
    /// piece is a part that no line can break, such as a fraction.
    pub piece: f32,
}

/// Lays out a row of a table, or one of its cells, on lines that do not wrap.
///
/// `row` is the index of the row in the table. `column` is the index of a cell in it, or
/// `RMD_NO_INDEX` for all of them. The callback returns a row from `rmd_table_row_create` with
/// these cells, or null when it has none. The host owns the row and keeps it until the next call of
/// the callback, or until the export that called it returns.
///
/// The callback runs on the thread of that export, before it returns. No lock of the core is held.
pub type RmdMeasureCellsCallback = Option<
    unsafe extern "C" fn(context: *mut c_void, row: usize, column: u32) -> *const RmdTableRow,
>;

/// Returns whether to measure the next row of a table.
///
/// The callback runs as `RmdMeasureCellsCallback` does.
pub type RmdShouldContinueCallback = Option<unsafe extern "C" fn(context: *mut c_void) -> bool>;

/// What the columns of a table depend on besides its rows.
#[derive(Debug)]
#[repr(C)]
pub struct RmdTableOptions {
    /// The measures of the table's latest layout in the same style, or null to measure every row.
    pub earlier: *const RmdTableMeasures,
    /// The number of rows from the top that did not change since `earlier`.
    pub unchanged_row_count: usize,
    /// The left edge of the room that the table can take, in points from the left edge of the
    /// text around it.
    pub left: f64,
    /// The right edge of the room, which does not lie left of `left`.
    pub right: f64,
    /// The direction of the text around the table, which decides the side that a table narrower
    /// than its room lies at.
    ///
    /// `RMD_WRITING_DIRECTION_NATURAL` leaves the side to the direction of the table itself, as
    /// outside lists and quotes.
    pub direction: RmdWritingDirection,
    /// The point size of the table's text, which is one em.
    pub point_size: f64,
    /// The space in points between the left edge of a cell and its text.
    pub left_padding: f64,
    /// The space in points between the text of a cell and its right edge.
    pub right_padding: f64,
    /// The indexes of the rows that show, the most important first.
    pub shown_rows: *const usize,
    /// The number of `shown_rows`.
    pub shown_row_count: usize,
    /// The most UTF-16 code units of source in a row to measure, or 0 to measure every row however
    /// long that takes.
    pub longest_row: usize,
    /// What the callbacks work with. The caller keeps it valid until the call returns, and the core
    /// never retains or releases it.
    pub context: *mut c_void,
    /// Lays out the cells to measure.
    pub measure_cells: RmdMeasureCellsCallback,
    /// Tells whether to go on before each row of a table that measures all of them, or is null to
    /// always go on.
    pub should_continue: RmdShouldContinueCallback,
    /// Whether the columns can be estimated from some of the rows.
    pub can_estimate: bool,
}

/// Where the text of a column lies, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdColumn {
    /// The distance from the left edge of the text around the table.
    pub left: f64,
    /// The width that the lines of the column's cells wrap at.
    pub width: f64,
}

/// The columns of a table, which `rmd_table_measures_contents` gives.
///
/// `columns` stays valid until the host frees the measures, and it is null when `column_count` is
/// 0.
#[derive(Debug)]
#[repr(C)]
pub struct RmdTableContents {
    /// The columns in the order of the source.
    ///
    /// In a right-to-left table the first column is the rightmost one.
    pub columns: *const RmdColumn,
    /// The number of `columns`.
    pub column_count: usize,
    /// The left edge of the leftmost column with its padding, in points from the left edge of the
    /// text around the table.
    pub left: f64,
    /// The right edge of the rightmost column with its padding.
    pub right: f64,
    /// The most rows that a frame lays out at once, which is at least 1.
    pub largest_frame_row_count: usize,
    /// Whether the columns were fitted to only some of the rows.
    pub is_estimate: bool,
    /// Whether the columns run from right to left.
    pub is_right_to_left: bool,
    /// Whether the columns are wider together than their room, so that the table scrolls sideways.
    pub scrolls: bool,
}

/// The widths of the text in a table's cells and the columns that fit them.
///
/// Create one with `rmd_table_measures_create` and free it with `rmd_table_measures_free`. It never
/// changes, and every call that takes one, except the free call, may run on any thread at the same
/// time as others.
#[derive(Debug)]
pub struct RmdTableMeasures {
    measures: Arc<TableMeasures>,
    columns: Box<[RmdColumn]>,
}

/// Measures the rows of a table that have no widths yet and fits the columns to all rows.
///
/// `rows` holds every element of the table, each with one row, and the first one is the header row.
/// In a room of another width, the columns fit the text of the rows as if the table had never been
/// wider. The time grows with the text of the rows to measure and with the number of all cells.
///
/// With a `longest_row`, a table with too much to measure gets an estimate of its columns instead.
/// That is a table with a longer row to measure, with more than twice as much source in all of
/// them, or with more than 256 cells to measure if each row had one for every column. An estimate
/// in `earlier` stays while the table has the same room and as many columns, so that new rows lie
/// in line with those that show already. Otherwise the estimate comes from the rows at the top, the
/// rows that show and the cells with the longest text in each column.
///
/// On `RMD_OK`, `*out_measures` holds the measures, which the caller owns and frees with
/// `rmd_table_measures_free`, or null when the table waits for a later layout. It waits when
/// `should_continue` returns `false`, and when it needs an estimate while `can_estimate` is `false`
/// or its header row holds more source than `longest_row` or more than 128 cells. With a
/// `longest_row`, a table of more than 256 columns always waits. The call returns
/// `RMD_INVALID_ARGUMENT` when an argument, a row or `measure_cells` is null, when `shown_rows` is
/// null with a nonzero count, when a size or an edge is not finite, when `right` is smaller than
/// `left`, and for an unknown `direction`. `rows` may be null if `row_count` is 0. A panic leaves
/// `*out_measures` null, and there is nothing to free.
///
/// # Safety
///
/// `rows` points to `row_count` pointers unless `row_count` is 0. Each of them is null or an
/// element from `rmd_document_content_element` that is not being freed. `options` is null or points
/// to readable options whose `shown_rows` is null or points to `shown_row_count` readable values
/// and whose `earlier` is null or came from this function and is not being freed. Its callbacks
/// keep the promises of their types with its `context`. All of them stay unchanged until the call
/// returns. `out_measures` is null or points to aligned storage for a pointer, which may be
/// uninitialized and which nothing else reads or writes until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_table_measures_create(
    rows: *const *const RmdTextElement,
    row_count: usize,
    options: Option<&RmdTableOptions>,
    out_measures: Option<&mut MaybeUninit<*mut RmdTableMeasures>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_measures = clear(out_measures, ptr::null_mut());
        // SAFETY: The caller guarantees that `rows` points to `row_count` pointers unless that is
        // 0, and `values` checks the null pointer.
        let rows = unsafe { values(rows, row_count) };
        let (Some(rows), Some(options), Some(out_measures)) = (rows, options, out_measures) else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that each pointer is null or an element that nothing frees
        // during the call.
        let rows = rows.iter().map(|row| unsafe { row.as_ref() });
        let rows: Option<Vec<&TextElement>> =
            rows.map(|row| row.map(RmdTextElement::element)).collect();
        // SAFETY: The caller guarantees the same of `shown_rows` as of `rows`.
        let shown_rows = unsafe { values(options.shown_rows, options.shown_row_count) };
        // SAFETY: The caller guarantees that `earlier` is null or came from this function and that
        // nothing frees it during the call.
        let earlier = unsafe { options.earlier.as_ref() };
        let (Some(rows), Some(shown_rows), Some(room), Some(metrics), Some(measure_cells)) = (
            rows,
            shown_rows,
            options.room(),
            options.metrics(),
            options.measure_cells,
        ) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::TableMeasuresCreate);
        let table = TableOptions {
            earlier: earlier.map(|earlier| &earlier.measures),
            unchanged_rows: options.unchanged_row_count,
            room,
            metrics,
            longest_row: (options.longest_row > 0).then_some(options.longest_row),
            shown_rows: options.can_estimate.then_some(shown_rows),
        };
        let mut callbacks = Callbacks {
            options,
            measure_cells,
        };
        let measures = TableMeasures::new(&rows, &table, &mut callbacks);
        *out_measures = measures.map_or(ptr::null_mut(), |measures| {
            Box::into_raw(Box::new(RmdTableMeasures::new(measures)))
        });
        RMD_OK
    })
}

/// Gives the columns of a table.
///
/// A null argument returns `RMD_INVALID_ARGUMENT`. A panic leaves `*out_contents` without columns.
///
/// # Safety
///
/// `measures` is null or came from `rmd_table_measures_create` and is not being freed.
/// `out_contents` is null or points to aligned storage for the contents, which may be uninitialized
/// and which nothing else reads or writes until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_table_measures_contents(
    measures: Option<&RmdTableMeasures>,
    out_contents: Option<&mut MaybeUninit<RmdTableContents>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_contents = clear(out_contents, RmdTableContents::EMPTY);
        let (Some(measures), Some(out_contents)) = (measures, out_contents) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::TableMeasuresContents);
        *out_contents = measures.contents();
        RMD_OK
    })
}

/// Gives the widths of the text in the cells of a row.
///
/// A row whose text got narrower keeps its widest widths until its room gets another width. The
/// call writes up to `capacity` widths to `out_widths` and sets `*out_count` to the number of
/// cells, which can exceed `capacity`. It is 0 for a row that was measured only for an estimate, or
/// not at all. `out_widths` may be null when `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `measures` or `out_count` is null, and when
/// `out_widths` is null with a nonzero capacity. A panic leaves `*out_count` at 0.
///
/// # Safety
///
/// `measures` is null or came from `rmd_table_measures_create` and is not being freed. `out_widths`
/// points to `capacity` writable values unless `capacity` is 0, and they may be uninitialized.
/// `out_count` is null or points to aligned storage for a `size_t`, which may be uninitialized. The
/// outputs do not overlap, and nothing else reads or writes them during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_table_measures_row(
    measures: Option<&RmdTableMeasures>,
    row: usize,
    out_widths: *mut RmdCellWidths,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `out_widths` points to `capacity` writable values that
        // nothing else uses during the call, unless `capacity` is 0, and `outputs` checks the null
        // pointer.
        let out_widths = unsafe { outputs(out_widths, capacity) };
        let (Some(measures), Some(out_widths), Some(out_count)) = (measures, out_widths, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::TableMeasuresRow);
        let cells = measures.measures.cells(row).unwrap_or_default();
        *out_count = write(cells.iter().map(RmdCellWidths::from), out_widths);
        RMD_OK
    })
}

/// Frees the measures of a table and sets the caller's pointer to null.
///
/// A null `measures` returns `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing
/// and returns `RMD_OK`. If freeing them panics, the call returns `RMD_PANIC` and the pointer is
/// null anyway. The call may run on any thread. Measures that were made with these as `earlier` stay
/// valid.
///
/// # Safety
///
/// `measures` is null or points to a null pointer or to measures from `rmd_table_measures_create`
/// that the caller owns and that no other call uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_table_measures_free(
    measures: Option<&mut *mut RmdTableMeasures>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = measures else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library
            // and that nothing else frees or uses it. The caller's pointer is already null.
            let measures = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::TableMeasuresFree);
            drop(measures);
        }
        RMD_OK
    })
}

impl RmdTableOptions {
    /// Returns the room of the table, or `None` when it is not valid.
    fn room(&self) -> Option<AvailableTableWidth> {
        let direction = match self.direction {
            RMD_WRITING_DIRECTION_LEFT_TO_RIGHT => Some(WritingDirection::LeftToRight),
            RMD_WRITING_DIRECTION_RIGHT_TO_LEFT => Some(WritingDirection::RightToLeft),
            RMD_WRITING_DIRECTION_NATURAL => None,
            _ => return None,
        };
        let is_valid = self.left.is_finite() && self.right.is_finite() && self.left <= self.right;
        is_valid.then_some(AvailableTableWidth {
            left: self.left,
            right: self.right,
            direction,
        })
    }

    /// Returns the sizes of the cells, or `None` when one is not finite.
    fn metrics(&self) -> Option<CellMetrics> {
        let sizes = [self.point_size, self.left_padding, self.right_padding];
        let are_finite = sizes.iter().all(|size| size.is_finite());
        are_finite.then_some(CellMetrics {
            point_size: self.point_size,
            left_padding: self.left_padding,
            right_padding: self.right_padding,
            point_length: 1.0,
        })
    }
}

/// The callbacks of some options.
struct Callbacks<'a> {
    options: &'a RmdTableOptions,
    measure_cells: unsafe extern "C" fn(*mut c_void, usize, u32) -> *const RmdTableRow,
}

impl Callbacks<'_> {
    fn measure(&self, row: usize, column: u32) -> Option<RowWidths> {
        // SAFETY: The caller of `rmd_table_measures_create` guarantees that the callback keeps the
        // promises of `RmdMeasureCellsCallback` with its context during the call. It returns null
        // or a row that stays valid until the next call, and the widths are copies.
        unsafe { (self.measure_cells)(self.options.context, row, column).as_ref() }
            .map(RmdTableRow::widths)
    }
}

impl MeasureCells for Callbacks<'_> {
    fn row(&mut self, row: usize) -> Option<RowWidths> {
        self.measure(row, RMD_NO_INDEX)
    }

    fn cell(&mut self, row: usize, column: usize) -> Option<CellWidths> {
        let column = u32::try_from(column).ok()?;
        self.measure(row, column)?.cells.into_iter().next()
    }

    fn should_continue(&mut self) -> bool {
        self.options.should_continue.is_none_or(|callback| {
            // SAFETY: The caller of `rmd_table_measures_create` guarantees that the callback keeps
            // the promises of `RmdShouldContinueCallback` with its context during the call.
            unsafe { callback(self.options.context) }
        })
    }
}

impl From<&CellWidths> for RmdCellWidths {
    fn from(cell: &CellWidths) -> Self {
        Self {
            column: u32::try_from(cell.column).unwrap_or(u32::MAX),
            text: cell.text,
            word: cell.word,
            piece: cell.piece,
        }
    }
}

impl RmdTableContents {
    const EMPTY: Self = Self {
        columns: ptr::null(),
        column_count: 0,
        left: 0.0,
        right: 0.0,
        largest_frame_row_count: 1,
        is_estimate: false,
        is_right_to_left: false,
        scrolls: false,
    };
}

impl RmdTableMeasures {
    fn new(measures: Arc<TableMeasures>) -> Self {
        let columns = measures.columns().columns.iter();
        let columns = columns.map(|column| RmdColumn {
            left: column.left,
            width: column.width,
        });
        Self {
            columns: columns.collect(),
            measures,
        }
    }

    fn contents(&self) -> RmdTableContents {
        let columns = self.measures.columns();
        RmdTableContents {
            columns: if self.columns.is_empty() {
                ptr::null()
            } else {
                self.columns.as_ptr()
            },
            column_count: self.columns.len(),
            left: columns.left,
            right: columns.right,
            largest_frame_row_count: self.measures.largest_frame_row_count(),
            is_estimate: self.measures.is_estimate(),
            is_right_to_left: columns.is_right_to_left,
            scrolls: columns.scrolls,
        }
    }
}
