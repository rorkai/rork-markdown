//! The exports that lay out a whole document.
//!
//! A document layout keeps the blocks of a text with their places. It takes each change of the
//! text, says what a view should lay out next, and keeps the text that the reader sees in place.
//! The layout of the elements runs in jobs, on any thread, or in the call of a frame that waits for
//! it.
//!
//! The host calls a document from one thread at a time. A callback can come while a call runs, and
//! an app can call the same document from there. Such a call finds the document in use and returns
//! `RMD_RECURSIVE_CALL`.

mod copy;
mod fades;
pub(super) mod places;
mod selection;
mod texts;
mod touch;
mod views;

use std::cell::{Cell, RefCell};
use std::mem::{self, ManuallyDrop, MaybeUninit};
use std::ops::Range;
use std::panic::{self, AssertUnwindSafe};
use std::ptr;
use std::sync::Arc;

use rork_markdown_core::TextCounts;
use rork_markdown_layout::document::{
    CodeEvent, DocumentLayout, DocumentLayoutChange, Dropped, FragmentId, HeldSelection,
    KeptFragments, RecentLayouts, TextPosition, VisibleAreaOptions,
};
use rork_markdown_layout::element_layout::ElementLayouts;

use super::document_style::RmdDocumentStyle;
use super::host::{
    DocumentFunctions, Drawn, DrawnByApp, Fragment, OwnedContext, Platform, RmdDocumentCallbacks,
};
use super::image_sizes::address;
use super::job::RmdLayoutJob;
use crate::content::RmdDocumentUpdate;
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RMD_POISONED, RMD_RECURSIVE_CALL, RmdStatus,
    RmdTextCounts, clear, discard, guarded, panic_if_selected,
};

pub use fades::{
    RMD_FADE_DURATION, RMD_FADING_BLOCK, RMD_FADING_FORMULA, RMD_FADING_IMAGE, RmdFadeArea,
    RmdFades, RmdFadesUpdate, RmdFadingKind, rmd_fades_areas, rmd_fades_create, rmd_fades_forget,
    rmd_fades_free, rmd_fades_start, rmd_fades_update,
};
pub use places::{
    RMD_CARD_CODE, RMD_CARD_FORMULA, RMD_CARD_NONE, RMD_CARD_TABLE, RmdCardKind, RmdCardPlace,
    RmdPlacedBlock, RmdPlacedFragment, RmdQuoteRule, rmd_document_layout_block,
    rmd_document_layout_block_fragments, rmd_document_layout_blocks,
    rmd_document_layout_card_place, rmd_document_layout_code, rmd_document_layout_element,
    rmd_document_layout_fragment, rmd_document_layout_fragment_above,
    rmd_document_layout_fragment_below, rmd_document_layout_fragments,
    rmd_document_layout_has_current_layout, rmd_document_layout_needs_layout,
};
pub use selection::{
    RmdCaret, RmdSelectedArea, RmdSelectedTexts, RmdTouchedText, rmd_document_layout_caret_at,
    rmd_document_layout_caret_frame, rmd_document_layout_character_at,
    rmd_document_layout_hold_selection, rmd_document_layout_kept_selection,
    rmd_document_layout_move_caret, rmd_document_layout_position_order,
    rmd_document_layout_selected_areas, rmd_document_layout_shown_character,
    rmd_document_layout_text_around, rmd_document_layout_touched_point,
    rmd_document_layout_touched_text, rmd_document_layout_whole_characters,
    rmd_document_layout_word_beside_formulas, rmd_selected_texts_create, rmd_selected_texts_free,
    rmd_touched_text_free,
};
pub use touch::{
    RmdFrame, RmdTaskReach, RmdTouchCard, RmdTouchedLink, RmdTouchedTaskBox,
    rmd_document_layout_has_link, rmd_document_layout_link_at, rmd_document_layout_task_box_at,
};
pub use views::{
    RMD_CODE_EVENT_CLOSED, RMD_CODE_EVENT_CODE_CHANGED, RMD_CODE_EVENT_COLORS_DROPPED,
    RMD_CODE_EVENT_VIEW_ADDED, RMD_CODE_EVENT_VIEW_REMOVED, RmdCodeEvent, RmdCodeEventKind,
    RmdViewHeight, rmd_document_layout_code_colors_changed, rmd_document_layout_code_views_changed,
    rmd_document_layout_measure_views_again, rmd_document_layout_set_highlighted_lines,
    rmd_document_layout_set_view_heights, rmd_document_layout_take_events,
    rmd_document_layout_view_is_ready,
};

/// The blocks of a document with their places and their fragments.
///
/// Create one with `rmd_document_layout_create` and free it with `rmd_document_layout_free`. One
/// thread at a time can use it. The host never reads its fields.
///
/// While a call on the document runs, every other call from one of its callbacks returns
/// `RMD_RECURSIVE_CALL` and does nothing.
///
/// A panic can leave half of a change in the document. After a call that returned `RMD_PANIC`, every
/// later call returns `RMD_POISONED`, except `rmd_document_layout_free`. A host shows the text in a
/// new document.
#[derive(Debug)]
pub struct RmdDocumentLayout {
    state: RefCell<ManuallyDrop<State>>,
    is_poisoned: Cell<bool>,
}

/// A document with what its host gave it.
struct State {
    layout: DocumentLayout<Fragment>,
    functions: DocumentFunctions,
    /// The styles that the document or any of its blocks has.
    styles: Vec<RmdDocumentStyle>,
    drawn_by_app: DrawnByApp,
    /// What the host has not taken yet, from the earliest to the latest.
    events: Vec<CodeEvent>,
    /// The latest selection with an end in the document, or `None` once the document noticed that it
    /// ended.
    selection: Option<HeldSelection<Drawn>>,
    context: OwnedContext,
}

impl std::fmt::Debug for State {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("State")
            .field("layout", &self.layout)
            .field("styles", &self.styles)
            .field("drawn_by_app", &self.drawn_by_app)
            .field("events", &self.events)
            .field("selection", &self.selection)
            .finish_non_exhaustive()
    }
}

/// The element of a block that a fragment shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdFragmentId {
    /// The id of the block.
    pub block: u64,
    /// Tells the block apart from an earlier one with the same id.
    pub version: u64,
    /// The index of the element in the block.
    pub element: usize,
}

/// What a call changed for the views that show a document.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct RmdDocumentLayoutChange {
    /// How far in points the content at the anchor moved down, or not a number when the views show
    /// the latest places already.
    pub anchor_shift: f64,
    /// The height that the document had for its host before, or not a number when it did not change.
    pub earlier_height: f64,
}

/// From where to where the text of a document reaches, in points from its left edge.
///
/// The extent starts at the leading edge of each paragraph, so a narrower background around the text
/// leaves the indents of lists and quotes as they are. A scroll view gives it to
/// `rmd_collection_layout_set_sizes`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdDocumentExtent {
    /// The left edge.
    pub left: f64,
    /// The right edge.
    pub right: f64,
    /// Whether a part of the document takes its whole width.
    ///
    /// Code blocks, tables, thematic breaks, blocks with a background and views of the app do. So
    /// does text that still has the layout of another width, and text without a layout that is
    /// estimated at more than a line.
    pub fills_width: bool,
}

/// What a document is like between two calls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdDocumentLayoutState {
    /// The width in points that the text wraps at.
    pub width: f64,
    /// The height in points, with estimates for the blocks that are not laid out.
    pub height: f64,
    /// The distance in points from the top of the document to the content that stays in place, such
    /// as the top of the visible area. A change that moves this content moves the anchor with it.
    pub anchor: f64,
    /// The height that the views round the places of the content from. It moves with the content at
    /// the anchor, so that a change above moves everything below by the same whole pixels.
    pub pixel_origin: f64,
    /// Tells the results of jobs apart that started before a new width, a new style or another
    /// document.
    pub generation: u64,
    /// The number of changes that the document reported to its views.
    pub revision: u64,
    /// How many times the document got more text or ended since its first text. Checked task boxes,
    /// or other text in its place, count only if they end the document.
    pub update_count: u64,
    /// How many times the document forgot its blocks, after which an id can name another block.
    pub reset_count: u64,
    /// Whether the last time removed the text at the anchor.
    pub last_reset_removed_anchor: bool,
    /// Whether the document waits for its blocks or for an edit.
    pub waits_for_text: bool,
    /// Whether any block waits for a layout, also one that keeps the height of an earlier width.
    pub has_waiting_blocks: bool,
    /// Whether `rmd_document_layout_take_job` has a job for blocks that wait.
    pub needs_job: bool,
    /// Whether the document has blocks that a view should lay out before it first draws them.
    pub needs_first_layout: bool,
    /// Whether the next `rmd_document_layout_layout_visible` goes on from the top after the visible
    /// area, for as long as `should_continue` lets it.
    pub goes_on_from_top: bool,
    /// Whether a job lays out the first screen. A view draws nothing of the document until then.
    pub waits_for_first_screen: bool,
    /// Whether the blocks outside the visible area keep their heights at a new width.
    pub keeps_heights_off_screen: bool,
    /// Whether `rmd_document_layout_take_events` has anything to give.
    pub has_events: bool,
    /// Whether `rmd_document_layout_take_dropped` has anything to give.
    pub has_dropped: bool,
}

/// What a view shows of a document.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdVisibleArea {
    /// The distance in points from the top of the document to where the reader reads from, such as
    /// the lower edge of a bar that covers the top of the view.
    pub anchor: f64,
    /// The height in points of the area that the view shows from there down.
    pub height: f64,
    /// The top of the part that the view shows when its scroll view shows the end of its content.
    /// It is more than `scroll_end_end` when the view then shows none of the document.
    pub scroll_end_start: f64,
    /// The bottom of that part.
    pub scroll_end_end: f64,
    /// Whether the reader selected text.
    pub has_selection: bool,
    /// The first fragment of that text.
    pub first_selected: RmdFragmentId,
    /// The last fragment of that text.
    pub last_selected: RmdFragmentId,
}

/// Which fragments stay at a new width or in a new style until the new ones are there.
pub type RmdKeptFragments = u32;

/// Every one, so that the views go on showing the earlier layout.
pub const RMD_KEPT_FRAGMENTS_ALL: RmdKeptFragments = 0_u32;

/// Those of the blocks that hold a part of the selection or a fragment of a long element. The other
/// blocks get estimated heights at once, for a list that asks a row for its height as soon as the
/// width of the row changes.
pub const RMD_KEPT_FRAGMENTS_SELECTED_OR_LONG: RmdKeptFragments = 1_u32;

/// None, so that the next frame shows only the new width and style.
pub const RMD_KEPT_FRAGMENTS_NONE: RmdKeptFragments = 2_u32;

/// How a frame lays out its visible area.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdVisibleAreaOptions {
    /// The most UTF-16 code units in an element that the frame lays out, or 0 for 2,048. A longer
    /// element waits for a job.
    pub longest_element: usize,
    /// Whether the visible area moves with the content at the anchor, which lies at the top of the
    /// area or below it. Only a view that scrolls by the `anchor_shift` of the change sets it.
    pub follows_anchor: bool,
    /// Whether several views on the screen show the document, so that a block keeps the fragments of
    /// its latest text for the other views.
    pub is_shared: bool,
}

/// What a document no longer shows, which can take long to free.
///
/// `rmd_document_layout_take_dropped` gives it, and `rmd_dropped_layouts_free` frees it. The host
/// can release it bit by bit before that with `rmd_dropped_layouts_release_next`. One thread at a
/// time uses it. The host never reads the fields.
#[derive(Debug)]
pub struct RmdDroppedLayouts {
    dropped: Dropped<Fragment>,
}

/// The blocks that documents laid out before their first frame, for other documents with the same
/// text.
///
/// Create one with `rmd_recent_layouts_create` and free it with `rmd_recent_layouts_free`. The
/// documents that share it have equal styles, and one thread at a time uses it. The host never reads
/// its fields.
#[derive(Debug)]
pub struct RmdRecentLayouts {
    layouts: RefCell<RecentLayouts<Fragment>>,
}

/// Creates an empty document whose text wraps at a width in points.
///
/// The document keeps the style, copies the callbacks and owns their `context`. On `RMD_OK`,
/// `*out_layout` holds a document that the caller owns and frees with `rmd_document_layout_free`,
/// which releases the context. With any other status, this call releases it.
///
/// A null argument returns `RMD_INVALID_ARGUMENT`, and so does a width that is not a number. So do
/// callbacks without `sources`, `font`, `bullet_bounds` or `make_fragment`. A panic leaves
/// `*out_layout` null.
///
/// # Safety
///
/// `style` is null or a style from `rmd_document_style_create` that nothing frees during the call.
/// `callbacks` is null or points to readable callbacks that keep the promises of their types with
/// its `context` until the core passes it to `release_context`. `release` takes each object that
/// `make_fragment` returns, once and on any thread, also after that. `out_layout` is null or points
/// to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_create(
    width: f64,
    style: Option<&RmdDocumentStyle>,
    callbacks: Option<&RmdDocumentCallbacks>,
    out_layout: Option<&mut MaybeUninit<*mut RmdDocumentLayout>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let context = callbacks.map(OwnedContext::new);
        let out_layout = clear(out_layout, ptr::null_mut());
        let functions = callbacks.and_then(DocumentFunctions::new);
        let (Some(style), Some(functions), Some(context), Some(out_layout)) =
            (style, functions, context, out_layout)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        if width.is_nan() {
            return RMD_INVALID_ARGUMENT;
        }
        panic_if_selected(Function::DocumentLayoutCreate);
        let style = style.for_document();
        let state = State {
            layout: DocumentLayout::new(width, Arc::clone(style.style())),
            functions,
            styles: vec![style],
            drawn_by_app: DrawnByApp::default(),
            events: Vec::new(),
            selection: None,
            context,
        };
        *out_layout = Box::into_raw(Box::new(RmdDocumentLayout {
            state: RefCell::new(ManuallyDrop::new(state)),
            is_poisoned: Cell::new(false),
        }));
        RMD_OK
    })
}

/// Frees a document and sets the caller's pointer to null.
///
/// It releases the objects of the fragments that no job, no store and no other document has, and
/// then the `context` of the callbacks. A null `layout` returns `RMD_INVALID_ARGUMENT`, and a
/// pointer to a null pointer does nothing and returns `RMD_OK`. During another call on the
/// document, it returns `RMD_RECURSIVE_CALL` and leaves the document and the pointer as they are. A
/// call on the document from one of the release callbacks returns that too. If freeing it panics,
/// the call returns `RMD_PANIC` and the pointer is null anyway.
///
/// # Safety
///
/// `layout` is null or points to a null pointer or to a document from `rmd_document_layout_create`
/// that no other thread uses and nothing else frees.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_free(
    layout: Option<&mut *mut RmdDocumentLayout>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = layout else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that the pointer is null or from this library and that
        // nothing has freed the document. A call that runs now has only a shared reference too.
        let is_used = unsafe { slot.as_ref() }.is_some_and(RmdDocumentLayout::is_used);
        if is_used {
            return RMD_RECURSIVE_CALL;
        }
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            let _freed = FreedLayout(raw);
            panic_if_selected(Function::DocumentLayoutFree);
        }
        RMD_OK
    })
}

/// Applies a change of the text.
///
/// The document applies the updates of one content in the order in which that content changed.
/// `starts_over` tells that the update names every part as new, because another content or the
/// parser started again. The document then drops the blocks that it has. `is_complete` tells
/// whether the text is final now.
///
/// The host then takes the events, and asks for the job of the first screen if the document waited
/// for these blocks.
///
/// The call returns `RMD_INVALID_ARGUMENT` when an argument is null, `RMD_RECURSIVE_CALL` during
/// another call on the document, and `RMD_POISONED` after a panic. Every other result than
/// `RMD_OK` leaves `*out_change` without a change.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `update` is null or an update from `rmd_document_update_create` that nothing frees during the
/// call. `out_change` is null or points to aligned storage for a change, which may be
/// uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_apply(
    layout: Option<&RmdDocumentLayout>,
    update: Option<&RmdDocumentUpdate>,
    starts_over: bool,
    is_complete: bool,
    out_change: Option<&mut MaybeUninit<RmdDocumentLayoutChange>>,
) -> RmdStatus {
    let has_arguments = update.is_some();
    change(
        Function::DocumentLayoutApply,
        layout.filter(|_| has_arguments),
        out_change,
        |layout, platform| {
            let update = update.map(RmdDocumentUpdate::update);
            update.map_or(NO_CHANGE, |update| {
                layout.apply_update(update, starts_over, is_complete, platform)
            })
        },
    )
}

/// Drops every block, and keeps a height estimated from the new text until its blocks arrive.
///
/// A host calls it when it starts to parse a long text on another thread. `counts` holds the counts
/// of that text, as `rmd_text_counts` gives them. The next `rmd_document_layout_apply` gives the
/// blocks estimated heights that add up to the same height, so that the content around the document
/// stays in place. The document takes another height if the text has no blocks, or if their padding
/// and spacing alone need all of the height or more.
///
/// The call returns the same statuses as `rmd_document_layout_apply`.
///
/// # Safety
///
/// As for `rmd_document_layout_apply`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_wait_for_blocks(
    layout: Option<&RmdDocumentLayout>,
    counts: RmdTextCounts,
    out_change: Option<&mut MaybeUninit<RmdDocumentLayoutChange>>,
) -> RmdStatus {
    let counts = TextCounts::from(counts);
    change(
        Function::DocumentLayoutWaitForBlocks,
        layout,
        out_change,
        |layout, platform| layout.wait_for_blocks(counts, platform),
    )
}

/// Tells the document that the next change comes from checked or unchecked task boxes and not from
/// more text at the end.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` is null, and otherwise the same statuses as
/// `rmd_document_layout_apply`.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_wait_for_edit(
    layout: Option<&RmdDocumentLayout>,
) -> RmdStatus {
    record(Function::DocumentLayoutWaitForEdit, layout, |state| {
        state.layout.wait_for_edit();
    })
}

/// Tells the document that the next change comes from more text at the end, which the host reads
/// together with all of the text before it.
///
/// The blocks stay until then, and the height counts as an estimate. The call returns the same
/// statuses as `rmd_document_layout_wait_for_edit`.
///
/// # Safety
///
/// As for `rmd_document_layout_wait_for_edit`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_wait_for_growth(
    layout: Option<&RmdDocumentLayout>,
) -> RmdStatus {
    record(Function::DocumentLayoutWaitForGrowth, layout, |state| {
        state.layout.wait_for_growth();
    })
}

/// Lays out the document again at a width in points and in a style.
///
/// The blocks wait for a job. `kept` tells which fragments stay until then. At a new width, a
/// document that no view drew keeps none. A block without fragments takes the space of the new
/// style at once. Fragments of an earlier style count as laid out again when the document gets the
/// same style back. The call does nothing at the width and in the style that the document has.
///
/// The call returns the same statuses as `rmd_document_layout_apply`, and `RMD_INVALID_ARGUMENT`
/// also for a width that is not a number and for an unknown `kept`.
///
/// # Safety
///
/// As for `rmd_document_layout_apply`. `style` is null or a style from `rmd_document_style_create`
/// that nothing frees during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_set_width_and_style(
    layout: Option<&RmdDocumentLayout>,
    width: f64,
    style: Option<&RmdDocumentStyle>,
    kept: RmdKeptFragments,
    out_change: Option<&mut MaybeUninit<RmdDocumentLayoutChange>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_change = clear(out_change, RmdDocumentLayoutChange::from(NO_CHANGE));
        let kept = kept_fragments(kept).filter(|_| !width.is_nan());
        let (Some(layout), Some(style), Some(kept), Some(out_change)) =
            (layout, style, kept, out_change)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let change = layout.change(Function::DocumentLayoutSetWidthAndStyle, |state| {
            let known = state.styles.iter().find(|known| known.is_same(style));
            let known = known.map(|known| Arc::clone(known.style()));
            let style = known.unwrap_or_else(|| {
                let style = style.for_document();
                let kept = Arc::clone(style.style());
                state.styles.push(style);
                kept
            });
            let change = state.with_platform(|layout, platform| {
                layout.set_width_and_style(width, style, kept, platform)
            });
            state.styles.retain(|style| !style.is_unused());
            change
        });
        write_change(change, out_change)
    })
}

/// Returns the height in points that a document that a view drew would have right after a call of
/// `rmd_document_layout_set_width_and_style` with a width and its latest style.
///
/// The views of the app count with the heights that they have now. So does the room around the
/// fragments, such as that for ink outside their boxes, although a part of it goes with fragments
/// that the other call drops.
///
/// On `RMD_OK`, `*out_height` holds the height, and the document stays as it is. The call returns
/// the same statuses as `rmd_document_layout_set_width_and_style`, and leaves `*out_height` at 0
/// with any other status than `RMD_OK`.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_height` is null or points to aligned storage for a `double`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_height_at_width(
    layout: Option<&RmdDocumentLayout>,
    width: f64,
    kept: RmdKeptFragments,
    out_height: Option<&mut MaybeUninit<f64>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_height = clear(out_height, 0.0);
        let kept = kept_fragments(kept).filter(|_| !width.is_nan());
        let (Some(layout), Some(kept), Some(out_height)) = (layout, kept, out_height) else {
            return RMD_INVALID_ARGUMENT;
        };
        let height = layout.ask(Function::DocumentLayoutHeightAtWidth, |state| {
            let mut platform = state.platform();
            let mut layouts = ElementLayouts::new(&mut platform);
            state.layout.height_at_width(width, kept, &mut layouts)
        });
        write(height, out_height)
    })
}

/// Makes the blocks outside the visible area keep their heights at a new width, until
/// `rmd_document_layout_update_heights_off_screen`.
///
/// The call returns the same statuses as `rmd_document_layout_wait_for_edit`.
///
/// # Safety
///
/// As for `rmd_document_layout_wait_for_edit`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_keep_heights_off_screen(
    layout: Option<&RmdDocumentLayout>,
) -> RmdStatus {
    record(
        Function::DocumentLayoutKeepHeightsOffScreen,
        layout,
        |state| state.layout.keep_heights_off_screen(),
    )
}

/// Gives the blocks that kept the height of an earlier width an estimate for the current one, after
/// which they wait for a job.
///
/// The call returns the same statuses as `rmd_document_layout_apply`.
///
/// # Safety
///
/// As for `rmd_document_layout_apply`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_update_heights_off_screen(
    layout: Option<&RmdDocumentLayout>,
    out_change: Option<&mut MaybeUninit<RmdDocumentLayoutChange>>,
) -> RmdStatus {
    change(
        Function::DocumentLayoutUpdateHeightsOffScreen,
        layout,
        out_change,
        |layout, platform| layout.update_heights_off_screen(platform),
    )
}

/// Lays out the blocks with images again, after the host starts or stops to give images boxes or
/// gives them other sizes.
///
/// `shows_images` tells whether the host gives any image a box. It does not at first, and the cells
/// of tables then show the alternative texts of their images. `source` points to the `length` UTF-8
/// bytes of the address whose images changed, and a null pointer stands for all images.
///
/// The blocks keep the boxes that they show until a job lays them out. The elements that are not
/// laid out get new estimated heights at once.
///
/// The call returns the same statuses as `rmd_document_layout_apply`, and `RMD_INVALID_ARGUMENT` for
/// an address that is not UTF-8.
///
/// # Safety
///
/// As for `rmd_document_layout_apply`. `source` is null or points to `length` readable bytes that
/// stay unchanged during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_images_changed(
    layout: Option<&RmdDocumentLayout>,
    shows_images: bool,
    source: *const u8,
    length: usize,
    out_change: Option<&mut MaybeUninit<RmdDocumentLayoutChange>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_change = clear(out_change, RmdDocumentLayoutChange::from(NO_CHANGE));
        let (Some(layout), Some(out_change)) = (layout, out_change) else {
            return RMD_INVALID_ARGUMENT;
        };
        let source = if source.is_null() {
            None
        } else {
            // SAFETY: The caller guarantees that `source` points to `length` readable bytes.
            let Some(source) = (unsafe { address(source, length) }) else {
                return RMD_INVALID_ARGUMENT;
            };
            Some(source)
        };
        let change = layout.change(Function::DocumentLayoutImagesChanged, |state| {
            state.drawn_by_app.images = shows_images;
            state.with_platform(|layout, platform| layout.images_changed(source, platform))
        });
        write_change(change, out_change)
    })
}

/// Sets what a view shows of the document. The call moves nothing and lays out nothing.
///
/// The jobs then take the blocks near the visible area first, and every change keeps the content at
/// the anchor in place.
///
/// The call returns `RMD_INVALID_ARGUMENT` when an argument is null and when `anchor` or `height` is
/// not a number, and otherwise the same statuses as `rmd_document_layout_apply`.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `area` is null or readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_set_visible_area(
    layout: Option<&RmdDocumentLayout>,
    area: Option<&RmdVisibleArea>,
) -> RmdStatus {
    let area = area.filter(|area| !area.anchor.is_nan() && !area.height.is_nan());
    let layout = layout.zip(area).map(|(layout, _)| layout);
    record(Function::DocumentLayoutSetVisibleArea, layout, |state| {
        let Some(area) = area else {
            return;
        };
        let has_end = area.scroll_end_start <= area.scroll_end_end;
        let end = has_end.then_some(area.scroll_end_start..area.scroll_end_end);
        let selection = area.has_selection.then(|| {
            let place = |fragment: RmdFragmentId| TextPosition {
                fragment: fragment.into(),
                offset: 0,
            };
            (place(area.first_selected)..place(area.last_selected)).into()
        });
        state.layout.set_visible_area(area.anchor, area.height);
        state.layout.set_scroll_end_area(end);
        state.layout.set_selection(selection);
    })
}

/// Lays out the elements between two heights of the document while a frame waits for them.
///
/// It also brings back the lines there that `rmd_document_layout_discard_lines` took.
///
/// The first time, the call then goes on from the top while `should_continue` lets it, unless the
/// document waited for its blocks. The rest of the document keeps its estimated height until a job
/// lays it out. While no frame has shown the first screen of a document that waited for its blocks,
/// the call prepares a job for it instead, which `rmd_document_layout_take_job` gives.
///
/// The call returns `RMD_INVALID_ARGUMENT` when an argument is null and when `start` or `end` is not
/// a number, and otherwise the same statuses as `rmd_document_layout_apply`.
///
/// # Safety
///
/// As for `rmd_document_layout_apply`. `options` is null or readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_layout_visible(
    layout: Option<&RmdDocumentLayout>,
    start: f64,
    end: f64,
    options: Option<&RmdVisibleAreaOptions>,
    out_change: Option<&mut MaybeUninit<RmdDocumentLayoutChange>>,
) -> RmdStatus {
    let options = options.map(|options| {
        let default = VisibleAreaOptions::default();
        VisibleAreaOptions {
            follows_anchor: options.follows_anchor,
            is_shared: options.is_shared,
            longest_element: match options.longest_element {
                0 => default.longest_element,
                longest => longest,
            },
        }
    });
    let is_valid = options.is_some() && !start.is_nan() && !end.is_nan();
    change(
        Function::DocumentLayoutLayoutVisible,
        layout.filter(|_| is_valid),
        out_change,
        |layout, platform| layout.layout_visible(start..end, options.unwrap_or_default(), platform),
    )
}

/// Lays out whole blocks from the top while `should_continue` lets it, before a view first shows the
/// document.
///
/// A view whose height is that of the document calls it before it reports its size. `recent` holds
/// the blocks that other documents laid out, which take no time, and gets those that this call lays
/// out. It may be null. After the first layout the call does nothing, and neither does it for blocks
/// that the document waited for.
///
/// The call returns the same statuses as `rmd_document_layout_apply`, and `RMD_RECURSIVE_CALL` also
/// while another call uses `recent`.
///
/// # Safety
///
/// As for `rmd_document_layout_apply`. `recent` is null or a store from `rmd_recent_layouts_create`
/// that no other thread uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_layout_from_top(
    layout: Option<&RmdDocumentLayout>,
    recent: Option<&RmdRecentLayouts>,
    out_change: Option<&mut MaybeUninit<RmdDocumentLayoutChange>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_change = clear(out_change, RmdDocumentLayoutChange::from(NO_CHANGE));
        let (Some(layout), Some(out_change)) = (layout, out_change) else {
            return RMD_INVALID_ARGUMENT;
        };
        let mut recent = match recent.map(|recent| recent.layouts.try_borrow_mut()) {
            Some(Err(_)) => return RMD_RECURSIVE_CALL,
            Some(Ok(recent)) => Some(recent),
            None => None,
        };
        let change = layout.change(Function::DocumentLayoutLayoutFromTop, |state| {
            state.with_platform(|layout, platform| {
                layout.layout_from_top(recent.as_deref_mut(), platform)
            })
        });
        write_change(change, out_change)
    })
}

/// Records that a view drew the document, after which a new width can keep the fragments until the
/// new ones are there.
///
/// The call returns the same statuses as `rmd_document_layout_wait_for_edit`.
///
/// # Safety
///
/// As for `rmd_document_layout_wait_for_edit`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_did_draw(
    layout: Option<&RmdDocumentLayout>,
) -> RmdStatus {
    record(Function::DocumentLayoutDidDraw, layout, |state| {
        state.layout.did_draw();
    })
}

/// Returns what the document is like now.
///
/// The call returns the same statuses as `rmd_document_layout_wait_for_edit`, and
/// `RMD_INVALID_ARGUMENT` also when `out_state` is null. Every other status than `RMD_OK` leaves
/// `*out_state` at zeros.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_state` is null or points to aligned storage for a state, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_state(
    layout: Option<&RmdDocumentLayout>,
    out_state: Option<&mut MaybeUninit<RmdDocumentLayoutState>>,
) -> RmdStatus {
    read(
        Function::DocumentLayoutState,
        layout,
        out_state,
        RmdDocumentLayoutState::default(),
        State::state,
    )
}

/// Returns from where to where the text reaches in the width of the document.
///
/// The call returns the same statuses as `rmd_document_layout_state`. Every other status than
/// `RMD_OK` leaves zeros and false in `*out_extent`.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_extent` is null or points to aligned storage for an extent, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_extent(
    layout: Option<&RmdDocumentLayout>,
    out_extent: Option<&mut MaybeUninit<RmdDocumentExtent>>,
) -> RmdStatus {
    read(
        Function::DocumentLayoutExtent,
        layout,
        out_extent,
        RmdDocumentExtent::default(),
        |state| match state.layout.extent() {
            Some(extent) => RmdDocumentExtent {
                left: extent.left,
                right: extent.right,
                fills_width: false,
            },
            None => RmdDocumentExtent {
                left: 0.0,
                right: state.layout.width(),
                fills_width: true,
            },
        },
    )
}

/// Returns whether the height of the document can still change without a new change of the text.
///
/// That is so while the document waits for its text or for a job that can change its height, also one
/// that runs, and while a view of the app did not report its height at the width that it has. The host
/// adds what it waits for itself. Text whose lines `rmd_document_layout_discard_lines` took keeps its
/// height, so it does not count.
///
/// The call returns the same statuses as `rmd_document_layout_state`.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_is_estimated` is null or points to storage for a `bool`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_is_height_estimated(
    layout: Option<&RmdDocumentLayout>,
    out_is_estimated: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_is_estimated = clear(out_is_estimated, false);
        let (Some(layout), Some(out_is_estimated)) = (layout, out_is_estimated) else {
            return RMD_INVALID_ARGUMENT;
        };
        let is_estimated = layout.ask(Function::DocumentLayoutIsHeightEstimated, |state| {
            let mut platform = state.platform();
            let mut layouts = ElementLayouts::new(&mut platform);
            state.layout.is_height_estimated(&mut layouts)
        });
        write(is_estimated, out_is_estimated)
    })
}

/// Returns whether a block still has an estimated height, or one of an earlier width or style.
///
/// The document then takes another height without new text. A layout job for new text does not count.
/// Neither does a view of the app without a measurement, because one far from the visible area waits
/// until the reader scrolls there.
///
/// The call returns the same statuses as `rmd_document_layout_state`.
///
/// # Safety
///
/// As for `rmd_document_layout_is_height_estimated`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_awaits_heights_for_width(
    layout: Option<&RmdDocumentLayout>,
    out_awaits_heights: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    read(
        Function::DocumentLayoutAwaitsHeightsForWidth,
        layout,
        out_awaits_heights,
        false,
        |state| state.layout.awaits_heights_for_width(),
    )
}

/// Takes the next job, which the host runs on any thread with `rmd_layout_job_run`.
///
/// With `is_first_screen`, it is the job that lays out the first screen ahead of the rest. A host
/// asks for it right after `rmd_document_layout_apply` and `rmd_document_layout_layout_visible`.
/// Otherwise the job has the blocks that wait, those near the visible area first. The host runs one
/// of these at a time and installs its results before it takes the next one.
///
/// The blocks of a job no longer wait for one. `should_continue` therefore stops the job only once
/// the `generation` of the document has changed. The document then drops the results, and its
/// blocks wait again.
///
/// On `RMD_OK`, `*out_job` holds a job that the caller owns and frees with `rmd_layout_job_free`, or
/// null when there is none to run. The call returns the same statuses as
/// `rmd_document_layout_state`, and any other status than `RMD_OK` leaves `*out_job` null.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_job` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_take_job(
    layout: Option<&RmdDocumentLayout>,
    is_first_screen: bool,
    out_job: Option<&mut MaybeUninit<*mut RmdLayoutJob>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_job = clear(out_job, ptr::null_mut());
        let (Some(layout), Some(out_job)) = (layout, out_job) else {
            return RMD_INVALID_ARGUMENT;
        };
        let job = layout.change(Function::DocumentLayoutTakeJob, |state| {
            state.selection.take_if(|selection| selection.has_ended());
            let job = state.with_platform(|layout, platform| {
                if is_first_screen {
                    layout.take_first_screen_job(platform)
                } else {
                    layout.take_job(platform)
                }
            })?;
            let style = Arc::clone(&job.blocks().first()?.style);
            let style = RmdDocumentStyle::find(&state.styles, &style)?.clone();
            let selection = state.selection.clone();
            let drawn_by_app = state.drawn_by_app;
            Some(RmdLayoutJob::new(
                job,
                style,
                is_first_screen,
                drawn_by_app,
                selection,
            ))
        });
        match job {
            Ok(job) => {
                *out_job = job.map_or(ptr::null_mut(), |job| Box::into_raw(Box::new(job)));
                RMD_OK
            }
            Err(status) => status,
        }
    })
}

/// Puts the results of a job in place, unless the document changed its generation since it gave the
/// job.
///
/// The host installs the results of the first screen at the start of a frame, and calls
/// `rmd_document_layout_did_show_first_screen` at the start of the next one. A job has no results
/// left after `RMD_OK`, and the host frees it. After `RMD_RECURSIVE_CALL`, the job still has them,
/// and the host calls again once the other call has returned.
///
/// The call returns the same statuses as `rmd_document_layout_apply`.
///
/// # Safety
///
/// As for `rmd_document_layout_apply`. `job` is null or a job that this document gave and that no
/// other call uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_install(
    layout: Option<&RmdDocumentLayout>,
    job: Option<&mut RmdLayoutJob>,
    out_change: Option<&mut MaybeUninit<RmdDocumentLayoutChange>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_change = clear(out_change, RmdDocumentLayoutChange::from(NO_CHANGE));
        let (Some(layout), Some(job), Some(out_change)) = (layout, job, out_change) else {
            return RMD_INVALID_ARGUMENT;
        };
        let change = layout.change(Function::DocumentLayoutInstall, |state| {
            let (results, generation) = (job.take_results(), job.generation());
            let change = state.with_platform(|layout, platform| {
                if job.is_first_screen() {
                    layout.install_first_screen(results, generation, platform)
                } else {
                    layout.install(results, generation, platform)
                }
            });
            state.styles.retain(|style| !style.is_unused());
            change
        });
        write_change(change, out_change)
    })
}

/// Records that a frame has shown the first screen that a job of a generation laid out.
///
/// The call returns the same statuses as `rmd_document_layout_wait_for_edit`.
///
/// # Safety
///
/// As for `rmd_document_layout_wait_for_edit`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_did_show_first_screen(
    layout: Option<&RmdDocumentLayout>,
    generation: u64,
) -> RmdStatus {
    record(
        Function::DocumentLayoutDidShowFirstScreen,
        layout,
        |state| state.layout.did_show_first_screen(generation),
    )
}

/// Lets go of the lines of the text to free their memory while no view shows the document.
///
/// The document keeps its height and every place. The host gets the objects of the lines from
/// `rmd_document_layout_take_dropped`, and the fragments then have a null object. The document also
/// lets go of the lines that later jobs bring. This ends with the next
/// `rmd_document_layout_layout_visible`, which brings back the lines between its heights at once, and
/// with `rmd_document_layout_restore_lines`. Jobs then lay out the rest.
///
/// The lines of an element with more than 2,048 UTF-16 code units and of a table with many columns
/// stay, because a frame would take too long to lay them out again. So do those of a block that waits
/// for another layout and of a block that holds a part of the selection from
/// `rmd_document_layout_set_visible_area`.
///
/// The call returns the same statuses as `rmd_document_layout_wait_for_edit`.
///
/// # Safety
///
/// As for `rmd_document_layout_wait_for_edit`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_discard_lines(
    layout: Option<&RmdDocumentLayout>,
) -> RmdStatus {
    record(Function::DocumentLayoutDiscardLines, layout, |state| {
        state.layout.discard_lines();
    })
}

/// Lets the text whose lines `rmd_document_layout_discard_lines` took wait for a job, before a view
/// shows it again.
///
/// The call returns the same statuses as `rmd_document_layout_wait_for_edit`.
///
/// # Safety
///
/// As for `rmd_document_layout_wait_for_edit`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_restore_lines(
    layout: Option<&RmdDocumentLayout>,
) -> RmdStatus {
    record(Function::DocumentLayoutRestoreLines, layout, |state| {
        state.layout.restore_lines();
    })
}

/// Takes what the document no longer shows, which the host frees on another thread.
///
/// On `RMD_OK`, `*out_dropped` holds what the caller owns and frees with
/// `rmd_dropped_layouts_free`, or null when there is nothing. `*out_byte_count` is the sum of the
/// bytes that `make_fragment` gave for the objects in it, and about how many bytes the elements
/// that no fragment shows take. The call returns the same statuses as `rmd_document_layout_state`,
/// and any other status than `RMD_OK` leaves both outputs empty.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses. The
/// outputs are null or point to aligned storage for their types, which may be uninitialized and
/// does not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_take_dropped(
    layout: Option<&RmdDocumentLayout>,
    out_dropped: Option<&mut MaybeUninit<*mut RmdDroppedLayouts>>,
    out_byte_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_dropped = clear(out_dropped, ptr::null_mut());
        let out_byte_count = clear(out_byte_count, 0);
        let (Some(layout), Some(out_dropped), Some(out_byte_count)) =
            (layout, out_dropped, out_byte_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let dropped = layout.change(Function::DocumentLayoutTakeDropped, |state| {
            state.layout.take_dropped()
        });
        match dropped {
            Ok(dropped) => {
                if !dropped.is_empty() {
                    *out_byte_count = dropped_byte_count(&dropped);
                    *out_dropped = Box::into_raw(Box::new(RmdDroppedLayouts { dropped }));
                }
                RMD_OK
            }
            Err(status) => status,
        }
    })
}

/// Lets go of the next piece of what a document dropped, which is a fragment, a block with its
/// fragments or what a job made of a block.
///
/// A host calls it until `*out_is_empty` is true, and can stop in between while other work needs
/// the processor. `*out_byte_count` is the share of the piece in the byte count of
/// `rmd_document_layout_take_dropped`. The call releases an object only if nothing else has it,
/// such as a store, another document or what that one dropped. A null argument returns
/// `RMD_INVALID_ARGUMENT`. A panic returns `RMD_PANIC` and can leave the objects released. Every
/// other status than `RMD_OK` leaves the outputs at 0 and false. The call may run on any thread,
/// and calls `release` there.
///
/// # Safety
///
/// `dropped` is null or what `rmd_document_layout_take_dropped` gave and that nothing else uses.
/// The outputs are null or point to aligned storage for their types, which may be uninitialized and
/// does not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_dropped_layouts_release_next(
    dropped: Option<&mut RmdDroppedLayouts>,
    out_byte_count: Option<&mut MaybeUninit<usize>>,
    out_is_empty: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_byte_count = clear(out_byte_count, 0);
        let out_is_empty = clear(out_is_empty, false);
        let (Some(dropped), Some(out_byte_count), Some(out_is_empty)) =
            (dropped, out_byte_count, out_is_empty)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::DroppedLayoutsReleaseNext);
        let next = dropped.dropped.take_next();
        let byte_count = dropped_byte_count(&next);
        drop(next);
        *out_byte_count = byte_count;
        *out_is_empty = dropped.dropped.is_empty();
        RMD_OK
    })
}

/// Frees what a document dropped and sets the caller's pointer to null.
///
/// A null `dropped` returns `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and
/// returns `RMD_OK`. If freeing it panics, the call returns `RMD_PANIC` and the pointer is null
/// anyway. The call may run on any thread, and calls `release` there.
///
/// # Safety
///
/// `dropped` is null or points to a null pointer or to what `rmd_document_layout_take_dropped` gave
/// and that nothing else frees or uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_dropped_layouts_free(
    dropped: Option<&mut *mut RmdDroppedLayouts>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = dropped else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library
            // and that nothing else frees or uses it. The caller's pointer is already null.
            let dropped = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::DroppedLayoutsFree);
            drop(dropped);
        }
        RMD_OK
    })
}

/// Creates a store without layouts.
///
/// On `RMD_OK`, `*out_recent` holds a store that the caller owns and frees with
/// `rmd_recent_layouts_free`. A null `out_recent` returns `RMD_INVALID_ARGUMENT`. A panic leaves
/// `*out_recent` null.
///
/// # Safety
///
/// `out_recent` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_recent_layouts_create(
    out_recent: Option<&mut MaybeUninit<*mut RmdRecentLayouts>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(out_recent) = clear(out_recent, ptr::null_mut()) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::RecentLayoutsCreate);
        *out_recent = Box::into_raw(Box::new(RmdRecentLayouts {
            layouts: RefCell::default(),
        }));
        RMD_OK
    })
}

/// Adds the layouts of another store to a store, which then share them.
///
/// The call returns `RMD_INVALID_ARGUMENT` when an argument is null and when both are the same
/// store, and `RMD_RECURSIVE_CALL` while another call uses one of them. A panic can leave a part of
/// the layouts out.
///
/// # Safety
///
/// `recent` and `other` are null or stores from `rmd_recent_layouts_create` that no other thread
/// uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_recent_layouts_add(
    recent: Option<&RmdRecentLayouts>,
    other: Option<&RmdRecentLayouts>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let (Some(recent), Some(other)) = (recent, other) else {
            return RMD_INVALID_ARGUMENT;
        };
        if ptr::eq(recent, other) {
            return RMD_INVALID_ARGUMENT;
        }
        let layouts = (recent.layouts.try_borrow_mut(), other.layouts.try_borrow());
        let (Ok(mut recent), Ok(other)) = layouts else {
            return RMD_RECURSIVE_CALL;
        };
        panic_if_selected(Function::RecentLayoutsAdd);
        recent.add(&other);
        RMD_OK
    })
}

/// Adds the blocks of a document that show their latest text to a store, for other documents with
/// the same text.
///
/// A host does so with a document that it laid out ahead, once no block waits any more.
/// `*out_byte_count` is the sum of the bytes that `make_fragment` gave for the objects of the
/// document.
///
/// The call returns `RMD_INVALID_ARGUMENT` when an argument is null, `RMD_RECURSIVE_CALL` during
/// another call on the document or the store, and `RMD_POISONED` after a panic of the document.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create`, and `recent` is null or a store
/// from `rmd_recent_layouts_create`, and no other thread uses either. `out_byte_count` is null or
/// points to aligned storage for a `size_t`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_share_blocks(
    layout: Option<&RmdDocumentLayout>,
    recent: Option<&RmdRecentLayouts>,
    out_byte_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_byte_count = clear(out_byte_count, 0);
        let (Some(layout), Some(recent), Some(out_byte_count)) = (layout, recent, out_byte_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let Ok(mut recent) = recent.layouts.try_borrow_mut() else {
            return RMD_RECURSIVE_CALL;
        };
        let byte_count = layout.ask(Function::DocumentLayoutShareBlocks, |state| {
            let mut platform = state.platform();
            let mut layouts = ElementLayouts::new(&mut platform);
            state.layout.share_blocks(&mut recent, &mut layouts);
            let fragments = state.layout.fragments(EVERY_HEIGHT);
            byte_count(fragments.filter_map(|place| place.fragment.value.as_ref()))
        });
        write(byte_count, out_byte_count)
    })
}

/// Frees a store and sets the caller's pointer to null.
///
/// The documents keep the layouts that they show. A null `recent` returns `RMD_INVALID_ARGUMENT`,
/// and a pointer to a null pointer does nothing and returns `RMD_OK`. During a call that uses the
/// store, it returns `RMD_RECURSIVE_CALL` and leaves the store and the pointer as they are. A call
/// on the store from `release` returns that too. If freeing it panics, the call returns `RMD_PANIC`
/// and the pointer is null anyway. The call may run on any thread, and calls `release` there.
///
/// # Safety
///
/// `recent` is null or points to a null pointer or to a store from `rmd_recent_layouts_create` that
/// no other thread uses and nothing else frees.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_recent_layouts_free(
    recent: Option<&mut *mut RmdRecentLayouts>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = recent else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that the pointer is null or from this library and that
        // nothing has freed the store. A call that runs now has only a shared reference too.
        let shared = unsafe { slot.as_ref() };
        if shared.is_some_and(|recent| recent.layouts.try_borrow_mut().is_err()) {
            return RMD_RECURSIVE_CALL;
        }
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            let _freed = FreedStore(raw);
            panic_if_selected(Function::RecentLayoutsFree);
        }
        RMD_OK
    })
}

/// The heights that hold every fragment of a document.
const EVERY_HEIGHT: Range<f64> = f64::NEG_INFINITY..f64::INFINITY;

const NO_CHANGE: DocumentLayoutChange = DocumentLayoutChange {
    anchor_shift: None,
    earlier_height: None,
};

impl RmdDocumentLayout {
    /// Returns whether a call on the document runs now.
    fn is_used(&self) -> bool {
        self.state.try_borrow_mut().is_err()
    }

    /// Runs work that reads the document and asks the host, unless a call runs or an earlier one
    /// panicked.
    ///
    /// No other call can run inside it, because that one could ask the host too. The host would
    /// then give other fonts while this call still reads the earlier ones. The document is poisoned
    /// if the work panics.
    fn ask<T>(&self, function: Function, work: impl FnOnce(&State) -> T) -> Result<T, RmdStatus> {
        self.change(function, |state| work(state))
    }

    /// Runs work that changes the document, unless a call runs or an earlier one panicked.
    ///
    /// The document is poisoned if the work panics.
    fn change<T>(
        &self,
        function: Function,
        work: impl FnOnce(&mut State) -> T,
    ) -> Result<T, RmdStatus> {
        if self.is_poisoned.get() {
            return Err(RMD_POISONED);
        }
        let Ok(mut state) = self.state.try_borrow_mut() else {
            return Err(RMD_RECURSIVE_CALL);
        };
        self.catch(function, || work(&mut state))
    }

    /// Runs work that only reads the document, unless a call runs or an earlier one panicked.
    ///
    /// The document is poisoned if the work panics.
    fn read<T>(&self, function: Function, work: impl FnOnce(&State) -> T) -> Result<T, RmdStatus> {
        if self.is_poisoned.get() {
            return Err(RMD_POISONED);
        }
        let Ok(state) = self.state.try_borrow() else {
            return Err(RMD_RECURSIVE_CALL);
        };
        self.catch(function, || work(&state))
    }

    /// Runs work of another module that only reads the layout, as [`read`](Self::read) does.
    pub(super) fn read_layout<T>(
        &self,
        function: Function,
        work: impl FnOnce(&DocumentLayout<Fragment>) -> T,
    ) -> Result<T, RmdStatus> {
        self.read(function, |state| work(&state.layout))
    }

    fn catch<T>(&self, function: Function, work: impl FnOnce() -> T) -> Result<T, RmdStatus> {
        let result = panic::catch_unwind(AssertUnwindSafe(|| {
            panic_if_selected(function);
            work()
        }));
        result.map_err(|payload| {
            self.is_poisoned.set(true);
            discard(payload);
            RMD_PANIC
        })
    }
}

/// A document that `rmd_document_layout_free` frees when this is dropped.
struct FreedLayout(*mut RmdDocumentLayout);

impl Drop for FreedLayout {
    fn drop(&mut self) {
        // SAFETY: The pointer came from `Box::into_raw`, and only this value frees it.
        let layout = unsafe { &*self.0 };
        if let Ok(mut state) = layout.state.try_borrow_mut() {
            // SAFETY: Nothing reads the state again, because a call from a release callback finds
            // it in use and the document is gone after that.
            let state = unsafe { ManuallyDrop::take(&mut state) };
            drop(state.layout);
            drop(state.context);
        }
        // SAFETY: As above, and every callback has returned.
        drop(unsafe { Box::from_raw(self.0) });
    }
}

/// A store that `rmd_recent_layouts_free` frees when this is dropped.
struct FreedStore(*mut RmdRecentLayouts);

impl Drop for FreedStore {
    fn drop(&mut self) {
        // SAFETY: The pointer came from `Box::into_raw`, and only this value frees it.
        let store = unsafe { &*self.0 };
        if let Ok(mut layouts) = store.layouts.try_borrow_mut() {
            drop(mem::take(&mut *layouts));
        }
        // SAFETY: As above, and every callback has returned.
        drop(unsafe { Box::from_raw(self.0) });
    }
}

/// Returns about how many bytes the objects and the other elements in `dropped` take.
fn dropped_byte_count(dropped: &Dropped<Fragment>) -> usize {
    let objects = byte_count(
        dropped
            .fragments()
            .filter_map(|fragment| fragment.value.as_ref()),
    );
    objects.saturating_add(dropped.text_byte_count())
}

/// Returns the sum of the bytes that the host gave for the objects of some fragments.
fn byte_count<'a>(fragments: impl Iterator<Item = &'a Fragment>) -> usize {
    let counts = fragments.map(Fragment::byte_count);
    counts.fold(0, usize::saturating_add)
}

impl State {
    fn platform(&self) -> Platform<'_> {
        Platform::of_document(self.functions, &self.styles, self.drawn_by_app)
    }

    /// Runs work that changes the layout and asks the host.
    fn with_platform<T>(
        &mut self,
        work: impl FnOnce(&mut DocumentLayout<Fragment>, &mut ElementLayouts<'_, Platform<'_>>) -> T,
    ) -> T {
        let mut platform = Platform::of_document(self.functions, &self.styles, self.drawn_by_app)
            .with_selection(self.selection.clone());
        work(&mut self.layout, &mut ElementLayouts::new(&mut platform))
    }

    fn state(&self) -> RmdDocumentLayoutState {
        let layout = &self.layout;
        let (reset_count, last_reset_removed_anchor) = layout.resets();
        RmdDocumentLayoutState {
            width: layout.width(),
            height: layout.height(),
            anchor: layout.anchor(),
            pixel_origin: layout.pixel_origin(),
            generation: layout.generation(),
            revision: layout.revision(),
            update_count: layout.update_count(),
            reset_count,
            last_reset_removed_anchor,
            waits_for_text: layout.waits_for_text(),
            has_waiting_blocks: layout.has_waiting_blocks(),
            needs_job: layout.needs_job(),
            needs_first_layout: layout.needs_first_layout(),
            goes_on_from_top: layout.goes_on_from_top(),
            waits_for_first_screen: layout.waits_for_first_screen(),
            keeps_heights_off_screen: layout.keeps_heights_off_screen(),
            has_events: layout.has_events() || !self.events.is_empty(),
            has_dropped: layout.has_dropped(),
        }
    }
}

/// Runs an export that changes the document, and writes what that changed for the views.
fn change(
    function: Function,
    layout: Option<&RmdDocumentLayout>,
    out_change: Option<&mut MaybeUninit<RmdDocumentLayoutChange>>,
    work: impl FnOnce(
        &mut DocumentLayout<Fragment>,
        &mut ElementLayouts<'_, Platform<'_>>,
    ) -> DocumentLayoutChange,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_change = clear(out_change, RmdDocumentLayoutChange::from(NO_CHANGE));
        let (Some(layout), Some(out_change)) = (layout, out_change) else {
            return RMD_INVALID_ARGUMENT;
        };
        let change = layout.change(function, |state| state.with_platform(work));
        write_change(change, out_change)
    })
}

/// Runs an export that records something and changes nothing for the views.
fn record(
    function: Function,
    layout: Option<&RmdDocumentLayout>,
    work: impl FnOnce(&mut State),
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(layout) = layout else {
            return RMD_INVALID_ARGUMENT;
        };
        layout.change(function, work).err().unwrap_or(RMD_OK)
    })
}

/// Runs an export that reads the document, and writes its result.
fn read<T>(
    function: Function,
    layout: Option<&RmdDocumentLayout>,
    out: Option<&mut MaybeUninit<T>>,
    empty: T,
    work: impl FnOnce(&State) -> T,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out = clear(out, empty);
        let (Some(layout), Some(out)) = (layout, out) else {
            return RMD_INVALID_ARGUMENT;
        };
        write(layout.read(function, work), out)
    })
}

/// Writes the result of a call to its output, or returns the status of one that failed.
pub(super) fn write<T>(result: Result<T, RmdStatus>, out: &mut T) -> RmdStatus {
    match result {
        Ok(value) => {
            *out = value;
            RMD_OK
        }
        Err(status) => status,
    }
}

fn write_change(
    change: Result<DocumentLayoutChange, RmdStatus>,
    out_change: &mut RmdDocumentLayoutChange,
) -> RmdStatus {
    write(change.map(RmdDocumentLayoutChange::from), out_change)
}

const fn kept_fragments(kept: RmdKeptFragments) -> Option<KeptFragments> {
    match kept {
        RMD_KEPT_FRAGMENTS_ALL => Some(KeptFragments::All),
        RMD_KEPT_FRAGMENTS_SELECTED_OR_LONG => Some(KeptFragments::SelectedOrLong),
        RMD_KEPT_FRAGMENTS_NONE => Some(KeptFragments::None),
        _ => None,
    }
}

impl From<DocumentLayoutChange> for RmdDocumentLayoutChange {
    fn from(change: DocumentLayoutChange) -> Self {
        Self {
            anchor_shift: change.anchor_shift.unwrap_or(f64::NAN),
            earlier_height: change.earlier_height.unwrap_or(f64::NAN),
        }
    }
}

impl From<RmdFragmentId> for FragmentId {
    fn from(id: RmdFragmentId) -> Self {
        Self {
            block: id.block,
            version: id.version,
            element: id.element,
        }
    }
}

impl From<FragmentId> for RmdFragmentId {
    fn from(id: FragmentId) -> Self {
        Self {
            block: id.block,
            version: id.version,
            element: id.element,
        }
    }
}
