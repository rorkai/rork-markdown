//! The exports for the views of an app that show code blocks, and for the colors of code.

use std::mem::MaybeUninit;

use rork_markdown_layout::document::{CodeEvent, CodeViewKind};

use super::{
    NO_CHANGE, RmdDocumentLayout, RmdDocumentLayoutChange, change, record, write, write_change,
};
use crate::layout::host::{
    RMD_CODE_VIEW_LIVE, RMD_CODE_VIEW_NONE, RMD_CODE_VIEW_WHEN_CLOSED, RmdCodeViewKind,
};
use crate::layout::{outputs, values};
use crate::{Function, RMD_INVALID_ARGUMENT, RMD_PANIC, RmdStatus, clear, guarded};

/// What a change means for the views of an app and for the code highlighter.
pub type RmdCodeEventKind = u32;

/// A code block needs a view, which `serial` numbers and `view` describes.
pub const RMD_CODE_EVENT_VIEW_ADDED: RmdCodeEventKind = 0_u32;

/// A code block no longer has the view that `serial` numbers.
pub const RMD_CODE_EVENT_VIEW_REMOVED: RmdCodeEventKind = 1_u32;

/// The code in an `RMD_CODE_VIEW_LIVE` view changed from `line` on.
pub const RMD_CODE_EVENT_CODE_CHANGED: RmdCodeEventKind = 2_u32;

/// A code block with an `RMD_CODE_VIEW_LIVE` view closed, or had closed before it got the view.
pub const RMD_CODE_EVENT_CLOSED: RmdCodeEventKind = 3_u32;

/// The code that the highlighter received changed, so its colors are gone.
pub const RMD_CODE_EVENT_COLORS_DROPPED: RmdCodeEventKind = 4_u32;

/// An event of a code block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct RmdCodeEvent {
    /// The id of the block.
    pub block: u64,
    /// Tells a view apart from the other views of the block, or 0 for an event that is not about
    /// one.
    pub serial: u64,
    /// The index of the first changed line for `RMD_CODE_EVENT_CODE_CHANGED`, or 0.
    pub line: usize,
    /// What happened.
    pub kind: RmdCodeEventKind,
    /// When the view shows the block for `RMD_CODE_EVENT_VIEW_ADDED`, or `RMD_CODE_VIEW_NONE`.
    pub view: RmdCodeViewKind,
}

/// The height that the view of a code block asks for.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdViewHeight {
    /// The id of the block.
    pub block: u64,
    /// The height in points at the width that `rmd_document_layout_card_place` gives.
    pub height: f64,
}

/// Gives the code blocks their views again, after the app changed which languages it draws.
///
/// `has_views` tells whether the app draws any code blocks with views of its own. The document asks
/// `code_view` only then. It has none at first.
///
/// The call returns the same statuses as `rmd_document_layout_wait_for_blocks`.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_change` is null or points to aligned storage for a change, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_code_views_changed(
    layout: Option<&RmdDocumentLayout>,
    has_views: bool,
    out_change: Option<&mut MaybeUninit<RmdDocumentLayoutChange>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_change = clear(out_change, RmdDocumentLayoutChange::from(NO_CHANGE));
        let (Some(layout), Some(out_change)) = (layout, out_change) else {
            return RMD_INVALID_ARGUMENT;
        };
        let change = layout.change(Function::DocumentLayoutCodeViewsChanged, |state| {
            state.drawn_by_app.code = has_views;
            state.with_platform(|layout, platform| layout.code_views_changed(platform))
        });
        write_change(change, out_change)
    })
}

/// Records that the app has made the view of a closed code block.
///
/// `serial` is the number that `RMD_CODE_EVENT_VIEW_ADDED` gave the view. The built-in block shows
/// until `rmd_document_layout_set_view_heights` gives the view a height. A view that the document no
/// longer has changes nothing.
///
/// The call returns the same statuses as `rmd_document_layout_wait_for_blocks`.
///
/// # Safety
///
/// As for `rmd_document_layout_code_views_changed`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_view_is_ready(
    layout: Option<&RmdDocumentLayout>,
    block: u64,
    serial: u64,
    out_change: Option<&mut MaybeUninit<RmdDocumentLayoutChange>>,
) -> RmdStatus {
    change(
        Function::DocumentLayoutViewIsReady,
        layout,
        out_change,
        |layout, _| layout.view_is_ready(block, serial),
    )
}

/// Records the heights that views ask for at the widths of their blocks, and shows each view in
/// place of its built-in block from then on.
///
/// The blocks below the views move once for all of them. A height that is not finite or below 0
/// counts as 0. A block without a view changes nothing.
///
/// The call returns the same statuses as `rmd_document_layout_wait_for_blocks`, and
/// `RMD_INVALID_ARGUMENT` also when `heights` is null with a nonzero count.
///
/// # Safety
///
/// As for `rmd_document_layout_code_views_changed`. `heights` points to `count` readable heights
/// unless `count` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_set_view_heights(
    layout: Option<&RmdDocumentLayout>,
    heights: *const RmdViewHeight,
    count: usize,
    out_change: Option<&mut MaybeUninit<RmdDocumentLayoutChange>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `heights` points to `count` readable values, unless
    // `count` is 0.
    let heights = unsafe { values(heights, count) };
    change(
        Function::DocumentLayoutSetViewHeights,
        layout.filter(|_| heights.is_some()),
        out_change,
        |layout, platform| {
            let heights = heights.unwrap_or_default().iter();
            let heights: Vec<_> = heights.map(|view| (view.block, view.height)).collect();
            layout.set_view_heights(&heights, platform)
        },
    )
}

/// Asks for new heights of the `RMD_CODE_VIEW_LIVE` views of some blocks, after their code changed.
///
/// `blocks` points to `count` ids. Other views and other blocks change nothing.
///
/// The call returns the same statuses as `rmd_document_layout_wait_for_blocks`, and
/// `RMD_INVALID_ARGUMENT` also when `blocks` is null with a nonzero count.
///
/// # Safety
///
/// As for `rmd_document_layout_code_views_changed`. `blocks` points to `count` readable ids unless
/// `count` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_measure_views_again(
    layout: Option<&RmdDocumentLayout>,
    blocks: *const u64,
    count: usize,
    out_change: Option<&mut MaybeUninit<RmdDocumentLayoutChange>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `blocks` points to `count` readable values, unless `count`
    // is 0.
    let blocks = unsafe { values(blocks, count) };
    change(
        Function::DocumentLayoutMeasureViewsAgain,
        layout.filter(|_| blocks.is_some()),
        out_change,
        |layout, platform| layout.measure_views_again(blocks.unwrap_or_default(), platform),
    )
}

/// Records how many lines of a block the latest call of the code highlighter received.
///
/// The document then gives `RMD_CODE_EVENT_COLORS_DROPPED` when one of these lines changes.
/// `has_colors` is false after the host dropped the colors of the block, and `line_count` then
/// counts for nothing. A block that the document does not have changes nothing.
///
/// The call returns the same statuses as `rmd_document_layout_wait_for_edit`.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_set_highlighted_lines(
    layout: Option<&RmdDocumentLayout>,
    block: u64,
    has_colors: bool,
    line_count: usize,
) -> RmdStatus {
    record(
        Function::DocumentLayoutSetHighlightedLines,
        layout,
        |state| {
            let lines = has_colors.then_some(line_count);
            state.layout.set_highlighted_lines(block, lines);
        },
    )
}

/// Records that a code block shows other colors from a line on, so that it lays out again from there
/// unless a view shows it.
///
/// `has_colors` tells whether the block has any colors now. A block that the document does not have
/// changes nothing.
///
/// The call returns the same statuses as `rmd_document_layout_wait_for_edit`.
///
/// # Safety
///
/// As for `rmd_document_layout_set_highlighted_lines`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_code_colors_changed(
    layout: Option<&RmdDocumentLayout>,
    block: u64,
    line: usize,
    has_colors: bool,
) -> RmdStatus {
    record(Function::DocumentLayoutCodeColorsChanged, layout, |state| {
        state.layout.code_colors_changed(block, line, has_colors);
    })
}

/// Takes what the calls so far meant for the views of an app and for the code highlighter, from the
/// earliest event to the latest.
///
/// The call moves up to `capacity` events to `out_events` and sets `*out_count` to their number. A
/// caller repeats it until `*out_count` is less than `capacity`. `out_events` may be null when
/// `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` or `out_count` is null and when
/// `out_events` is null with a nonzero capacity. It returns `RMD_RECURSIVE_CALL` during another call
/// on the document and `RMD_POISONED` after a panic. Every other status than `RMD_OK` leaves
/// `*out_count` at 0.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_events` points to `capacity` writable events unless `capacity` is 0, and they may be
/// uninitialized. `out_count` is null or points to aligned storage for a `size_t`, which may be
/// uninitialized. The outputs do not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_take_events(
    layout: Option<&RmdDocumentLayout>,
    out_events: *mut RmdCodeEvent,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `out_events` points to `capacity` writable values that
        // nothing else uses during the call, unless `capacity` is 0.
        let out_events = unsafe { outputs(out_events, capacity) };
        let (Some(layout), Some(out_events), Some(out_count)) = (layout, out_events, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let count = layout.change(Function::DocumentLayoutTakeEvents, |state| {
            state.events.extend(state.layout.take_events());
            let count = state.events.len().min(out_events.len());
            for (slot, event) in out_events.iter_mut().zip(state.events.drain(..count)) {
                slot.write(RmdCodeEvent::from(event));
            }
            count
        });
        write(count, out_count)
    })
}

impl From<CodeEvent> for RmdCodeEvent {
    fn from(event: CodeEvent) -> Self {
        let of_block = |block, kind| Self {
            block,
            serial: 0,
            line: 0,
            kind,
            view: RMD_CODE_VIEW_NONE,
        };
        match event {
            CodeEvent::ViewAdded {
                block,
                serial,
                kind,
            } => Self {
                serial,
                view: match kind {
                    CodeViewKind::WhenClosed => RMD_CODE_VIEW_WHEN_CLOSED,
                    CodeViewKind::Live => RMD_CODE_VIEW_LIVE,
                },
                ..of_block(block, RMD_CODE_EVENT_VIEW_ADDED)
            },
            CodeEvent::ViewRemoved { block, serial } => Self {
                serial,
                ..of_block(block, RMD_CODE_EVENT_VIEW_REMOVED)
            },
            CodeEvent::CodeChanged { block, line } => Self {
                line,
                ..of_block(block, RMD_CODE_EVENT_CODE_CHANGED)
            },
            CodeEvent::Closed { block } => of_block(block, RMD_CODE_EVENT_CLOSED),
            CodeEvent::ColorsDropped { block } => of_block(block, RMD_CODE_EVENT_COLORS_DROPPED),
        }
    }
}
