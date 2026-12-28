//! The exports that lay out the elements of blocks.
//!
//! A host describes each block in a job and lets the core run it, on any thread. The core asks the
//! host for the fonts and the style of each text, builds the text and lays it out. It hands the
//! result to the host, which makes an object from it, such as the one that draws the element. The
//! job keeps these objects until the host frees it.

use std::ffi::c_void;
use std::mem::{self, ManuallyDrop, MaybeUninit};
use std::ptr;
use std::sync::Arc;

use rork_markdown_layout::block_text::CodeColor;
use rork_markdown_layout::content::TextElement;
use rork_markdown_layout::display_list::WritingDirection;
use rork_markdown_layout::document::{
    BlockLayoutResult, BlockPlacement, BlockWork, ElementRequest, FragmentMetrics, MeasuredRows,
    MeasuredTable, TableWork,
};
use rork_markdown_layout::element_layout::{
    ElementHost, ElementLayouts, LaidOutElement, Simplification, TextSources,
};
use rork_markdown_layout::fragment::RowMetrics;
use rork_markdown_layout::table::{AvailableTableWidth, CellMetrics, TableMeasures};

use super::block_text::{TextCallbacks, TextFunctions};
use super::{
    Callbacks, RMD_WRITING_DIRECTION_LEFT_TO_RIGHT, RMD_WRITING_DIRECTION_NATURAL,
    RMD_WRITING_DIRECTION_RIGHT_TO_LEFT, RmdAttributedText, RmdBulletBoundsCallback, RmdCodeColor,
    RmdFontState, RmdFormulaFontsCallback, RmdImageSizeCallback, RmdLayoutFragment, RmdLayoutStyle,
    RmdPadding, RmdReleaseCallback, RmdSizedFontCallback, RmdSpan, RmdSplitsLigatureCallback,
    RmdStyleFontCallback, RmdWritingDirection, pointer, values,
};
use crate::content::RmdTextElement;
use crate::table::RmdTableMeasures;
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdStatus, clear, guarded, panic_if_selected,
};

/// The most in points that drawing a row can move its ink down to put it on whole pixels, on a
/// screen with 2 pixels per point or more.
const DRAWING_SHIFT: f64 = 0.5;

/// How much of its style a text gives up, so that text that a font state refuses still shows.
pub type RmdSimplification = u32;

/// The text keeps its style.
pub const RMD_SIMPLIFICATION_NONE: RmdSimplification = 0_u32;

/// The text takes fonts of the system. Formulas show their source, and images their alternative
/// text.
pub const RMD_SIMPLIFICATION_SYSTEM_FONTS: RmdSimplification = 1_u32;

/// The text also loses the styles of its paragraphs, and each character that starts outside ASCII
/// shows as a question mark.
pub const RMD_SIMPLIFICATION_PLAIN_TEXT: RmdSimplification = 2_u32;

/// What the text of an element takes from the host.
#[derive(Debug)]
#[repr(C)]
pub struct RmdTextSources {
    /// The state that lays out the text.
    pub fonts: *const RmdFontState,
    /// The style of the text.
    pub style: *const RmdLayoutStyle,
    /// The colors of the lines of an element in a code block, in the order of its text, or null.
    pub code_colors: *const RmdCodeColor,
    /// The number of `code_colors`.
    pub code_color_count: usize,
}

/// Gives what the text of an element takes, before the core builds it.
///
/// `block` is the index of the block in the job, and `element` that of the element in the block.
/// The core asks with `RMD_SIMPLIFICATION_NONE` first and with a simpler style only while the state
/// refuses the text. For all rows of a table, the host gives the same state without a
/// simplification, because a row keeps the lines that it was measured on. `out_sources` points to
/// sources without values. The callback fills them in and returns true, or returns false when it
/// has no such style. What they point to stays valid until the next call of the callback or the end
/// of the run. The other callbacks of the job are about this element until then.
pub type RmdTextSourcesCallback = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        block: usize,
        element: usize,
        simplification: RmdSimplification,
        out_sources: *mut RmdTextSources,
    ) -> bool,
>;

/// Returns whether to go on, which the core asks before each block, between the elements of a block
/// and before each row of a table that it measures.
///
/// A layout that estimates the columns of a table from some of its rows measures them all without
/// asking. After the first false, the core asks no more in this run. The callback has to be quick.
pub type RmdShouldContinueCallback = Option<unsafe extern "C" fn(context: *mut c_void) -> bool>;

/// The sizes of an element that decide where it and its neighbors go, in points from the top of its
/// box.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdFragmentMetrics {
    /// The height of the box that holds every line.
    pub height: f64,
    /// The distance from the top of the box to where the next element of the block starts.
    pub advance: f64,
    /// The space above the element when another one of its block comes before it.
    pub leading_spacing: f64,
    /// The heights of the ink, where the start exceeds the end without ink.
    pub ink: RmdSpan,
    /// The heights of the ink that other elements stay clear of, where the start exceeds the end
    /// without such ink.
    ///
    /// It leaves out what glyphs draw past their line to join the lines around it.
    pub clear_ink: RmdSpan,
    /// The baseline of the first line, or not a number without lines.
    pub first_baseline: f64,
    /// Whether ink can reach past the lines that draw it, which is so for all text but that of a
    /// table row.
    pub can_overflow: bool,
    /// Whether the content is wider than the document, so that a display formula scrolls on a card.
    pub is_wide: bool,
}

/// An element that a job laid out.
#[derive(Debug)]
#[repr(C)]
pub struct RmdLaidOutElement {
    /// The index of the block in the job.
    pub block: usize,
    /// The index of the element in the block.
    pub element: usize,
    /// The text, which the host owns and frees with `rmd_attributed_text_free`, or null when the
    /// font state refuses the text in every style. Such an element takes no room, apart from a
    /// table row that keeps the height that it shows.
    pub text: *mut RmdAttributedText,
    /// The lines and what they draw, which the host owns and frees with `rmd_layout_fragment_free`,
    /// or null with `text`.
    pub fragment: *mut RmdLayoutFragment,
    /// The columns that a table row lies in, which stay valid until the callback returns, or null
    /// for any other element.
    pub table: *const RmdTableMeasures,
    /// The formulas that show their source although they have not closed, by the offsets of their
    /// opening delimiters in the source. They stay valid until the callback returns.
    pub open_formulas: *const u32,
    /// The number of `open_formulas`.
    pub open_formula_count: usize,
    /// The sizes of the element.
    pub metrics: RmdFragmentMetrics,
    /// What the text gave up of its style. The latest sources with this simplification are those
    /// that the text is laid out in.
    pub simplification: RmdSimplification,
}

/// Makes the object that a host keeps for an element, such as the one that draws it.
///
/// `element` stays valid until the callback returns. The host takes over its text and its fragment
/// and frees them itself. The job keeps the object that the callback returns until it passes it to
/// the `release` of its callbacks. An object can be null.
pub type RmdMakeFragmentCallback = Option<
    unsafe extern "C" fn(context: *mut c_void, element: *const RmdLaidOutElement) -> *mut c_void,
>;

/// What a job asks its host.
///
/// The core calls everything but `release` on the thread that runs the job, and holds no lock while
/// a callback runs.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdLayoutCallbacks {
    /// What the callbacks work with, such as an object of the host. The host keeps it valid until
    /// the run ends, and the core never retains or releases it.
    pub context: *mut c_void,
    /// Gives the fonts and the style of an element.
    pub sources: RmdTextSourcesCallback,
    /// Finds the fonts of a style.
    pub font: RmdStyleFontCallback,
    /// Finds the fonts of formulas, or is null to show the source of every formula.
    pub formula_fonts: RmdFormulaFontsCallback,
    /// Gives the sizes of images, or is null to show the alternative text of every image. The
    /// images in tables always show theirs.
    pub image_size: RmdImageSizeCallback,
    /// Finds where a font draws its bullet.
    pub bullet_bounds: RmdBulletBoundsCallback,
    /// Gives a font of a formula at another point size, or is null when the host has none to give.
    pub sized_font: RmdSizedFontCallback,
    /// Tells which ligatures the core divides, or is null to divide none.
    pub splits_ligature: RmdSplitsLigatureCallback,
    /// Tells whether to go on, or is null to go on to the end.
    pub should_continue: RmdShouldContinueCallback,
    /// Makes the object for an element.
    pub make_fragment: RmdMakeFragmentCallback,
    /// Releases an object of `make_fragment` without a context.
    ///
    /// The core calls it on the thread that frees the job. It also calls it on the thread of a run,
    /// for the objects of an earlier run and for those of a run that fails. Each of them can be any
    /// thread, so an object that holds a view of the app has to let go of it on the main thread
    /// itself.
    pub release: RmdReleaseCallback,
}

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
/// Create one with `rmd_layout_job_create` and free it with `rmd_layout_job_free`. One thread at a
/// time can use it. The host never reads its fields.
#[derive(Debug)]
pub struct RmdLayoutJob {
    width: f64,
    blocks: Vec<JobBlock>,
    results: Vec<ResultBlock>,
}

/// A block of a job.
#[derive(Debug)]
struct JobBlock {
    work: BlockWork,
    /// The space around the cells of a table row, without the side that the table starts at.
    row: RowMetrics,
}

/// What a job made of a block, with the objects of the host.
#[derive(Debug)]
struct ResultBlock {
    first: usize,
    fragments: Fragments,
    table: Option<MeasuredTable>,
}

/// An object of the host, which it gets back when this one drops.
#[derive(Debug)]
struct Object {
    pointer: *mut c_void,
    release: RmdReleaseCallback,
}

impl Object {
    fn into_pointer(self) -> *mut c_void {
        ManuallyDrop::new(self).pointer
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        release(self.pointer, self.release);
    }
}

/// The objects of the host for the elements of a block, in the form that the host reads.
#[derive(Debug)]
struct Fragments {
    pointers: Box<[*mut c_void]>,
    release: RmdReleaseCallback,
}

impl Drop for Fragments {
    fn drop(&mut self) {
        for pointer in &self.pointers {
            release(*pointer, self.release);
        }
    }
}

/// Gives an object back to the host.
fn release(pointer: *mut c_void, release: RmdReleaseCallback) {
    let Some(release) = release.filter(|_| !pointer.is_null()) else {
        return;
    };
    // SAFETY: The object came from `make_fragment` of the same callbacks, nothing uses it after
    // this call, and the caller of `rmd_layout_job_run` guarantees that `release` takes it on any
    // thread.
    unsafe { release(pointer) };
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
            width,
            blocks: Vec::new(),
            results: Vec::new(),
        }));
        RMD_OK
    })
}

/// Adds a block to a job, which lays out its blocks in the order that they arrive in.
///
/// The job keeps what it needs of the elements and the measures, so the host can free them after
/// the call.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `job`, `block` or an element is null, and when an
/// array is null with a nonzero count. It also does when `end_element` lies before `first_element`,
/// when the elements are not those that `elements` describes, when a direction or a way to measure
/// rows is unknown, and when a length is not finite. Only `end` and `filled_height` may be
/// infinity. A panic leaves the job without the block.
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
        // SAFETY: The caller guarantees what `read` asks for.
        let Some(block) = (unsafe { block.read(job) }) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::LayoutJobAddBlock);
        job.blocks.push(block);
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
/// `job` is null or a job from `rmd_layout_job_create` that no other call uses, which the callbacks
/// leave alone. `callbacks` is null or points to readable callbacks that keep the promises of their
/// types with its `context` until the call returns. `release` takes each object that
/// `make_fragment` returns, once and on any thread, also after the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_job_run(
    job: Option<&mut RmdLayoutJob>,
    callbacks: Option<&RmdLayoutCallbacks>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let (Some(job), Some(callbacks)) = (job, callbacks) else {
            return RMD_INVALID_ARGUMENT;
        };
        let Some(mut host) = JobHost::new(callbacks, &job.blocks) else {
            return RMD_INVALID_ARGUMENT;
        };
        drop(mem::take(&mut job.results));
        panic_if_selected(Function::LayoutJobRun);
        let mut results = Vec::with_capacity(job.blocks.len());
        for (index, block) in job.blocks.iter().enumerate() {
            if !host.should_continue() {
                break;
            }
            let result = block.work.run(index, &mut ElementLayouts::new(&mut host));
            results.push(ResultBlock::new(result, callbacks.release));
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
        let block = job.and_then(|job| job.results.get(index));
        let (Some(block), Some(out_block)) = (block, out_block) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::LayoutJobBlock);
        let table = block.table.as_ref();
        let table = table.map(|table| RmdTableMeasures::new(Arc::clone(&table.measures)));
        *out_block = RmdLaidOutBlock {
            first_element: block.first,
            fragments: pointer(&block.fragments.pointers),
            fragment_count: block.fragments.pointers.len(),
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
/// `job` is null or points to a null pointer or to a job from `rmd_layout_job_create` that the
/// caller owns and that no other call uses.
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
    unsafe fn read(&self, job: &RmdLayoutJob) -> Option<JobBlock> {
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
        let shared = job.blocks.last().map(|block| &block.work.source_formulas);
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
        Some(JobBlock {
            work: BlockWork {
                width: job.width,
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
        })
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

/// The host of a job behind its callbacks.
struct JobHost<'a> {
    context: *mut c_void,
    sources: unsafe extern "C" fn(
        *mut c_void,
        usize,
        usize,
        RmdSimplification,
        *mut RmdTextSources,
    ) -> bool,
    make_fragment: unsafe extern "C" fn(*mut c_void, *const RmdLaidOutElement) -> *mut c_void,
    should_continue: RmdShouldContinueCallback,
    /// Whether `should_continue` returned false.
    has_stopped: bool,
    release: RmdReleaseCallback,
    functions: TextFunctions,
    layout: Callbacks,
    blocks: &'a [JobBlock],
    /// What the latest sources gave, which nothing reads once the host gives others.
    text: Option<TextCallbacks<'a>>,
    code_colors: Vec<CodeColor>,
    /// The measures that the rows of a table lie in, in the form that the host reads.
    table: Option<RmdTableMeasures>,
}

impl<'a> JobHost<'a> {
    /// Returns the host, or `None` without a callback that every job needs.
    fn new(callbacks: &RmdLayoutCallbacks, blocks: &'a [JobBlock]) -> Option<Self> {
        Some(Self {
            context: callbacks.context,
            sources: callbacks.sources?,
            make_fragment: callbacks.make_fragment?,
            should_continue: callbacks.should_continue,
            has_stopped: false,
            release: callbacks.release,
            functions: TextFunctions::new(
                callbacks.context,
                callbacks.font,
                callbacks.formula_fonts,
                callbacks.image_size,
                callbacks.bullet_bounds,
            )?,
            layout: Callbacks {
                context: callbacks.context,
                sized_font: callbacks.sized_font,
                splits_ligature: callbacks.splits_ligature,
            },
            blocks,
            text: None,
            code_colors: Vec::new(),
            table: None,
        })
    }

    /// Returns the measures of a table in the form that the host reads.
    fn table(&mut self, measures: &Arc<TableMeasures>) -> &RmdTableMeasures {
        let known = self.table.take();
        let known = known.filter(|known| Arc::ptr_eq(known.measures(), measures));
        self.table
            .insert(known.unwrap_or_else(|| RmdTableMeasures::new(Arc::clone(measures))))
    }
}

impl ElementHost for JobHost<'_> {
    type Fragment = Object;

    fn sources(
        &mut self,
        element: &ElementRequest<'_>,
        simplification: Simplification,
    ) -> Option<TextSources<'_>> {
        self.text = None;
        let mut sources = RmdTextSources::EMPTY;
        // SAFETY: The caller of `rmd_layout_job_run` guarantees that the callback keeps the
        // promises of `RmdTextSourcesCallback` with its context during the call. `sources` is valid
        // until the callback returns.
        let has_sources = unsafe {
            (self.sources)(
                self.context,
                block_index(element),
                element.index,
                number(simplification),
                &raw mut sources,
            )
        };
        if !has_sources {
            return None;
        }
        // SAFETY: The callback promises that the state, the style and the colors are null or stay
        // valid until its next call or the end of the run. `text` keeps the state no longer.
        let (fonts, style, colors) = unsafe {
            (
                sources.fonts.as_ref()?,
                sources.style.as_ref()?,
                values(sources.code_colors, sources.code_color_count)?,
            )
        };
        self.code_colors.clear();
        self.code_colors.extend(colors.iter().map(CodeColor::from));
        let text = self.text.insert(TextCallbacks {
            state: &fonts.state,
            functions: self.functions,
        });
        Some(TextSources {
            fonts: &fonts.state,
            style: style.style(),
            code_colors: &self.code_colors,
            shows_images: self.functions.has_images(),
            text,
            layout: &self.layout,
        })
    }

    fn row_metrics(&self, row: &ElementRequest<'_>, table: &TableMeasures) -> RowMetrics {
        RowMetrics {
            is_right_to_left: table.columns().is_right_to_left,
            ..self.blocks[block_index(row)].row
        }
    }

    fn fragment(
        &mut self,
        element: &ElementRequest<'_>,
        table: Option<&Arc<TableMeasures>>,
        laid_out: Option<LaidOutElement>,
        metrics: &FragmentMetrics,
    ) -> Object {
        let table = table.map_or(ptr::null(), |table| ptr::from_ref(self.table(table)));
        let simplification = laid_out
            .as_ref()
            .map_or(Simplification::PlainText, |laid_out| {
                laid_out.simplification
            });
        let (text, fragment) = laid_out.map_or((ptr::null_mut(), ptr::null_mut()), |laid_out| {
            (
                Box::into_raw(Box::new(RmdAttributedText::new(laid_out.text))),
                Box::into_raw(Box::new(RmdLayoutFragment::new(laid_out.layout))),
            )
        });
        let element = RmdLaidOutElement {
            block: block_index(element),
            element: element.index,
            text,
            fragment,
            table,
            open_formulas: pointer(&metrics.open_formulas),
            open_formula_count: metrics.open_formulas.len(),
            metrics: RmdFragmentMetrics::from(metrics),
            simplification: number(simplification),
        };
        // SAFETY: The caller of `rmd_layout_job_run` guarantees that the callback keeps the
        // promises of `RmdMakeFragmentCallback` with its context during the call. What `element`
        // points to is valid until the callback returns, and the host takes over the text and the
        // fragment.
        let pointer = unsafe { (self.make_fragment)(self.context, &raw const element) };
        Object {
            pointer,
            release: self.release,
        }
    }

    fn should_continue(&mut self) -> bool {
        let callback = self.should_continue.filter(|_| !self.has_stopped);
        // SAFETY: The caller of `rmd_layout_job_run` guarantees that the callback keeps the
        // promises of `RmdShouldContinueCallback` with its context during the call.
        self.has_stopped |= callback.is_some_and(|callback| unsafe { !callback(self.context) });
        !self.has_stopped
    }
}

/// Returns the index in the job of the block that holds an element.
fn block_index(element: &ElementRequest<'_>) -> usize {
    usize::try_from(element.block.block).unwrap_or(usize::MAX)
}

impl RmdTextSources {
    const EMPTY: Self = Self {
        fonts: ptr::null(),
        style: ptr::null(),
        code_colors: ptr::null(),
        code_color_count: 0,
    };
}

impl RmdLaidOutBlock {
    const EMPTY: Self = Self {
        first_element: 0,
        fragments: ptr::null(),
        fragment_count: 0,
        table: ptr::null_mut(),
    };
}

impl ResultBlock {
    fn new(result: BlockLayoutResult<Object>, release: RmdReleaseCallback) -> Self {
        let objects = result.fragments.into_iter().map(|fragment| fragment.value);
        Self {
            first: result.first,
            fragments: Fragments {
                pointers: objects.map(Object::into_pointer).collect(),
                release,
            },
            table: result.table,
        }
    }
}

/// Returns a simplification as the C ABI holds it.
const fn number(simplification: Simplification) -> RmdSimplification {
    match simplification {
        Simplification::None => RMD_SIMPLIFICATION_NONE,
        Simplification::SystemFonts => RMD_SIMPLIFICATION_SYSTEM_FONTS,
        Simplification::PlainText => RMD_SIMPLIFICATION_PLAIN_TEXT,
    }
}

impl From<&FragmentMetrics> for RmdFragmentMetrics {
    fn from(metrics: &FragmentMetrics) -> Self {
        Self {
            height: metrics.height,
            advance: metrics.advance,
            leading_spacing: metrics.leading_spacing,
            ink: metrics.ink.into(),
            clear_ink: metrics.clear_ink.into(),
            first_baseline: metrics.first_baseline.unwrap_or(f64::NAN),
            can_overflow: metrics.can_overflow,
            is_wide: metrics.is_wide,
        }
    }
}

impl RmdFragmentMetrics {
    /// Returns what decides the distance to the element beside a block, or `None` when one of these
    /// sizes is not finite.
    fn beside(&self) -> Option<FragmentMetrics> {
        let span = |span: RmdSpan| {
            let is_empty = span.start > span.end;
            let is_valid = is_empty || span.start.is_finite() && span.end.is_finite();
            is_valid.then(|| (!is_empty).then_some((span.start, span.end)))
        };
        let sizes = [self.height, self.advance, self.leading_spacing];
        let metrics = FragmentMetrics {
            height: self.height,
            advance: self.advance,
            leading_spacing: self.leading_spacing,
            ink: span(self.ink)?,
            clear_ink: span(self.clear_ink)?,
            can_overflow: self.can_overflow,
            ..FragmentMetrics::default()
        };
        sizes.into_iter().all(f64::is_finite).then_some(metrics)
    }
}
