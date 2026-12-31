//! The parts of a document that lay out on their own, which follow the text as it streams.
//!
//! A [`DocumentContent`] reads the blocks that a [`Parser`] found. It splits lists and quotes at
//! the code blocks and tables inside them, and splits each part into [`TextElement`]s that hold
//! copies of what they read. A host lays out the elements and stacks them.
//!
//! # Example
//!
//! ```
//! use rork_markdown_core::Parser;
//! use rork_markdown_layout::content::{DocumentContent, PartChange};
//!
//! let mut parser = Parser::new();
//! let mut content = DocumentContent::new();
//! let _ = parser.push(b"- One\n- Two\n");
//! let change = content.update(&mut parser);
//! assert_eq!(change.parts[0].change, PartChange::New);
//!
//! let _ = parser.push(b"- Three\n");
//! let change = content.update(&mut parser);
//! let (_, list) = content.part(0).unwrap();
//! assert_eq!(list.elements().len(), 3);
//! assert!(matches!(change.parts[0].change, PartChange::Elements { from: 1, .. }));
//! ```

mod direction;
mod elements;
mod part;
mod plain_text;

use std::collections::HashMap;
use std::ops::Range;

use rork_markdown_core::{
    Block as CoreBlock, Document, Parser, Record, RecordKind, RecordPosition, Source, Strings,
};

pub use elements::{
    Container, CutContainer, ElementCounts, LINES_PER_ELEMENT, TextElement, TextElements,
};
pub use part::PartContent;

pub(crate) use direction::FirstLetter;
pub(crate) use part::is_line_break;
use part::{Part, SearchStart};
use plain_text::PlainText;

/// The number of low bits of a part's id that hold the id of its block.
///
/// The bits above them hold the position of the part among the parts of its block. The parser
/// counts the ids of blocks up from 1, so they never reach those bits.
pub const PART_BLOCK_BITS: u32 = 40;

/// The bit that marks the id of a part of plain text, whose low bits hold its position.
pub const PLAIN_TEXT_PART: u64 = 1 << 63;

/// The flag of a record of waiting text that shows, because the wait took too long.
///
/// The parser never sets it. It stands beside the flag of an `inline-math` record whose closing
/// `$` can still arrive.
pub const SHOWS_WAITING_TEXT: u16 = 1 << 15;

/// The flag of an `inline-math` record whose text can still turn out to be a formula or a price.
pub(crate) const WAITS: u16 = 1 << 1;

/// The most records that waiting text takes after its own, which has at most 64 code units.
const MAX_WAITING_RECORDS: usize = 65;

/// The fewest digits that an ordered list keeps room for.
const MIN_MARKER_DIGITS: u32 = 2;

/// A block of the document with the strings and the source that its records reference.
struct Block<'a> {
    id: u64,
    records: &'a [Record],
    strings: &'a Strings,
    source: &'a Source,
    /// The start of the waiting text that shows, or `None` when none does.
    shown_wait: Option<u32>,
}

impl<'a> Block<'a> {
    /// Returns the source between two UTF-16 offsets.
    fn text(&self, range: Range<u32>) -> &'a str {
        let start = self.source.byte_offset(range.start as usize);
        let end = self.source.byte_offset(range.end as usize);
        self.source.text().get(start..end).unwrap_or("")
    }

    fn string(&self, id: u32) -> &'a str {
        self.strings.get(id).unwrap_or("")
    }
}

/// Returns the number of records in a record's subtree, which is at least 1 even for a record
/// whose size is wrong.
fn size(record: &Record) -> usize {
    (record.size as usize).max(1)
}

/// Returns the number of digits that an ordered list with a number of items keeps room for.
fn marker_digits(list: &Record, items: usize) -> u32 {
    let number = u64::from(list.values[0]) + (items as u64).saturating_sub(1);
    let digits = number.checked_ilog10().map_or(1, |power| power + 1);
    digits.max(MIN_MARKER_DIGITS)
}

/// Converts an index or a count to the width that records use.
///
/// A document has fewer than 2^32 code units, so the value never saturates.
fn narrow(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

/// How a part differs from the part with its id before a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartChange {
    /// The document had no part with this id.
    New,
    /// The part turned from text into the markers beside a card or into a card, or the other way
    /// round.
    Replaced,
    /// Elements changed, and the first of them comes at an index.
    ///
    /// The elements after it can be the same as before. [`ChangedPart::same_element_count`] counts
    /// those at the end of the part.
    Elements {
        /// The index of the first element that changed, or of the last element that stayed if the
        /// part only lost elements at its end.
        from: usize,
        /// The index in the block of the first record that changed. If the part only lost records
        /// at its end, it is the index of the last one that stayed or of the first one that is
        /// gone.
        record: usize,
    },
}

/// A part of the document that a change touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChangedPart {
    /// The index of the part in the document after the change.
    pub index: usize,
    /// The id of the part.
    pub id: u64,
    /// How the part changed.
    pub change: PartChange,
    /// The number of elements at the end of the part that are the same as before and have the same
    /// indexes.
    ///
    /// It is 0 unless `change` is [`PartChange::Elements`]. A host keeps the layouts of these
    /// elements, except for the rows of a table, whose columns depend on every row.
    pub same_element_count: usize,
}

/// What changed in the parts of a document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocumentContentChange {
    /// The parts that changed, from top to bottom.
    pub parts: Vec<ChangedPart>,
    /// The ids of the parts that are gone.
    ///
    /// After a reset of the parser every part is new, and this list leaves out the earlier ones.
    pub removed: Vec<u64>,
}

/// The parts of a document that stack from top to bottom, each split into elements.
///
/// A list or a quote splits at the code blocks and tables inside it and can give several parts.
/// Every other block is one part. Text that the parser does not read, because it gave up or failed,
/// comes after the blocks as parts of whole lines.
#[derive(Clone, Debug, Default)]
pub struct DocumentContent {
    generation: u64,
    revision: u64,
    parts: Vec<(u64, TextElements)>,
    /// The ids of the blocks and the index of the first part of each.
    blocks: Vec<(u64, usize)>,
    plain_text: PlainText,
    /// The start of the text that waits for a closing `$`, or `None` when none waits.
    wait: Option<u32>,
    /// The start of the last waiting text that shows because it waited too long.
    shown_wait: Option<u32>,
}

impl DocumentContent {
    /// Creates the content of an empty document.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the number of parts.
    #[must_use]
    pub fn part_count(&self) -> usize {
        self.parts.len() + self.plain_text.len()
    }

    /// Returns a part by its index from the top, with its id.
    ///
    /// The first part of a block has the id of its block, and [`PART_BLOCK_BITS`] says where the id
    /// of another part holds its position. The id of plain text has the bit [`PLAIN_TEXT_PART`].
    #[must_use]
    pub fn part(&self, index: usize) -> Option<(u64, &TextElements)> {
        match index.checked_sub(self.parts.len()) {
            None => self.parts.get(index).map(|(id, elements)| (*id, elements)),
            Some(index) => self.plain_text.part(index),
        }
    }

    /// Returns where text starts that stays hidden because it can still turn out to be a formula,
    /// in UTF-16 code units, or `None` when no text waits.
    #[must_use]
    pub fn hidden_wait(&self) -> Option<u32> {
        self.wait.filter(|_| self.wait != self.shown_wait)
    }

    /// Follows the blocks that the parser found and returns what changed.
    ///
    /// The work grows with the end of the document that changed since the last call. If another
    /// reader took a change from the parser, the content reads the whole document again and finds
    /// what differs. It does the same for a new parser of the same generation that takes the place
    /// of the one before, if nobody took a change from that parser yet.
    pub fn update(&mut self, parser: &mut Parser) -> DocumentContentChange {
        let news = parser.take_change();
        let restarts = parser.generation() != self.generation;
        if restarts {
            *self = Self::new();
        }
        let from = match news {
            Some(news) if !restarts && news.base_revision == self.revision => Some(news.from),
            None if !restarts && parser.revision() == self.revision => None,
            _ => Some(RecordPosition::START),
        };
        self.generation = parser.generation();
        self.revision = parser.revision();
        let document = parser.document();
        let source = parser.source();
        let mut change = from.map_or_else(DocumentContentChange::default, |from| {
            self.wait = wait_start(document);
            self.update_blocks(document, source, from)
        });
        let start = document.plain_text_from.unwrap_or(0);
        let plain_text = document.plain_text_from.map_or("", |start| {
            let byte = source.byte_offset(start as usize);
            source.text().get(byte..).unwrap_or("")
        });
        let grows = from != Some(RecordPosition::START);
        let blocks = self.parts.len();
        self.plain_text
            .follow(plain_text, start, grows, blocks, &mut change);
        change
    }

    /// Follows a new parser that read the text so far with more at its end, as
    /// [`update`](Self::update) does.
    ///
    /// The caller makes sure that the text starts with the one before. Every block above the last one
    /// then stays with its id. It returns `None` if one of them is gone or new, because its id can
    /// depend on how the text streamed, and if the parser has another generation. The caller then
    /// needs a new `DocumentContent` for the text.
    pub fn follow_growth(&mut self, parser: &mut Parser) -> Option<DocumentContentChange> {
        if self.part_count() > 0 && parser.generation() != self.generation {
            return None;
        }
        let first = self.blocks.last().map_or(0, |&(_, part)| part);
        let last: Vec<_> = self.parts[first..].iter().map(|&(id, _)| id).collect();
        let change = self.update(parser);
        let stays = change.removed.iter().all(|id| last.contains(id))
            && change.parts.iter().all(|part| {
                part.index >= first || matches!(part.change, PartChange::Elements { .. })
            });
        stays.then_some(change)
    }

    /// Shows a whole document as plain text in place of the blocks, after the parser failed.
    ///
    /// When the text grows, the next call takes the whole text again and splits only its last part.
    /// If the text does not start with the text of the last call, it needs a new `DocumentContent`.
    pub fn show_plain_text(&mut self, text: &str) -> DocumentContentChange {
        let mut change = DocumentContentChange::default();
        change
            .removed
            .extend(self.parts.drain(..).map(|(id, _)| id));
        self.blocks.clear();
        self.wait = None;
        self.plain_text.follow(text, 0, true, 0, &mut change);
        change
    }

    /// Shows the text that waits for a closing `$`, until the parser knows what it is.
    pub fn show_waiting_text(&mut self) -> DocumentContentChange {
        let mut change = DocumentContentChange::default();
        let Some(wait) = self.hidden_wait() else {
            return change;
        };
        self.shown_wait = Some(wait);
        let index = self.parts.len().saturating_sub(1);
        if let Some((id, elements)) = self.parts.last_mut()
            && let Some(elements) = elements.show_wait(wait)
        {
            change.parts.push(ChangedPart {
                index,
                id: *id,
                change: elements.change(),
                same_element_count: elements.same_count,
            });
        }
        change
    }

    fn update_blocks(
        &mut self,
        document: &Document,
        source: &Source,
        from: RecordPosition,
    ) -> DocumentContentChange {
        let blocks = &document.blocks;
        let first = from.block.min(self.blocks.len()).min(blocks.len());
        let hint = if first == from.block { from.record } else { 0 };
        let first_part = self
            .blocks
            .get(first)
            .map_or(self.parts.len(), |&(_, part)| part);
        let mut earlier: HashMap<u64, Vec<TextElements>> = HashMap::new();
        for (id, elements) in self.parts.drain(first_part..) {
            earlier.entry(block_id(id)).or_default().push(elements);
        }
        self.blocks.truncate(first);
        let mut change = DocumentContentChange::default();
        for (position, block) in blocks.iter().enumerate().skip(first) {
            let block = self.block(block, document, source);
            let hint = if position == first { hint } else { 0 };
            let earlier = earlier.remove(&block.id).unwrap_or_default();
            let index = self.parts.len();
            let parts = update_block(&block, earlier, hint, index, &mut change);
            self.blocks.push((block.id, index));
            self.parts.extend(
                (0..)
                    .zip(parts)
                    .map(|(part, elements)| (part_id(block.id, part), elements)),
            );
        }
        for (block, parts) in earlier {
            let ids = (0..parts.len()).map(|part| part_id(block, part));
            change.removed.extend(ids);
        }
        change.removed.sort_unstable();
        change
    }

    fn block<'a>(
        &self,
        block: &'a CoreBlock,
        document: &'a Document,
        source: &'a Source,
    ) -> Block<'a> {
        Block {
            id: block.id,
            records: &block.records,
            strings: &document.strings,
            source,
            shown_wait: self.shown_wait,
        }
    }
}

/// Returns where the text starts that ends a document and can still turn out to be a formula.
fn wait_start(document: &Document) -> Option<u32> {
    let records = &document.blocks.last()?.records;
    let first = records.len().saturating_sub(MAX_WAITING_RECORDS + 1);
    records[first..]
        .iter()
        .rfind(|record| record.kind == RecordKind::InlineMath && record.flags & WAITS != 0)
        .map(|record| record.start)
}

fn part_id(block: u64, part: usize) -> u64 {
    block | (part as u64) << PART_BLOCK_BITS
}

fn block_id(part: u64) -> u64 {
    part & ((1 << PART_BLOCK_BITS) - 1)
}

/// Splits a block that can have changed from the record `hint` on, and keeps the elements before
/// it.
fn update_block(
    block: &Block<'_>,
    mut parts: Vec<TextElements>,
    hint: usize,
    index: usize,
    change: &mut DocumentContentChange,
) -> Vec<TextElements> {
    let hint = first_changed_record(block, &parts, hint);
    let new_parts = split(block, &parts, hint)
        .map_or_else(|| vec![None], |parts| parts.into_iter().map(Some).collect());
    let gone = new_parts.len()..parts.len();
    change
        .removed
        .extend(gone.map(|part| part_id(block.id, part)));
    parts.truncate(new_parts.len());
    let content = |part: Option<&Part>| part.map_or(PartContent::Text, |part| part.content);
    for (position, part) in new_parts.into_iter().enumerate() {
        let part_change = match parts.get_mut(position) {
            None => {
                parts.push(TextElements::new(block, part));
                Some((PartChange::New, 0))
            }
            Some(elements) if content(part.as_ref()) != content(elements.part()) => {
                *elements = TextElements::new(block, part);
                Some((PartChange::Replaced, 0))
            }
            Some(elements) => part::first_change(part.as_ref(), elements.part(), hint)
                .and_then(|record| elements.follow(block, part, record))
                .map(|elements| (elements.change(), elements.same_count)),
        };
        if let Some((part_change, same_element_count)) = part_change {
            change.parts.push(ChangedPart {
                index: index + position,
                id: part_id(block.id, position),
                change: part_change,
                same_element_count,
            });
        }
    }
    parts
}

/// Returns the first record whose change can reach more elements than the one that holds it.
///
/// The parser keeps the start of the record before `hint` and of the records around it, but their
/// attributes can change, as those of a list do that turns loose. The elements of the block's root
/// notice such a change of the root. The parts of a block hold copies of the lists, items and
/// quotes around them, so the first of these that looks different lowers the hint.
fn first_changed_record(block: &Block<'_>, earlier: &[TextElements], hint: usize) -> usize {
    let held = earlier.partition_point(|elements| part_start(elements) < hint);
    let Some(elements) = held.checked_sub(1).map(|held| &earlier[held]) else {
        return hint;
    };
    let Some(part) = elements.part() else {
        return hint;
    };
    part.containers
        .iter()
        .map(|container| container.record as usize)
        .zip(elements.container_copies())
        .find(|&(record, copy)| {
            let now = &block.records[record];
            (now.kind, now.flags, now.values) != (copy.kind, copy.flags, copy.values)
        })
        .map_or(hint, |(record, _)| record)
}

fn part_start(elements: &TextElements) -> usize {
    elements.part().map_or(0, |part| part.records.start)
}

/// Splits a block at the cards inside it, and looks only at the part of it that can have changed.
fn split(block: &Block<'_>, earlier: &[TextElements], hint: usize) -> Option<Vec<Part>> {
    let unchanged = hint.checked_sub(1);
    let kept = earlier
        .partition_point(|elements| part_start(elements) < hint)
        .checked_sub(1);
    let (Some(unchanged), Some(kept)) = (unchanged, kept) else {
        let start = SearchStart::default();
        return part::split(block, Vec::new(), start.clone(), &start);
    };
    let first = earlier[kept]
        .part()
        .map_or_else(SearchStart::default, |part| SearchStart {
            record: part.records.start,
            containers: part.containers.clone(),
        });
    part::split(
        block,
        earlier[..kept]
            .iter()
            .filter_map(|elements| elements.part().cloned())
            .collect(),
        first,
        &earlier[kept].search_start(unchanged),
    )
}

/// Returns whether a record is a list whose items have numbers.
pub(crate) fn is_numbered(record: &Record) -> bool {
    record.kind == RecordKind::List && record.flags & 1 != 0
}
