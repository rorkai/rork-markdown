//! The text that a reader selects in a document.

mod gestures;
mod texts;

use std::ops::Range;
use std::sync::Arc;

use rork_markdown_layout::block_text::BlockText;
use rork_markdown_layout::document::{
    CardContent, CopiedText, DocumentText, HeldSelection, KeptTexts, LaidOutText, PlacedCard,
    SelectedArea, TextPosition, TextSelection, TextUnit,
};

use super::{Document, Shown, with_document};
use crate::card::CardId;
use crate::drawing::whole;
use crate::elements::Fragment;
use crate::jni::{NativeMethod, RawEnvironment, Reference};
use crate::{Failure, call};

use gestures::{Handle, caret, joined};
pub(super) use texts::SelectedTexts;

/// Returns the functions that `CoreLibrary` declares for the selection in a document.
pub fn functions() -> [NativeMethod; 9] {
    [
        NativeMethod::new(c"documentSelect", c"(JFFI[B)Z", select as *const _),
        NativeMethod::new(c"documentDragSelection", c"(JFF[B)V", drag as *const _),
        NativeMethod::new(c"documentGrabHandle", c"(JZ)V", grab_handle as *const _),
        NativeMethod::new(c"documentClearSelection", c"(J)V", clear as *const _),
        NativeMethod::new(c"documentSelectedPart", c"(J)I", selected_part as *const _),
        NativeMethod::new(
            c"documentHasTextToCopy",
            c"(J)Z",
            has_text_to_copy as *const _,
        ),
        NativeMethod::new(c"documentCopyFits", c"(JI)Z", copy_fits as *const _),
        NativeMethod::new(c"documentSelectionAreas", c"(JII[B)[B", areas as *const _),
        NativeMethod::new(c"documentSelectedText", c"(JI)[B", copy as *const _),
    ]
}

/// How many bytes name a card and how far it is scrolled.
const SCROLLED_CARD: usize = 20;

/// How far in pixels a handle can lie past the edge of a card that shows it.
const TOLERANCE: f64 = 0.5;

/// The number of the document for its selection, which lies in no other one.
const DOCUMENT: usize = 0;

/// The text that the reader selected.
pub(super) struct Selected {
    /// The selected text, which is empty while a mouse that is pressed did not move yet.
    range: Range<TextPosition>,
    /// The texts of the elements that hold its start and its end, as the reader saw them last.
    earlier: [Arc<BlockText>; 2],
    /// What the reader selected first, from which a finger that stays down goes on by `unit`.
    origin: Range<TextPosition>,
    unit: TextUnit,
    /// The handle that a finger moves.
    handle: Option<Handle>,
    /// The revision of the layout whose text the selection fits.
    revision: u64,
}

/// How far the reader scrolled the cards of the document.
pub(super) struct ScrolledCards(Vec<(CardId, f64)>);

impl ScrolledCards {
    /// Reads the cards that are not at their start.
    ///
    /// Each has its id as [`Card::write`](crate::card::Card::write) gives it, which takes 16 bytes,
    /// and then the distance in whole pixels in 4.
    pub(super) fn read(bytes: &[u8]) -> Self {
        let cards = bytes.as_chunks::<SCROLLED_CARD>().0.iter().map(|card| {
            let number = |start: usize| {
                let bytes = card[start..start + 4].try_into().unwrap_or_default();
                i32::from_be_bytes(bytes)
            };
            let block = i64::from_be_bytes(card[..8].try_into().unwrap_or_default());
            let id = CardId::new(block, number(8), number(12));
            (id, f64::from(number(16)))
        });
        Self(cards.collect())
    }

    /// Returns how far the content of a card moved to the left.
    pub(super) fn offset(&self, id: CardId) -> f64 {
        let card = self.0.iter().find(|(card, _)| *card == id);
        card.map_or(0.0, |(_, offset)| *offset)
    }
}

impl Document {
    /// Selects the word or another unit of text at a point, or everything, and returns whether there
    /// is any.
    ///
    /// For a word in a link, that is the whole link, as in a `TextView`.
    fn select(&mut self, x: f64, y: f64, unit: TextUnit, cards: &ScrolledCards) -> bool {
        self.selected = None;
        let found = self.ask(cards, Some(y), |text| {
            if unit == TextUnit::Document {
                return text.whole_text();
            }
            if unit == TextUnit::Character {
                let place = text.caret_at(x, y)?.position;
                return Some(place..place);
            }
            if unit == TextUnit::Word {
                let character = text.range_at(x, y, TextUnit::Character)?;
                if let Some(link) = text.link_at(character.start) {
                    return Some(link);
                }
            }
            text.range_at(x, y, unit)
        });
        let Some(range) = found.flatten() else {
            self.end_selection();
            return false;
        };
        let origin = range.clone();
        self.keep(range, origin, unit, None)
    }

    /// Moves the end of the selection that a finger holds to a point.
    ///
    /// Without a handle, the selection goes from what the reader selected first to the unit at the
    /// point.
    fn drag(&mut self, x: f64, y: f64, cards: &ScrolledCards) {
        self.follow_text();
        let Some(selected) = self.selected.take() else {
            return;
        };
        let Selected {
            range,
            origin,
            unit,
            mut handle,
            ..
        } = selected;
        let moved = self.ask(cards, Some(y), |text| {
            if let Some(handle) = &mut handle {
                return handle.drag(text, &range, x, y);
            }
            let touched = if unit == TextUnit::Character {
                let place = text.caret_at(x, y)?.position;
                place..place
            } else {
                text.range_at(x, y, unit)?
            };
            joined(text, &origin, &touched)
        });
        self.keep(moved.flatten().unwrap_or(range), origin, unit, handle);
    }

    /// Lets the next [`drag`](Self::drag) move an end of the selection.
    fn grab_handle(&mut self, is_end: bool) {
        if let Some(selected) = &mut self.selected {
            selected.handle = Some(Handle::new(is_end));
        }
    }

    /// Ends the selection, and lets go of the texts and lines that only it needed.
    pub(super) fn end_selection(&mut self) {
        self.selected = None;
        if let Some(shown) = &mut self.shown {
            shown.kept = KeptTexts::default();
            shown.selection_lines = None;
            shown.elements.set_selection(None);
        }
    }

    /// Keeps a selection with the texts at its ends, and returns whether it holds any text.
    fn keep(
        &mut self,
        range: Range<TextPosition>,
        origin: Range<TextPosition>,
        unit: TextUnit,
        handle: Option<Handle>,
    ) -> bool {
        let Some(shown) = &mut self.shown else {
            return false;
        };
        let mut texts = SelectedTexts::new(&shown.layout, &mut shown.elements, &mut shown.kept);
        let mut text = |place: TextPosition| texts.text(place.fragment);
        let earlier = text(range.start).zip(text(range.end));
        let has_text = range.start != range.end;
        if earlier.is_some() {
            let ends = [range.start, range.end].map(|end| Some(end.fragment));
            let lines = shown.selection_lines.get_or_insert_default();
            lines.hold(DOCUMENT, ends);
            let selection = HeldSelection::new(DOCUMENT, lines);
            shown.elements.set_selection(Some(selection));
        }
        self.selected = earlier.map(|(start, end)| Selected {
            range,
            earlier: [start, end],
            origin,
            unit,
            handle,
            revision: shown.layout.revision(),
        });
        has_text && self.selected.is_some()
    }

    /// Ends the selection if the text up to its ends changed, and otherwise fits it to the text
    /// that shows now.
    fn follow_text(&mut self) {
        let revision = self.shown.as_ref().map(|shown| shown.layout.revision());
        let selected = self.selected.take();
        let Some(selected) = selected.filter(|_| revision.is_some()) else {
            return;
        };
        if revision == Some(selected.revision) {
            self.selected = Some(selected);
            return;
        }
        let [start, end] = &selected.earlier;
        let earlier = [Some(&**start), Some(&**end)];
        let selection = TextSelection::from(selected.range.clone());
        let kept = self.ask(&ScrolledCards(Vec::new()), None, |text| {
            let kept = text.kept_selection(&selection, earlier)?;
            let range = kept.start?..kept.end?;
            let origin = text.whole_characters(&selected.origin.clone().into());
            let origin = origin.and_then(|origin| Some(origin.start?..origin.end?));
            Some((origin.unwrap_or_else(|| range.clone()), range))
        });
        if let Some((origin, range)) = kept.flatten() {
            self.keep(range, origin, selected.unit, selected.handle);
        } else {
            self.end_selection();
        }
    }

    /// Returns the selected text, or `None` without any.
    fn selection(&mut self) -> Option<TextSelection> {
        self.follow_text();
        let range = &self.selected.as_ref()?.range;
        (range.start != range.end).then(|| range.clone().into())
    }

    fn is_whole_text(&mut self, selection: &TextSelection) -> bool {
        let whole = self.ask(&ScrolledCards(Vec::new()), None, |text| {
            text.whole_text().map(TextSelection::from)
        });
        whole.flatten() == Some(*selection)
    }

    /// Returns whether a copy of the selection has any text, which one of a thematic break or of
    /// empty code does not.
    fn has_text_to_copy(&mut self) -> bool {
        let Some(selection) = self.selection() else {
            return false;
        };
        let has_text = self.ask(&ScrolledCards(Vec::new()), None, |text| {
            text.has_text_to_copy(&selection)
        });
        has_text.unwrap_or_default()
    }

    /// Returns whether a copy of the selection has at most `length` UTF-16 code units of plain text.
    fn copy_fits(&mut self, length: usize) -> bool {
        let Some(selection) = self.selection() else {
            return true;
        };
        let fits = self.ask(&ScrolledCards(Vec::new()), None, |text| {
            text.copy_fits(&selection, length)
        });
        fits.unwrap_or(true)
    }

    fn copied(&mut self) -> Option<CopiedText> {
        let selection = self.selection()?;
        self.ask(&ScrolledCards(Vec::new()), None, |text| {
            text.copied(&selection)
        })
    }

    /// Returns what the selection covers in some heights, which is nothing without a selection.
    ///
    /// Every number has 32 bits and starts with its highest byte. The number of the areas comes
    /// first, then the left, top, right and bottom edge of each in whole pixels. After them come the
    /// handles at the start and at the end of the selection with these numbers.
    ///
    /// 1. Whether the document shows the handle, which is 0 or 1. A card can hide it, and it can
    ///    lie in text that is not laid out yet.
    /// 2. Where the handle lies, as the distance from the left, the top and the bottom of its line.
    /// 3. Whether the selected text lies to the right of the handle, which is 0 or 1.
    fn selection_areas(&mut self, heights: Range<f64>, cards: &ScrolledCards) -> Vec<u8> {
        let Some(selection) = self.selection() else {
            return Vec::new();
        };
        let Some(shown) = &mut self.shown else {
            return Vec::new();
        };
        shown.kept.start_frame();
        let placed = shown.placed_cards(heights.clone(), |id| cards.offset(id));
        let mut texts = SelectedTexts::new(&shown.layout, &mut shown.elements, &mut shown.kept);
        let mut text = DocumentText::new(&shown.layout, &placed, &mut texts);
        let areas = text.selection_areas(&selection, heights);
        let mut bytes = u32::try_from(areas.len())
            .unwrap_or(0)
            .to_be_bytes()
            .to_vec();
        for area in &areas {
            let frame = area.frame;
            for edge in [frame.left, frame.top, frame.right, frame.bottom] {
                bytes.extend(whole(edge).to_be_bytes());
            }
        }
        for (place, is_end) in [(selection.start, false), (selection.end, true)] {
            let frame = place.and_then(|place| text.caret_frame(caret(place, is_end)));
            let is_laid_out = frame.is_some();
            let frame = frame.unwrap_or_default();
            let columns = place.and_then(|place| columns(&placed, place, frame.top));
            let is_shown = columns.is_none_or(|columns| {
                (columns.start - TOLERANCE..=columns.end + TOLERANCE).contains(&frame.left)
            });
            let holds = |area: &&SelectedArea| {
                if is_end {
                    area.contains_end
                } else {
                    area.contains_start
                }
            };
            let area = areas.iter().find(holds);
            let is_left = area.map_or(!is_end, |area| area.is_right_to_left == is_end);
            let numbers = [
                i32::from(is_shown && is_laid_out),
                whole(frame.left),
                whole(frame.top),
                whole(frame.bottom),
                i32::from(is_left),
            ];
            for number in numbers {
                bytes.extend(number.to_be_bytes());
            }
        }
        bytes
    }

    /// Calls `ask` with what finds the text in the document, or returns `None` before the first
    /// layout.
    ///
    /// The cards that matter are those on the screen and at the height of a finger.
    fn ask<R>(
        &mut self,
        cards: &ScrolledCards,
        y: Option<f64>,
        ask: impl FnOnce(&mut DocumentText<'_, Fragment>) -> R,
    ) -> Option<R> {
        let shown = self.shown.as_mut()?;
        let placed = shown.cards_beside(cards, y);
        let mut texts = SelectedTexts::new(&shown.layout, &mut shown.elements, &mut shown.kept);
        Some(ask(&mut DocumentText::new(
            &shown.layout,
            &placed,
            &mut texts,
        )))
    }
}

impl Shown {
    /// Returns the cards on the screen and at the height of a finger, which is none without one.
    pub(super) fn cards_beside(&self, cards: &ScrolledCards, y: Option<f64>) -> Vec<PlacedCard> {
        let Some(y) = y.filter(|y| y.is_finite()) else {
            return Vec::new();
        };
        let visible = self.visible_area();
        let heights = visible.start.min(y)..visible.end.max(y.next_up());
        self.placed_cards(heights, |id| cards.offset(id))
    }
}

/// Returns the part of a card that shows a place of the text, or `None` for a place on no card.
fn columns(cards: &[PlacedCard], place: TextPosition, y: f64) -> Option<Range<f64>> {
    let holds = |card: &&PlacedCard| match card.content {
        CardContent::Block(block) => block == place.fragment.block,
        CardContent::Line { fragment, .. } => {
            fragment == place.fragment && card.frame.top <= y && y < card.frame.bottom
        }
    };
    cards.iter().find(holds).map(|card| card.columns.clone())
}

/// Returns the unit that Kotlin names by its place in `SelectionUnit`.
pub(super) fn unit(number: i32) -> Result<TextUnit, Failure> {
    let units = [
        TextUnit::Character,
        TextUnit::Word,
        TextUnit::Paragraph,
        TextUnit::Document,
    ];
    let index = usize::try_from(number).ok();
    let unit = index.and_then(|index| units.get(index)).copied();
    unit.ok_or_else(|| Failure::IllegalArgument(format!("The core has no unit {number}.")))
}

/// Selects a unit of text at a point, and returns whether there is any.
///
/// `cards` names those that the reader scrolled, as [`ScrolledCards::read`] describes.
pub(super) unsafe extern "system" fn select(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    x: f32,
    y: f32,
    number: i32,
    cards: Reference,
) -> bool {
    // SAFETY: The virtual machine passes the environment of the thread, and `MarkdownDocument` a
    // document that it has not freed and that no other call uses.
    unsafe {
        call(environment, |environment| {
            let unit = unit(number)?;
            let cards = ScrolledCards::read(&environment.all_bytes(cards)?);
            with_document(document, |document| {
                Ok(document.select(x.into(), y.into(), unit, &cards))
            })
        })
    }
}

/// Moves the end of the selection that a finger holds, as [`Document::drag`] describes.
pub(super) unsafe extern "system" fn drag(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    x: f32,
    y: f32,
    cards: Reference,
) {
    // SAFETY: As in `select`.
    unsafe {
        call(environment, |environment| {
            let cards = ScrolledCards::read(&environment.all_bytes(cards)?);
            with_document(document, |document| {
                document.drag(x.into(), y.into(), &cards);
                Ok(())
            })
        });
    }
}

/// Lets the next [`drag`] move the start or the end of the selection.
pub(super) unsafe extern "system" fn grab_handle(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    is_end: bool,
) {
    // SAFETY: As in `select`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.grab_handle(is_end);
                Ok(())
            })
        });
    }
}

/// Ends the selection.
pub(super) unsafe extern "system" fn clear(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) {
    // SAFETY: As in `select`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.end_selection();
                Ok(())
            })
        });
    }
}

/// Returns 0 without a selection, 2 when all of the text is selected and 1 for a part of it.
pub(super) unsafe extern "system" fn selected_part(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> i32 {
    // SAFETY: As in `select`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                Ok(match document.selection() {
                    None => 0,
                    Some(selection) if document.is_whole_text(&selection) => 2,
                    Some(_) => 1,
                })
            })
        })
    }
}

/// Returns what [`Document::has_text_to_copy`] describes.
pub(super) unsafe extern "system" fn has_text_to_copy(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> bool {
    // SAFETY: As in `select`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| Ok(document.has_text_to_copy()))
        })
    }
}

/// Returns what [`Document::copy_fits`] describes.
pub(super) unsafe extern "system" fn copy_fits(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    length: i32,
) -> bool {
    // SAFETY: As in `select`.
    unsafe {
        call(environment, |_| {
            let length = length.try_into().unwrap_or_default();
            with_document(document, |document| Ok(document.copy_fits(length)))
        })
    }
}

/// Returns the areas and the handles that [`Document::selection_areas`] describes.
pub(super) unsafe extern "system" fn areas(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    top: i32,
    bottom: i32,
    cards: Reference,
) -> Reference {
    // SAFETY: As in `select`.
    unsafe {
        call(environment, |environment| {
            let cards = ScrolledCards::read(&environment.all_bytes(cards)?);
            with_document(document, |document| {
                let areas = document.selection_areas(top.into()..bottom.into(), &cards);
                environment.byte_array(&areas)
            })
        })
    }
}

/// Returns a copy in a format, which is 0 for plain text, 1 for Markdown and 2 for HTML.
///
/// The HTML is empty for text without formatting.
pub(super) fn in_format(copied: &CopiedText, format: i32) -> String {
    match format {
        0 => copied.plain_text(),
        1 => copied.markdown(),
        _ => copied.html().unwrap_or_default(),
    }
}

/// Returns the selected text as UTF-8 in a format of [`in_format`], which is empty without a
/// selection.
pub(super) unsafe extern "system" fn copy(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    format: i32,
) -> Reference {
    // SAFETY: As in `select`.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                let copied = document.copied().unwrap_or_default();
                environment.byte_array(in_format(&copied, format).as_bytes())
            })
        })
    }
}
