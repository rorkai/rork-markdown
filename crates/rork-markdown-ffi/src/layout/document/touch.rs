//! The exports that tell what a touch in a document means.

use std::mem::MaybeUninit;

use rork_markdown_layout::document::{
    CardContent, FragmentId, Frame, PlacedCard, TaskReach, TouchTargets, Touchable, TouchedLink,
    TouchedTaskBox,
};

use super::{Fragment, RmdDocumentLayout, RmdFragmentId, State, read};
use crate::layout::values;
use crate::{Function, RmdStatus};

/// A rectangle by its edges, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdFrame {
    /// The left edge.
    pub left: f64,
    /// The top.
    pub top: f64,
    /// The right edge.
    pub right: f64,
    /// The bottom.
    pub bottom: f64,
}

/// A card at the height of a touch, or a view of the app in the place of one.
///
/// A card covers the text around it and hides what the reader scrolled out of sight. Distances
/// count from the top left corner of the document.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdTouchCard {
    /// The fragment with the wide part of a formula on the card. Of a card with a whole block, only
    /// the id of the block counts.
    pub fragment: RmdFragmentId,
    /// The index of the line that holds the part of the formula, or 0 for a whole block.
    pub line: usize,
    /// Whether the card holds a part of a formula and not a whole block.
    pub is_formula_part: bool,
    /// Where the card lies, with its borders.
    pub frame: RmdFrame,
    /// The left end of the columns that show the content of the card.
    pub left: f64,
    /// The right end of these columns.
    pub right: f64,
    /// How far the content moved to the left, which is negative when it moved to the right.
    pub offset: f64,
}

/// How far a finger can be from the box of a task, in points.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdTaskReach {
    /// The shortest side of the area around a box in which a touch can mean the box.
    pub shortest_side: f64,
    /// How far that area can reach past the left edge of the document.
    pub past_left: f64,
    /// How far that area can reach past the right edge of the document.
    pub past_right: f64,
}

/// The link under a touch.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdTouchedLink {
    /// The fragment that holds the link. Its `version` is 0 when no link lies at the point.
    pub fragment: RmdFragmentId,
    /// The offset in UTF-16 code units where the link starts in the text of the fragment.
    pub text_start: u32,
}

/// The box of a task that a touch means.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdTouchedTaskBox {
    /// The fragment that holds the box. Its `version` is 0 when the touch means no box.
    pub fragment: RmdFragmentId,
    /// The offset in UTF-16 code units of the source where the marker of the task starts, such as
    /// `[ ]`.
    pub marker_start: u32,
    /// Whether the box has a check mark.
    pub is_checked: bool,
    /// Where the box lies, from the top left corner of the document.
    pub frame: RmdFrame,
    /// Where a touch can mean the box, from the top left corner of the document.
    ///
    /// A touch there means something else on text, on a card and closer to another box.
    pub touch_area: RmdFrame,
}

/// Finds the link that a touch at a point of the document means.
///
/// `x` and `y` count in points from the top left corner of the document. This is the link whose text
/// lies at the point. Without one there, it is the closest link whose text lies less than `reach`
/// points away, because a finger often lands a little beside a short link. With a `reach` of 0, only
/// the text at the point counts. A host whose links have a reach asks without it first and then for
/// the box of a task, so that a box comes before a link beside it.
///
/// A height belongs to the fragment whose box or ink holds it. Where the box of one fragment and the
/// ink of another both do, it belongs to the ink. Where the ink of two fragments overlaps, the links
/// of both count, those of the upper one first.
///
/// `cards` holds the cards up to `reach` points above and below the point, and can hold others. A
/// link that a card scrolls out of sight does not count. At a point on a card, or on a view of the
/// app in the place of a block, no link beside the card does either.
///
/// On `RMD_OK`, `*out_link` is the link, or has a fragment with the `version` 0 without one. On
/// another status, it has that too. The call returns `RMD_INVALID_ARGUMENT` for null `layout` or
/// `out_link`, for null `cards` with a nonzero count, for a coordinate that is not a number and for a
/// `reach` that is negative or not finite. It returns `RMD_PANIC`, `RMD_POISONED` or
/// `RMD_RECURSIVE_CALL` as `RmdDocumentLayout` describes. It reads the cards only while it runs and
/// keeps no pointer.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `cards` points to `card_count` readable cards unless `card_count` is 0. `out_link` is null or
/// points to aligned storage for an `RmdTouchedLink`, which may be uninitialized. Nothing writes the
/// cards or uses that storage during the call, and the two do not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_link_at(
    layout: Option<&RmdDocumentLayout>,
    x: f64,
    y: f64,
    reach: f64,
    cards: *const RmdTouchCard,
    card_count: usize,
    out_link: Option<&mut MaybeUninit<RmdTouchedLink>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `cards` points to `card_count` readable cards, unless the
    // count is 0.
    let cards = unsafe { values(cards, card_count) };
    find(
        Function::DocumentLayoutLinkAt,
        layout.filter(|_| reach.is_finite() && reach >= 0.0),
        (x, y),
        cards,
        out_link,
        |state, cards| {
            let link = state.layout.link_at(x, y, reach, cards);
            link.map(RmdTouchedLink::from)
        },
    )
}

/// Finds the box of a task that a touch at a point of the document means.
///
/// This is the closest box whose area holds the point. No box counts on text, on a link or on a
/// card, because the reader sees something else there. The point can lie beside the document, as far
/// as `reach` says.
///
/// `cards` holds the cards at the height of the point, and can hold others. The text of a table or a
/// code block without a card counts like any other text.
///
/// `*out_task_box` and the statuses are as in `rmd_document_layout_link_at`, and a null `reach` is
/// an invalid argument too.
///
/// # Safety
///
/// As for `rmd_document_layout_link_at`. `reach` is null or points to a readable `RmdTaskReach`,
/// which nothing writes during the call and which does not overlap the storage of `out_task_box`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_task_box_at(
    layout: Option<&RmdDocumentLayout>,
    x: f64,
    y: f64,
    reach: Option<&RmdTaskReach>,
    cards: *const RmdTouchCard,
    card_count: usize,
    out_task_box: Option<&mut MaybeUninit<RmdTouchedTaskBox>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `cards` points to `card_count` readable cards, unless the
    // count is 0.
    let cards = unsafe { values(cards, card_count) };
    let layout = layout.filter(|_| reach.is_some());
    let reach = reach.map_or_else(TaskReach::default, TaskReach::from);
    find(
        Function::DocumentLayoutTaskBoxAt,
        layout,
        (x, y),
        cards,
        out_task_box,
        |state, cards| {
            let task_box = state.layout.task_box_at(x, y, &reach, cards);
            task_box.map(RmdTouchedTaskBox::from)
        },
    )
}

/// Tells whether a block of the document has a link to an address.
///
/// `address` holds `length` bytes of UTF-8, as the element of a link that
/// `rmd_document_layout_link_at` found gives it. A finger that lifts opens the link that it landed
/// on only then, because the text can change in between. The link can lie elsewhere by now, and it
/// counts even if it is not laid out yet. After `rmd_document_layout_wait_for_growth`, the blocks
/// that the reader still sees count. The call reads every record of the document, and `address` only
/// while it runs.
///
/// `*out_has_link` is false on every status but `RMD_OK`. The call returns `RMD_INVALID_ARGUMENT`
/// for null `layout` or `out_has_link` and for null `address` with a nonzero length. It returns
/// `RMD_PANIC`, `RMD_POISONED` or `RMD_RECURSIVE_CALL` as `RmdDocumentLayout` describes.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `address` points to `length` readable bytes unless `length` is 0. `out_has_link` is null or
/// points to storage for a `bool`, which may be uninitialized. Nothing writes the address or uses
/// that storage during the call, and the two do not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_has_link(
    layout: Option<&RmdDocumentLayout>,
    address: *const u8,
    length: usize,
    out_has_link: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `address` points to `length` readable bytes, unless the
    // length is 0.
    let address = unsafe { values(address, length) };
    read(
        Function::DocumentLayoutHasLink,
        layout.filter(|_| address.is_some()),
        out_has_link,
        false,
        |state| {
            let address = address.and_then(|address| str::from_utf8(address).ok());
            address.is_some_and(|address| state.layout.has_link(address))
        },
    )
}

/// Runs an export that finds what lies at a point, and writes an empty value for nothing.
fn find<T: Default>(
    function: Function,
    layout: Option<&RmdDocumentLayout>,
    (x, y): (f64, f64),
    cards: Option<&[RmdTouchCard]>,
    out: Option<&mut MaybeUninit<T>>,
    work: impl FnOnce(&State, &[PlacedCard]) -> Option<T>,
) -> RmdStatus {
    let layout = layout.filter(|_| !x.is_nan() && !y.is_nan() && cards.is_some());
    read(function, layout, out, T::default(), |state| {
        let cards = cards.unwrap_or_default().iter();
        let cards: Vec<_> = cards.map(PlacedCard::from).collect();
        work(state, &cards).unwrap_or_default()
    })
}

impl Touchable for Fragment {
    fn touch_targets(&self) -> &TouchTargets {
        self.touch_targets()
    }
}

impl From<&RmdTouchCard> for PlacedCard {
    fn from(card: &RmdTouchCard) -> Self {
        let fragment = FragmentId::from(card.fragment);
        Self {
            content: if card.is_formula_part {
                CardContent::Line {
                    fragment,
                    line: card.line,
                }
            } else {
                CardContent::Block(fragment.block)
            },
            frame: Frame {
                left: card.frame.left,
                top: card.frame.top,
                right: card.frame.right,
                bottom: card.frame.bottom,
            },
            columns: card.left..card.right,
            offset: card.offset,
        }
    }
}

impl From<&RmdTaskReach> for TaskReach {
    fn from(reach: &RmdTaskReach) -> Self {
        Self {
            shortest_side: reach.shortest_side,
            past_left: reach.past_left,
            past_right: reach.past_right,
        }
    }
}

impl From<Frame> for RmdFrame {
    fn from(frame: Frame) -> Self {
        Self {
            left: frame.left,
            top: frame.top,
            right: frame.right,
            bottom: frame.bottom,
        }
    }
}

impl From<TouchedLink<'_>> for RmdTouchedLink {
    fn from(link: TouchedLink<'_>) -> Self {
        Self {
            fragment: RmdFragmentId::from(link.fragment),
            text_start: link.range.start,
        }
    }
}

impl From<TouchedTaskBox> for RmdTouchedTaskBox {
    fn from(touched: TouchedTaskBox) -> Self {
        Self {
            fragment: RmdFragmentId::from(touched.fragment),
            marker_start: touched.task_box.marker_start,
            is_checked: touched.task_box.is_checked,
            frame: RmdFrame::from(touched.frame),
            touch_area: RmdFrame::from(touched.touch_area),
        }
    }
}
