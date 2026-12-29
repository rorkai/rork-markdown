//! The places in the text of a document, for a selection and for the moves of a caret.

use std::cmp::Ordering;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use super::anchor::{upper_holds, vertical_extent};
use super::block::Block;
use super::{CardContent, DocumentLayout, FragmentId, FragmentPlace, Frame, PlacedCard};
use crate::analysis::BreakIterator;
use crate::block_text::BlockText;
use crate::element_geometry::{ElementGeometry, SelectionArea};
use crate::element_layout::LaidOutElement;
use crate::geometry::{Affinity, Position};
use crate::text_units::TextUnits;

/// How far in points from a height the search for the closest fragment starts.
const FIRST_REACH: f64 = 64.0;

/// A place between two characters of a document.
///
/// A line break stands between two elements, so the end of one and the start of the next are two
/// places.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextPosition {
    /// The element that holds the place.
    pub fragment: FragmentId,
    /// The offset in UTF-16 code units in the text that the element shows.
    pub offset: u32,
}

/// A place in the text with the line that its caret lies on.
///
/// The end of a wrapped line and the start of the next line are the same place. The caret after the
/// text of the first line is upstream, and the one before the text of the next line is downstream.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Caret {
    /// The place.
    pub position: TextPosition,
    /// The side of the place that the caret belongs to.
    pub affinity: Affinity,
}

/// What a selection grows by and a caret moves by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextUnit {
    /// A grapheme cluster, or a formula.
    Character,
    /// A word, as [`TextUnits`] finds it.
    Word,
    /// The text on one line, which can be a part of a paragraph.
    Line,
    /// The text between two line feeds, or that of a table cell.
    Paragraph,
    /// All text.
    Document,
}

/// Gives the text of the elements of a document with their lines.
///
/// A host that keeps no lines lays the element out again. The answers for the elements on the screen
/// are asked for again and again while a finger moves, so such a host keeps those for a while.
pub trait LaidOutText {
    /// Returns an element as the document shows it, or `None` when it shows no text.
    fn laid_out(&mut self, element: FragmentId) -> Option<Arc<LaidOutElement>>;

    /// Returns the text of an element alone, with [what each record shows](BlockText::record_ranges),
    /// or `None` when it shows none.
    ///
    /// A copy asks for that of every selected element.
    fn text(&mut self, element: FragmentId) -> Option<Arc<BlockText>>;

    /// Returns what finds the words of a text such as Thai, or `None` without a dictionary.
    fn break_iterator(&self) -> Option<Arc<dyn BreakIterator>> {
        None
    }
}

/// Finds the carets, the selection and the units of text in a document.
///
/// Distances count from the top left corner of the document. `cards` holds the cards on the screen,
/// whose content lies where the reader scrolled it.
pub struct DocumentText<'a, T> {
    pub(super) document: &'a DocumentLayout<T>,
    cards: &'a [PlacedCard],
    pub(super) texts: &'a mut dyn LaidOutText,
}

impl<T> fmt::Debug for DocumentText<'_, T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DocumentText")
            .field("cards", &self.cards.len())
            .finish_non_exhaustive()
    }
}

impl<'a, T> DocumentText<'a, T> {
    /// Takes a document with the cards on the screen and the texts of its elements.
    pub fn new(
        document: &'a DocumentLayout<T>,
        cards: &'a [PlacedCard],
        texts: &'a mut dyn LaidOutText,
    ) -> Self {
        Self {
            document,
            cards,
            texts,
        }
    }

    /// Returns the caret that lies closest to a point, or `None` in a document that shows no text.
    pub fn caret_at(&mut self, x: f64, y: f64) -> Option<Caret> {
        let place = self.closest_fragment(x, y)?;
        let element = self.texts.laid_out(place.id)?;
        let geometry = ElementGeometry::new(&element, self.document.width());
        let position = geometry.position_at(self.shown_x(place.id, x), y - place.top);
        Some(caret(place.id, position))
    }

    /// Returns the unit of text under a point, or the closest one on the line that the height of the
    /// point finds. The result is `None` when the closest element has no text.
    ///
    /// For a word, a point on a space finds the word at the closer end of the space. A point on
    /// other text without a word finds only the character there.
    pub fn range_at(&mut self, x: f64, y: f64, unit: TextUnit) -> Option<Range<TextPosition>> {
        if unit == TextUnit::Document {
            return self.whole_text();
        }
        let place = self.closest_fragment(x, y)?;
        let element = self.texts.laid_out(place.id)?;
        let geometry = ElementGeometry::new(&element, self.document.width());
        let point = (self.shown_x(place.id, x), y - place.top);
        let character = geometry.character_at(point.0, point.1)?;
        let iterator = self.texts.break_iterator();
        let units = TextUnits::new(&element.text, iterator.as_deref());
        let range = match unit {
            TextUnit::Character | TextUnit::Document => character,
            TextUnit::Word => {
                let closest = geometry.position_at(point.0, point.1).offset;
                let under = units.word_at(character.start);
                under
                    .filter(|word| word.contains(&character.start))
                    .or_else(|| units.word_at(closest))
                    .unwrap_or(character)
            }
            TextUnit::Line => geometry.line_range(geometry.position_at(point.0, point.1))?,
            TextUnit::Paragraph => units.paragraph_at(character.start),
        };
        Some(positions(place.id, &range))
    }

    /// Returns the caret of a place as a frame without width, or `None` when its element is not laid
    /// out in the document.
    ///
    /// On a card, the frame lies where the reader scrolled the text, also when the card hides it.
    pub fn caret_frame(&mut self, caret: Caret) -> Option<Frame> {
        let place = self.document.fragment(caret.position.fragment)?;
        let element = self.texts.laid_out(place.id)?;
        let geometry = ElementGeometry::new(&element, self.document.width());
        let frame = geometry.caret_frame(position(caret))?;
        let shift = self.card_of(place.id).map_or(0.0, |card| card.offset);
        Some(frame.moved(-shift, place.top))
    }

    /// Returns the end of the unit of text after a caret, or `None` at the end of the document.
    ///
    /// A move by characters goes from the end of an element to the start of the next. A move by words
    /// goes to the end of the next word, and a move by paragraphs to the end of the next paragraph
    /// that has one. A move by lines goes to the end of the line, where it stays.
    pub fn caret_after(&mut self, caret: Caret, unit: TextUnit) -> Option<Caret> {
        self.moved(caret, unit, true)
    }

    /// Returns the start of the unit of text before a caret, or `None` at the start of the document.
    ///
    /// The moves are those of [`caret_after`](Self::caret_after) in the other direction.
    pub fn caret_before(&mut self, caret: Caret, unit: TextUnit) -> Option<Caret> {
        self.moved(caret, unit, false)
    }

    /// Returns the caret on the line below that lies closest to a distance from the left edge, or
    /// `None` on the last line of the document.
    ///
    /// A caller that moves several times passes the same `x` each time, so that a short line between
    /// two long ones does not move the caret aside. In a table, the line below the last line of a
    /// cell is in the next row.
    pub fn caret_below(&mut self, caret: Caret, x: f64) -> Option<Caret> {
        self.on_next_line(caret, x, true)
    }

    /// Returns the caret on the line above, as [`caret_below`](Self::caret_below) does.
    pub fn caret_above(&mut self, caret: Caret, x: f64) -> Option<Caret> {
        self.on_next_line(caret, x, false)
    }

    /// Returns what a selection covers in some heights of the document, from top to bottom.
    ///
    /// The areas on a card end at its edges, and those that the card hides are left out. The space
    /// between two elements has no area.
    pub fn selection_areas(
        &mut self,
        range: &Range<TextPosition>,
        heights: Range<f64>,
    ) -> Vec<SelectionArea> {
        let (start, end) = (range.start, range.end);
        let mut areas = Vec::new();
        for place in self.document.fragments_drawing_in(heights.clone()) {
            let at =
                |position: TextPosition| self.document.fragment_order(place.id, position.fragment);
            let (Some(after_start), Some(before_end)) = (at(start), at(end)) else {
                return Vec::new();
            };
            if after_start.is_lt() || before_end.is_gt() {
                continue;
            }
            let Some(element) = self.texts.laid_out(place.id) else {
                continue;
            };
            let first = if after_start.is_eq() { start.offset } else { 0 };
            let last = if before_end.is_eq() {
                end.offset
            } else {
                u32::MAX
            };
            let geometry = ElementGeometry::new(&element, self.document.width());
            let shown = heights.start - place.top..heights.end - place.top;
            let card = self.card_of(place.id);
            let found = geometry.selection_areas(&(first..last), &shown);
            areas.extend(found.into_iter().filter_map(|area| {
                let shift = card.map_or(0.0, |card| card.offset);
                let frame = area.frame.moved(-shift, place.top);
                let frame = card.map_or(frame, |card| frame.within(&card.columns));
                (frame.left <= frame.right).then_some(SelectionArea {
                    frame,
                    contains_start: area.contains_start && after_start.is_eq(),
                    contains_end: area.contains_end && before_end.is_eq(),
                    ..area
                })
            }));
        }
        areas
    }

    /// Returns a range that holds each character and each formula that it touches as a whole, or
    /// `None` when the document no longer has one of its elements.
    pub fn whole_characters(&mut self, range: &Range<TextPosition>) -> Option<Range<TextPosition>> {
        let mut edge = |position: TextPosition, is_end: bool| {
            let element = self.texts.laid_out(position.fragment)?;
            let units = TextUnits::new(&element.text, None);
            let character = units.character_with(position.offset);
            let offset = character.map_or(length(&element), |character| {
                if character.start == position.offset {
                    position.offset
                } else if is_end {
                    character.end
                } else {
                    character.start
                }
            });
            Some(TextPosition { offset, ..position })
        };
        Some(edge(range.start, false)?..edge(range.end, true)?)
    }

    /// Returns a selection after the text changed, or `None` when it ended with the change.
    ///
    /// `earlier` holds the texts that the elements at its start and at its end showed before. A
    /// selection goes on while each of these elements still shows the same text before the end that it
    /// holds. Text that arrives in a stream therefore leaves a selection alone, and so does the box of
    /// a task that changes. When the new text joins the last selected character, such as an accent
    /// after a letter, the selection holds all of it.
    pub fn kept_range(
        &mut self,
        range: &Range<TextPosition>,
        earlier: [&BlockText; 2],
    ) -> Option<Range<TextPosition>> {
        for (position, earlier) in [range.start, range.end].into_iter().zip(earlier) {
            let element = self.texts.laid_out(position.fragment)?;
            let end = position.offset as usize;
            if element.text.text.get(..end)? != earlier.text.get(..end)? {
                return None;
            }
        }
        self.whole_characters(range)
    }

    /// Returns all text of the document, or `None` when it shows none.
    pub fn whole_text(&mut self) -> Option<Range<TextPosition>> {
        let start = self.end_of_document(false)?;
        Some(start..self.end_of_document(true)?)
    }

    /// Returns the end or the start of the text of the document.
    fn end_of_document(&mut self, is_end: bool) -> Option<TextPosition> {
        let mut next = None;
        loop {
            let fragment = self.document.element_beside(next, !is_end)?;
            if let Some(element) = self.texts.laid_out(fragment) {
                let offset = if is_end { length(&element) } else { 0 };
                return Some(TextPosition { fragment, offset });
            }
            next = Some(fragment);
        }
    }

    fn moved(&mut self, from: Caret, unit: TextUnit, is_forward: bool) -> Option<Caret> {
        let TextPosition { fragment, offset } = from.position;
        let element = self.texts.laid_out(fragment)?;
        if unit == TextUnit::Line {
            let geometry = ElementGeometry::new(&element, self.document.width());
            let line = geometry.line_range(position(from))?;
            let place = if is_forward {
                Position {
                    offset: line.end,
                    affinity: Affinity::Upstream,
                }
            } else {
                Position {
                    offset: line.start,
                    affinity: Affinity::Downstream,
                }
            };
            return Some(caret(fragment, place));
        }
        let edge = self.end_of_document(is_forward)?;
        if edge == from.position {
            return None;
        }
        if unit == TextUnit::Document {
            return Some(downstream(edge));
        }
        let iterator = self.texts.break_iterator();
        let found = stop(&element, iterator.as_deref(), offset, unit, is_forward);
        if let Some(offset) = found {
            return Some(downstream(TextPosition { fragment, offset }));
        }
        let mut last = fragment;
        while let Some(fragment) = self.document.element_beside(Some(last), is_forward) {
            last = fragment;
            let Some(element) = self.texts.laid_out(fragment) else {
                continue;
            };
            let offset = if is_forward { 0 } else { length(&element) };
            let found = if unit == TextUnit::Character {
                Some(offset)
            } else {
                stop(&element, iterator.as_deref(), offset, unit, is_forward)
            };
            if let Some(offset) = found {
                return Some(downstream(TextPosition { fragment, offset }));
            }
        }
        Some(downstream(edge))
    }

    fn on_next_line(&mut self, from: Caret, x: f64, is_below: bool) -> Option<Caret> {
        let fragment = from.position.fragment;
        let element = self.texts.laid_out(fragment)?;
        let geometry = ElementGeometry::new(&element, self.document.width());
        let line = geometry.line_of(position(from))?;
        if let Some(line) = geometry.line_beside(line, is_below) {
            let found = geometry.position_on_line(line, self.moved_x(fragment, x));
            return Some(caret(fragment, found));
        }
        let mut last = fragment;
        while let Some(fragment) = self.document.element_beside(Some(last), is_below) {
            last = fragment;
            let is_marker = self.document.is_marker(fragment);
            let Some(element) = self.texts.laid_out(fragment).filter(|_| !is_marker) else {
                continue;
            };
            let geometry = ElementGeometry::new(&element, self.document.width());
            let x = self.moved_x(fragment, x);
            if let Some(line) = geometry.line_entered(is_below, x) {
                return Some(caret(fragment, geometry.position_on_line(line, x)));
            }
        }
        None
    }

    /// Returns the fragment whose box or ink holds a height, or the closest one.
    ///
    /// The markers beside a card count only for a point beside the card.
    fn closest_fragment(&self, x: f64, y: f64) -> Option<FragmentPlace<'a, T>> {
        let distance = |place: &FragmentPlace<'_, T>| {
            let (top, bottom) = vertical_extent(place.top, &place.fragment.metrics);
            (top - y).max(y - bottom).max(0.0)
        };
        let is_on_card = self.cards.iter().any(|card| card.frame.contains(x, y));
        let mut reach = FIRST_REACH;
        loop {
            let heights = y - reach..y + reach;
            let mut closest: Option<FragmentPlace<'a, T>> = None;
            for place in self.document.fragments_drawing_in(heights) {
                if place.is_marker && is_on_card {
                    continue;
                }
                let is_closer = closest.as_ref().is_none_or(|upper| {
                    match distance(&place).total_cmp(&distance(upper)) {
                        Ordering::Less => true,
                        Ordering::Greater => false,
                        Ordering::Equal => {
                            let upper_metrics = (upper.top, &upper.fragment.metrics);
                            let metrics = (place.top, &place.fragment.metrics);
                            distance(upper) == 0.0
                                && !upper.is_marker
                                && !upper_holds(y, upper_metrics, metrics)
                        }
                    }
                });
                if is_closer {
                    closest = Some(place);
                }
            }
            if closest.is_some() {
                return closest;
            }
            if y - reach < 0.0 && y + reach > self.document.height() {
                return None;
            }
            reach *= 4.0;
        }
    }

    fn card_of(&self, fragment: FragmentId) -> Option<&'a PlacedCard> {
        let content = CardContent::Block(fragment.block);
        self.cards.iter().find(|card| card.content == content)
    }

    /// Returns the distance from the left edge of an element to what shows at `x`, or at the closer
    /// edge of its card.
    fn shown_x(&self, fragment: FragmentId, x: f64) -> f64 {
        self.card_of(fragment).map_or(x, |card| {
            x.max(card.columns.start).min(card.columns.end) + card.offset
        })
    }

    /// Returns the distance from the left edge of an element to what lies at `x`, on or beside its
    /// card.
    fn moved_x(&self, fragment: FragmentId, x: f64) -> f64 {
        self.card_of(fragment).map_or(x, |card| x + card.offset)
    }
}

impl<T> DocumentLayout<T> {
    /// Returns the order of two places in the text, or `None` when the document no longer has the
    /// block of one of them.
    #[must_use]
    pub fn position_order(&self, first: TextPosition, second: TextPosition) -> Option<Ordering> {
        let order = self.fragment_order(first.fragment, second.fragment)?;
        Some(order.then(first.offset.cmp(&second.offset)))
    }

    fn fragment_order(&self, first: FragmentId, second: FragmentId) -> Option<Ordering> {
        let index = |id: FragmentId| {
            let block = self.index_of_version(id.block, id.version)?;
            Some((block, id.element))
        };
        Some(index(first)?.cmp(&index(second)?))
    }

    fn is_marker(&self, id: FragmentId) -> bool {
        self.index_of_version(id.block, id.version)
            .is_some_and(|index| self.blocks[index].is_marker())
    }

    /// Returns the element below another one, or above it, laid out or not. For `None`, it is the
    /// first or the last one of the document.
    ///
    /// A block that a view of the app shows has none, because its text is not that of the document.
    pub(super) fn element_beside(
        &self,
        id: Option<FragmentId>,
        is_below: bool,
    ) -> Option<FragmentId> {
        let mut rest = &self.blocks[..];
        if let Some(id) = id {
            let index = self.index_of_version(id.block, id.version)?;
            let block = &self.blocks[index];
            let next = if is_below {
                id.element.checked_add(1)
            } else {
                id.element.checked_sub(1)
            };
            let next = next.filter(|&next| next < block.elements.len());
            if let Some(element) = next.filter(|_| !block.is_in_view()) {
                return Some(FragmentId { element, ..id });
            }
            rest = if is_below {
                &self.blocks[index + 1..]
            } else {
                &self.blocks[..index]
            };
        }
        let has_text = |block: &&Block<T>| block.elements.len() > 0 && !block.is_in_view();
        let block = if is_below {
            rest.iter().find(has_text)
        } else {
            rest.iter().rfind(has_text)
        }?;
        Some(FragmentId {
            block: block.id,
            version: block.version,
            element: if is_below {
                0
            } else {
                block.elements.len() - 1
            },
        })
    }
}

/// Returns where a move by a character, a word or a paragraph stops in an element, or `None` when it
/// leaves the element.
fn stop(
    element: &LaidOutElement,
    break_iterator: Option<&dyn BreakIterator>,
    offset: u32,
    unit: TextUnit,
    is_forward: bool,
) -> Option<u32> {
    let units = TextUnits::new(&element.text, break_iterator);
    match (unit, is_forward) {
        (TextUnit::Word, true) => units.word_end_after(offset),
        (TextUnit::Word, false) => units.word_start_before(offset),
        (TextUnit::Paragraph, true) => {
            let mut offset = offset;
            loop {
                let end = units.paragraph_at(offset).end;
                if end > offset {
                    return Some(end);
                }
                offset = units.character_with(offset)?.end;
            }
        }
        (TextUnit::Paragraph, false) => {
            let mut offset = offset;
            loop {
                let start = units.paragraph_at(offset).start;
                if start < offset {
                    return Some(start);
                }
                offset = units.character_with(offset.checked_sub(1)?)?.start;
            }
        }
        (_, true) => Some(units.character_with(offset)?.end),
        (_, false) => Some(units.character_with(offset.checked_sub(1)?)?.start),
    }
}

fn length(element: &LaidOutElement) -> u32 {
    u32::try_from(element.text.text.len()).unwrap_or(u32::MAX)
}

fn caret(fragment: FragmentId, position: Position) -> Caret {
    Caret {
        position: TextPosition {
            fragment,
            offset: position.offset,
        },
        affinity: position.affinity,
    }
}

fn downstream(position: TextPosition) -> Caret {
    Caret {
        position,
        affinity: Affinity::Downstream,
    }
}

fn position(caret: Caret) -> Position {
    Position {
        offset: caret.position.offset,
        affinity: caret.affinity,
    }
}

fn positions(fragment: FragmentId, range: &Range<u32>) -> Range<TextPosition> {
    let position = |offset| TextPosition { fragment, offset };
    position(range.start)..position(range.end)
}
