//! The exports of a selection that goes over several items.

use std::cmp::Ordering;
use std::mem::MaybeUninit;

use rork_markdown_layout::collection::{
    CollectionLayout, CollectionPosition, CollectionSelection, ItemPosition,
};
use rork_markdown_layout::document::{TextPosition, TextSelection};

use super::super::document::places::write_all;
use super::super::document::{RmdDocumentLayout, RmdFragmentId};
use super::super::outputs;
use super::{RmdCollectionLayout, find, list, record};
use crate::{Function, RMD_PANIC, RmdStatus, clear, guarded};

/// Which place in an item a position is.
pub type RmdItemPositionKind = u8;

/// The place above everything that the item shows, now and later.
pub const RMD_ITEM_POSITION_START: RmdItemPositionKind = 0_u8;

/// A place in the text of a document.
pub const RMD_ITEM_POSITION_TEXT: RmdItemPositionKind = 1_u8;

/// The place below everything that the item shows, now and later.
pub const RMD_ITEM_POSITION_END: RmdItemPositionKind = 2_u8;

/// A place between two characters of a document.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RmdDocumentPosition {
    /// The element that holds the place.
    pub fragment: RmdFragmentId,
    /// The offset in UTF-16 code units in the text that the element shows.
    pub offset: u32,
}

/// A place in a collection.
///
/// A view of the app has only the two places at its edges, so a selection holds all of it or
/// nothing.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RmdCollectionPosition {
    /// The id of the item.
    pub item: u64,
    /// The place in the text, which counts only for `RMD_ITEM_POSITION_TEXT`.
    pub text: RmdDocumentPosition,
    /// Which place it is. Any other number than those of `RmdItemPositionKind` counts as
    /// `RMD_ITEM_POSITION_END`.
    pub kind: RmdItemPositionKind,
}

/// The selected part of a collection, from its start to its end.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RmdCollectionSelection {
    /// Where the selection starts.
    pub start: RmdCollectionPosition,
    /// Where the selection ends.
    pub end: RmdCollectionPosition,
}

/// The selected part of a document.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RmdDocumentSelection {
    /// Where the selection starts, which counts only with `has_start`.
    pub start: RmdDocumentPosition,
    /// Where the selection ends, which counts only with `has_end`.
    pub end: RmdDocumentPosition,
    /// Whether the selection starts in the document and not above it.
    pub has_start: bool,
    /// Whether the selection ends in the document and not below it.
    pub has_end: bool,
}

/// The selected part of an item.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RmdSelectedItem {
    /// The id of the item.
    pub id: u64,
    /// The part, which in a view of the app has no ends.
    pub selection: RmdDocumentSelection,
}

/// Selects everything between two places, in whichever order they come.
///
/// `document` is the document of the item that both places lie in. It is null when they lie in
/// different items or when either is at an edge of its item. When the collection or the document no
/// longer has one of the places, the selection ends and `*out_has_selection` is false.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` or an output is null. It returns
/// `RMD_RECURSIVE_CALL` while a call on the document runs and `RMD_POISONED` after a panic in either
/// of the two. Any other status than `RMD_OK` leaves zeros in the outputs and the selection as it was.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `document` is null or a layout from `rmd_document_layout_create` that no other thread uses.
/// `out_selection` and `out_has_selection` are null or point to aligned storage, which may be
/// uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_select(
    layout: Option<&RmdCollectionLayout>,
    first: RmdCollectionPosition,
    second: RmdCollectionPosition,
    document: Option<&RmdDocumentLayout>,
    out_selection: Option<&mut MaybeUninit<RmdCollectionSelection>>,
    out_has_selection: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    let empty = RmdCollectionSelection::default();
    guarded(RMD_PANIC, || {
        let has_arguments =
            layout.is_some() && out_selection.is_some() && out_has_selection.is_some();
        let order = match text_order(document.filter(|_| has_arguments), first, second) {
            Ok(order) => order,
            Err(status) => return fail(status, out_selection, empty, out_has_selection),
        };
        find(
            Function::CollectionLayoutSelect,
            layout,
            out_selection,
            empty,
            out_has_selection,
            |layout| {
                let selection = layout.select(first.into(), second.into(), |_, _| order);
                selection.map(RmdCollectionSelection::from)
            },
        )
    })
}

/// Selects everything, from the start of the first item to the end of the last one.
///
/// The selection holds the text that arrives in the last item later, and not the items that come
/// below it. It returns the same statuses as `rmd_collection_layout_select`.
///
/// # Safety
///
/// As for `rmd_collection_layout_select`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_select_all(
    layout: Option<&RmdCollectionLayout>,
    out_selection: Option<&mut MaybeUninit<RmdCollectionSelection>>,
    out_has_selection: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    find(
        Function::CollectionLayoutSelectAll,
        layout,
        out_selection,
        RmdCollectionSelection::default(),
        out_has_selection,
        |layout| layout.select_all().map(RmdCollectionSelection::from),
    )
}

/// Ends the selection.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` is null and `RMD_POISONED` after a panic.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_end_selection(
    layout: Option<&RmdCollectionLayout>,
) -> RmdStatus {
    record(
        Function::CollectionLayoutEndSelection,
        layout,
        CollectionLayout::end_selection,
    )
}

/// Returns the selection, which moves its ends when their items go away.
///
/// It returns the same statuses as `rmd_collection_layout_select`.
///
/// # Safety
///
/// As for `rmd_collection_layout_select`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_selection(
    layout: Option<&RmdCollectionLayout>,
    out_selection: Option<&mut MaybeUninit<RmdCollectionSelection>>,
    out_has_selection: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    find(
        Function::CollectionLayoutSelection,
        layout,
        out_selection,
        RmdCollectionSelection::default(),
        out_has_selection,
        |layout| layout.selection().map(RmdCollectionSelection::from),
    )
}

/// Returns the part of an item in a selection, where `*out_has_selection` is false when the
/// selection leaves the item out.
///
/// `selection` is null for the one of the layout. A platform that moves an end under a finger before
/// it sets the selection passes the one of the moment. The call returns the same statuses as
/// `rmd_collection_layout_select`.
///
/// # Safety
///
/// As for `rmd_collection_layout_select`. `selection` is null or points to a readable selection.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_selection_in_item(
    layout: Option<&RmdCollectionLayout>,
    selection: Option<&RmdCollectionSelection>,
    id: u64,
    out_selection: Option<&mut MaybeUninit<RmdDocumentSelection>>,
    out_has_selection: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    find(
        Function::CollectionLayoutSelectionInItem,
        layout,
        out_selection,
        RmdDocumentSelection::default(),
        out_has_selection,
        |layout| {
            let selection = selection.map(CollectionSelection::from);
            let part = layout.part_of(&selection.or(layout.selection())?, id)?;
            Some(part.into())
        },
    )
}

/// Lists the items that the selection reaches with their selected parts, from top to bottom.
///
/// The call writes at most `capacity` items to `out_items` and the number of all of them to
/// `*out_count`. It returns `RMD_INVALID_ARGUMENT` when `layout` or `out_count` is null, and when
/// `out_items` is null with a nonzero `capacity`. It returns `RMD_POISONED` after a panic. Any other
/// status than `RMD_OK` leaves 0 in `*out_count`.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `out_items` points to aligned storage for `capacity` items unless `capacity` is 0. `out_count` is
/// null or points to aligned storage for a number. The storage may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_selected_items(
    layout: Option<&RmdCollectionLayout>,
    out_items: *mut RmdSelectedItem,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `out_items` points to storage for `capacity` items unless
    // it is 0.
    let out_items = unsafe { outputs(out_items, capacity) };
    list(
        Function::CollectionLayoutSelectedItems,
        layout,
        out_items,
        out_count,
        |layout, out_items| {
            let items = layout.selected_items();
            let items = items.map(|(place, selection)| RmdSelectedItem {
                id: place.id,
                selection: selection.into(),
            });
            write_all(items, out_items)
        },
    )
}

/// Takes what a document kept of its selected part after its text changed.
///
/// `kept` is null when the text changed before an end of the selection, and the whole selection then
/// ends. The call changes nothing for an item that the selection leaves out. It returns
/// `RMD_INVALID_ARGUMENT` when `layout` is null and `RMD_POISONED` after a panic.
///
/// # Safety
///
/// `layout` is null or a layout from `rmd_collection_layout_create` that no other thread uses.
/// `kept` is null or points to a readable selection.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_keep_selection(
    layout: Option<&RmdCollectionLayout>,
    id: u64,
    kept: Option<&RmdDocumentSelection>,
) -> RmdStatus {
    record(Function::CollectionLayoutKeepSelection, layout, |layout| {
        layout.keep_selection(id, kept.map(TextSelection::from));
    })
}

/// Returns the order of two places as -1, 0 or 1, where `*out_has_order` is false when the
/// collection or the document no longer has one of them.
///
/// `document` is that of `rmd_collection_layout_select`. The call also returns the same statuses.
///
/// # Safety
///
/// As for `rmd_collection_layout_select`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_collection_layout_position_order(
    layout: Option<&RmdCollectionLayout>,
    first: RmdCollectionPosition,
    second: RmdCollectionPosition,
    document: Option<&RmdDocumentLayout>,
    out_order: Option<&mut MaybeUninit<i8>>,
    out_has_order: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let has_arguments = layout.is_some() && out_order.is_some() && out_has_order.is_some();
        let text_order = match text_order(document.filter(|_| has_arguments), first, second) {
            Ok(order) => order,
            Err(status) => return fail(status, out_order, 0, out_has_order),
        };
        find(
            Function::CollectionLayoutPositionOrder,
            layout,
            out_order,
            0,
            out_has_order,
            |layout| {
                let order = layout.position_order(first.into(), second.into(), |_, _| text_order);
                order.map(|order| match order {
                    Ordering::Less => -1,
                    Ordering::Equal => 0,
                    Ordering::Greater => 1,
                })
            },
        )
    })
}

/// Returns the order of two places in the text of a document, or `None` without a document and when
/// it no longer has one of them.
fn text_order(
    document: Option<&RmdDocumentLayout>,
    first: RmdCollectionPosition,
    second: RmdCollectionPosition,
) -> Result<Option<Ordering>, RmdStatus> {
    let places = CollectionPosition::from(first)
        .position
        .text()
        .zip(CollectionPosition::from(second).position.text());
    match (document, places) {
        (Some(document), Some((first, second))) => document.position_order(first, second),
        _ => Ok(None),
    }
}

/// Empties the outputs of a call that fails, and returns its status.
fn fail<T>(
    status: RmdStatus,
    out_value: Option<&mut MaybeUninit<T>>,
    empty: T,
    out_has_value: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    clear(out_value, empty);
    clear(out_has_value, false);
    status
}

impl From<RmdDocumentPosition> for TextPosition {
    fn from(position: RmdDocumentPosition) -> Self {
        Self {
            fragment: position.fragment.into(),
            offset: position.offset,
        }
    }
}

impl From<TextPosition> for RmdDocumentPosition {
    fn from(position: TextPosition) -> Self {
        Self {
            fragment: position.fragment.into(),
            offset: position.offset,
        }
    }
}

impl From<RmdCollectionPosition> for CollectionPosition {
    fn from(position: RmdCollectionPosition) -> Self {
        Self {
            item: position.item,
            position: match position.kind {
                RMD_ITEM_POSITION_START => ItemPosition::Start,
                RMD_ITEM_POSITION_TEXT => ItemPosition::Text(position.text.into()),
                _ => ItemPosition::End,
            },
        }
    }
}

impl From<CollectionPosition> for RmdCollectionPosition {
    fn from(position: CollectionPosition) -> Self {
        let text = position.position.text();
        Self {
            item: position.item,
            text: text.map_or_default(RmdDocumentPosition::from),
            kind: match position.position {
                ItemPosition::Start => RMD_ITEM_POSITION_START,
                ItemPosition::Text(_) => RMD_ITEM_POSITION_TEXT,
                ItemPosition::End => RMD_ITEM_POSITION_END,
            },
        }
    }
}

impl From<CollectionSelection> for RmdCollectionSelection {
    fn from(selection: CollectionSelection) -> Self {
        Self {
            start: selection.start.into(),
            end: selection.end.into(),
        }
    }
}

impl From<&RmdCollectionSelection> for CollectionSelection {
    fn from(selection: &RmdCollectionSelection) -> Self {
        Self {
            start: selection.start.into(),
            end: selection.end.into(),
        }
    }
}

impl From<&RmdDocumentSelection> for TextSelection {
    fn from(selection: &RmdDocumentSelection) -> Self {
        Self {
            start: selection.has_start.then(|| selection.start.into()),
            end: selection.has_end.then(|| selection.end.into()),
        }
    }
}

impl From<TextSelection> for RmdDocumentSelection {
    fn from(selection: TextSelection) -> Self {
        let position = |end: Option<TextPosition>| end.map_or_default(RmdDocumentPosition::from);
        Self {
            start: position(selection.start),
            end: position(selection.end),
            has_start: selection.start.is_some(),
            has_end: selection.end.is_some(),
        }
    }
}
