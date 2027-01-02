//! The exports that find the places in the text of a document for a selection.

use std::cell::{OnceCell, RefCell};
use std::cmp::Ordering;
use std::mem::MaybeUninit;
use std::ops::Range;
use std::ptr;
use std::sync::Arc;

use rork_markdown_layout::block_text::BlockText;
use rork_markdown_layout::document::{
    Caret, DocumentText, HeldSelection, KeptTexts, LaidOutText, PlacedCard, SelectionLines,
    TextPosition, TextSelection, TextUnit, TouchedText,
};
use rork_markdown_layout::geometry::Affinity;

use super::super::collection::{RmdDocumentPosition, RmdDocumentSelection};
use super::super::host::{Drawn, Fragment};
use super::texts::SelectedTexts;
use super::touch::{RmdFrame, RmdTouchCard};
use super::{RmdDocumentLayout, write};
use crate::layout::{outputs, values};
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RMD_RECURSIVE_CALL, RmdStatus, clear,
    guarded, panic_if_selected,
};

/// A place in the text of a document with the line that its caret lies on.
///
/// The end of a wrapped line and the start of the next line are the same place, and so are the two
/// sides of a change of direction.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RmdCaret {
    /// The place, whose fragment has the `version` 0 when there is none.
    pub position: RmdDocumentPosition,
    /// Whether the caret belongs to the text before the place and not to the text after it.
    pub is_upstream: bool,
}

/// What a selection keeps of the texts that it lies in.
///
/// A document keeps no lines, so it lays an element out again when a finger asks for a place there.
/// The results stay here for the next question. They are those of at most 128 elements, and of fewer
/// long ones, of any number of documents. The texts of the elements with the two ends stay here too,
/// because a change of the text before an end ends the selection. So do the lines of these elements
/// from the latest job, so that text that still arrives there needs no second layout.
///
/// A view creates one with `rmd_selected_texts_create` when a selection starts and frees it with
/// `rmd_selected_texts_free` when the selection ends, also while a job of a document runs. One thread
/// at a time can use it, with the documents that it is passed along with. The host never reads its
/// fields.
#[derive(Debug, Default)]
pub struct RmdSelectedTexts {
    kept: RefCell<KeptTexts>,
    /// The texts that held the start and the end of the selection when it was held last.
    ends: RefCell<[Option<Arc<BlockText>>; 2]>,
    /// The lines of the elements that hold the ends, once the selection was held.
    lines: OnceCell<Arc<SelectionLines<Drawn>>>,
}

/// Creates the texts of a selection, which hold nothing yet.
///
/// The result is null only after a panic. Free it with `rmd_selected_texts_free`.
#[unsafe(no_mangle)]
pub extern "C" fn rmd_selected_texts_create() -> *mut RmdSelectedTexts {
    guarded(ptr::null_mut(), || {
        panic_if_selected(Function::SelectedTextsCreate);
        Box::into_raw(Box::default())
    })
}

/// Frees the texts of a selection, or does nothing for null.
///
/// # Safety
///
/// `texts` is null or comes from `rmd_selected_texts_create`. No call uses it now, and none does
/// afterward.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_selected_texts_free(texts: *mut RmdSelectedTexts) {
    guarded((), || {
        if !texts.is_null() {
            // SAFETY: The caller guarantees that the texts come from `rmd_selected_texts_create` and
            // that nothing uses them any longer.
            drop(unsafe { Box::from_raw(texts) });
        }
        panic_if_selected(Function::SelectedTextsFree);
    });
}

/// The text that a finger landed on.
///
/// Text can move while a finger rests on it, when new text arrives or the document gets another width.
/// The finger then means the text that it landed on, not the one below it now. Every scroll and every
/// tap starts with a finger that lands, so the core looks for the character under it only when
/// `rmd_document_layout_touched_point` asks after the text changed.
///
/// Create one with `rmd_document_layout_touched_text` and free it with `rmd_touched_text_free`. One
/// thread at a time can use it. The host never reads its fields.
#[derive(Debug)]
pub struct RmdTouchedText {
    touched: RefCell<TouchedText>,
    /// The lines that the reader saw, which tell what the images showed.
    drawn: Option<Arc<Drawn>>,
}

/// Notes the text that lies closest to a point where a finger landed.
///
/// On `RMD_OK`, `*out_touched` is the text, or null in a document that shows none and for a point that
/// is not finite. On another status, it is null too. The other arguments and the statuses are those of
/// `rmd_document_layout_caret_at`. The result stays valid when the document changes or is freed.
///
/// # Safety
///
/// As for `rmd_document_layout_caret_at`, with storage for a pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_touched_text(
    layout: Option<&RmdDocumentLayout>,
    x: f64,
    y: f64,
    cards: *const RmdTouchCard,
    card_count: usize,
    out_touched: Option<&mut MaybeUninit<*mut RmdTouchedText>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `cards` points to `card_count` readable cards, unless the
    // count is 0.
    let cards = unsafe { values(cards, card_count) };
    ask(
        Function::DocumentLayoutTouchedText,
        layout,
        None,
        cards,
        out_touched,
        |document| {
            let touched = document.touched_text(x, y)?;
            let place = document.document().fragment(touched.fragment());
            let shown = place.and_then(|place| place.fragment.value.as_ref());
            Some(Box::into_raw(Box::new(RmdTouchedText {
                touched: RefCell::new(touched),
                drawn: shown.map(|shown| Arc::clone(shown.drawn())),
            })))
        },
    )
}

/// Returns where a finger would be if it had moved along with the character that it landed on.
///
/// `x` and `y` of `rmd_document_layout_touched_text` are the place of the finger then. The character
/// moves with its element until the text of the element changes. Only after that does the core lay out
/// the element that the reader saw, once, to find the character in it.
///
/// `*out_has_point` is false once the document changed the text before the character or removed it. The
/// other arguments and the statuses are those of `rmd_document_layout_caret_at`, and a null `touched`
/// or output is an invalid argument too.
///
/// # Safety
///
/// As for `rmd_document_layout_caret_at`, without cards. `touched` is null or comes from
/// `rmd_document_layout_touched_text` of the same document, and no other thread uses it. `out_x`,
/// `out_y` and `out_has_point` are null or point to aligned storage, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_touched_point(
    layout: Option<&RmdDocumentLayout>,
    texts: Option<&RmdSelectedTexts>,
    touched: Option<&RmdTouchedText>,
    out_x: Option<&mut MaybeUninit<f64>>,
    out_y: Option<&mut MaybeUninit<f64>>,
    out_has_point: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let (out_x, out_y) = (clear(out_x, 0.0), clear(out_y, 0.0));
        let out_has_point = clear(out_has_point, false);
        let (Some(layout), Some(touched)) = (layout, touched) else {
            return RMD_INVALID_ARGUMENT;
        };
        let (Some(out_x), Some(out_y), Some(out_has_point)) = (out_x, out_y, out_has_point) else {
            return RMD_INVALID_ARGUMENT;
        };
        let unkept = RmdSelectedTexts::default();
        let texts = texts.unwrap_or(&unkept);
        let function = Function::DocumentLayoutTouchedPoint;
        let point = layout.ask(function, |state| {
            let drawn = touched.drawn.as_deref();
            let mut touched = touched
                .touched
                .try_borrow_mut()
                .map_err(|_| RMD_RECURSIVE_CALL)?;
            let mut kept = texts
                .kept
                .try_borrow_mut()
                .map_err(|_| RMD_RECURSIVE_CALL)?;
            let mut texts = SelectedTexts {
                layout: &state.layout,
                platform: state.platform(),
                kept: &mut kept,
                lines: texts.lines.get().map(Arc::as_ref),
            };
            let mut document = DocumentText::new(&state.layout, &[], &mut texts);
            Ok(document.touched_point(&mut touched, |touched| {
                SelectedTexts::earlier(&mut state.platform(), touched, drawn)
            }))
        });
        match point.and_then(|point| point) {
            Ok(point) => {
                *out_has_point = point.is_some();
                (*out_x, *out_y) = point.unwrap_or_default();
                RMD_OK
            }
            Err(status) => status,
        }
    })
}

/// Frees the text that a finger landed on, or does nothing for null.
///
/// # Safety
///
/// `touched` is null or comes from `rmd_document_layout_touched_text`. No call uses it now, and none
/// does afterward.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_touched_text_free(touched: *mut RmdTouchedText) {
    guarded((), || {
        if !touched.is_null() {
            // SAFETY: The caller guarantees that the text comes from
            // `rmd_document_layout_touched_text` and that nothing uses it any longer.
            drop(unsafe { Box::from_raw(touched) });
        }
        panic_if_selected(Function::TouchedTextFree);
    });
}

/// Finds the place in the text that lies closest to a point of the document.
///
/// `x` and `y` count in points from the top left corner of the document. Beside a card, the closest
/// text that the card shows has the place, and so does it in a table whose card shows only the space
/// around a cell there.
///
/// `cards` holds the cards at the height of the point, and can hold others. `texts` holds the texts
/// of the selection, or is null to keep nothing for the next question.
///
/// On `RMD_OK`, `*out_caret` is the place, or has a fragment with the `version` 0 in a document that
/// shows no text and for a point that is not finite. On another status, it has that too. The call
/// returns `RMD_INVALID_ARGUMENT` for null `layout` or `out_caret` and for null `cards` with a nonzero
/// count. It returns `RMD_RECURSIVE_CALL` while a call on the document or on `texts` runs, and
/// `RMD_PANIC` or `RMD_POISONED` as `RmdDocumentLayout` describes. It reads the cards only while it
/// runs and keeps no pointer.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create`, and `texts` is null or comes
/// from `rmd_selected_texts_create`. No other thread uses the two. `cards` points to `card_count`
/// readable cards unless `card_count` is 0. `out_caret` is null or points to aligned storage for an
/// `RmdCaret`, which may be uninitialized. Nothing writes the cards or uses that storage during the
/// call, and the two do not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_caret_at(
    layout: Option<&RmdDocumentLayout>,
    texts: Option<&RmdSelectedTexts>,
    x: f64,
    y: f64,
    cards: *const RmdTouchCard,
    card_count: usize,
    out_caret: Option<&mut MaybeUninit<RmdCaret>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `cards` points to `card_count` readable cards, unless the
    // count is 0.
    let cards = unsafe { values(cards, card_count) };
    ask(
        Function::DocumentLayoutCaretAt,
        layout,
        texts,
        cards,
        out_caret,
        |document| document.caret_at(x, y).map(RmdCaret::from),
    )
}

/// Finds the character that lies closest to a point of the document.
///
/// A formula counts as one character. At the edge of a card, this is the closest character on the
/// line that shows 8 points or half of it. In an empty cell of a table, it is the closest one of the
/// row.
///
/// The arguments and the statuses are those of `rmd_document_layout_caret_at`. `*out_range` has both
/// ends, or none when the closest element has no text and for a point that is not finite.
///
/// # Safety
///
/// As for `rmd_document_layout_caret_at`, with storage for an `RmdDocumentSelection`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_character_at(
    layout: Option<&RmdDocumentLayout>,
    texts: Option<&RmdSelectedTexts>,
    x: f64,
    y: f64,
    cards: *const RmdTouchCard,
    card_count: usize,
    out_range: Option<&mut MaybeUninit<RmdDocumentSelection>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `cards` points to `card_count` readable cards, unless the
    // count is 0.
    let cards = unsafe { values(cards, card_count) };
    ask(
        Function::DocumentLayoutCharacterAt,
        layout,
        texts,
        cards,
        out_range,
        |document| {
            let range: Range<TextPosition> = document.range_at(x, y, TextUnit::Character)?;
            Some(TextSelection::from(range).into())
        },
    )
}

/// Finds the character that a touch means when a card hides the word that was found for it.
///
/// A host that finds words with the text engine of its platform asks this after a touch, and then takes
/// the word of that character. It is the closest character on the line that shows 8 points or half of
/// it, apart from white space.
///
/// `word` is the word that the host found for the point and has both ends. The other arguments and the
/// statuses are those of `rmd_document_layout_caret_at`, and a null `word` is an invalid argument too.
/// `*out_range` has both ends, or none when enough of the word shows for the touch to mean it and where
/// no card shows text on the line.
///
/// # Safety
///
/// As for `rmd_document_layout_caret_at`, with storage for an `RmdDocumentSelection`. `word` is null or
/// points to a readable selection, which nothing writes during the call and which does not overlap
/// that storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_shown_character(
    layout: Option<&RmdDocumentLayout>,
    texts: Option<&RmdSelectedTexts>,
    x: f64,
    y: f64,
    cards: *const RmdTouchCard,
    card_count: usize,
    word: Option<&RmdDocumentSelection>,
    out_range: Option<&mut MaybeUninit<RmdDocumentSelection>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `cards` points to `card_count` readable cards, unless the
    // count is 0.
    let cards = unsafe { values(cards, card_count) };
    ask(
        Function::DocumentLayoutShownCharacter,
        layout.filter(|_| word.is_some()),
        texts,
        cards,
        out_range,
        |document| {
            let word = TextSelection::from(word?);
            let shown = document.shown_character(x, y, &(word.start?..word.end?))?;
            Some(TextSelection::from(shown).into())
        },
    )
}

/// Returns a word that the text engine of the platform found, with each formula as a word of its own.
///
/// Such an engine reads the source of a formula like other text. It finds words inside a formula and
/// takes the signs beside one together with its first letters.
///
/// `word` is the word around `position`, or the text that a move to the edge of a word passes. An end
/// that it lacks stands for a move that finds no further word. The move then still stops at a formula
/// in the rest of the text that is laid out.
///
/// On `RMD_OK`, `*out_word` is the formula that holds the place, or that starts there with `is_forward`
/// and ends there without it. Otherwise, it is `word` up to the closest formula on each side. It has no
/// end when the document no longer has the place. The other arguments and the statuses are those of
/// `rmd_document_layout_caret_at`, and a null `position` or `word` is an invalid argument too.
///
/// # Safety
///
/// As for `rmd_document_layout_caret_at`, without cards and with storage for an
/// `RmdDocumentSelection`. `position` and `word` are null or point to readable values, which nothing
/// writes during the call and which do not overlap that storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_word_beside_formulas(
    layout: Option<&RmdDocumentLayout>,
    texts: Option<&RmdSelectedTexts>,
    position: Option<&RmdDocumentPosition>,
    is_forward: bool,
    word: Option<&RmdDocumentSelection>,
    out_word: Option<&mut MaybeUninit<RmdDocumentSelection>>,
) -> RmdStatus {
    ask(
        Function::DocumentLayoutWordBesideFormulas,
        layout.filter(|_| position.is_some() && word.is_some()),
        texts,
        Some(&[]),
        out_word,
        |document| {
            let position = TextPosition::from(*position?);
            let word = document.word_beside_formulas(position, is_forward, &word?.into())?;
            Some(word.into())
        },
    )
}

/// Returns the line that a caret lies on, or the paragraph around it.
///
/// A line ends before the character that ends it, and a paragraph before its line feed. In a table,
/// each cell has lines of its own and is a paragraph. A formula that wraps lies on several lines, and
/// each of them holds all of it.
///
/// `is_line` asks for the line, and for the paragraph when it is false. `*out_range` has both ends, or
/// none when the document no longer has the place and for a line that is not laid out. The other
/// arguments and the statuses are those of `rmd_document_layout_caret_at`, and a null `caret` is an
/// invalid argument too.
///
/// # Safety
///
/// As for `rmd_document_layout_caret_at`, without cards and with storage for an
/// `RmdDocumentSelection`. `caret` is null or points to a readable `RmdCaret`, which nothing writes
/// during the call and which does not overlap that storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_text_around(
    layout: Option<&RmdDocumentLayout>,
    texts: Option<&RmdSelectedTexts>,
    caret: Option<&RmdCaret>,
    is_line: bool,
    out_range: Option<&mut MaybeUninit<RmdDocumentSelection>>,
) -> RmdStatus {
    ask(
        Function::DocumentLayoutTextAround,
        layout.filter(|_| caret.is_some()),
        texts,
        Some(&[]),
        out_range,
        |document| {
            let caret = Caret::from(*caret?);
            let range = if is_line {
                document.line_at(caret)
            } else {
                document.paragraph_at(caret.position)
            }?;
            Some(TextSelection::from(range).into())
        },
    )
}

/// Returns where the caret of a place lies, as tall as its line.
///
/// The frame starts at the caret and is `width` points wide. It counts from the top left corner of
/// the document, with the text of a card where the reader scrolled it. It ends at the edges of the
/// card, so a caret that the card hides has no width at the closer edge.
///
/// `cards` holds the card of the line, and can hold others. `*out_has_frame` is false when the
/// document has no such place and while its element is not laid out. The other arguments and the
/// statuses are those of `rmd_document_layout_caret_at`, and a null `caret` or `out_has_frame` is an
/// invalid argument too.
///
/// # Safety
///
/// As for `rmd_document_layout_caret_at`. `caret` is null or points to a readable `RmdCaret`, which
/// nothing writes during the call. `out_frame` and `out_has_frame` are null or point to aligned
/// storage, which may be uninitialized, and none of the storage overlaps.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_caret_frame(
    layout: Option<&RmdDocumentLayout>,
    texts: Option<&RmdSelectedTexts>,
    caret: Option<&RmdCaret>,
    width: f64,
    cards: *const RmdTouchCard,
    card_count: usize,
    out_frame: Option<&mut MaybeUninit<RmdFrame>>,
    out_has_frame: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `cards` points to `card_count` readable cards, unless the
    // count is 0.
    let cards = unsafe { values(cards, card_count) };
    let out_has_frame = clear(out_has_frame, false);
    let layout = layout.filter(|_| caret.is_some() && out_has_frame.is_some());
    ask(
        Function::DocumentLayoutCaretFrame,
        layout,
        texts,
        cards,
        out_frame,
        |document| {
            let frame = document.shown_caret_frame(caret.copied()?.into(), width)?;
            if let Some(has_frame) = out_has_frame {
                *has_frame = true;
            }
            Some(frame.into())
        },
    )
}

/// Moves a caret by a number of characters or lines, back or up with a negative one.
///
/// A formula counts as one character, and so does the step from one element into the next. A move by
/// lines ends on the last of them, at the place that lies closest below or above the caret. In a
/// table, the line below the last line of a cell is in the next row. Every move passes the elements
/// that are not laid out.
///
/// `cards` holds the cards at the heights of the caret and of the move, and can hold others.
/// `*out_caret` is the new place, or has a fragment with the `version` 0 when the text ends before the
/// move does. The other arguments and the statuses are those of `rmd_document_layout_caret_at`, and a
/// null `caret` is an invalid argument too.
///
/// # Safety
///
/// As for `rmd_document_layout_caret_at`. `caret` is null or points to a readable `RmdCaret`, which
/// nothing writes during the call and which does not overlap the storage of `out_caret`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_move_caret(
    layout: Option<&RmdDocumentLayout>,
    texts: Option<&RmdSelectedTexts>,
    caret: Option<&RmdCaret>,
    count: i64,
    is_by_lines: bool,
    cards: *const RmdTouchCard,
    card_count: usize,
    out_caret: Option<&mut MaybeUninit<RmdCaret>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `cards` points to `card_count` readable cards, unless the
    // count is 0.
    let cards = unsafe { values(cards, card_count) };
    ask(
        Function::DocumentLayoutMoveCaret,
        layout.filter(|_| caret.is_some()),
        texts,
        cards,
        out_caret,
        |document| {
            let mut caret = Caret::from(*caret?);
            let is_forward = count > 0;
            let x = if is_by_lines {
                document.caret_frame(caret)?.left
            } else {
                0.0
            };
            for _ in 0..count.unsigned_abs() {
                caret = match (is_by_lines, is_forward) {
                    (true, true) => document.caret_below(caret, x),
                    (true, false) => document.caret_above(caret, x),
                    (false, _) => next_character(document, caret, is_forward),
                }?;
            }
            Some(caret.into())
        },
    )
}

/// Returns the caret after or before the next character, past the elements that are not laid out.
///
/// It goes from fragment to fragment there, because the text of a long document can wait for its
/// layout as a whole.
fn next_character(
    document: &mut DocumentText<'_, Fragment>,
    caret: Caret,
    is_forward: bool,
) -> Option<Caret> {
    let moved = if is_forward {
        document.caret_after(caret, TextUnit::Character)
    } else {
        document.caret_before(caret, TextUnit::Character)
    }?;
    let layout = document.document();
    let reached = moved.position.fragment;
    let place = layout.fragment(reached);
    if place.is_some_and(|place| place.fragment.value.is_some()) {
        return Some(moved);
    }
    let (place, offset) = if is_forward {
        (layout.fragment_below(Some(reached))?, 0)
    } else {
        let place = layout.fragment_above(Some(reached))?;
        let length = place.fragment.value.as_ref()?.drawn().text_length;
        (place, u32::try_from(length).ok()?)
    };
    let fragment = place.id;
    Some(Caret {
        position: TextPosition { fragment, offset },
        affinity: Affinity::Downstream,
    })
}

/// The part of a selection on one line of a document, in one direction.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RmdSelectedArea {
    /// The area that the reader sees, in points from the top left corner of the document.
    ///
    /// An area that its card hides has no width and lies at the closest edge of the card.
    pub frame: RmdFrame,
    /// Where the area lies before its card scrolls, with the parts that the card hides. Without a
    /// card, it is the same as `frame`.
    ///
    /// On a card, it can reach far past the content on a side where the selection goes on outside the
    /// line. The highlight then ends where the content does.
    pub uncut: RmdFrame,
    /// The index of its card among those of the call, or the number of these cards for text on none
    /// of them.
    pub card: usize,
    /// Whether the text of the area runs from right to left.
    ///
    /// A selection that starts in such text starts at the right edge of the area, and one that ends
    /// there ends at the left edge. In other text it is the other way round.
    pub is_right_to_left: bool,
    /// Whether the selection starts in the area, at a place that the reader sees.
    pub contains_start: bool,
    /// Whether the selection ends in the area, at a place that the reader sees.
    pub contains_end: bool,
}

/// Finds what a selection covers in some heights of a document.
///
/// The areas come element by element from top to bottom, and those of a table row cell by cell. Each
/// one is as high as what its line holds, so the space between two elements has none. An area on a
/// card ends at the edges of the card. Those that the card hides come too, so that a highlight in the
/// content of the card needs no other call while the reader scrolls the card. An end of the selection
/// that the reader does not see, or that lies in text without lines, is in no area. A selection whose
/// start or end lies in another document covers all text up to that side.
///
/// `start` and `end` are heights in points from the top of the document, and `cards` holds the cards
/// between them. `texts` holds the texts of the selection, or is null to keep nothing for the next
/// question.
///
/// The call writes up to `capacity` areas to `out_areas` and sets `*out_count` to the number of areas
/// that there are, which can exceed `capacity`. A caller whose array was too small calls again with a
/// larger one. `out_areas` may be null when `capacity` is 0. There is no area when the document no
/// longer has an end that lies inside it.
///
/// The call returns `RMD_INVALID_ARGUMENT` for null `layout`, `selection` or `out_count`, for a null
/// array with a nonzero count or capacity, and when a height is not a number. The other statuses are
/// those of `rmd_document_layout_caret_at`, and each of them leaves `*out_count` at 0.
///
/// # Safety
///
/// As for `rmd_document_layout_caret_at`. `selection` is null or points to a readable selection.
/// `out_areas` points to `capacity` writable areas unless `capacity` is 0, and they may be
/// uninitialized. Nothing else uses the arguments during the call, and the outputs do not overlap
/// them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_selected_areas(
    layout: Option<&RmdDocumentLayout>,
    texts: Option<&RmdSelectedTexts>,
    selection: Option<&RmdDocumentSelection>,
    start: f64,
    end: f64,
    cards: *const RmdTouchCard,
    card_count: usize,
    out_areas: *mut RmdSelectedArea,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `cards` points to `card_count` readable cards, unless the
    // count is 0.
    let cards = unsafe { values(cards, card_count) };
    // SAFETY: The caller guarantees that `out_areas` points to `capacity` writable values that
    // nothing else uses during the call, unless `capacity` is 0.
    let mut out_areas = unsafe { outputs(out_areas, capacity) };
    let is_valid = selection.is_some() && out_areas.is_some() && !start.is_nan() && !end.is_nan();
    ask(
        Function::DocumentLayoutSelectedAreas,
        layout.filter(|_| is_valid),
        texts,
        cards,
        out_count,
        |document| {
            let areas = document.selection_areas_with_hidden(&selection?.into(), start..end);
            for (out, area) in out_areas.as_mut()?.iter_mut().zip(&areas) {
                out.write(RmdSelectedArea {
                    frame: area.frame.into(),
                    uncut: area.uncut.into(),
                    card: area.card.unwrap_or(card_count),
                    is_right_to_left: area.is_right_to_left,
                    contains_start: area.contains_start,
                    contains_end: area.contains_end,
                });
            }
            Some(areas.len())
        },
    )
}

/// Moves the ends of a selection to the edges of the characters and the formulas that hold them.
///
/// A selection without text stays without text. `*out_selection` has the ends of `selection`, or none
/// when the document no longer has one of them. The other arguments and the statuses are those of
/// `rmd_document_layout_caret_at`, and a null `selection` is an invalid argument too.
///
/// # Safety
///
/// As for `rmd_document_layout_caret_at`, without cards. `selection` is null or points to a readable
/// selection, which nothing writes during the call and which does not overlap the storage of
/// `out_selection`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_whole_characters(
    layout: Option<&RmdDocumentLayout>,
    texts: Option<&RmdSelectedTexts>,
    selection: Option<&RmdDocumentSelection>,
    out_selection: Option<&mut MaybeUninit<RmdDocumentSelection>>,
) -> RmdStatus {
    ask(
        Function::DocumentLayoutWholeCharacters,
        layout.filter(|_| selection.is_some()),
        texts,
        Some(&[]),
        out_selection,
        |document| {
            let whole = document.whole_characters(&selection?.into())?;
            Some(whole.into())
        },
    )
}

/// Remembers the texts of the elements that hold the ends of a selection, for
/// `rmd_document_layout_kept_selection`, and keeps the lines of their next layouts.
///
/// An end outside the document leaves what `texts` holds for that end. A selection that goes over
/// several documents therefore holds its start with one call and its end with another.
///
/// The call returns `RMD_INVALID_ARGUMENT` for a null argument, and the other statuses of
/// `rmd_document_layout_caret_at`.
///
/// # Safety
///
/// As for `rmd_document_layout_caret_at`. `selection` is null or points to a readable selection, which
/// nothing writes during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_hold_selection(
    layout: Option<&RmdDocumentLayout>,
    texts: Option<&RmdSelectedTexts>,
    selection: Option<&RmdDocumentSelection>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let (Some(layout), Some(texts), Some(selection)) = (layout, texts, selection) else {
            return RMD_INVALID_ARGUMENT;
        };
        let selection = TextSelection::from(selection);
        let function = Function::DocumentLayoutHoldSelection;
        let held = layout.with_texts(function, texts, |document| {
            let mut ends = texts
                .ends
                .try_borrow_mut()
                .map_err(|_| RMD_RECURSIVE_CALL)?;
            for (held, end) in ends.iter_mut().zip([selection.start, selection.end]) {
                if let Some(end) = end {
                    *held = document.text(end.fragment);
                }
            }
            Ok(())
        });
        let held = held.and_then(|()| layout.hold_lines(function, texts, &selection));
        write(held, &mut ())
    })
}

/// Returns a selection after the text of a document changed, or none when the change ended it.
///
/// The selection goes on while the text before each of its ends is still the text that
/// `rmd_document_layout_hold_selection` remembered. When new text joins the last selected character,
/// such as an accent after a letter, the selection holds all of it. An end outside the document is
/// left as it is.
///
/// `*out_selection` has the ends of `selection`, or none when the selection ended. The arguments and
/// the statuses are those of `rmd_document_layout_whole_characters`, and a null `texts` is an invalid
/// argument too.
///
/// # Safety
///
/// As for `rmd_document_layout_whole_characters`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_kept_selection(
    layout: Option<&RmdDocumentLayout>,
    texts: Option<&RmdSelectedTexts>,
    selection: Option<&RmdDocumentSelection>,
    out_selection: Option<&mut MaybeUninit<RmdDocumentSelection>>,
) -> RmdStatus {
    ask(
        Function::DocumentLayoutKeptSelection,
        layout.filter(|_| selection.is_some() && texts.is_some()),
        texts,
        Some(&[]),
        out_selection,
        |document| {
            let ends = texts?.ends.try_borrow().ok()?;
            let ends = ends.each_ref().map(Option::as_deref);
            let kept = document.kept_selection(&selection?.into(), ends)?;
            Some(kept.into())
        },
    )
}

/// Returns the order of two places in the text as -1, 0 or 1, where `*out_has_order` is false when
/// the document no longer has one of them.
///
/// The call returns `RMD_INVALID_ARGUMENT` for a null argument, `RMD_RECURSIVE_CALL` while a call on
/// the document runs and `RMD_POISONED` after a panic. Any other status than `RMD_OK` leaves zeros in
/// the outputs.
///
/// # Safety
///
/// `layout` is null or a document from `rmd_document_layout_create` that no other thread uses.
/// `out_order` and `out_has_order` are null or point to storage, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_layout_position_order(
    layout: Option<&RmdDocumentLayout>,
    first: RmdDocumentPosition,
    second: RmdDocumentPosition,
    out_order: Option<&mut MaybeUninit<i8>>,
    out_has_order: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let (out_order, out_has_order) = (clear(out_order, 0), clear(out_has_order, false));
        let (Some(layout), Some(out_order), Some(out_has_order)) =
            (layout, out_order, out_has_order)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let function = Function::DocumentLayoutPositionOrder;
        let order = layout.read_layout(function, |document| {
            document.position_order(first.into(), second.into())
        });
        match order {
            Ok(order) => {
                *out_has_order = order.is_some();
                *out_order = match order {
                    Some(Ordering::Less) => -1,
                    Some(Ordering::Equal) | None => 0,
                    Some(Ordering::Greater) => 1,
                };
                RMD_OK
            }
            Err(status) => status,
        }
    })
}

/// Runs an export that finds something in the text of a document, and writes its result.
fn ask<T: Default>(
    function: Function,
    layout: Option<&RmdDocumentLayout>,
    texts: Option<&RmdSelectedTexts>,
    cards: Option<&[RmdTouchCard]>,
    out: Option<&mut MaybeUninit<T>>,
    work: impl FnOnce(&mut DocumentText<'_, Fragment>) -> Option<T>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out = clear(out, T::default());
        let (Some(layout), Some(cards), Some(out)) = (layout, cards, out) else {
            return RMD_INVALID_ARGUMENT;
        };
        let cards: Vec<_> = cards.iter().map(PlacedCard::from).collect();
        let unkept = RmdSelectedTexts::default();
        let texts = texts.unwrap_or(&unkept);
        let found = layout.with_texts(function, texts, |texts| {
            let mut document = DocumentText::new(texts.layout, &cards, texts);
            Ok(work(&mut document).unwrap_or_default())
        });
        write(found, out)
    })
}

impl RmdDocumentLayout {
    /// Lets the texts of a selection keep the lines of the elements with its ends in the document.
    fn hold_lines(
        &self,
        function: Function,
        texts: &RmdSelectedTexts,
        selection: &TextSelection,
    ) -> Result<(), RmdStatus> {
        let elements = [selection.start, selection.end].map(|end| Some(end?.fragment));
        if elements == [None; 2] {
            return Ok(());
        }
        let document = ptr::from_ref(self).addr();
        let lines = texts.lines.get_or_init(Arc::default);
        lines.hold(document, elements);
        self.change(function, |state| {
            state.selection = Some(HeldSelection::new(document, lines));
        })
    }

    /// Runs work with the texts of the document, and keeps them with those of the selection.
    fn with_texts<T>(
        &self,
        function: Function,
        texts: &RmdSelectedTexts,
        work: impl FnOnce(&mut SelectedTexts<'_>) -> Result<T, RmdStatus>,
    ) -> Result<T, RmdStatus> {
        self.ask(function, |state| {
            let mut kept = texts
                .kept
                .try_borrow_mut()
                .map_err(|_| RMD_RECURSIVE_CALL)?;
            work(&mut SelectedTexts {
                layout: &state.layout,
                platform: state.platform(),
                kept: &mut kept,
                lines: texts.lines.get().map(Arc::as_ref),
            })
        })?
    }
}

impl From<RmdCaret> for Caret {
    fn from(caret: RmdCaret) -> Self {
        Self {
            position: caret.position.into(),
            affinity: if caret.is_upstream {
                Affinity::Upstream
            } else {
                Affinity::Downstream
            },
        }
    }
}

impl From<Caret> for RmdCaret {
    fn from(caret: Caret) -> Self {
        Self {
            position: caret.position.into(),
            is_upstream: caret.affinity == Affinity::Upstream,
        }
    }
}
