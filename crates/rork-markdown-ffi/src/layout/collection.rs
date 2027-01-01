//! The exports that place the items of a scrolling collection and keep the reader's place in it.

mod copy;
mod selection;

use std::cell::{Cell, RefCell};
use std::mem::{self, MaybeUninit};
use std::panic::{self, AssertUnwindSafe};
use std::ptr;

use rork_markdown_layout::collection::{
    CollectionLayout, CollectionLayoutChange, CollectionUpdate, ContentChange, Extent,
    HorizontalAlignment, Item, ItemPlace, ItemSize, Margins, PlaceInView, ScrollPosition, Section,
    SectionPlace, TextInView, Viewport,
};

use super::document::places::write_all;
use super::document::write;
use super::end_follower::RmdEndDistance;
use super::{outputs, values};
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RMD_POISONED, RMD_RECURSIVE_CALL, RmdStatus,
    clear, discard, guarded, panic_if_selected,
};

pub use copy::{
    RMD_EXPORT_HTML, RMD_EXPORT_MARKDOWN, RMD_EXPORT_PLAIN_TEXT, RmdCopiedItems, RmdExportFormat,
    rmd_copied_items_create, rmd_copied_items_export, rmd_copied_items_free,
    rmd_copied_items_has_text, rmd_copied_items_push_document, rmd_copied_items_push_view,
};
pub use selection::{
    RMD_ITEM_POSITION_END, RMD_ITEM_POSITION_START, RMD_ITEM_POSITION_TEXT, RmdCollectionPosition,
    RmdCollectionSelection, RmdDocumentPosition, RmdDocumentSelection, RmdItemPositionKind,
    RmdSelectedItem, rmd_collection_layout_end_selection, rmd_collection_layout_keep_selection,
    rmd_collection_layout_position_order, rmd_collection_layout_select,
    rmd_collection_layout_select_all, rmd_collection_layout_selected_items,
    rmd_collection_layout_selection, rmd_collection_layout_selection_in_item,
};

/// The items of a scroll view with their places, and the place of its reader.
///
/// An item can be a document or a view of the app. The layout knows only its id, its size and the
/// space around it. Neighboring items form a section, whose box the app can draw a background in.
/// Create a layout with `rmd_collection_layout_create` and free it with
/// `rmd_collection_layout_free`. Its calls may run on any thread, but only one at a time.
#[derive(Debug)]
pub struct RmdCollectionLayout {
    layout: RefCell<CollectionLayout>,
    is_poisoned: Cell<bool>,
}

/// The space in points around a section or an item.
///
/// The leading edge is the left one, or the right one in a view that goes from right to left. A
/// margin that is not a finite number from 0 on counts as 0.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RmdMargins {
    /// The space above.
    pub top: f64,
    /// The space at the leading edge.
    pub leading: f64,
    /// The space below.
    pub bottom: f64,
    /// The space at the trailing edge.
    pub trailing: f64,
}

/// The side of the view where a section lies that is narrower than the view.
pub type RmdHorizontalAlignment = u8;

/// The section lies at the leading edge.
pub const RMD_HORIZONTAL_ALIGNMENT_LEADING: RmdHorizontalAlignment = 0_u8;

/// The section lies in the middle.
pub const RMD_HORIZONTAL_ALIGNMENT_CENTER: RmdHorizontalAlignment = 1_u8;

/// The section lies at the trailing edge.
pub const RMD_HORIZONTAL_ALIGNMENT_TRAILING: RmdHorizontalAlignment = 2_u8;

/// A run of neighboring items in one box, such as a text on its background with a picture above it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RmdSection {
    /// The id, which no other section of the collection has.
    pub id: u64,
    /// The space between the box and its neighbors, and between the box and the edges of the view.
    ///
    /// A large margin on the side away from the box limits its width. That limit follows the view
    /// when it turns, so the same sections do at every width.
    pub margins: RmdMargins,
    /// The largest width of the box in points, or infinity for all the width between the margins.
    ///
    /// It keeps the lines short in a wide view, where the margins leave too much. A negative number and
    /// NaN count as infinity.
    pub maximum_width: f64,
    /// The number of items.
    pub item_count: usize,
    /// The side of the view where the box lies when it is narrower than the space between the
    /// margins.
    pub alignment: RmdHorizontalAlignment,
    /// Whether the box is only as wide as its widest item.
    ///
    /// An item that fills its width makes the box as wide as it can be. The box keeps its width when
    /// an item gets taller. A word that moves from the longest line to the next one makes the text
    /// narrower, and the next line can soon be as long. Text that gets narrower on the lines that it
    /// has takes the box with it, as it does when its markup closes.
    pub hugs_content: bool,
}

/// An item, by what the layout needs to know of it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RmdItem {
    /// The id, which no other item of the collection has.
    pub id: u64,
    /// The space between the item and the items above and below it or the edges of the box.
    pub margins: RmdMargins,
    /// The height in points until `rmd_collection_layout_set_sizes` gives another one.
    ///
    /// A height that is not a finite number from 0 on counts as 0.
    pub estimated_height: f64,
}

/// A new size of an item.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RmdItemSize {
    /// The id of the item.
    pub id: u64,
    /// The height in points without the margins.
    pub height: f64,
    /// How far the content at the reader's place moved down in the item, in points.
    ///
    /// A document reports it as the `anchor_shift` of its change.
    pub content_shift: f64,
    /// The left edge of the part that the content takes, in points from the left edge of the width
    /// that it was laid out at.
    ///
    /// A text reports the space that its lines take, starting at the leading edge of each
    /// paragraph.
    pub extent_left: f64,
    /// The right edge of that part.
    pub extent_right: f64,
    /// Whether nothing tells where the content went, as in a view of the app or after another
    /// document took the place of the earlier one.
    ///
    /// The same part of the height then stays above the reader's place, a box that hugs its content
    /// keeps no earlier width, and `content_shift` does not count.
    pub is_scaled: bool,
    /// Whether the content takes the whole width or does not tell where it reaches.
    ///
    /// `extent_left` and `extent_right` do not count then. Only a section that hugs its content
    /// needs them. Edges that are not finite numbers in their order count as the whole width.
    pub fills_width: bool,
    /// Whether the height can still change without new content, as in a document that waits for its
    /// lines at another width.
    pub is_estimated: bool,
}

/// The part of a scroll view that shows the content, in points.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RmdViewport {
    /// The width that the sections and their margins share.
    pub width: f64,
    /// The height of the scroll view.
    pub height: f64,
    /// How much of its top a bar covers. The reader reads from the lower edge of the bar.
    pub top_inset: f64,
    /// How much of its bottom a bar or the keyboard covers.
    pub bottom_inset: f64,
    /// Whether the leading edge is the right one.
    pub is_right_to_left: bool,
}

/// Where an item lies in points, without its margins.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RmdItemPlace {
    /// The id of the item.
    pub id: u64,
    /// The number of items above this one.
    pub index: usize,
    /// The id of its section.
    pub section_id: u64,
    /// The distance from the left edge of the view.
    pub left: f64,
    /// The distance from the top of the content.
    pub top: f64,
    /// The width that the box of the section leaves the item.
    pub width: f64,
    /// The height.
    pub height: f64,
    /// The height from the top that shows, which is less than `height` while the item opens, closes or
    /// gets higher, and more while it gets lower.
    pub shown_height: f64,
    /// The distance of the content from the left edge of the view.
    ///
    /// It differs from `left` in a box that is narrower than it can be. The part that the content
    /// takes then lies between the edges of the item.
    pub content_left: f64,
    /// The width to lay out the content at, which is the largest one that the item can have.
    pub content_width: f64,
    /// How far to the right of its place the item shows, or to the left if it is less than 0, while it
    /// moves there.
    pub translation_x: f64,
    /// How far below its place the item shows, or above it if it is less than 0, while it moves there.
    pub translation_y: f64,
    /// How opaque the item is, from 0 to 1. It is less than 1 while all of its section comes or goes.
    pub opacity: f64,
    /// Whether the height is an estimate, as before the item gets its first size.
    pub is_estimated: bool,
}

/// How a collection takes other sections or sizes.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RmdCollectionUpdate {
    /// The id of the item that stays where the reader sees it, such as the title of a row that opens.
    pub anchor: u64,
    /// Whether the update names an item that stays. Otherwise, the item of an earlier update stays as
    /// long as the collection moves. If there is none, or if the collection does not have the item
    /// before and after, the text at the reader's place stays. If that text moves to another place
    /// among the items, the closest item that does not stays instead. An item that came with other
    /// sizes stays only until the next update of the sections.
    pub has_anchor: bool,
    /// Whether the reader follows the end of the content, and stays there when the text at their place
    /// moves to another place among the items.
    pub follows_end: bool,
    /// Whether the items take their new places and heights over some frames.
    ///
    /// New items open, items that are gone close, and all others go from where they were to their new
    /// places. What is outside the view before and after is there at once, and so is everything if none
    /// of the earlier items is left. Items that move already go on in any case.
    ///
    /// The items below one with another size follow it to their new places.
    pub is_animated: bool,
}

impl From<RmdCollectionUpdate> for CollectionUpdate {
    fn from(update: RmdCollectionUpdate) -> Self {
        Self {
            anchor: update.has_anchor.then_some(update.anchor),
            follows_end: update.follows_end,
            is_animated: update.is_animated,
        }
    }
}

/// Where the box of a section shows, in points, which is on the way to its place while it moves.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RmdSectionPlace {
    /// The id of the section.
    pub id: u64,
    /// The number of sections above this one.
    pub index: usize,
    /// The index of its first item.
    pub first_item: usize,
    /// The number of its items.
    pub item_count: usize,
    /// The distance from the left edge of the view.
    pub left: f64,
    /// The distance from the top of the content.
    pub top: f64,
    /// The width.
    pub width: f64,
    /// The height with the margins of the items.
    pub height: f64,
    /// How opaque the box is, from 0 to 1. It is less than 1 while all of the section comes or goes.
    pub opacity: f64,
}

/// Where the content lies in the scroll view at one moment, as distances in points from the top edge
/// of the view.
///
/// A host gets it from `rmd_collection_layout_place_in_view` before the scroll view gets another
/// size, and `rmd_collection_layout_distance_moved_since` takes it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RmdPlaceInView {
    /// The top of the content.
    pub content_top: f64,
    /// The end of the content.
    pub content_end: f64,
    /// The text at the reader's place, or 0 without one.
    ///
    /// It lies at the top inset, or below it while an end of the content keeps the view from
    /// scrolling that far.
    pub text: f64,
    /// The id of the item that holds the text or lies below it, or 0 without a text.
    pub item: u64,
    /// Whether the reader's place is a text, which it is not without items.
    pub has_text: bool,
    /// Whether all of the content fits between the insets.
    pub shows_all: bool,
}

const NO_PLACE_IN_VIEW: RmdPlaceInView = RmdPlaceInView {
    content_top: 0.0,
    content_end: 0.0,
    text: 0.0,
    item: 0,
    has_text: false,
    shows_all: false,
};

/// What a call changed for the scroll view, which has to follow the content in the same frame.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RmdCollectionLayoutChange {
    /// How far in points the offset has to move, so that the reader sees the same content.
    pub offset_shift: f64,
    /// The offset at the reader's place after the call.
    pub offset: f64,
    /// The height of the content after the call, without the insets.
    pub height: f64,
    /// Whether the call changed the height of the content.
    pub changes_height: bool,
}

/// Where in the scroll view a scroll to an item puts it, together with its margins.
pub type RmdScrollPosition = u8;

/// The top of the item is at the top of the part that no bar covers.
pub const RMD_SCROLL_POSITION_TOP: RmdScrollPosition = 0_u8;

/// The middle of the item is in the middle of the part that no bar covers.
pub const RMD_SCROLL_POSITION_CENTER: RmdScrollPosition = 1_u8;

/// The bottom of the item is at the bottom of the part that no bar covers.
pub const RMD_SCROLL_POSITION_BOTTOM: RmdScrollPosition = 2_u8;

const NO_CHANGE: RmdCollectionLayoutChange = RmdCollectionLayoutChange {
    offset_shift: 0.0,
    offset: 0.0,
    height: 0.0,
    changes_height: false,
};

/// Creates a layout without items, whose reader starts at the top of the first ones.
///
/// On `RMD_OK`, `*out_layout` holds a layout that the caller owns and frees with
/// `rmd_collection_layout_free`. The call returns `RMD_INVALID_ARGUMENT` when `out_layout` is null.
/// Any other status than `RMD_OK` leaves `*out_layout` null.
///
/// # Safety
///
/// `out_layout` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_create(
    out_layout: Option<&mut MaybeUninit<*mut RmdCollectionLayout>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(out_layout) = clear(out_layout, ptr::null_mut()) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::CollectionLayoutCreate);
        *out_layout = Box::into_raw(Box::new(RmdCollectionLayout {
            layout: RefCell::new(CollectionLayout::new()),
            is_poisoned: Cell::new(false),
        }));
        RMD_OK
    })
}

/// Frees a layout and sets the caller's pointer to null.
///
/// A null `layout` returns `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and
/// returns `RMD_OK`. If freeing it panics, the call returns `RMD_PANIC` and the pointer is null
/// anyway.
///
/// # Safety
///
/// `layout` is null or points to a null pointer or to a layout from `rmd_collection_layout_create`
/// that no other thread uses and nothing else frees.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_free(
    layout: Option<&mut *mut RmdCollectionLayout>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = layout else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that the pointer is from this library and that nothing
            // else uses or frees the layout.
            let _freed = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::CollectionLayoutFree);
        }
        RMD_OK
    })
}

/// Takes the sections with their items in their order.
///
/// `items` holds the items of the first section, then those of the second one, and so on. Items that
/// the collection had before keep their sizes, also in another section. A section without items takes
/// no space. A section whose id comes again is left out with its items, and so is an item whose id
/// comes again. If the item at the reader's place is gone, the reader goes on with the next one that
/// is still there, or at the end of the content without one.
///
/// If `update` is animated, new items open, others close and the rest moves to new places. An item that
/// closes stays below the closest item above it that keeps its place in the order, and opens again from
/// where it is if it comes back meanwhile. The host then calls
/// `rmd_collection_layout_advance_animation` in each frame until `rmd_collection_layout_is_animating`
/// gives false.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` or `out_change` is null, when `sections` or
/// `items` is null with a nonzero count, when the sections together have another number of items than
/// `item_count`, and when an alignment is not an `RmdHorizontalAlignment`. It returns `RMD_POISONED`
/// after a panic. Any other status than `RMD_OK` changes nothing and leaves zeros in `*out_change`.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `sections` points to `section_count` readable sections and `items` to `item_count` readable
/// items, unless their count is 0. `out_change` is null or points to aligned storage for a change,
/// which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_set_sections(
    layout: Option<&RmdCollectionLayout>,
    sections: *const RmdSection,
    section_count: usize,
    items: *const RmdItem,
    item_count: usize,
    update: RmdCollectionUpdate,
    out_change: Option<&mut MaybeUninit<RmdCollectionLayoutChange>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `sections` points to `section_count` readable values that
    // nothing changes during the call, unless the count is 0.
    let sections = unsafe { values(sections, section_count) };
    // SAFETY: The same holds for `items` and `item_count`.
    let items = unsafe { values(items, item_count) };
    guarded(RMD_PANIC, || {
        let out_change = clear(out_change, NO_CHANGE);
        let (Some(sections), Some(items)) = (sections, items) else {
            return RMD_INVALID_ARGUMENT;
        };
        let items: Vec<Item> = items.iter().map(Item::from).collect();
        let Some(sections) = sections_of(sections, &items) else {
            return RMD_INVALID_ARGUMENT;
        };
        change(
            Function::CollectionLayoutSetSections,
            layout,
            out_change,
            |layout| layout.update_sections(sections, update.into()),
        )
    })
}

/// Gives whether an item opens, closes, moves or changes its height, so that the host has to advance
/// the animation in the next frame.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` or `out_is_animating` is null and
/// `RMD_POISONED` after a panic. Any other status than `RMD_OK` leaves `*out_is_animating` false.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `out_is_animating` is null or points to storage for a `bool`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_is_animating(
    layout: Option<&RmdCollectionLayout>,
    out_is_animating: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    read(
        Function::CollectionLayoutIsAnimating,
        layout,
        out_is_animating,
        false,
        CollectionLayout::is_animating,
    )
}

/// Moves on the items that open, close, move or change their heights, and gives what that changed.
///
/// The item that the latest `rmd_collection_layout_set_sections` named stays where the reader sees it,
/// or else the text at the reader's place. If the item at that place closes, the reader ends at the item
/// above it. `seconds` is the time since the frame of the previous call.
///
/// The call returns the same statuses as `rmd_collection_layout_set_viewport`, and also
/// `RMD_INVALID_ARGUMENT` when `seconds` is not a number.
///
/// # Safety
///
/// As for `rmd_collection_layout_set_viewport`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_advance_animation(
    layout: Option<&RmdCollectionLayout>,
    seconds: f64,
    out_change: Option<&mut MaybeUninit<RmdCollectionLayoutChange>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_change = clear(out_change, NO_CHANGE);
        change(
            Function::CollectionLayoutAdvanceAnimation,
            layout.filter(|_| !seconds.is_nan()),
            out_change,
            |layout| layout.advance_animation(seconds),
        )
    })
}

/// Gives the ids of the items that closed in the latest `rmd_collection_layout_advance_animation`, whose
/// content the host can free.
///
/// The call writes its ids and returns its statuses as `rmd_collection_layout_items_in` does.
///
/// # Safety
///
/// As for `rmd_collection_layout_items_in`, with `out_ids` in place of `out_places`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_closed_items(
    layout: Option<&RmdCollectionLayout>,
    out_ids: *mut u64,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `out_ids` points to `capacity` writable values that nothing
    // else uses during the call, unless `capacity` is 0.
    let out_ids = unsafe { outputs(out_ids, capacity) };
    list(
        Function::CollectionLayoutClosedItems,
        layout,
        out_ids,
        out_count,
        |layout, out_ids| write_all(layout.closed_items().iter().copied(), out_ids),
    )
}

/// Gives each section its items, or returns `None` when their numbers do not agree or an alignment
/// is unknown.
fn sections_of<'a>(sections: &[RmdSection], items: &'a [Item]) -> Option<Vec<Section<'a>>> {
    let mut rest = items;
    let sections: Option<Vec<_>> = sections
        .iter()
        .map(|section| {
            let (items, others) = rest.split_at_checked(section.item_count)?;
            rest = others;
            Some(Section {
                id: section.id,
                margins: section.margins.into(),
                maximum_width: Some(section.maximum_width),
                alignment: match section.alignment {
                    RMD_HORIZONTAL_ALIGNMENT_LEADING => HorizontalAlignment::Leading,
                    RMD_HORIZONTAL_ALIGNMENT_CENTER => HorizontalAlignment::Center,
                    RMD_HORIZONTAL_ALIGNMENT_TRAILING => HorizontalAlignment::Trailing,
                    _ => return None,
                },
                hugs_content: section.hugs_content,
                items,
            })
        })
        .collect();
    sections.filter(|_| rest.is_empty())
}

/// Gives items other sizes.
///
/// If `update` is animated, the host then calls `rmd_collection_layout_advance_animation` in each frame
/// until `rmd_collection_layout_is_animating` gives false.
///
/// The call leaves out each item that the collection does not have, and each one whose height is not
/// a finite number from 0 on. It returns `RMD_INVALID_ARGUMENT` when `layout` or `out_change` is
/// null and when `sizes` is null with a nonzero `count`, and `RMD_POISONED` after a panic. Any other
/// status than `RMD_OK` leaves zeros in `*out_change`.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `sizes` points to `count` readable sizes unless `count` is 0. `out_change` is null or points to
/// aligned storage for a change, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_set_sizes(
    layout: Option<&RmdCollectionLayout>,
    sizes: *const RmdItemSize,
    count: usize,
    update: RmdCollectionUpdate,
    out_change: Option<&mut MaybeUninit<RmdCollectionLayoutChange>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `sizes` points to `count` readable values that nothing
    // changes during the call, unless `count` is 0.
    let sizes = unsafe { values(sizes, count) };
    guarded(RMD_PANIC, || {
        change(
            Function::CollectionLayoutSetSizes,
            layout.filter(|_| sizes.is_some()),
            clear(out_change, NO_CHANGE),
            |layout| {
                let sizes = sizes.unwrap_or_default().iter();
                let sizes = sizes.map(|size| (size.id, ItemSize::from(size)));
                layout.update_sizes(sizes, update.into())
            },
        )
    })
}

/// Takes another size of the scroll view, for example when the phone turns or the keyboard moves.
///
/// The reader's place stays, and a reader at the end stays there. An item whose content gets another
/// width waits for a layout again and keeps its height until then. A length that is not a finite
/// number from 0 on counts as 0. The call returns the same statuses as
/// `rmd_collection_layout_set_sizes`.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `out_change` is null or points to aligned storage for a change, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_set_viewport(
    layout: Option<&RmdCollectionLayout>,
    viewport: RmdViewport,
    out_change: Option<&mut MaybeUninit<RmdCollectionLayoutChange>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        change(
            Function::CollectionLayoutSetViewport,
            layout,
            clear(out_change, NO_CHANGE),
            |layout| {
                layout.set_viewport(Viewport {
                    width: viewport.width,
                    height: viewport.height,
                    top_inset: viewport.top_inset,
                    bottom_inset: viewport.bottom_inset,
                    is_right_to_left: viewport.is_right_to_left,
                })
            },
        )
    })
}

/// Takes the offset after a scroll by the reader or the app, which chooses another place.
///
/// The host does not call it for the moves that a change asked for. An offset past an end of the
/// content, as in a bounce, chooses the place at that end. An offset that is not a finite number
/// leaves the place as it is. The call returns `RMD_INVALID_ARGUMENT` when `layout` is null
/// and `RMD_POISONED` after a panic.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_scroll(
    layout: Option<&RmdCollectionLayout>,
    offset: f64,
) -> RmdStatus {
    record(Function::CollectionLayoutScroll, layout, |layout| {
        layout.scroll(offset);
    })
}

/// Records whether an item waits for a layout, which a new item does.
///
/// The call does nothing for an item that the collection does not have, and returns the same
/// statuses as `rmd_collection_layout_scroll`.
///
/// # Safety
///
/// As for `rmd_collection_layout_scroll`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_set_needs_layout(
    layout: Option<&RmdCollectionLayout>,
    id: u64,
    needs_layout: bool,
) -> RmdStatus {
    record(Function::CollectionLayoutSetNeedsLayout, layout, |layout| {
        layout.set_needs_layout(id, needs_layout);
    })
}

/// Gives the offset of the scroll view at the reader's place, in points.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` or `out_offset` is null and
/// `RMD_POISONED` after a panic. Any other status than `RMD_OK` leaves `*out_offset` at 0.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `out_offset` is null or points to aligned storage for a `double`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_offset(
    layout: Option<&RmdCollectionLayout>,
    out_offset: Option<&mut MaybeUninit<f64>>,
) -> RmdStatus {
    read(
        Function::CollectionLayoutOffset,
        layout,
        out_offset,
        0.0,
        CollectionLayout::offset,
    )
}

/// Gives where the content and the reader's place lie in the scroll view now.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` or `out_place` is null and `RMD_POISONED`
/// after a panic. Any other status than `RMD_OK` leaves zeros in `*out_place`.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `out_place` is null or points to aligned storage for an `RmdPlaceInView`, which may be
/// uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_place_in_view(
    layout: Option<&RmdCollectionLayout>,
    out_place: Option<&mut MaybeUninit<RmdPlaceInView>>,
) -> RmdStatus {
    read(
        Function::CollectionLayoutPlaceInView,
        layout,
        out_place,
        NO_PLACE_IN_VIEW,
        |layout| {
            let place = layout.place_in_view();
            RmdPlaceInView {
                content_top: place.content_top,
                content_end: place.content_end,
                text: place.text.map_or(0.0, |text| text.top),
                item: place.text.map_or(0, |text| text.item),
                has_text: place.text.is_some(),
                shows_all: place.shows_all,
            }
        },
    )
}

/// Gives how far down in the scroll view the reader sees the content move since an earlier moment,
/// in points.
///
/// The text at the reader's place moves with the top inset, or farther when an end of the content
/// comes into the view. For a reader who `follows_end`, the end moves with the lower edge of the
/// visible part. Content that fits into the view at both moments moves with its top. A host that
/// animates a new size puts everything at its new place at once and then slides the content by this
/// distance.
///
/// The distance means nothing if the reader or the app scrolled in between, unless the host took a
/// reader who follows the end there. The call returns `RMD_INVALID_ARGUMENT` when `layout` or
/// `out_distance` is null and `RMD_POISONED` after a panic. Any other status than `RMD_OK` leaves
/// `*out_distance` at 0.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `out_distance` is null or points to aligned storage for a `double`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_distance_moved_since(
    layout: Option<&RmdCollectionLayout>,
    earlier: RmdPlaceInView,
    follows_end: bool,
    out_distance: Option<&mut MaybeUninit<f64>>,
) -> RmdStatus {
    read(
        Function::CollectionLayoutDistanceMovedSince,
        layout,
        out_distance,
        0.0,
        |layout| {
            let earlier = PlaceInView {
                content_top: earlier.content_top,
                content_end: earlier.content_end,
                text: earlier.has_text.then_some(TextInView {
                    item: earlier.item,
                    top: earlier.text,
                }),
                shows_all: earlier.shows_all,
            };
            layout.distance_moved_since(earlier, follows_end)
        },
    )
}

/// Gives how far the end of the content is below what the scroll view shows at an offset.
///
/// The distance is not exact while an item in the view or below it has an estimated height.
/// `rmd_end_follower_step` takes it. The call returns `RMD_INVALID_ARGUMENT` when `layout` or `out_end`
/// is null and `RMD_POISONED` after a panic. Any other status than `RMD_OK` leaves zeros in `*out_end`.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `out_end` is null or points to aligned storage for an `RmdEndDistance`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_distance_to_end(
    layout: Option<&RmdCollectionLayout>,
    offset: f64,
    out_end: Option<&mut MaybeUninit<RmdEndDistance>>,
) -> RmdStatus {
    let empty = RmdEndDistance {
        height: 0.0,
        reachable_height: 0.0,
        is_exact: false,
    };
    read(
        Function::CollectionLayoutDistanceToEnd,
        layout,
        out_end,
        empty,
        |layout| {
            let end = layout.distance_to_end(offset);
            RmdEndDistance {
                height: end.height,
                reachable_height: end.reachable_height,
                is_exact: end.is_exact,
            }
        },
    )
}

/// Gives the offset that shows an item, as far as the ends of the content allow it.
///
/// Items on the way get their heights while the view scrolls there, so an animation asks again in
/// each frame. `*out_has_item` is false when the collection does not have the item.
///
/// The call returns `RMD_INVALID_ARGUMENT` when a pointer is null and when `position` is not an
/// `RmdScrollPosition`, and `RMD_POISONED` after a panic.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `out_offset` and `out_has_item` are null or point to aligned storage, which may be uninitialized
/// and does not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_offset_of_item(
    layout: Option<&RmdCollectionLayout>,
    id: u64,
    position: RmdScrollPosition,
    out_offset: Option<&mut MaybeUninit<f64>>,
    out_has_item: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    let position = match position {
        RMD_SCROLL_POSITION_TOP => Some(ScrollPosition::Top),
        RMD_SCROLL_POSITION_CENTER => Some(ScrollPosition::Center),
        RMD_SCROLL_POSITION_BOTTOM => Some(ScrollPosition::Bottom),
        _ => None,
    };
    find(
        Function::CollectionLayoutOffsetOfItem,
        layout.filter(|_| position.is_some()),
        out_offset,
        0.0,
        out_has_item,
        |layout| layout.offset_of(id, position?),
    )
}

/// Gives the place of an item by its id.
///
/// `*out_has_item` is false when the collection does not have the item. The call returns
/// `RMD_INVALID_ARGUMENT` when a pointer is null and `RMD_POISONED` after a panic.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `out_place` and `out_has_item` are null or point to aligned storage, which may be uninitialized
/// and does not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_place(
    layout: Option<&RmdCollectionLayout>,
    id: u64,
    out_place: Option<&mut MaybeUninit<RmdItemPlace>>,
    out_has_item: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    find(
        Function::CollectionLayoutPlace,
        layout,
        out_place,
        NO_PLACE,
        out_has_item,
        |layout| layout.place(id).map(RmdItemPlace::from),
    )
}

/// Gives the item to lay out next.
///
/// Items on the screen come first, from top to bottom. The others follow by their distance up to
/// `reach` points, and one that the reader scrolls away from counts as twice as far.
/// `*out_has_item` is false when none of them waits for a layout. The call returns the same statuses
/// as `rmd_collection_layout_place`, and `RMD_INVALID_ARGUMENT` also when `reach` is not a number.
///
/// # Safety
///
/// As for `rmd_collection_layout_place`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_next_item(
    layout: Option<&RmdCollectionLayout>,
    reach: f64,
    out_place: Option<&mut MaybeUninit<RmdItemPlace>>,
    out_has_item: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    find(
        Function::CollectionLayoutNextItem,
        layout.filter(|_| !reach.is_nan()),
        out_place,
        NO_PLACE,
        out_has_item,
        |layout| layout.next_item(reach).map(RmdItemPlace::from),
    )
}

/// Gives the places of the items that lie in some heights of the content, and of those that show there
/// while they move to another place, in the order of their places.
///
/// The call writes up to `capacity` places to `out_places` and sets `*out_count` to the number of
/// items that there are, which can exceed `capacity`. A caller whose array was too small calls again
/// with a larger one. `out_places` may be null when `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` or `out_count` is null, when `out_places`
/// is null with a nonzero capacity, and when a height is not a number. It returns `RMD_POISONED`
/// after a panic. Any other status than `RMD_OK` leaves `*out_count` at 0.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `out_places` points to `capacity` writable places unless `capacity` is 0, and they may be
/// uninitialized. `out_count` is null or points to aligned storage for a `size_t`, which may be
/// uninitialized. The outputs do not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_items_in(
    layout: Option<&RmdCollectionLayout>,
    start: f64,
    end: f64,
    out_places: *mut RmdItemPlace,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `out_places` points to `capacity` writable values that
    // nothing else uses during the call, unless `capacity` is 0.
    let out_places = unsafe { outputs(out_places, capacity) };
    list(
        Function::CollectionLayoutItemsIn,
        layout.filter(|_| !start.is_nan() && !end.is_nan()),
        out_places,
        out_count,
        |layout, out_places| {
            write_all(
                layout.items_in(start..end).map(RmdItemPlace::from),
                out_places,
            )
        },
    )
}

/// Gives the places of the sections whose boxes lie in some heights of the content, and of those that
/// show there while they move to another place, in the order of their places.
///
/// The call writes its places and returns its statuses as `rmd_collection_layout_items_in` does.
///
/// # Safety
///
/// As for `rmd_collection_layout_items_in`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_sections_in(
    layout: Option<&RmdCollectionLayout>,
    start: f64,
    end: f64,
    out_places: *mut RmdSectionPlace,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `out_places` points to `capacity` writable values that
    // nothing else uses during the call, unless `capacity` is 0.
    let out_places = unsafe { outputs(out_places, capacity) };
    list(
        Function::CollectionLayoutSectionsIn,
        layout.filter(|_| !start.is_nan() && !end.is_nan()),
        out_places,
        out_count,
        |layout, out_places| {
            write_all(
                layout.sections_in(start..end).map(RmdSectionPlace::from),
                out_places,
            )
        },
    )
}

/// Gives the places of the items that have a layout and lie farther than `reach` points from the
/// visible heights.
///
/// A host can free their layouts and call `rmd_collection_layout_set_needs_layout`. They keep their
/// heights. The call writes its places and returns its statuses as `rmd_collection_layout_items_in`
/// does.
///
/// # Safety
///
/// As for `rmd_collection_layout_items_in`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_far_items(
    layout: Option<&RmdCollectionLayout>,
    reach: f64,
    out_places: *mut RmdItemPlace,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `out_places` points to `capacity` writable values that
    // nothing else uses during the call, unless `capacity` is 0.
    let out_places = unsafe { outputs(out_places, capacity) };
    list(
        Function::CollectionLayoutFarItems,
        layout.filter(|_| !reach.is_nan()),
        out_places,
        out_count,
        |layout, out_places| write_all(layout.far_items(reach).map(RmdItemPlace::from), out_places),
    )
}

const NO_PLACE: RmdItemPlace = RmdItemPlace {
    id: 0,
    index: 0,
    section_id: 0,
    left: 0.0,
    top: 0.0,
    width: 0.0,
    height: 0.0,
    shown_height: 0.0,
    content_left: 0.0,
    content_width: 0.0,
    translation_x: 0.0,
    translation_y: 0.0,
    opacity: 0.0,
    is_estimated: false,
};

impl From<RmdMargins> for Margins {
    fn from(margins: RmdMargins) -> Self {
        Self {
            top: margins.top,
            leading: margins.leading,
            bottom: margins.bottom,
            trailing: margins.trailing,
        }
    }
}

impl From<&RmdItem> for Item {
    fn from(item: &RmdItem) -> Self {
        Self {
            id: item.id,
            margins: item.margins.into(),
            estimated_height: item.estimated_height,
        }
    }
}

impl From<&RmdItemSize> for ItemSize {
    fn from(size: &RmdItemSize) -> Self {
        Self {
            height: size.height,
            content: if size.is_scaled {
                ContentChange::Scaled
            } else {
                ContentChange::Moved(size.content_shift)
            },
            extent: (!size.fills_width).then_some(Extent {
                left: size.extent_left,
                right: size.extent_right,
            }),
            is_estimated: size.is_estimated,
        }
    }
}

impl From<ItemPlace> for RmdItemPlace {
    fn from(place: ItemPlace) -> Self {
        Self {
            id: place.id,
            index: place.index,
            section_id: place.section_id,
            left: place.left,
            top: place.top,
            width: place.width,
            height: place.height,
            shown_height: place.shown_height,
            content_left: place.content_left,
            content_width: place.content_width,
            translation_x: place.translation_x,
            translation_y: place.translation_y,
            opacity: place.opacity,
            is_estimated: place.is_estimated,
        }
    }
}

impl From<SectionPlace> for RmdSectionPlace {
    fn from(place: SectionPlace) -> Self {
        Self {
            id: place.id,
            index: place.index,
            first_item: place.items.start,
            item_count: place.items.len(),
            left: place.left,
            top: place.top,
            width: place.width,
            height: place.height,
            opacity: place.opacity,
        }
    }
}

impl RmdCollectionLayout {
    /// Runs work on the layout, unless a call runs or an earlier one panicked.
    ///
    /// The layout is poisoned if the work panics.
    fn run<T>(
        &self,
        function: Function,
        work: impl FnOnce(&mut CollectionLayout) -> T,
    ) -> Result<T, RmdStatus> {
        if self.is_poisoned.get() {
            return Err(RMD_POISONED);
        }
        let Ok(mut layout) = self.layout.try_borrow_mut() else {
            return Err(RMD_RECURSIVE_CALL);
        };
        let result = panic::catch_unwind(AssertUnwindSafe(|| {
            panic_if_selected(function);
            work(&mut layout)
        }));
        result.map_err(|payload| {
            self.is_poisoned.set(true);
            discard(payload);
            RMD_PANIC
        })
    }
}

fn change(
    function: Function,
    layout: Option<&RmdCollectionLayout>,
    out_change: Option<&mut RmdCollectionLayoutChange>,
    work: impl FnOnce(&mut CollectionLayout) -> CollectionLayoutChange,
) -> RmdStatus {
    let (Some(layout), Some(out_change)) = (layout, out_change) else {
        return RMD_INVALID_ARGUMENT;
    };
    let change = layout.run(function, |layout| {
        let change = work(layout);
        RmdCollectionLayoutChange {
            offset_shift: change.offset_shift,
            offset: layout.offset(),
            height: layout.height(),
            changes_height: change.earlier_height.is_some(),
        }
    });
    write(change, out_change)
}

fn record(
    function: Function,
    layout: Option<&RmdCollectionLayout>,
    work: impl FnOnce(&mut CollectionLayout),
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(layout) = layout else {
            return RMD_INVALID_ARGUMENT;
        };
        layout.run(function, work).err().unwrap_or(RMD_OK)
    })
}

fn read<T>(
    function: Function,
    layout: Option<&RmdCollectionLayout>,
    out_value: Option<&mut MaybeUninit<T>>,
    empty: T,
    work: impl FnOnce(&CollectionLayout) -> T,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_value = clear(out_value, empty);
        let (Some(layout), Some(out_value)) = (layout, out_value) else {
            return RMD_INVALID_ARGUMENT;
        };
        write(layout.run(function, |layout| work(layout)), out_value)
    })
}

fn find<T>(
    function: Function,
    layout: Option<&RmdCollectionLayout>,
    out_value: Option<&mut MaybeUninit<T>>,
    empty: T,
    out_has_item: Option<&mut MaybeUninit<bool>>,
    work: impl FnOnce(&mut CollectionLayout) -> Option<T>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_value = clear(out_value, empty);
        let out_has_item = clear(out_has_item, false);
        let (Some(layout), Some(out_value), Some(out_has_item)) = (layout, out_value, out_has_item)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        match layout.run(function, work) {
            Ok(value) => {
                *out_has_item = value.is_some();
                if let Some(value) = value {
                    *out_value = value;
                }
                RMD_OK
            }
            Err(status) => status,
        }
    })
}

fn list<T>(
    function: Function,
    layout: Option<&RmdCollectionLayout>,
    out_items: Option<&mut [MaybeUninit<T>]>,
    out_count: Option<&mut MaybeUninit<usize>>,
    work: impl FnOnce(&CollectionLayout, &mut [MaybeUninit<T>]) -> usize,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        let (Some(layout), Some(out_items), Some(out_count)) = (layout, out_items, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        write(
            layout.run(function, |layout| work(layout, out_items)),
            out_count,
        )
    })
}
