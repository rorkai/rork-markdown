//! The exports that tell where the blocks of a document and their fragments lie.

use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::ops::Range;
use std::ptr;

use rork_markdown_layout::document::{BlockPlace, CardKind, CardPlace, FragmentId, FragmentPlace};
use rork_markdown_layout::element_layout::ElementLayouts;

use super::{Fragment, RmdDocumentLayout, RmdDocumentStyle, RmdFragmentId, State, read, write};
use crate::content::{RMD_PART_TEXT, RmdPartContent, RmdRecordKind, RmdTextElement, part_content};
use crate::layout::outputs;
use crate::{Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdStatus, clear, guarded};

/// What lies on the card of a block.
pub type RmdCardKind = u32;

/// The block has no card.
pub const RMD_CARD_NONE: RmdCardKind = 0_u32;

/// The lines of a code block.
pub const RMD_CARD_CODE: RmdCardKind = 1_u32;

/// The rows of a table.
pub const RMD_CARD_TABLE: RmdCardKind = 2_u32;

/// A display formula that is wider than the document.
pub const RMD_CARD_FORMULA: RmdCardKind = 3_u32;

/// The place of a block, or of a part of a list or a quote that a card divides.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdPlacedBlock {
    /// The id of the block.
    pub id: u64,
    /// Tells the block apart from an earlier one with the same id. It is 0 when the document has no
    /// block to give.
    pub version: u64,
    /// The number of blocks above this one.
    pub index: usize,
    /// The distance in points from the top of the document to the content of the block, below its
    /// padding.
    pub top: f64,
    /// The height of the content.
    pub height: f64,
    /// The part of the height that is only an estimate, below the last fragment.
    ///
    /// A block with an `RMD_CODE_VIEW_LIVE` view keeps here the height that it takes before the view
    /// has one.
    pub estimate: f64,
    /// The space above the content.
    pub top_padding: f64,
    /// The space below the content.
    pub bottom_padding: f64,
    /// The distance from the top of the card to the end of the markers beside it, or 0 without
    /// them.
    pub marker_height: f64,
    /// The width of the document that the fragments were laid out at, or not a number without
    /// fragments.
    pub fragments_width: f64,
    /// The index of the element that the first fragment shows.
    pub first_fragment: usize,
    /// The number of fragments.
    pub fragment_count: usize,
    /// The number of elements of the latest text, also of those without a fragment.
    pub element_count: usize,
    /// What the host keeps for the style that places the block, which is that of its fragments. It
    /// stays valid until the next call that changes the document.
    pub style: *mut c_void,
    /// What lies on the card of the block.
    pub card: RmdCardKind,
    /// What the block holds of a list or a quote that a card divides.
    pub content: RmdPartContent,
    /// The kind of the record at the root of the block, or that of its card for a card inside a list
    /// or a quote. It is 0 without a record.
    pub kind: RmdRecordKind,
    /// The level of the heading that the block is, or 0 for another block.
    pub heading_level: u32,
    /// Whether a view of the app shows the block in place of its fragments.
    pub is_in_view: bool,
    /// Whether the block shows its latest text and waits for no layout of the rest, as one that a
    /// view of the app shows.
    pub shows_latest_text: bool,
    /// Whether a later block or the end of the document closed the block.
    pub is_finished: bool,
}

/// The place of a fragment.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdPlacedFragment {
    /// The element that the fragment shows.
    pub id: RmdFragmentId,
    /// Tells the fragment apart from every other one of the document. It is 0 when the document has
    /// no fragment to give.
    pub serial: u64,
    /// The distance in points from the top of the document.
    pub top: f64,
    /// What `make_fragment` returned for the element, or null while the document lacks its lines after
    /// `rmd_document_layout_discard_lines`. It stays valid until the next call that changes the
    /// document.
    pub object: *mut c_void,
    /// The level of the heading that the fragment shows, or 0 for another block.
    pub heading_level: u32,
    /// What lies on the card of the block.
    pub card: RmdCardKind,
    /// Whether the fragment is the markers beside the card in the next block.
    pub is_marker: bool,
}

/// Where a block with a card, or with a view of the app, lies between the edges of the document, in
/// points from the left edge.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdCardPlace {
    /// The left edge of the part of the width that the card can take.
    pub left: f64,
    /// The right edge of that part.
    pub right: f64,
    /// The space between the card and the edge of the document where the text around it starts.
    pub leading_inset: f64,
    /// Whether that edge is the right one.
    pub is_right_to_left: bool,
    /// Whether the block has a view of the app that did not report its height at this width.
    pub needs_height: bool,
}

/// The rule of a quote around a card.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct RmdQuoteRule {
    /// The index of the record of the quote in the block.
    pub record: u32,
    /// The distance in points of the rule from the edge that `leading_inset` counts from.
    pub distance: f64,
}

/// Returns whether a view should lay out what it shows between two heights before it draws it.
///
/// That is so when the view would show a block there that has only an estimated height or that lacks
/// its lines, and when it shows the document for the first time or after
/// `rmd_document_layout_discard_lines`.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` or `out_needs_layout` is null and when a
/// height is not a number, `RMD_RECURSIVE_CALL` during another call on the document, and
/// `RMD_POISONED` after a panic.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_needs_layout` is null or points to storage for a `bool`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_needs_layout(
    layout: Option<&RmdDocumentLayout>,
    start: f64,
    end: f64,
    out_needs_layout: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    read(
        Function::DocumentLayoutNeedsLayout,
        layout.filter(|_| are_heights(start, end)),
        out_needs_layout,
        false,
        |state| state.layout.needs_layout(start..end),
    )
}

/// Returns whether every block between two heights shows its latest text at the latest width and in
/// the latest style, without an estimated height there and with all of its lines.
///
/// A block that a view of the app shows counts as laid out, also before the view has a height.
///
/// The call returns the same statuses as `rmd_document_layout_needs_layout`.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_has_layout` is null or points to storage for a `bool`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_has_current_layout(
    layout: Option<&RmdDocumentLayout>,
    start: f64,
    end: f64,
    out_has_layout: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    read(
        Function::DocumentLayoutHasCurrentLayout,
        layout.filter(|_| are_heights(start, end)),
        out_has_layout,
        false,
        |state| state.layout.has_current_layout(start..end),
    )
}

/// Gives the places of the blocks that overlap some heights of the document, and of up to
/// `neighbors` blocks above and below them, from top to bottom.
///
/// The padding of a block counts as a part of it, also while the block has no height. A host then
/// finds a view of the app that needs a height as soon as its block arrives at the end of the
/// document. The markers beside a card are a block of their own. The heights from minus infinity to
/// infinity hold every block.
///
/// The call writes up to `capacity` blocks to `out_blocks` and sets `*out_count` to the number of
/// blocks that there are, which can exceed `capacity`. A caller whose array was too small calls
/// again with a larger one. `out_blocks` may be null when `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` or `out_count` is null, when `out_blocks`
/// is null with a nonzero capacity, and when a height is not a number. It returns
/// `RMD_RECURSIVE_CALL` during another call on the document, and `RMD_POISONED` after a panic.
/// Every other status than `RMD_OK` leaves `*out_count` at 0.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_blocks` points to `capacity` writable blocks unless `capacity` is 0, and they may be
/// uninitialized. `out_count` is null or points to aligned storage for a `size_t`, which may be
/// uninitialized. The outputs do not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_blocks(
    layout: Option<&RmdDocumentLayout>,
    start: f64,
    end: f64,
    neighbors: usize,
    out_blocks: *mut RmdPlacedBlock,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `out_blocks` points to `capacity` writable values that
    // nothing else uses during the call, unless `capacity` is 0.
    let out_blocks = unsafe { outputs(out_blocks, capacity) };
    let layout = layout.filter(|_| are_heights(start, end));
    list(
        Function::DocumentLayoutBlocks,
        layout,
        out_blocks,
        out_count,
        |state, out_blocks| {
            let blocks = state.layout.blocks_around(start..end, neighbors);
            write_all(blocks.map(|place| state.block(&place)), out_blocks)
        },
    )
}

/// Gives the place of a block by its id.
///
/// The `version` of `*out_block` is 0 when the document has no such block, and with any other status
/// than `RMD_OK`. The call returns the same statuses as `rmd_document_layout_state`.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_block` is null or points to aligned storage for a block, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_block(
    layout: Option<&RmdDocumentLayout>,
    id: u64,
    out_block: Option<&mut MaybeUninit<RmdPlacedBlock>>,
) -> RmdStatus {
    read(
        Function::DocumentLayoutBlock,
        layout,
        out_block,
        RmdPlacedBlock::EMPTY,
        |state| {
            let place = state.layout.block(id);
            place.map_or(RmdPlacedBlock::EMPTY, |place| state.block(&place))
        },
    )
}

/// Gives the fragments between two heights of the document, from top to bottom.
///
/// With `draws`, a fragment counts by its box and by the ink that reaches past it, which a view that
/// draws these heights needs. Without it, only the box counts.
///
/// The outputs and the statuses are those of `rmd_document_layout_blocks`.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_fragments` points to `capacity` writable fragments unless `capacity` is 0, and they may be
/// uninitialized. `out_count` is null or points to aligned storage for a `size_t`, which may be
/// uninitialized. The outputs do not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_fragments(
    layout: Option<&RmdDocumentLayout>,
    start: f64,
    end: f64,
    draws: bool,
    out_fragments: *mut RmdPlacedFragment,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `out_fragments` points to `capacity` writable values that
    // nothing else uses during the call, unless `capacity` is 0.
    let out_fragments = unsafe { outputs(out_fragments, capacity) };
    let layout = layout.filter(|_| are_heights(start, end));
    list(
        Function::DocumentLayoutFragments,
        layout,
        out_fragments,
        out_count,
        |state, out_fragments| {
            let heights = start..end;
            if draws {
                let fragments = state.layout.fragments_drawing_in(heights);
                write_all(fragments.map(RmdPlacedFragment::from), out_fragments)
            } else {
                let fragments = state.layout.fragments(heights);
                write_all(fragments.map(RmdPlacedFragment::from), out_fragments)
            }
        },
    )
}

/// Gives the fragments of a block by its id, from top to bottom.
///
/// There are none when the block has only an estimated height, or when the document has no such
/// block. The outputs and the statuses are those of `rmd_document_layout_blocks`.
///
/// # Safety
///
/// As for `rmd_document_layout_fragments`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_block_fragments(
    layout: Option<&RmdDocumentLayout>,
    id: u64,
    out_fragments: *mut RmdPlacedFragment,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `out_fragments` points to `capacity` writable values that
    // nothing else uses during the call, unless `capacity` is 0.
    let out_fragments = unsafe { outputs(out_fragments, capacity) };
    list(
        Function::DocumentLayoutBlockFragments,
        layout,
        out_fragments,
        out_count,
        |state, out_fragments| {
            let fragments = state.layout.fragments_of(id);
            write_all(fragments.map(RmdPlacedFragment::from), out_fragments)
        },
    )
}

/// Gives a fragment by its id.
///
/// The `serial` of `*out_fragment` is 0 when the element is not laid out, when the document no longer
/// has the block, and with any other status than `RMD_OK`. The call returns the same statuses as
/// `rmd_document_layout_state`.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_fragment` is null or points to aligned storage for a fragment, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_fragment(
    layout: Option<&RmdDocumentLayout>,
    id: RmdFragmentId,
    out_fragment: Option<&mut MaybeUninit<RmdPlacedFragment>>,
) -> RmdStatus {
    find_fragment(
        Function::DocumentLayoutFragment,
        layout,
        out_fragment,
        |state| state.layout.fragment(id.into()),
    )
}

/// Gives the next fragment below another one, or the first one of the document when `id` is null.
///
/// It skips fragments whose lines `rmd_document_layout_discard_lines` took. The other one need not
/// be laid out. The `serial` of `*out_fragment` is 0 below the last fragment, when the document no
/// longer has the block of the other one, and with any other status than `RMD_OK`. The call
/// returns the same statuses as `rmd_document_layout_state`.
///
/// # Safety
///
/// As for `rmd_document_layout_fragment`. `id` is null or readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_fragment_below(
    layout: Option<&RmdDocumentLayout>,
    id: Option<&RmdFragmentId>,
    out_fragment: Option<&mut MaybeUninit<RmdPlacedFragment>>,
) -> RmdStatus {
    let id = id.map(|&id| FragmentId::from(id));
    find_fragment(
        Function::DocumentLayoutFragmentBelow,
        layout,
        out_fragment,
        |state| state.layout.fragment_below(id),
    )
}

/// Gives the next fragment above another one, or the last one of the document when `id` is null.
///
/// It skips fragments whose lines `rmd_document_layout_discard_lines` took. The other one need not
/// be laid out. The `serial` of `*out_fragment` is 0 above the first fragment, when the document
/// no longer has the block of the other one, and with any other status than `RMD_OK`. The call
/// returns the same statuses as `rmd_document_layout_state`.
///
/// # Safety
///
/// As for `rmd_document_layout_fragment_below`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_fragment_above(
    layout: Option<&RmdDocumentLayout>,
    id: Option<&RmdFragmentId>,
    out_fragment: Option<&mut MaybeUninit<RmdPlacedFragment>>,
) -> RmdStatus {
    let id = id.map(|&id| FragmentId::from(id));
    find_fragment(
        Function::DocumentLayoutFragmentAbove,
        layout,
        out_fragment,
        |state| state.layout.fragment_above(id),
    )
}

/// Gives an element of the latest text of a block, which can be ahead of its fragments.
///
/// On `RMD_OK`, `*out_element` holds an element that the caller owns and frees with
/// `rmd_text_element_free`. It is null when the document has no such block, when the block has no
/// such element, and with any other status than `RMD_OK`. The call returns the same statuses as
/// `rmd_document_layout_state`.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_element` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_element(
    layout: Option<&RmdDocumentLayout>,
    block: u64,
    index: usize,
    out_element: Option<&mut MaybeUninit<*mut RmdTextElement>>,
) -> RmdStatus {
    read(
        Function::DocumentLayoutElement,
        layout,
        out_element,
        ptr::null_mut(),
        |state| {
            let element = state.layout.elements_of(block).get(index);
            element.map_or(ptr::null_mut(), |element| {
                Box::into_raw(Box::new(RmdTextElement::from(element)))
            })
        },
    )
}

/// Gives the code of a block as a reader copies it, in UTF-16.
///
/// The lines of the latest text are joined by line feeds, whatever ends them in the source, and the
/// last one ends without one. There are none when the document has no code block with the id. The
/// outputs and the statuses are those of `rmd_document_layout_blocks`.
///
/// # Safety
///
/// As for `rmd_document_layout_fragments`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_code(
    layout: Option<&RmdDocumentLayout>,
    id: u64,
    out_code: *mut u16,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `out_code` points to `capacity` writable values that
    // nothing else uses during the call, unless `capacity` is 0.
    let out_code = unsafe { outputs(out_code, capacity) };
    list(
        Function::DocumentLayoutCode,
        layout,
        out_code,
        out_count,
        |state, out_code| {
            let code = state.layout.code(id).unwrap_or_default();
            write_all(code.into_iter(), out_code)
        },
    )
}

/// Tells where a block with a card, or with a view of the app, lies between the edges of the
/// document, and where the rules of the quotes around it are.
///
/// Before the block has fragments, the lists and the quotes around it decide it in the latest style.
/// The card of a table or a formula keeps the width that its fragments fit until they are laid out
/// again.
///
/// The call writes up to `capacity` rules to `out_rules`, from the outer quote to the inner one, and
/// sets `*out_count` to the number of rules, which can exceed `capacity`. `out_rules` may be null
/// when `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout`, `out_place` or `out_count` is null, when
/// `out_rules` is null with a nonzero capacity, and when the document has no block with the id. It
/// returns `RMD_RECURSIVE_CALL` during another call on the document, and `RMD_POISONED` after a
/// panic. Every other status than `RMD_OK` leaves `*out_place` at zeros and `*out_count` at 0.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_place` is null or points to aligned storage for a place, and `out_count` to such storage for
/// a `size_t`. `out_rules` points to `capacity` writable rules unless `capacity` is 0. The outputs
/// may be uninitialized and do not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_card_place(
    layout: Option<&RmdDocumentLayout>,
    id: u64,
    out_place: Option<&mut MaybeUninit<RmdCardPlace>>,
    out_rules: *mut RmdQuoteRule,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_place = clear(out_place, RmdCardPlace::default());
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `out_rules` points to `capacity` writable values that
        // nothing else uses during the call, unless `capacity` is 0.
        let out_rules = unsafe { outputs(out_rules, capacity) };
        let (Some(layout), Some(out_place), Some(out_rules), Some(out_count)) =
            (layout, out_place, out_rules, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let place = layout.ask(Function::DocumentLayoutCardPlace, |state| {
            let mut platform = state.platform();
            let mut layouts = ElementLayouts::new(&mut platform);
            state.layout.card_place(id, &mut layouts)
        });
        match place {
            Ok(Some(place)) => {
                *out_place = RmdCardPlace::from(&place);
                let rules = place.insets.quote_rules.into_iter();
                let rules = rules.map(|(record, distance)| RmdQuoteRule { record, distance });
                *out_count = write_all(rules, out_rules);
                RMD_OK
            }
            Ok(None) => RMD_INVALID_ARGUMENT,
            Err(status) => status,
        }
    })
}

/// Runs an export that gives the parts of a document in an array.
fn list<T>(
    function: Function,
    layout: Option<&RmdDocumentLayout>,
    out_items: Option<&mut [MaybeUninit<T>]>,
    out_count: Option<&mut MaybeUninit<usize>>,
    work: impl FnOnce(&State, &mut [MaybeUninit<T>]) -> usize,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        let (Some(layout), Some(out_items), Some(out_count)) = (layout, out_items, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        write(
            layout.read(function, |state| work(state, out_items)),
            out_count,
        )
    })
}

/// Runs an export that gives one fragment.
fn find_fragment(
    function: Function,
    layout: Option<&RmdDocumentLayout>,
    out_fragment: Option<&mut MaybeUninit<RmdPlacedFragment>>,
    find: impl FnOnce(&State) -> Option<FragmentPlace<'_, Fragment>>,
) -> RmdStatus {
    read(
        function,
        layout,
        out_fragment,
        RmdPlacedFragment::EMPTY,
        |state| find(state).map_or(RmdPlacedFragment::EMPTY, RmdPlacedFragment::from),
    )
}

/// Writes values until the output runs out, and returns how many values there were.
pub(in crate::layout) fn write_all<T>(
    values: impl Iterator<Item = T>,
    out: &mut [MaybeUninit<T>],
) -> usize {
    let mut count = 0;
    for value in values {
        if let Some(slot) = out.get_mut(count) {
            slot.write(value);
        }
        count += 1;
    }
    count
}

pub(super) const fn are_heights(start: f64, end: f64) -> bool {
    !start.is_nan() && !end.is_nan()
}

impl State {
    /// Returns the place of a block in the form that the host reads.
    fn block(&self, place: &BlockPlace) -> RmdPlacedBlock {
        let style = self.layout.style_of_block(place);
        let style = RmdDocumentStyle::find(&self.styles, style);
        RmdPlacedBlock {
            id: place.id,
            version: place.version,
            index: place.index,
            top: place.top,
            height: place.height,
            estimate: place.estimate,
            top_padding: place.top_padding,
            bottom_padding: place.bottom_padding,
            marker_height: place.marker_height,
            fragments_width: place.fragments_width.unwrap_or(f64::NAN),
            first_fragment: place.first_fragment,
            fragment_count: place.fragment_count,
            element_count: place.element_count,
            style: style.map_or(ptr::null_mut(), RmdDocumentStyle::pointer),
            card: card_kind(place.card),
            content: part_content(place.content),
            kind: place.kind.map_or(0, |kind| kind as RmdRecordKind),
            heading_level: place.heading_level,
            is_in_view: place.is_in_view,
            shows_latest_text: place.shows_latest_text,
            is_finished: place.is_finished,
        }
    }
}

impl RmdPlacedBlock {
    const EMPTY: Self = Self {
        id: 0,
        version: 0,
        index: 0,
        top: 0.0,
        height: 0.0,
        estimate: 0.0,
        top_padding: 0.0,
        bottom_padding: 0.0,
        marker_height: 0.0,
        fragments_width: f64::NAN,
        first_fragment: 0,
        fragment_count: 0,
        element_count: 0,
        style: ptr::null_mut(),
        card: RMD_CARD_NONE,
        content: RMD_PART_TEXT,
        kind: 0,
        heading_level: 0,
        is_in_view: false,
        shows_latest_text: false,
        is_finished: false,
    };
}

impl RmdPlacedFragment {
    const EMPTY: Self = Self {
        id: RmdFragmentId {
            block: 0,
            version: 0,
            element: 0,
        },
        serial: 0,
        top: 0.0,
        object: ptr::null_mut(),
        heading_level: 0,
        card: RMD_CARD_NONE,
        is_marker: false,
    };
}

impl From<FragmentPlace<'_, Fragment>> for RmdPlacedFragment {
    fn from(place: FragmentPlace<'_, Fragment>) -> Self {
        let value = place.fragment.value.as_ref();
        Self {
            id: place.id.into(),
            serial: place.serial,
            top: place.top,
            object: value.map_or(ptr::null_mut(), Fragment::pointer),
            heading_level: place.heading_level,
            card: card_kind(place.card),
            is_marker: place.is_marker,
        }
    }
}

impl From<&CardPlace> for RmdCardPlace {
    fn from(place: &CardPlace) -> Self {
        let Range { start, end } = place.columns;
        Self {
            left: start,
            right: end,
            leading_inset: place.insets.leading,
            is_right_to_left: place.insets.is_right_to_left,
            needs_height: place.needs_height,
        }
    }
}

const fn card_kind(card: Option<CardKind>) -> RmdCardKind {
    match card {
        None => RMD_CARD_NONE,
        Some(CardKind::Code) => RMD_CARD_CODE,
        Some(CardKind::Table) => RMD_CARD_TABLE,
        Some(CardKind::Formula) => RMD_CARD_FORMULA,
    }
}
