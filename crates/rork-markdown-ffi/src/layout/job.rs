//! The exports that lay out the elements of blocks in a job.
//!
//! A document gives the job for the blocks that wait, or a host describes each block itself. The
//! host then lets the core run the job on any thread. The job keeps the objects of its elements
//! until a document takes them or the host frees it.

use std::ffi::c_void;
use std::mem::{self, MaybeUninit};
use std::ptr;
use std::sync::Arc;

use rork_markdown_layout::content::TextElement;
use rork_markdown_layout::display_list::WritingDirection;
use rork_markdown_layout::document::{
    BlockLayoutResult, BlockPlacement, BlockWork, LayoutJob, MeasuredRows, MeasuredTable, TableWork,
};
use rork_markdown_layout::element_layout::ElementLayouts;
use rork_markdown_layout::fragment::RowMetrics;
use rork_markdown_layout::table::{AvailableTableWidth, CellMetrics};

use super::document_style::RmdDocumentStyle;
use super::host::{Fragment, LayoutFunctions, Platform, RmdLayoutCallbacks, Styles};
use super::{
    RMD_WRITING_DIRECTION_LEFT_TO_RIGHT, RMD_WRITING_DIRECTION_NATURAL,
    RMD_WRITING_DIRECTION_RIGHT_TO_LEFT, RmdFragmentMetrics, RmdPadding, RmdWritingDirection,
    pointer, values,
};
use crate::content::RmdTextElement;
use crate::table::RmdTableMeasures;
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdStatus, clear, guarded, panic_if_selected,
};

/// The most in points that drawing a row can move its ink down to put it on whole pixels, on a
/// screen with 2 pixels per point or more.
const DRAWING_SHIFT: f64 = 0.5;

/// Which changed rows of a table a layout measures before it fits the columns.
pub type RmdMeasuredRows = u32;

/// The layout measures every one.
pub const RMD_MEASURED_ROWS_EVERY: RmdMeasuredRows = 0_u32;

/// The layout measures every one if a frame has time for them, and otherwise some of those that
/// fill a height.
pub const RMD_MEASURED_ROWS_FILLING: RmdMeasuredRows = 1_u32;

/// The layout measures every one if a frame has time for them, and otherwise leaves the table to a
/// later layout.
pub const RMD_MEASURED_ROWS_SHORT: RmdMeasuredRows = 2_u32;

/// What laying out some rows of a table needs besides the rows.
#[derive(Debug)]
#[repr(C)]
pub struct RmdLayoutJobTable {
    /// The left edge of the part of the document that the table can take, in points.
    pub left: f64,
    /// The right edge of that part.
    pub right: f64,
    /// The direction of the text around the table, which decides the side that a table narrower
    /// than its room lies at. `RMD_WRITING_DIRECTION_NATURAL` leaves it to the table.
    pub direction: RmdWritingDirection,
    /// The point size of the text, which is one em.
    pub point_size: f64,
    /// The height in points of a row with one line of text.
    pub row_height: f64,
    /// The space around the text of a cell.
    pub cell_padding: RmdPadding,
    /// The width in points of the line above a row.
    pub border_width: f64,
    /// The measures from the latest layout of the table in the same style, or null without one.
    pub earlier: *const RmdTableMeasures,
    /// The number of rows from the top that did not change since `earlier`.
    pub unchanged_row_count: usize,
    /// The measures of the rows that stay above the first one to lay out, or null to start there in
    /// any columns.
    ///
    /// When the table gets other columns and the block has time, the layout starts over from the
    /// first row.
    pub shown: *const RmdTableMeasures,
    /// The heights in points of the rows that the table shows, from `first_shown_row` on.
    ///
    /// A row keeps at least this height, so that the text below it does not move up. When the table
    /// starts to scroll, its columns widen and the rows can get lower.
    pub shown_heights: *const f64,
    /// The number of `shown_heights`.
    pub shown_height_count: usize,
    /// The index of the first row that the table shows.
    pub first_shown_row: usize,
    /// The rows that the layout measures.
    pub measured_rows: RmdMeasuredRows,
    /// The height in points that the measured rows fill with `RMD_MEASURED_ROWS_FILLING`.
    pub filled_height: f64,
}

/// Some elements of a block to lay out.
#[derive(Debug)]
#[repr(C)]
pub struct RmdLayoutJobBlock {
    /// The elements from `first_element` to `end_element`, or every row of a table.
    pub elements: *const *const RmdTextElement,
    /// The number of `elements`.
    pub element_count: usize,
    /// The index in the block of the first element to lay out.
    pub first_element: usize,
    /// The index after the last element to lay out.
    pub end_element: usize,
    /// The space in points between the block and the edge of the document that the lines of the
    /// lists and the quotes around it start at.
    pub inset: f64,
    /// The formulas that show their source without the core reading them, by the offsets of their
    /// opening delimiters in the source, in ascending order.
    pub source_formulas: *const u32,
    /// The number of `source_formulas`.
    pub source_formula_count: usize,
    /// What the rows of a table need, or null for another block.
    pub table: *const RmdLayoutJobTable,
    /// The element above the first one, or the one below the last one if the layout goes up, or
    /// null without one. The core reads only what decides the distance to it, which leaves out
    /// `first_baseline` and `is_wide`.
    pub neighbor: *const RmdFragmentMetrics,
    /// The place in points that the heights of the elements count from.
    pub start: f64,
    /// The layout goes on while its elements end above this place, which is infinity for none.
    pub end: f64,
    /// The number of rows of the table that the frame laid out before.
    pub frame_row_count: usize,
    /// Whether the edge that `inset` counts from is the right one.
    pub is_right_to_left: bool,
    /// Whether the layout goes from the last element up instead of from the first one down.
    pub goes_up: bool,
    /// Whether every element has time, however long it is, and a table every row, as away from the
    /// main thread. A frame leaves long elements to a later job.
    pub has_time: bool,
    /// Whether the core asks `should_continue` inside the block too, as its callback describes.
    pub asks_host: bool,
}

/// What a job made of a block.
#[derive(Debug)]
#[repr(C)]
pub struct RmdLaidOutBlock {
    /// The index of the first element that has an object.
    pub first_element: usize,
    /// The objects of `make_fragment`, one for each element from the first one on. The job owns
    /// them.
    pub fragments: *const *mut c_void,
    /// The number of `fragments`.
    pub fragment_count: usize,
    /// The measures of a table, which the host owns and frees with `rmd_table_measures_free`, or
    /// null for another block and for a table that waits for a later layout.
    pub table: *mut RmdTableMeasures,
}

/// Blocks to lay out, and then what came of them.
///
/// `rmd_document_layout_take_job` gives one for the blocks of a document, which takes the results
/// back with `rmd_document_layout_install`. `rmd_layout_job_create` makes one for blocks that the
/// host describes itself. `rmd_layout_job_free` frees both. One thread at a time can use it. The
/// host never reads its fields.
#[derive(Debug)]
pub struct RmdLayoutJob {
    work: JobWork,
    results: Vec<BlockLayoutResult<Fragment>>,
    /// The objects of the results of a job that the host described, in the form that it reads.
    objects: Vec<Box<[*mut c_void]>>,
}

#[derive(Debug)]
enum JobWork {
    /// Blocks that the host described, for a document of a width.
    Blocks {
        width: f64,
        blocks: Vec<BlockWork>,
        /// The space around the cells of the rows of each block, without the side that the table
        /// starts at.
        rows: Vec<RowMetrics>,
    },
    /// Blocks of a document.
    Document {
        job: LayoutJob,
        style: RmdDocumentStyle,
        is_first_screen: bool,
    },
}

impl RmdLayoutJob {
    /// Creates the job for some blocks of a document, which all take one style.
    pub(super) const fn of_document(
        job: LayoutJob,
        style: RmdDocumentStyle,
        is_first_screen: bool,
    ) -> Self {
        Self {
            work: JobWork::Document {
                job,
                style,
                is_first_screen,
            },
            results: Vec::new(),
            objects: Vec::new(),
        }
    }

    /// Takes what a run made of the blocks of a document, with the generation of the document and
    /// whether the job was for its first screen, or `None` for a job that the host described.
    pub(super) fn take_results(&mut self) -> Option<(Vec<BlockLayoutResult<Fragment>>, u64, bool)> {
        let JobWork::Document {
            job,
            is_first_screen,
            ..
        } = &self.work
        else {
            return None;
        };
        let results = mem::take(&mut self.results);
        Some((results, job.generation(), *is_first_screen))
    }

    fn run(&self, functions: LayoutFunctions) -> Vec<BlockLayoutResult<Fragment>> {
        match &self.work {
            JobWork::Blocks { blocks, rows, .. } => {
                let mut platform = Platform::of_job(functions, Styles::OfBlocks(rows));
                let mut results = Vec::with_capacity(blocks.len());
                for (index, block) in blocks.iter().enumerate() {
                    if !platform.may_continue() {
                        break;
                    }
                    results.push(block.run(index, &mut ElementLayouts::new(&mut platform)));
                }
                results
            }
            JobWork::Document { job, style, .. } => {
                let styles = Styles::OfDocument(std::slice::from_ref(style));
                let mut platform = Platform::of_job(functions, styles);
                job.run(&mut ElementLayouts::new(&mut platform))
            }
        }
    }
}

/// Creates a job without blocks for a document of a width in points.
///
/// On `RMD_OK`, `*out_job` holds a job that the caller owns and frees with `rmd_layout_job_free`. A
/// width that is not a number and a null `out_job` return `RMD_INVALID_ARGUMENT`. A panic leaves
/// `*out_job` null, and there is nothing to free.
///
/// # Safety
///
/// `out_job` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_job_create(
    width: f64,
    out_job: Option<&mut MaybeUninit<*mut RmdLayoutJob>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_job = clear(out_job, ptr::null_mut());
        let Some(out_job) = out_job.filter(|_| !width.is_nan()) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::LayoutJobCreate);
        *out_job = Box::into_raw(Box::new(RmdLayoutJob {
            work: JobWork::Blocks {
                width,
                blocks: Vec::new(),
                rows: Vec::new(),
            },
            results: Vec::new(),
            objects: Vec::new(),
        }));
        RMD_OK
    })
}

/// Adds a block to a job, which lays out its blocks in the order that they arrive in.
///
/// The job keeps what it needs of the elements and the measures, so the host can free them after
/// the call.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `job`, `block` or an element is null, for a job of
/// a document, and when an array is null with a nonzero count. It also does when `end_element` lies
/// before `first_element`, when the elements are not those that `elements` describes, when a
/// direction or a way to measure rows is unknown, and when a length is not finite. Only `end` and
/// `filled_height` may be infinity. A panic leaves the job without the block.
///
/// # Safety
///
/// `job` is null or a job from `rmd_layout_job_create` that no other call uses. `block` is null or
/// points to a readable block. Each of its arrays points to as many readable values as its count
/// tells, unless that is 0. Its elements and measures are null or objects of this library that
/// nothing frees during the call, and `table` and `neighbor` are null or readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_job_add_block(
    job: Option<&mut RmdLayoutJob>,
    block: Option<&RmdLayoutJobBlock>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let (Some(job), Some(block)) = (job, block) else {
            return RMD_INVALID_ARGUMENT;
        };
        let JobWork::Blocks {
            width,
            blocks,
            rows,
        } = &mut job.work
        else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees what `read` asks for.
        let Some((block, row)) = (unsafe { block.read(*width, blocks.last()) }) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::LayoutJobAddBlock);
        blocks.push(block);
        rows.push(row);
        RMD_OK
    })
}

/// Lays out the blocks of a job, until `should_continue` stops it.
///
/// The core asks `should_continue` before each block too. A job that stopped holds the blocks so
/// far, of which the last one can lack elements. A second run starts from the first block and
/// releases the objects of the first one.
///
/// An element whose text the font state refuses, or whose layout panics, takes a simpler style. It
/// gets no text when every style fails.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `job`, `callbacks`, `sources`, `font`,
/// `bullet_bounds` or `make_fragment` is null. A panic outside the layout of an element returns
/// `RMD_PANIC` and leaves the job without results.
///
/// # Safety
///
/// `job` is null or a job from `rmd_layout_job_create` or `rmd_document_layout_take_job` that no
/// other call uses, which the callbacks leave alone. `callbacks` is null or points to readable
/// callbacks that keep the promises of their types with its `context` until the call returns.
/// `release` takes each object that `make_fragment` returns, once and on any thread, also after the
/// call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_job_run(
    job: Option<&mut RmdLayoutJob>,
    callbacks: Option<&RmdLayoutCallbacks>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let (Some(job), Some(callbacks)) = (job, callbacks) else {
            return RMD_INVALID_ARGUMENT;
        };
        let Some(functions) = LayoutFunctions::new(callbacks) else {
            return RMD_INVALID_ARGUMENT;
        };
        job.objects.clear();
        drop(mem::take(&mut job.results));
        panic_if_selected(Function::LayoutJobRun);
        let results = job.run(functions);
        if matches!(job.work, JobWork::Blocks { .. }) {
            let objects = results.iter().map(|result| {
                let fragments = result.fragments.iter();
                fragments.map(|fragment| fragment.value.pointer()).collect()
            });
            job.objects = objects.collect();
        }
        job.results = results;
        RMD_OK
    })
}

/// Gives what a job made of a block.
///
/// `index` counts the blocks in the order that the host added them in. Each call on a table gives
/// new measures to free. The objects stay valid until the job runs again or the host frees it, so a
/// host that keeps one takes a reference of its own.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `job` or `out_block` is null, and for a block that
/// the job has not run. A panic leaves `*out_block` without objects and measures.
///
/// # Safety
///
/// `job` is null or a job from `rmd_layout_job_create` that nothing changes or frees during the
/// call. `out_block` is null or points to aligned storage for a block, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_job_block(
    job: Option<&RmdLayoutJob>,
    index: usize,
    out_block: Option<&mut MaybeUninit<RmdLaidOutBlock>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_block = clear(out_block, RmdLaidOutBlock::EMPTY);
        let result = job.and_then(|job| job.results.get(index).zip(job.objects.get(index)));
        let (Some((block, objects)), Some(out_block)) = (result, out_block) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::LayoutJobBlock);
        let table = block.table.as_ref();
        let table = table.map(|table| RmdTableMeasures::new(Arc::clone(&table.measures)));
        *out_block = RmdLaidOutBlock {
            first_element: block.first,
            fragments: pointer(objects),
            fragment_count: objects.len(),
            table: table.map_or(ptr::null_mut(), |table| Box::into_raw(Box::new(table))),
        };
        RMD_OK
    })
}

/// Frees a job, releases its objects and sets the caller's pointer to null.
///
/// A null `job` returns `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and
/// returns `RMD_OK`. If freeing it panics, the call returns `RMD_PANIC` and the pointer is null
/// anyway. The call may run on any thread, and calls `release` there.
///
/// # Safety
///
/// `job` is null or points to a null pointer or to a job from `rmd_layout_job_create` or
/// `rmd_document_layout_take_job` that the caller owns and that no other call uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_job_free(job: Option<&mut *mut RmdLayoutJob>) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = job else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library
            // and that nothing else frees or uses it. The caller's pointer is already null.
            let job = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::LayoutJobFree);
            drop(job);
        }
        RMD_OK
    })
}

impl RmdLayoutJobBlock {
    /// Returns the block for the core, or `None` when a value of it is not valid.
    ///
    /// # Safety
    ///
    /// The block keeps the promises of `rmd_layout_job_add_block`.
    unsafe fn read(&self, width: f64, last: Option<&BlockWork>) -> Option<(BlockWork, RowMetrics)> {
        // SAFETY: The caller guarantees that the arrays are readable, and `values` checks the null
        // pointers.
        let (elements, source_formulas) = unsafe {
            (
                values(self.elements, self.element_count)?,
                values(self.source_formulas, self.source_formula_count)?,
            )
        };
        // SAFETY: The caller guarantees that each pointer is null or an element that nothing frees
        // during the call.
        let elements = elements.iter().map(|element| unsafe { element.as_ref() });
        let elements: Option<Vec<Arc<TextElement>>> = elements
            .map(|element| element.map(RmdTextElement::shared))
            .collect();
        let elements = elements?;
        let shared = last.map(|block| &block.source_formulas);
        let shared = shared.filter(|shared| shared.as_slice() == source_formulas);
        let source_formulas = shared.map_or_else(|| Arc::new(source_formulas.to_vec()), Arc::clone);
        // SAFETY: The caller guarantees that `table` and `neighbor` are null or readable.
        let (table, neighbor) = unsafe { (self.table.as_ref(), self.neighbor.as_ref()) };
        let count = self.end_element.checked_sub(self.first_element)?;
        let holds_elements = if table.is_some() {
            self.end_element <= elements.len()
        } else {
            count == elements.len()
        };
        let neighbor = match neighbor {
            Some(neighbor) => Some(neighbor.beside()?),
            None => None,
        };
        let are_finite = self.inset.is_finite() && self.start.is_finite() && !self.end.is_nan();
        if !holds_elements || !are_finite {
            return None;
        }
        let row = table.map_or_else(RowMetrics::default, |table| RowMetrics {
            top_padding: table.cell_padding.top,
            bottom_padding: table.cell_padding.bottom,
            border_width: table.border_width,
            is_right_to_left: false,
            drawing_shift: DRAWING_SHIFT,
        });
        let table = match table {
            // SAFETY: The caller guarantees what `read` asks for.
            Some(table) => Some(unsafe { table.read() }?),
            None => None,
        };
        Some((
            BlockWork {
                width,
                inset: self.inset,
                is_right_to_left: self.is_right_to_left,
                source_formulas,
                elements,
                range: self.first_element..self.end_element,
                has_time: self.has_time,
                asks_host: self.asks_host,
                placement: BlockPlacement {
                    goes_up: self.goes_up,
                    neighbor,
                    start: self.start,
                    end: self.end.is_finite().then_some(self.end),
                    frame_rows: self.frame_row_count,
                },
                table,
            },
            row,
        ))
    }
}

impl RmdLayoutJobTable {
    /// Returns the table for the core, or `None` when a value of it is not valid.
    ///
    /// # Safety
    ///
    /// The table keeps the promises of `rmd_layout_job_add_block`.
    unsafe fn read(&self) -> Option<TableWork> {
        // SAFETY: The caller guarantees that `shown_heights` is readable and that the measures are
        // null or from this library and that nothing frees them during the call.
        let (heights, earlier, shown) = unsafe {
            (
                values(self.shown_heights, self.shown_height_count)?,
                self.earlier.as_ref(),
                self.shown.as_ref(),
            )
        };
        let direction = match self.direction {
            RMD_WRITING_DIRECTION_LEFT_TO_RIGHT => Some(WritingDirection::LeftToRight),
            RMD_WRITING_DIRECTION_RIGHT_TO_LEFT => Some(WritingDirection::RightToLeft),
            RMD_WRITING_DIRECTION_NATURAL => None,
            _ => return None,
        };
        let measuring = match self.measured_rows {
            RMD_MEASURED_ROWS_EVERY => MeasuredRows::Every,
            RMD_MEASURED_ROWS_FILLING => MeasuredRows::Filling(self.filled_height),
            RMD_MEASURED_ROWS_SHORT => MeasuredRows::Short,
            _ => return None,
        };
        let padding = self.cell_padding;
        let lengths = [
            self.left,
            self.right,
            self.point_size,
            self.row_height,
            padding.top,
            padding.left,
            padding.bottom,
            padding.right,
            self.border_width,
        ];
        let are_finite = lengths.iter().chain(heights).all(|value| value.is_finite());
        let is_valid = are_finite && self.left <= self.right && !self.filled_height.is_nan();
        is_valid.then(|| TableWork {
            room: AvailableTableWidth {
                left: self.left,
                right: self.right,
                direction,
            },
            metrics: CellMetrics {
                point_size: self.point_size,
                left_padding: padding.left,
                right_padding: padding.right,
                point_length: 1.0,
            },
            row_height: self.row_height,
            measured: earlier.map(|earlier| MeasuredTable {
                measures: Arc::clone(earlier.measures()),
                unchanged_rows: self.unchanged_row_count,
            }),
            shown: shown.map(|shown| Arc::clone(shown.measures())),
            shown_heights: heights.to_vec(),
            first_shown_row: self.first_shown_row,
            measuring,
        })
    }
}

impl RmdLaidOutBlock {
    const EMPTY: Self = Self {
        first_element: 0,
        fragments: ptr::null(),
        fragment_count: 0,
        table: ptr::null_mut(),
    };
}
