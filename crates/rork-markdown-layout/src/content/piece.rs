//! Splits lists and quotes at the code blocks and tables inside them.

use std::collections::HashMap;
use std::ops::Range;

use rork_markdown_core::{Record, RecordKind};

use super::direction::FirstLetter;
use super::{Block, is_numbered, marker_digits, narrow, size};
use crate::display_list::WritingDirection;

/// The deepest level at which a code block or a table sits on a card of its own.
const MAX_CARD_DEPTH: u16 = 32;

/// What a part of a block holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartContent {
    /// The text of lists and quotes, without any code block or table on a card.
    Text,
    /// The markers of the list items whose first content is the card in the next piece.
    ///
    /// The layout places the markers beside the card instead of above it.
    Marker,
    /// A code block or a table on a card.
    Card,
}

/// The place of the first record of a piece in a list, an item or a quote around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ContainerPlace {
    /// The index of the container's record in the block.
    pub(super) record: u32,
    /// The position among the container's children of the child that holds the first record.
    pub(super) position: u32,
}

/// An ordered list that a piece holds only a part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct NumberedList {
    /// The index of the list's record in the block.
    pub(super) record: usize,
    /// The number of digits that the list keeps room for, which its last item sets.
    pub(super) marker_digits: u32,
}

/// A part of a list or a quote that the layout stacks as a block of its own.
///
/// A code block or a table inside a list or a quote sits on a card, as one at the root of the
/// document does. The list or the quote therefore splits at each of them into the text above the
/// card, the card and the text below it. The pieces follow each other in document order, and each
/// of them is laid out, estimated and scrolled apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Piece {
    /// What the piece holds.
    pub(super) content: PartContent,
    /// The indexes in the block of the records that belong to this piece alone.
    pub(super) records: Range<usize>,
    /// The lists, items and quotes that start before the piece and hold its first record,
    /// outermost first.
    pub(super) containers: Vec<ContainerPlace>,
    /// The ordered lists among `containers`, and those that start in the piece and go on after it.
    pub(super) numbered_lists: Vec<NumberedList>,
    /// The indexes in the block of the quotes that hold both the end of a piece of text and the
    /// card below it.
    pub(super) open_quotes: Vec<usize>,
    /// The direction of the text around a card, which decides the side that the card leaves free
    /// and that its markers lie on.
    ///
    /// It is that of the nearest paragraph with a letter above the card in the block, or below it
    /// when none lies above. In a block without such a paragraph, it is that of the first header
    /// row with a letter. It is `None` when no text gives a direction, and in a piece of text.
    pub(super) direction: Option<WritingDirection>,
    /// Whether no paragraph with a letter lies above a card, so that text below it can still
    /// change its direction.
    follows_text_below: bool,
}

impl Piece {
    /// Returns the number of digits that a list keeps room for when it is one of the numbered
    /// lists, or 0.
    pub(super) fn marker_digits(&self, list: usize) -> u32 {
        let mut lists = self.numbered_lists.iter();
        lists
            .find(|numbered| numbered.record == list)
            .map_or(0, |numbered| numbered.marker_digits)
    }

    /// Whether the piece starts with the block, as the text of a whole block does.
    fn starts_block(&self) -> bool {
        self.content == PartContent::Text && self.records.start == 0
    }
}

/// Returns the first record from which the elements of a piece differ from those of the piece that
/// stood at the same position before a change to the block, or `None` when no element differs.
///
/// A piece is `None` for a whole block. `record` is the index of the first changed record of the
/// block, and the record right before it can have a new end. The result is 0 when every element
/// differs.
pub(super) fn first_change(
    piece: Option<&Piece>,
    earlier: Option<&Piece>,
    record: usize,
) -> Option<usize> {
    let Some(piece) = piece else {
        return Some(if earlier.is_none_or(Piece::starts_block) {
            record
        } else {
            0
        });
    };
    let last = piece.records.end - 1;
    let Some(earlier) = earlier else {
        return Some(match (piece.starts_block(), piece.open_quotes.is_empty()) {
            (false, _) => 0,
            (true, true) => record,
            (true, false) => record.min(last),
        });
    };
    if piece.content != earlier.content
        || piece.records.start != earlier.records.start
        || piece.containers != earlier.containers
        || piece.direction != earlier.direction
    {
        return Some(0);
    }
    let mut first = (piece.records != earlier.records || piece.records.end >= record)
        .then(|| record.max(piece.records.start));
    let mut change = |record: usize| first = Some(first.map_or(record, |first| first.min(record)));
    for list in &piece.numbered_lists {
        let before = earlier
            .numbered_lists
            .iter()
            .find(|before| before.record == list.record);
        if before.is_some_and(|before| before.marker_digits != list.marker_digits) {
            if list.record < piece.records.start {
                return Some(0);
            }
            change(list.record);
        }
    }
    if piece.open_quotes != earlier.open_quotes {
        change(last);
    }
    first
}

/// The place in a block from which a search for its cards goes on.
#[derive(Clone, Debug, Default)]
pub(super) struct SearchStart {
    /// The index of the first record to look at.
    pub(super) record: usize,
    /// The lists, items and quotes that hold the record.
    pub(super) containers: Vec<ContainerPlace>,
}

/// Returns whether a block can hold a card, as lists and quotes do.
pub(super) fn can_split(block: &Block<'_>) -> bool {
    matches!(
        block.records.first().map(|root| root.kind),
        Some(RecordKind::List | RecordKind::Quote)
    )
}

/// Splits a block at the code blocks and tables inside its lists and quotes.
///
/// The search keeps the pieces in `kept`, collects the next piece from `first` and looks at the
/// records from `start` on, so that a change near the end of a block costs little. The result is
/// `None` when the block stays whole.
pub(super) fn split(
    block: &Block<'_>,
    kept: Vec<Piece>,
    first: SearchStart,
    start: &SearchStart,
) -> Option<Vec<Piece>> {
    if !can_split(block) {
        return None;
    }
    CardSearch::new(block, kept, first, start).pieces()
}

/// A list, an item or a quote whose children the search looks at.
#[derive(Clone, Copy, Debug)]
struct OpenContainer {
    record: usize,
    /// The index of the first record after the container.
    end: usize,
    /// The number of children that the search has reached, which counts the current one.
    reached: usize,
}

struct CardSearch<'a> {
    block: &'a Block<'a>,
    records: &'a [Record],
    end: usize,
    found: Vec<Piece>,
    open: Vec<OpenContainer>,
    index: usize,
    /// The first record of the piece that the search collects, with the containers around it.
    start: SearchStart,
    /// The number of children of each container that ended during the search, by its record.
    child_counts: HashMap<usize, usize>,
}

impl<'a> CardSearch<'a> {
    fn new(
        block: &'a Block<'a>,
        kept: Vec<Piece>,
        first: SearchStart,
        start: &SearchStart,
    ) -> Self {
        let records = block.records;
        let mut open: Vec<OpenContainer> = start
            .containers
            .iter()
            .map(|container| {
                let record = container.record as usize;
                OpenContainer {
                    record,
                    end: record + size(&records[record]),
                    reached: container.position as usize + 1,
                }
            })
            .collect();
        if let Some(last) = open.last_mut() {
            last.reached -= 1;
        }
        Self {
            block,
            records,
            end: records.first().map_or(0, size).min(records.len()),
            found: kept,
            open,
            index: start.record,
            start: first,
            child_counts: HashMap::new(),
        }
    }

    fn pieces(mut self) -> Option<Vec<Piece>> {
        let kept = self.found.len();
        while self.index < self.end {
            while self.open.last().is_some_and(|last| last.end <= self.index) {
                self.close_container();
            }
            if let Some(last) = self.open.last_mut() {
                last.reached += 1;
            }
            if self.index == self.start.record {
                self.start.containers = self.containers();
            }
            let record = self.records[self.index];
            let size = size(&record);
            match record.kind {
                RecordKind::List | RecordKind::Item | RecordKind::Quote => {
                    self.open.push(OpenContainer {
                        record: self.index,
                        end: self.index + size,
                        reached: 0,
                    });
                    self.index += 1;
                }
                RecordKind::Code | RecordKind::Table
                    if !self.open.is_empty() && record.depth < MAX_CARD_DEPTH =>
                {
                    self.push_card(self.index..(self.index + size).min(self.end));
                    self.index += size;
                    self.start = SearchStart {
                        record: self.index,
                        containers: Vec::new(),
                    };
                }
                _ => self.index += size,
            }
        }
        while !self.open.is_empty() {
            self.close_container();
        }
        if self.found.is_empty() {
            return None;
        }
        if self.start.record < self.end {
            let containers = std::mem::take(&mut self.start.containers);
            self.push(
                PartContent::Text,
                self.start.record..self.end,
                containers,
                Vec::new(),
            );
        }
        self.number_lists();
        self.direct_cards(kept);
        Some(self.found)
    }

    fn containers(&self) -> Vec<ContainerPlace> {
        self.open
            .iter()
            .map(|open| ContainerPlace {
                record: narrow(open.record),
                position: narrow(open.reached.saturating_sub(1)),
            })
            .collect()
    }

    /// Adds the text above a code block or a table, the markers beside it and its card.
    ///
    /// The markers are those of the containers that start right before the card, with nothing
    /// between them. Such containers have no text above the card.
    fn push_card(&mut self, card: Range<usize>) {
        let depth = self.open.len();
        let outer = (0..depth)
            .rev()
            .take_while(|&level| {
                let record = self.open[level].record;
                record >= self.start.record && record + depth - level == card.start
            })
            .last()
            .unwrap_or(depth);
        let first_marker = self.open.get(outer).map_or(card.start, |open| open.record);
        if self.start.record < first_marker {
            let open_quotes = self.open[..outer]
                .iter()
                .map(|open| open.record)
                .filter(|&record| self.records[record].kind == RecordKind::Quote)
                .collect();
            let containers = std::mem::take(&mut self.start.containers);
            self.push(
                PartContent::Text,
                self.start.record..first_marker,
                containers,
                open_quotes,
            );
        }
        let containers = self.containers();
        let holds_item = self.open[outer..]
            .iter()
            .any(|open| self.records[open.record].kind == RecordKind::Item);
        if holds_item {
            self.push(
                PartContent::Marker,
                first_marker..card.start,
                containers[..outer].to_vec(),
                Vec::new(),
            );
        }
        self.push(PartContent::Card, card, containers, Vec::new());
    }

    fn push(
        &mut self,
        content: PartContent,
        records: Range<usize>,
        containers: Vec<ContainerPlace>,
        open_quotes: Vec<usize>,
    ) {
        let open = self.open.iter().map(|open| open.record);
        let numbered_lists = containers
            .iter()
            .map(|container| container.record as usize)
            .chain(open.filter(|record| records.contains(record)))
            .filter(|&record| is_numbered(&self.records[record]))
            .map(|record| NumberedList {
                record,
                marker_digits: 0,
            })
            .collect();
        self.found.push(Piece {
            content,
            records,
            containers,
            numbered_lists,
            open_quotes,
            direction: None,
            follows_text_below: false,
        });
    }

    /// Ends the innermost list, item or quote, whose children the search has all seen.
    fn close_container(&mut self) {
        if let Some(container) = self.open.pop() {
            self.child_counts
                .insert(container.record, container.reached);
        }
    }

    /// Gives the ordered lists of the pieces their digits.
    ///
    /// A list that ended before the search began keeps its digits, which a piece below takes from
    /// the piece above it. The lists that hold the start of the search can have changed below it,
    /// so the pieces above it get their new digits too.
    fn number_lists(&mut self) {
        for index in 0..self.found.len() {
            let (above, rest) = self.found.split_at_mut(index);
            for list in &mut rest[0].numbered_lists {
                if let Some(&count) = self.child_counts.get(&list.record) {
                    list.marker_digits = marker_digits(&self.records[list.record], count);
                } else if let Some(known) = above.last().and_then(|piece| {
                    piece
                        .numbered_lists
                        .iter()
                        .find(|known| known.record == list.record)
                }) {
                    *list = *known;
                }
            }
        }
    }

    /// Gives the cards and their markers the direction of the text around them, as
    /// [`Piece::direction`] describes.
    ///
    /// The first `kept` pieces keep theirs, unless it comes from text below them. The search looks
    /// at each record at most once, so its time grows with the block even when many cards have no
    /// text between them.
    fn direct_cards(&mut self, kept: usize) {
        let last_kept = self.found[..kept]
            .iter()
            .rfind(|piece| piece.content != PartContent::Text)
            .filter(|piece| !piece.follows_text_below);
        let (first, mut searched, mut above) = match last_kept {
            Some(piece) => (kept, piece.records.end, piece.direction),
            None => (0, 0, None),
        };
        let mut undirected = 0;
        for index in first..self.found.len() {
            if self.found[index].content == PartContent::Text {
                continue;
            }
            let records = self.found[index].records.clone();
            above = self
                .direction_of_text((searched..records.start).rev())
                .or(above);
            searched = records.end;
            self.found[index].direction = above;
            self.found[index].follows_text_below = above.is_none();
            if above.is_none() {
                undirected = index + 1;
            }
        }
        let Some(last) = undirected.checked_sub(1) else {
            return;
        };
        let below = self
            .direction_of_text(self.found[last].records.end..self.end)
            .or_else(|| self.direction_of_header_rows(undirected));
        for piece in &mut self.found[..undirected] {
            if piece.follows_text_below {
                piece.direction = below;
            }
        }
    }

    /// Returns the direction of the first of some paragraphs and headings with a letter.
    fn direction_of_text(&self, records: impl Iterator<Item = usize>) -> Option<WritingDirection> {
        records
            .filter(|&index| {
                matches!(
                    self.records[index].kind,
                    RecordKind::Paragraph | RecordKind::Heading
                )
            })
            .find_map(|index| self.direction_under(index))
    }

    /// Returns the direction of the first header row with a letter in the tables among the first
    /// pieces.
    fn direction_of_header_rows(&self, pieces: usize) -> Option<WritingDirection> {
        self.found[..pieces]
            .iter()
            .filter(|piece| piece.content == PartContent::Card)
            .map(|piece| piece.records.start)
            .filter(|&table| {
                self.records[table].kind == RecordKind::Table
                    && self
                        .records
                        .get(table + 1)
                        .is_some_and(|row| row.kind == RecordKind::Row)
            })
            .find_map(|table| self.direction_under(table + 1))
    }

    /// Returns the direction of the first letter of the text under a record.
    ///
    /// A `<br>` in a row of a table breaks the line there, so its letters do not count. Each cell
    /// of a row is a paragraph of its own, so an isolate that a cell leaves open ends with the
    /// cell.
    fn direction_under(&self, index: usize) -> Option<WritingDirection> {
        let end = (index + size(&self.records[index])).min(self.records.len());
        let in_row = self.records[index].kind == RecordKind::Row;
        let mut letter = FirstLetter::default();
        let mut position = index;
        while position < end {
            let record = &self.records[position];
            position += 1;
            let text = match record.kind {
                RecordKind::InlineHtml if in_row && self.is_line_break(record) => {
                    position += size(record) - 1;
                    continue;
                }
                RecordKind::Cell => {
                    letter = FirstLetter::default();
                    continue;
                }
                RecordKind::Text => self.block.text(record.start..record.end),
                RecordKind::Replaced => self.block.string(record.values[0]),
                _ => continue,
            };
            if let Some(direction) = letter.direction(text) {
                return Some(direction);
            }
        }
        None
    }

    /// Returns whether inline HTML is a `<br>` tag.
    fn is_line_break(&self, html: &Record) -> bool {
        is_line_break(self.block.text(html.start..html.end))
    }
}

/// Returns whether an HTML tag is `<br>`, in any letter case and with or without a slash at its
/// end.
pub(crate) fn is_line_break(tag: &str) -> bool {
    tag.to_lowercase()
        .strip_prefix("<br")
        .and_then(|rest| rest.strip_suffix('>'))
        .is_some_and(|rest| matches!(rest.trim(), "" | "/"))
}
