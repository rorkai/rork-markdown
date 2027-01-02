//! The places in the text of a document, for a selection and for the moves of a caret.

use std::cmp::Ordering;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::RecordKind;

use super::anchor::{upper_holds, vertical_extent};
use super::block::Block;
use super::change::are_in_same_block;
use super::{
    CardContent, DocumentLayout, ElementRequest, Fragment, FragmentId, FragmentPlace, Frame,
    FrameHost, PlacedCard,
};
use crate::analysis::BreakIterator;
use crate::block_text::BlockText;
use crate::element_geometry::{ElementGeometry, SelectionArea};
use crate::element_layout::LaidOutElement;
use crate::fragment::TextRun;
use crate::geometry::{Affinity, Position};
use crate::text_units::TextUnits;

/// How far in points from a height the search for the closest fragment starts.
const FIRST_REACH: f64 = 64.0;

/// How far a caret can lie past the edge of a card that shows it, because the edges of glyphs are
/// rounded.
const TOLERANCE: f64 = 0.01;

/// How far in points an area reaches on a card where the selection goes on outside the line, which is
/// past the content of any card.
const PAST_CONTENT: f64 = 100_000.0;

/// The width in points of a character or another unit of text that has to show for a point beside it to
/// find it, unless half of it is less.
const SHOWN_WIDTH: f64 = 8.0;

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

/// The selected part of a document.
///
/// A selection can go on in another document. The end on that side is then `None`, and the selection
/// covers all text up to that edge of this document, also the text that arrives there later. A
/// selection inside one document has both ends, as `(start..end).into()` gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextSelection {
    /// Where the selection starts, or `None` when it starts above the document.
    pub start: Option<TextPosition>,
    /// Where the selection ends, or `None` when it ends below the document.
    pub end: Option<TextPosition>,
}

/// The part of a selection on one line of a document, in one direction.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SelectedArea {
    /// The area that the reader sees, as high as what the line holds.
    ///
    /// An area that its card hides has no width and lies at the closest edge of the card.
    pub frame: Frame,
    /// Where the area lies before its card scrolls, with the parts that the card hides. Without a
    /// card, it is the same as `frame`.
    ///
    /// On a card, it can reach far past the content on a side where the selection goes on outside the
    /// line. The highlight then ends where the content does.
    pub uncut: Frame,
    /// The index of its card among those that [`DocumentText::new`] got, or `None` for text on no
    /// card.
    pub card: Option<usize>,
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

impl TextSelection {
    /// Returns whether the selection goes on above or below the document.
    #[must_use]
    pub const fn goes_on(&self) -> bool {
        self.start.is_none() || self.end.is_none()
    }
}

impl From<Range<TextPosition>> for TextSelection {
    fn from(range: Range<TextPosition>) -> Self {
        Self {
            start: Some(range.start),
            end: Some(range.end),
        }
    }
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
/// A host that keeps no lines lays the element out with
/// [`lay_out_again`](DocumentLayout::lay_out_again). The answers for the elements on the screen
/// are asked for again and again while a finger moves, so such a host keeps those for a while.
pub trait LaidOutText {
    /// Returns an element as the document shows it, or `None` when it shows no text or when the
    /// platform has no lines for it.
    fn laid_out(&mut self, element: FragmentId) -> Option<Arc<LaidOutElement>>;

    /// Returns the text of an element alone, with [what each record shows](BlockText::record_ranges),
    /// or `None` when it shows none.
    ///
    /// Every element has a text, also one that is not laid out yet, so a selection can reach the end
    /// of a long document at once. A copy asks for the text of every selected element.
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
    pub(super) cards: &'a [PlacedCard],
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

    /// Returns the document, which knows the order of two places.
    #[must_use]
    pub const fn document(&self) -> &'a DocumentLayout<T> {
        self.document
    }

    /// Returns the caret that lies closest to a point.
    ///
    /// At the edge of a card, a table can show only the space around a cell and hide its text. The
    /// closest text on the line that shows then has the caret, as it does for a point beside the card.
    ///
    /// The result is `None` in a document that shows no text and for a point that is not finite.
    pub fn caret_at(&mut self, x: f64, y: f64) -> Option<Caret> {
        let place = self.closest_fragment(x, y)?;
        let element = self.texts.laid_out(place.id)?;
        Some(self.caret_in(place.id, &element, x, y - place.top))
    }

    /// Returns the caret of an element that lies closest to a point, whose height counts from the top
    /// of the element.
    pub(super) fn caret_in(
        &self,
        fragment: FragmentId,
        element: &LaidOutElement,
        x: f64,
        y: f64,
    ) -> Caret {
        let geometry = self.geometry(fragment, element);
        let is_row = !element.text.cells.is_empty();
        let x = match self.point_on_card(fragment, &geometry, x, y) {
            Some(point) if point.is_beside || is_row && point.is_by_hidden_text(&geometry) => {
                let shown = point.closest_shown(&geometry, |_| true);
                shown.map_or(point.x, |edges| point.x.max(edges.start).min(edges.end))
            }
            Some(point) => point.x,
            None => x,
        };
        caret(fragment, geometry.position_at(x, y))
    }

    /// Returns the unit of text under a point, or the closest one on the line that the height of the
    /// point finds. The result is `None` when the closest element has no text and for a point that is
    /// not finite.
    ///
    /// For a word, a point on a space finds the word at the closer end of the space. A point on
    /// other text without a word finds only the character there.
    ///
    /// At the edge of a card, that unit can lie where the card hides it. The point then finds the
    /// closest one on the line that shows, if there is one.
    pub fn range_at(&mut self, x: f64, y: f64, unit: TextUnit) -> Option<Range<TextPosition>> {
        let place = self.closest_fragment(x, y)?;
        if unit == TextUnit::Document {
            return self.whole_text();
        }
        let element = self.texts.laid_out(place.id)?;
        let geometry = self.geometry(place.id, &element);
        let y = y - place.top;
        let iterator = self.texts.break_iterator();
        let units = TextUnits::new(&element.text, iterator.as_deref());
        let unit_at = |x: f64| {
            let character = geometry.character_at(x, y)?;
            match unit {
                TextUnit::Character | TextUnit::Document => Some(character),
                TextUnit::Word => {
                    let closest = geometry.position_at(x, y).offset;
                    let under = units.word_at(character.start);
                    let word = under
                        .filter(|word| word.contains(&character.start))
                        .or_else(|| {
                            let is_space = is_white_space(&element.text, &character);
                            is_space.then(|| units.word_at(closest)).flatten()
                        });
                    Some(word.unwrap_or(character))
                }
                TextUnit::Line => geometry.line_range(geometry.line_closest_to(x, y)?),
                TextUnit::Paragraph => Some(units.paragraph_at(character.start)),
            }
        };
        let Some(point) = self.point_on_card(place.id, &geometry, x, y) else {
            return Some(positions(place.id, &unit_at(x)?));
        };
        let mut touched = None;
        if !point.is_beside {
            let range = unit_at(point.x)?;
            if point.can_mean_unit(&geometry, &units, &range) {
                return Some(positions(place.id, &range));
            }
            touched = Some(range);
        }
        let is_meant = |character: &Range<u32>| {
            unit != TextUnit::Word || !is_white_space(&element.text, character)
        };
        let shown = point.closest_shown(&geometry, is_meant);
        let range = match (shown, touched) {
            (Some(edges), _) => unit_at(f64::midpoint(edges.start, edges.end)),
            (None, Some(touched)) => Some(touched),
            (None, None) => unit_at(point.x),
        }?;
        Some(positions(place.id, &range))
    }

    /// Returns the text of the link that holds the character after a place, or `None` without a link
    /// there.
    pub fn link_at(&mut self, position: TextPosition) -> Option<Range<TextPosition>> {
        let text = self.texts.text(position.fragment)?;
        let index = text.runs.partition_point(|run| run.end <= position.offset);
        let link = text.runs.get(index)?.link?;
        let is_in_link = |run: &&TextRun| run.link == Some(link);
        let before = text.runs[..index]
            .iter()
            .rev()
            .take_while(is_in_link)
            .count();
        let after = text.runs[index..].iter().take_while(is_in_link).count();
        let first = index - before;
        let start = first.checked_sub(1).map_or(0, |last| text.runs[last].end);
        let end = text.runs[index + after - 1].end;
        Some(positions(position.fragment, &(start..end)))
    }

    /// Returns the character that a touch means when a card hides the word that was found for it.
    ///
    /// A host that finds the words with the text engine of its platform asks this after a touch, and
    /// then takes the word of that character. It is the closest one on the line that shows, apart from
    /// white space.
    ///
    /// The result is `None` when enough of `word` shows for the touch to mean it, and where no card
    /// shows text on the line.
    pub fn shown_character(
        &mut self,
        x: f64,
        y: f64,
        word: &Range<TextPosition>,
    ) -> Option<Range<TextPosition>> {
        let place = self.closest_fragment(x, y)?;
        let element = self.texts.laid_out(place.id)?;
        let geometry = self.geometry(place.id, &element);
        let y = y - place.top;
        let point = self.point_on_card(place.id, &geometry, x, y)?;
        let offset = |end: TextPosition, outside| {
            let is_inside = end.fragment == place.id;
            if is_inside { end.offset } else { outside }
        };
        let word = offset(word.start, 0)..offset(word.end, length(&element.text));
        let units = TextUnits::new(&element.text, None);
        if point.can_mean_unit(&geometry, &units, &word) {
            return None;
        }
        let edges = point.closest_shown(&geometry, |character| {
            !is_white_space(&element.text, character)
        })?;
        let character = geometry.character_at(f64::midpoint(edges.start, edges.end), y)?;
        Some(positions(place.id, &character))
    }

    /// Returns a word that the text engine of the platform found, with each formula as a word of its
    /// own.
    ///
    /// The engine reads the source of a formula like other text. It finds words inside a formula and
    /// takes the signs beside one together with its first letters.
    ///
    /// `word` is the word around `position`, or the text that a move to the edge of a word passes. An
    /// end that is `None` stands for a move that finds no further word. The move then still stops at a
    /// formula in the rest of the text that is laid out, which is the text that the engine reads.
    ///
    /// The result is the formula that holds the place, or that starts there for a question forward and
    /// ends there for a question backward. Otherwise, it is `word` up to the closest formula on each
    /// side. It is `None` when the document no longer has the place.
    pub fn word_beside_formulas(
        &mut self,
        position: TextPosition,
        is_forward: bool,
        word: &TextSelection,
    ) -> Option<TextSelection> {
        if !self.document.has_text_element(position.fragment) {
            return None;
        }
        let held = if is_forward {
            Some(position.offset)
        } else {
            position.offset.checked_sub(1)
        };
        let text = self.text_with_formulas(position.fragment);
        let formula = text
            .zip(held)
            .and_then(|(text, offset)| formula_with(&text, offset));
        if let Some(formula) = formula {
            return Some(positions(position.fragment, &formula).into());
        }
        let here = Some(position);
        let mut word = *word;
        if word.start != here {
            word.start = self
                .formula_edge(position, word.start, false)
                .or(word.start);
        }
        if word.end != here {
            word.end = self.formula_edge(position, word.end, true).or(word.end);
        }
        Some(word)
    }

    /// Returns the edge of the first formula that a move from a place outside the formulas comes to, or
    /// `None` when it comes to `limit` or to the end of the text that is laid out before that.
    fn formula_edge(
        &mut self,
        from: TextPosition,
        limit: Option<TextPosition>,
        is_forward: bool,
    ) -> Option<TextPosition> {
        let mut fragment = from.fragment;
        let mut offset = Some(from.offset);
        loop {
            if let Some(text) = self.text_with_formulas(fragment) {
                let offset = offset.unwrap_or(if is_forward { 0 } else { length(&text) });
                let edge = if is_forward {
                    let mut edges = text.formulas.iter().map(|formula| formula.range.start);
                    edges.find(|&start| start >= offset)
                } else {
                    let mut edges = text.formulas.iter().map(|formula| formula.range.end);
                    edges.rfind(|&end| end <= offset)
                };
                if let Some(offset) = edge {
                    let limit = limit.filter(|limit| limit.fragment == fragment);
                    let is_past = limit.is_some_and(|limit| {
                        if is_forward {
                            offset > limit.offset
                        } else {
                            offset < limit.offset
                        }
                    });
                    return (!is_past).then_some(TextPosition { fragment, offset });
                }
            }
            if limit.is_some_and(|limit| limit.fragment == fragment) {
                return None;
            }
            let next = if is_forward {
                self.document.fragment_below(Some(fragment))
            } else {
                self.document.fragment_above(Some(fragment))
            };
            fragment = next?.id;
            offset = None;
        }
    }

    /// Returns the text of an element with a formula, or `None` for any other element.
    ///
    /// Most text has no formula, and the text of a long paragraph takes a while to build.
    fn text_with_formulas(&mut self, fragment: FragmentId) -> Option<Arc<BlockText>> {
        let element = self.document.element(fragment)?;
        let is_formula = |kind| matches!(kind, RecordKind::Math | RecordKind::InlineMath);
        let mut kinds = element.records.iter().map(|record| record.kind);
        kinds.any(is_formula).then(|| self.texts.text(fragment))?
    }

    /// Returns the text on the line of a caret without the character that ends the line, or `None`
    /// when the element of the caret has no lines.
    pub fn line_at(&mut self, caret: Caret) -> Option<Range<TextPosition>> {
        let fragment = caret.position.fragment;
        let element = self.texts.laid_out(fragment)?;
        let geometry = self.geometry(fragment, &element);
        let line = geometry.line_range(geometry.line_of(position(caret))?)?;
        Some(positions(fragment, &line))
    }

    /// Returns the paragraph around a place without the line feed that ends it, or the text of the
    /// table cell around it, as [`TextUnits`] finds them.
    ///
    /// The result is `None` when the document no longer has the place.
    pub fn paragraph_at(&mut self, position: TextPosition) -> Option<Range<TextPosition>> {
        let text = self.texts.text(position.fragment)?;
        let paragraph = TextUnits::new(&text, None).paragraph_at(position.offset);
        Some(positions(position.fragment, &paragraph))
    }

    /// Returns the word that the character after a place belongs to, or else the word that ends at
    /// the place, or `None` without a word there.
    pub fn word_at(&mut self, position: TextPosition) -> Option<Range<TextPosition>> {
        let text = self.texts.text(position.fragment)?;
        let iterator = self.texts.break_iterator();
        let word = TextUnits::new(&text, iterator.as_deref()).word_at(position.offset)?;
        Some(positions(position.fragment, &word))
    }

    /// Returns the caret of a place as a frame without width, or `None` when its element is not laid
    /// out in the document.
    ///
    /// On a card, the frame lies where the reader scrolled the text, also when the card hides it.
    pub fn caret_frame(&mut self, caret: Caret) -> Option<Frame> {
        Some(self.caret_on_card(caret)?.0)
    }

    /// Returns the caret of a place as a frame of some width that starts where the caret lies, or
    /// `None` as [`caret_frame`](Self::caret_frame) does.
    ///
    /// On a card, the frame ends at the edges of the card. A caret that the card hides is a frame
    /// without width at the closer edge.
    pub fn shown_caret_frame(&mut self, caret: Caret, width: f64) -> Option<Frame> {
        let (frame, card) = self.caret_on_card(caret)?;
        let (mut left, mut right) = (frame.left, frame.left + width);
        if let Some(card) = card {
            let Range { start, end } = card.columns;
            left = left.min(end).max(start);
            right = right.min(end).max(start);
        }
        Some(Frame {
            left,
            right,
            ..frame
        })
    }

    /// Returns the caret of a place where the reader scrolled it, and the card that it lies on.
    fn caret_on_card(&mut self, caret: Caret) -> Option<(Frame, Option<&'a PlacedCard>)> {
        let place = self.document.fragment(caret.position.fragment)?;
        let element = self.texts.laid_out(place.id)?;
        let geometry = self.geometry(place.id, &element);
        let frame = geometry.caret_frame(position(caret))?;
        let card = self.card_of(place.id, geometry.line_of(position(caret)));
        let shift = card.map_or(0.0, |card| card.offset);
        Some((frame.moved(-shift, place.top), card))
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

    /// Returns what a selection covers in some heights of the document.
    ///
    /// The areas come element by element from top to bottom, and those of a table row cell by cell.
    /// The areas on a card end at its edges, and those that the card hides are left out. The space
    /// between two elements has no area. No area holds an end of the selection that lies outside the
    /// document or that the card hides. The result is empty when the document no longer has an end
    /// that lies inside it.
    pub fn selection_areas(
        &mut self,
        selection: &TextSelection,
        heights: Range<f64>,
    ) -> Vec<SelectedArea> {
        let mut areas = self.selection_areas_with_hidden(selection, heights);
        areas.retain(|area| {
            area.card.is_none_or(|index| {
                let card = &self.cards[index];
                let shown = area.uncut.moved(-card.offset, 0.0).within(&card.columns);
                shown.left <= shown.right
            })
        });
        areas
    }

    /// Returns what [`selection_areas`](Self::selection_areas) returns, and the areas that a card
    /// hides.
    ///
    /// A host that draws the highlight into the content of a card does not ask again while the reader
    /// scrolls the card.
    pub fn selection_areas_with_hidden(
        &mut self,
        selection: &TextSelection,
        heights: Range<f64>,
    ) -> Vec<SelectedArea> {
        let mut areas = Vec::new();
        if !self.has_ends(selection) {
            return areas;
        }
        for place in self.document.fragments_drawing_in(heights.clone()) {
            let order = |position: Option<TextPosition>| {
                let position = position?;
                self.document.fragment_order(place.id, position.fragment)
            };
            let after_start = order(selection.start).unwrap_or(Ordering::Greater);
            let before_end = order(selection.end).unwrap_or(Ordering::Less);
            if after_start.is_lt() || before_end.is_gt() {
                continue;
            }
            let Some(element) = self.texts.laid_out(place.id) else {
                continue;
            };
            let start = selection.start.filter(|_| after_start.is_eq());
            let end = selection.end.filter(|_| before_end.is_eq());
            let first = start.map_or(0, |start| start.offset);
            let last = end.map_or(u32::MAX, |end| end.offset);
            let geometry = self.geometry(place.id, &element);
            let shown = heights.start - place.top..heights.end - place.top;
            let is_row = !element.text.cells.is_empty();
            let found = geometry.selection_areas(&(first..last), &shown);
            areas.extend(found.iter().enumerate().flat_map(|(number, area)| {
                let mut uncut = area.frame.moved(0.0, place.top);
                let index = self.index_of_card(place.id, Some(area.line));
                let card = index.map(|index| &self.cards[index]);
                let line = &element.layout.fragment.lines[area.line];
                let indent = card
                    .filter(|card| matches!(card.content, CardContent::Line { .. }))
                    .and_then(|card| {
                        let next = element.layout.fragment.lines.get(area.line + 1);
                        let starts_above = first < line.text_start;
                        let goes_on = next.is_some_and(|next| last >= next.text_start);
                        let [left, right] = if line.is_right_to_left {
                            [goes_on, starts_above]
                        } else {
                            [starts_above, goes_on]
                        };
                        let [leftmost, rightmost] = outer_areas(&found, area.line);
                        let passes = [
                            left && leftmost == Some(number),
                            right && rightmost == Some(number),
                        ];
                        self.cover_beside_line(card, &mut uncut, line.is_right_to_left, passes)
                    });
                let is_seen = |end: Option<TextPosition>, affinity| {
                    let caret = end.and_then(|end| {
                        let offset = end.offset;
                        geometry.caret_frame(Position { offset, affinity })
                    });
                    caret.is_some_and(|caret| {
                        card.is_none_or(|card| {
                            let Range { start, end } = card.columns;
                            let x = caret.left - card.offset;
                            (start - TOLERANCE..=end + TOLERANCE).contains(&x)
                        })
                    })
                };
                let frame = if let Some(card) = card {
                    let moved = uncut.moved(-card.offset, 0.0);
                    let Range { start, end } = card.columns;
                    Frame {
                        left: moved.left.min(end).max(start),
                        right: moved.right.min(end).max(start),
                        ..moved
                    }
                } else {
                    if !is_row {
                        uncut.right = uncut.right.min(self.document.width()).max(uncut.left);
                    }
                    uncut
                };
                let indent = indent.map(|frame| SelectedArea {
                    frame,
                    uncut: frame,
                    is_right_to_left: line.is_right_to_left,
                    ..SelectedArea::default()
                });
                let area = SelectedArea {
                    frame,
                    uncut,
                    card: index,
                    is_right_to_left: area.is_right_to_left,
                    contains_start: area.contains_start && is_seen(start, Affinity::Downstream),
                    contains_end: area.contains_end && is_seen(end, Affinity::Upstream),
                };
                let (left, right) = if line.is_right_to_left {
                    (None, indent)
                } else {
                    (indent, None)
                };
                left.into_iter().chain([area]).chain(right)
            }));
        }
        areas
    }

    /// Returns what a selection covers beside a card with a single line, and runs the area on the card
    /// past its content on the sides where the selection goes on outside the line.
    ///
    /// The card with a wide part of a formula starts after the indent, which does not scroll with the
    /// card. A selection that started above the line covers it.
    fn cover_beside_line(
        &self,
        card: &PlacedCard,
        area: &mut Frame,
        is_right_to_left: bool,
        [passes_left, passes_right]: [bool; 2],
    ) -> Option<Frame> {
        let (starts_above, indent) = if is_right_to_left {
            (passes_right, card.columns.end..self.document.width())
        } else {
            (passes_left, 0.0..card.columns.start)
        };
        if passes_left {
            area.left = area.left.min(-PAST_CONTENT);
        }
        if passes_right {
            area.right = area.right.max(PAST_CONTENT);
        }
        (starts_above && indent.end - indent.start > TOLERANCE).then_some(Frame {
            left: indent.start,
            right: indent.end,
            ..*area
        })
    }

    /// Returns a selection that holds each character and each formula that it touches as a whole, or
    /// `None` when the document no longer has an end that lies inside it.
    ///
    /// A selection without text stays without text. Inside a character, it moves to its start.
    pub fn whole_characters(&mut self, selection: &TextSelection) -> Option<TextSelection> {
        if !self.has_ends(selection) {
            return None;
        }
        let mut edge = |position: TextPosition, is_end: bool| {
            let text = self.texts.text(position.fragment)?;
            let units = TextUnits::new(&text, None);
            let character = units.character_with(position.offset);
            let offset = character.map_or(length(&text), |character| {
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
        let mut moved = *selection;
        let has_text = selection.start != selection.end;
        for (end, is_end) in [(&mut moved.start, false), (&mut moved.end, has_text)] {
            if let Some(position) = end {
                *position = edge(*position, is_end)?;
            }
        }
        Some(moved)
    }

    /// Returns a selection after the text changed, or `None` when it ended with the change.
    ///
    /// `earlier` holds the texts that the elements at its start and at its end showed before. A
    /// selection goes on while each of these elements still shows the same text before the end that it
    /// holds. Text that arrives in a stream therefore leaves a selection alone, and so does the box of
    /// a task that changes. When the new text joins the last selected character, such as an accent
    /// after a letter, the selection holds all of it.
    ///
    /// An end outside the document has no element here. Its text in `earlier` is `None`, nothing in
    /// this document can end the selection there, and the text that arrives at that edge is selected.
    pub fn kept_selection(
        &mut self,
        selection: &TextSelection,
        earlier: [Option<&BlockText>; 2],
    ) -> Option<TextSelection> {
        for (position, earlier) in [selection.start, selection.end].into_iter().zip(earlier) {
            let Some(position) = position else {
                continue;
            };
            let text = self.texts.text(position.fragment)?;
            let end = position.offset as usize;
            if text.text.get(..end)? != earlier?.text.get(..end)? {
                return None;
            }
        }
        self.whole_characters(selection)
    }

    /// Returns whether the document has the text of each end that lies inside it.
    pub(super) fn has_ends(&self, selection: &TextSelection) -> bool {
        let ends = [selection.start, selection.end];
        ends.into_iter()
            .flatten()
            .all(|end| self.document.has_text_element(end.fragment))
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
            if let Some(text) = self.texts.text(fragment) {
                let offset = if is_end { length(&text) } else { 0 };
                return Some(TextPosition { fragment, offset });
            }
            next = Some(fragment);
        }
    }

    fn moved(&mut self, from: Caret, unit: TextUnit, is_forward: bool) -> Option<Caret> {
        let TextPosition { fragment, offset } = from.position;
        if unit == TextUnit::Line {
            let line = self.line_at(from)?;
            let place = if is_forward {
                Position {
                    offset: line.end.offset,
                    affinity: Affinity::Upstream,
                }
            } else {
                Position {
                    offset: line.start.offset,
                    affinity: Affinity::Downstream,
                }
            };
            return Some(caret(fragment, place));
        }
        if unit == TextUnit::Document {
            return self.moved_to_edge(from, is_forward);
        }
        let text = self.texts.text(fragment)?;
        let iterator = self.texts.break_iterator();
        let found = stop(&text, iterator.as_deref(), offset, unit, is_forward);
        if let Some(offset) = found {
            return Some(downstream(TextPosition { fragment, offset }));
        }
        let mut last = fragment;
        while let Some(fragment) = self.document.element_beside(Some(last), is_forward) {
            last = fragment;
            let Some(text) = self.texts.text(fragment) else {
                continue;
            };
            let offset = if is_forward { 0 } else { length(&text) };
            let found = if unit == TextUnit::Character {
                Some(offset)
            } else {
                stop(&text, iterator.as_deref(), offset, unit, is_forward)
            };
            if let Some(offset) = found {
                return Some(downstream(TextPosition { fragment, offset }));
            }
        }
        self.moved_to_edge(from, is_forward)
    }

    /// Returns the end or the start of the document, or `None` when the caret is there already.
    fn moved_to_edge(&mut self, from: Caret, is_end: bool) -> Option<Caret> {
        let edge = self.end_of_document(is_end)?;
        (edge != from.position).then(|| downstream(edge))
    }

    /// Returns the caret on the next line that a caret can move to.
    ///
    /// A formula that wraps has carets only at its two ends, so a line in the middle of it can give
    /// one on the line that the caret came from. The search then goes on to the line after it. So it
    /// does from the marker of a list item beside a card, whose first line is at the same height.
    fn on_next_line(&mut self, from: Caret, x: f64, is_below: bool) -> Option<Caret> {
        let fragment = from.position.fragment;
        let element = self.texts.laid_out(fragment)?;
        let geometry = self.geometry(fragment, &element);
        let start = geometry.line_of(position(from))?;
        let is_marker = self.document.is_marker(fragment);
        let beside = is_marker.then(|| {
            let frame = geometry.caret_frame(position(from))?;
            Some(frame.moved(0.0, self.document.fragment(fragment)?.top))
        });
        let beside = beside.flatten();
        let mut next = geometry.line_beside(start, is_below);
        while let Some(line) = next {
            let x = self.moved_x(fragment, Some(line), x);
            let found = geometry.position_moved_to(line, x, is_below);
            let goes_on = geometry.line_of(found).is_some_and(|reached| {
                if is_below {
                    reached > start
                } else {
                    reached < start
                }
            });
            if goes_on {
                return Some(caret(fragment, found));
            }
            next = geometry.line_beside(line, is_below);
        }
        let mut last = fragment;
        while let Some(fragment) = self.document.element_beside(Some(last), is_below) {
            last = fragment;
            let is_marker = self.document.is_marker(fragment);
            let Some(element) = self.texts.laid_out(fragment).filter(|_| !is_marker) else {
                continue;
            };
            let geometry = self.geometry(fragment, &element);
            let mut entered = geometry.line_entered(is_below, self.moved_x(fragment, None, x));
            while let Some(line) = entered {
                let x = self.moved_x(fragment, entered, x);
                let found = geometry.position_moved_to(line, x, is_below);
                let is_beside =
                    beside
                        .zip(geometry.caret_frame(found))
                        .is_some_and(|(marker, caret)| {
                            let top = self
                                .document
                                .fragment(fragment)
                                .map_or(0.0, |place| place.top);
                            let middle = top + f64::midpoint(caret.top, caret.bottom);
                            marker.top <= middle && middle < marker.bottom
                        });
                if !is_beside {
                    return Some(caret(fragment, found));
                }
                entered = geometry.line_beside(line, is_below);
            }
        }
        None
    }

    /// Returns the fragment whose box or ink holds a height, or the closest one, and `None` for a
    /// point that is not finite, whose search would never end.
    ///
    /// For a point on the card of a block, only the text of that block counts. The row above some code
    /// can be closer to the text above the card. The markers beside a card count only for a point
    /// beside the card.
    pub(super) fn closest_fragment(&self, x: f64, y: f64) -> Option<FragmentPlace<'a, T>> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let distance = |place: &FragmentPlace<'_, T>| {
            let (top, bottom) = vertical_extent(place.top, &place.fragment.metrics);
            (top - y).max(y - bottom).max(0.0)
        };
        let mut under = self.cards.iter().filter(|card| card.frame.contains(x, y));
        let is_on_card = under.clone().next().is_some();
        let block = under.find_map(|card| match card.content {
            CardContent::Block(block) => Some(block),
            CardContent::Line { .. } => None,
        });
        let mut reach = FIRST_REACH;
        loop {
            let heights = y - reach..y + reach;
            let mut closest: Option<FragmentPlace<'a, T>> = None;
            for place in self.document.fragments_drawing_in(heights) {
                let is_beside = block.is_some_and(|block| block != place.id.block);
                if is_beside || (place.is_marker && is_on_card) {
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

    /// Returns the geometry of an element, which has no right edge when its text scrolls on a card.
    pub(super) fn geometry<'e>(
        &self,
        fragment: FragmentId,
        element: &'e LaidOutElement,
    ) -> ElementGeometry<'e> {
        let scrolls = self.cards.iter().any(|card| match card.content {
            CardContent::Block(block) => block == fragment.block,
            CardContent::Line { fragment: of, .. } => of == fragment,
        });
        let width = if scrolls {
            f64::INFINITY
        } else {
            self.document.width()
        };
        ElementGeometry::new(element, width)
    }

    /// Returns the card that a line of an element lies on, which is that of the line itself or that
    /// of the whole block.
    fn card_of(&self, fragment: FragmentId, line: Option<usize>) -> Option<&'a PlacedCard> {
        self.cards.get(self.index_of_card(fragment, line)?)
    }

    /// Returns the index of the card that [`card_of`](Self::card_of) returns.
    fn index_of_card(&self, fragment: FragmentId, line: Option<usize>) -> Option<usize> {
        let card_with = |content| self.cards.iter().position(|card| card.content == content);
        line.and_then(|line| card_with(CardContent::Line { fragment, line }))
            .or_else(|| card_with(CardContent::Block(fragment.block)))
    }

    /// Returns a point on or beside the card of a line in the coordinates of the element, or `None`
    /// for a line without a card.
    fn point_on_card(
        &self,
        fragment: FragmentId,
        geometry: &ElementGeometry<'_>,
        x: f64,
        y: f64,
    ) -> Option<CardPoint> {
        let card = self.card_of(fragment, geometry.line_closest_to(x, y))?;
        let Range { start, end } = card.columns;
        Some(CardPoint {
            x: x.min(end).max(start) + card.offset,
            y,
            shown: start + card.offset..end + card.offset,
            is_beside: x < start || x > end,
        })
    }

    /// Returns the distance from the left edge of an element to what lies at `x`, on or beside the
    /// card of a line.
    fn moved_x(&self, fragment: FragmentId, line: Option<usize>, x: f64) -> f64 {
        self.card_of(fragment, line)
            .map_or(x, |card| x + card.offset)
    }
}

impl<T> DocumentLayout<T> {
    /// Returns the order of two places in the text, or `None` when the document no longer has the
    /// text of one of them.
    #[must_use]
    pub fn position_order(&self, first: TextPosition, second: TextPosition) -> Option<Ordering> {
        if !self.has_text_element(first.fragment) || !self.has_text_element(second.fragment) {
            return None;
        }
        let order = self.fragment_order(first.fragment, second.fragment)?;
        Some(order.then(first.offset.cmp(&second.offset)))
    }

    /// Lays out an element again, as the document shows it, and returns what the host makes of it.
    ///
    /// This is for a host that keeps no lines and gets a selection on the element. The document
    /// itself stays as it is. An element that the document did not lay out yet lays out like its
    /// latest text. The result is `None` for a row of a table without columns so far, and when the
    /// document no longer has the element.
    pub fn lay_out_again<U>(&self, id: FragmentId, host: &mut dyn FrameHost<U>) -> Option<U> {
        self.lay_out_as_shown(id, host)?.value
    }

    /// Returns the fragment that [`lay_out_again`](Self::lay_out_again) makes of an element.
    pub(super) fn lay_out_as_shown<U>(
        &self,
        id: FragmentId,
        host: &mut dyn FrameHost<U>,
    ) -> Option<Fragment<U>> {
        let index = self.index_of_version(id.block, id.version)?;
        let block = &self.blocks[index];
        let shown = self.element(id)?;
        let style = self.style_of(block);
        let mut request = self.request(index, id.element..id.element + 1, style, host);
        request.width = block.fragments_width.unwrap_or(self.width);
        request.card_insets = self.shown_insets(block, host);
        let element = ElementRequest {
            block: &request,
            index: id.element,
            element: shown,
        };
        let place = self.fragment(id);
        let (metrics, value) = match &block.table {
            Some(table) => {
                let height = place.map_or(0.0, |place| place.fragment.metrics.height);
                host.row(&element, &table.measures, height)
            }
            None if place.is_none() && block.elements.kind() == Some(RecordKind::Table) => {
                return None;
            }
            None => host.element(&element),
        };
        Some(Fragment {
            element: Arc::clone(shown),
            metrics,
            value: Some(value),
        })
    }

    /// Returns the number of changes so far that a reader of the document's texts has to follow.
    pub(crate) const fn change_count(&self) -> u64 {
        self.changed.count()
    }

    /// Returns how many blocks from the top are as they were after the first `count` changes.
    ///
    /// A card splits its list or quote into several blocks, which are among them all or not at all.
    pub(crate) fn unchanged_block_count(&self, count: u64) -> usize {
        let Some(mut index) = self.changed.since(count) else {
            return self.blocks.len();
        };
        while let Some(above) = index.checked_sub(1)
            && let Some(block) = self.blocks.get(index)
            && are_in_same_block(self.blocks[above].id, block.id)
        {
            index = above;
        }
        index
    }

    /// Returns whether the document has a block among its first `count` ones.
    pub(crate) fn is_among_first(&self, block: u64, count: usize) -> bool {
        self.index(block).is_some_and(|index| index < count)
    }

    /// Returns a value that changes when a screen reader can read an element in another way although
    /// the element is the same.
    pub(crate) fn text_version(&self, id: FragmentId) -> TextVersion {
        let index = self.index_of_version(id.block, id.version);
        let block = index.map(|index| &self.blocks[index]);
        TextVersion {
            fragment: self.fragment(id).map(|place| place.serial),
            images: block.and_then(|block| block.images_revision),
            has_view: block.is_some_and(Block::has_view),
        }
    }

    /// Returns whether a code block shows a row above its code.
    pub(crate) fn has_code_headers(&self) -> bool {
        self.style.code_header_baseline.is_some()
    }

    /// Returns whether the document has the text of an element.
    pub(crate) fn has_text_element(&self, id: FragmentId) -> bool {
        self.has_element(id, Block::text_element_count)
    }

    /// Returns whether a screen reader reads an element, as [`read_below`](Self::read_below) finds
    /// them.
    pub(crate) fn is_read(&self, id: FragmentId) -> bool {
        self.has_element(id, Block::read_element_count)
    }

    fn has_element(&self, id: FragmentId, count: impl Fn(&Block<T>) -> usize) -> bool {
        let index = self.index_of_version(id.block, id.version);
        index.is_some_and(|index| id.element < count(&self.blocks[index]))
    }

    fn fragment_order(&self, first: FragmentId, second: FragmentId) -> Option<Ordering> {
        let index = |id: FragmentId| {
            let block = self.index_of_version(id.block, id.version)?;
            Some((block, id.element))
        };
        Some(index(first)?.cmp(&index(second)?))
    }

    pub(super) fn is_marker(&self, id: FragmentId) -> bool {
        self.index_of_version(id.block, id.version)
            .is_some_and(|index| self.blocks[index].is_marker())
    }

    /// Returns the element below another one, or above it, laid out or not. For `None`, it is the
    /// first or the last one of the document.
    ///
    /// A block that a view of the app shows has none, because its text is not that of the document.
    pub(crate) fn element_beside(
        &self,
        id: Option<FragmentId>,
        is_below: bool,
    ) -> Option<FragmentId> {
        self.beside(id, is_below, Block::text_element_count)
    }

    /// Returns the element that a screen reader reads after another one, or the first one for `None`.
    ///
    /// A block that the app draws in a view of its own has one, which stands for the whole view.
    pub(crate) fn read_below(&self, id: Option<FragmentId>) -> Option<FragmentId> {
        self.beside(id, true, Block::read_element_count)
    }

    /// Returns the element below another one, or above it, of those that `count` gives a block.
    fn beside(
        &self,
        id: Option<FragmentId>,
        is_below: bool,
        count: fn(&Block<T>) -> usize,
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
            if let Some(element) = next.filter(|&next| next < count(block)) {
                return Some(FragmentId { element, ..id });
            }
            rest = if is_below {
                &self.blocks[index + 1..]
            } else {
                &self.blocks[..index]
            };
        }
        let has_text = |block: &&Block<T>| count(block) > 0;
        let block = if is_below {
            rest.iter().find(has_text)
        } else {
            rest.iter().rfind(has_text)
        }?;
        Some(FragmentId {
            block: block.id,
            version: block.version,
            element: if is_below { 0 } else { count(block) - 1 },
        })
    }
}

/// What a screen reader reads of an element apart from the text of the element itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TextVersion {
    fragment: Option<u64>,
    images: Option<u64>,
    /// Whether the app draws the block of the element in a view of its own.
    pub(crate) has_view: bool,
}

/// Returns whether a range of a text holds only white space.
fn is_white_space(text: &BlockText, range: &Range<u32>) -> bool {
    let units = text.text.get(range.start as usize..range.end as usize);
    let units = units.unwrap_or_default().iter().copied();
    char::decode_utf16(units).all(|character| character.is_ok_and(char::is_whitespace))
}

/// Returns the numbers of the areas that reach furthest to the left and to the right on a line.
///
/// The space behind a formula can be an area without a width inside the line, so the order of the
/// areas does not tell.
fn outer_areas(areas: &[SelectionArea], line: usize) -> [Option<usize>; 2] {
    let on_line = || {
        let areas = areas.iter().enumerate();
        areas.filter(move |(_, area)| area.line == line)
    };
    let left = |area: &(usize, &SelectionArea)| area.1.frame.left;
    let right = |area: &(usize, &SelectionArea)| area.1.frame.right;
    let leftmost = on_line().min_by(|first, second| left(first).total_cmp(&left(second)));
    let rightmost = on_line().max_by(|first, second| right(first).total_cmp(&right(second)));
    [leftmost, rightmost].map(|area| area.map(|(number, _)| number))
}

/// A point on a card in the coordinates of the element that the card shows a part of.
struct CardPoint {
    /// The distance from the left, which is that of the closer edge for a point beside the card.
    x: f64,
    y: f64,
    /// What shows of the element between the edges of the card.
    shown: Range<f64>,
    is_beside: bool,
}

impl CardPoint {
    /// Returns the edges of what shows of the closest character on the line for which `is_meant` returns
    /// `true`, or `None` when the card shows none.
    fn closest_shown(
        &self,
        geometry: &ElementGeometry<'_>,
        is_meant: impl Fn(&Range<u32>) -> bool,
    ) -> Option<Range<f64>> {
        let distance = |edges: &Range<f64>| (edges.start - self.x).max(self.x - edges.end);
        geometry
            .clusters_between(&self.shown, self.y)
            .into_iter()
            .filter(|(text, _)| is_meant(text))
            .filter_map(|(_, edges)| self.shown_part(&edges))
            .min_by(|first, second| distance(first).total_cmp(&distance(second)))
    }

    /// Returns whether the closest character on the line, which is in the column of a table row that is
    /// closest to the point, is one that the card hides. An empty cell has none.
    fn is_by_hidden_text(&self, geometry: &ElementGeometry<'_>) -> bool {
        let character = geometry.character_at(self.x, self.y);
        character.is_some_and(|character| !self.can_mean(geometry, &character))
    }

    /// Returns whether a point on the card can mean a unit of the text, of which the card can show only
    /// the first or the last character.
    fn can_mean_unit(
        &self,
        geometry: &ElementGeometry<'_>,
        units: &TextUnits<'_>,
        unit: &Range<u32>,
    ) -> bool {
        let ends = [unit.start, unit.end.saturating_sub(1)].map(|at| units.character_with(at));
        let mut parts = ends.into_iter().flatten().chain([unit.clone()]);
        parts.any(|part| self.can_mean(geometry, &part))
    }

    /// Returns whether a point can mean a range of the text.
    ///
    /// On the card, it can where any of the range shows below it. A point beside the card means only text
    /// that shows enough for [`shown_part`](Self::shown_part).
    fn can_mean(&self, geometry: &ElementGeometry<'_>, range: &Range<u32>) -> bool {
        let areas = geometry.selection_areas(range, &(f64::NEG_INFINITY..f64::INFINITY));
        areas.iter().any(|area| {
            let edges = area.frame.left..area.frame.right;
            let is_at_point = !self.is_beside && edges.start <= self.x && self.x <= edges.end;
            let shown = self.cut(&edges);
            (is_at_point && shown.end - shown.start > TOLERANCE)
                || self.shown_part(&edges).is_some()
        })
    }

    /// Returns what the card shows between two edges of the text, or `None` when that is too little
    /// for a point beside it to find it.
    fn shown_part(&self, edges: &Range<f64>) -> Option<Range<f64>> {
        let shown = self.cut(edges);
        let width = shown.end - shown.start;
        let enough = ((edges.end - edges.start) / 2.0).min(SHOWN_WIDTH);
        (width > TOLERANCE && width >= enough).then_some(shown)
    }

    /// Returns two edges of the text, cut off at the edges of the card. The start lies behind the end
    /// when the card hides all between them.
    fn cut(&self, edges: &Range<f64>) -> Range<f64> {
        edges.start.max(self.shown.start)..edges.end.min(self.shown.end)
    }
}

/// Returns where a move by a character, a word or a paragraph stops in an element, or `None` when it
/// leaves the element.
fn stop(
    text: &BlockText,
    break_iterator: Option<&dyn BreakIterator>,
    offset: u32,
    unit: TextUnit,
    is_forward: bool,
) -> Option<u32> {
    let units = TextUnits::new(text, break_iterator);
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

/// Returns the formula that holds the code unit at `offset`.
fn formula_with(text: &BlockText, offset: u32) -> Option<Range<u32>> {
    let mut formulas = text.formulas.iter().map(|formula| &formula.range);
    formulas.find(|range| range.contains(&offset)).cloned()
}

pub(super) fn length(text: &BlockText) -> u32 {
    u32::try_from(text.text.len()).unwrap_or(u32::MAX)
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

pub(super) fn position(caret: Caret) -> Position {
    Position {
        offset: caret.position.offset,
        affinity: caret.affinity,
    }
}

fn positions(fragment: FragmentId, range: &Range<u32>) -> Range<TextPosition> {
    let position = |offset| TextPosition { fragment, offset };
    position(range.start)..position(range.end)
}
