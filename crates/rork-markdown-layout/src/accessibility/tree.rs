//! Numbers the parts of a document that a screen reader reads, while the text changes.

use std::hash::{DefaultHasher, Hasher};
use std::sync::Arc;

use rork_markdown_core::{Block as CoreBlock, Record, RecordKind};

use super::parts::{AccessibilityKind, AccessibilityPart, parts, slice};
use super::words::{FormulaLanguage, WordCounts};
use crate::block_text::BlockText;
use crate::content::{PART_BLOCK_BITS, PartContent, TextElement};
use crate::document::{DocumentLayout, FragmentId, LaidOutText};
use crate::excerpt::SelectedText;

/// How many rows of a table tell the language of a document without other text. One row often has
/// too few words for that.
const ROWS_WITH_LANGUAGE: usize = 32;

/// A part of a document at which a screen reader stops, with the number that names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessibilityElement {
    /// The number of the part, which no other part or container of the tree ever has.
    ///
    /// It stands for the same text as long as the document has it, also when that text grows.
    pub number: u32,
    /// The element of the document that holds the part. In a table, its index is that of the row.
    pub fragment: FragmentId,
    /// The part.
    pub part: AccessibilityPart,
    /// The number of the list or the table around the part, or `None` outside of both.
    pub container: Option<u32>,
    /// The position in its list of the item that the part starts, or `None` for any other part.
    pub position: Option<u32>,
}

/// A list or a table of a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccessibilityContainer {
    /// The number of the container, which no part or other container of the tree has.
    pub number: u32,
    /// What the container is.
    pub kind: AccessibilityContainerKind,
    /// The number of the list around a list, or `None` for a table and for a list in no other one.
    pub parent: Option<u32>,
    /// A hash of the block that holds the container and of its record there.
    place: u64,
}

/// What a container of a document is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessibilityContainerKind {
    /// A list.
    List {
        /// The number of its items.
        item_count: u32,
        /// The number of lists around its items, which is 1 for a list in no other one.
        level: u32,
    },
    /// A table.
    Table {
        /// The number of its rows with the header.
        row_count: u32,
        /// The number of its columns.
        column_count: u32,
    },
}

/// The parts of a document that a screen reader reads, in their order.
///
/// A host that a screen reader asks keeps one tree for each document and calls
/// [`update`](Self::update) after each change of the text.
///
/// The number of a part stands for one text. While text arrives at the end, a part keeps its number,
/// also as its own text grows. After a text that starts over, the parts whose text is the same as
/// before keep their numbers in the order that they had, and every other part gets a new one. A
/// paragraph that turned into a table, or that an edit changed, is therefore gone with its number.
/// `update` then names the part in its place, so that a host can move the focus there and have it
/// read. The focus never jumps to other text without a word.
#[derive(Clone, Debug, Default)]
pub struct AccessibilityTree {
    fragments: Vec<Fragment>,
    /// The parts of all fragments in their order.
    parts: Vec<NumberedPart>,
    containers: Vec<AccessibilityContainer>,
    /// The number of the next part or container.
    next: u32,
}

/// An element of the document.
#[derive(Clone, Debug)]
struct Fragment {
    id: FragmentId,
    element: Arc<TextElement>,
    /// The serial of the fragment that shows the element, which changes with its images.
    serial: Option<u64>,
    /// The words of the text outside of formulas, or none for code.
    words: WordCounts,
    is_row: bool,
    part_count: usize,
}

#[derive(Clone, Debug)]
struct NumberedPart {
    element: AccessibilityElement,
    /// What tells the part from the others of its fragment while text arrives.
    name: Name,
    /// A hash of the text and the kind, which finds the part after a text that starts over.
    text_hash: u64,
}

/// What names a part in its fragment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Name {
    kind: u8,
    /// The column of a cell, or the start of any other part. The first text or formula has
    /// [`FIRST`] in place of its start, because the marker before it can still change. The start of
    /// every other part stays, because text only arrives behind it.
    place: u32,
    /// A hash of the address of a link. Text that arrives can give a link another address, and then
    /// it is another link.
    address: u64,
}

/// The place of the first text or formula of a fragment.
const FIRST: u32 = u32::MAX;

/// The number of a part until it gets its own.
const UNNUMBERED: u32 = u32::MAX;

impl AccessibilityTree {
    /// Creates the tree of an empty document.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the parts in the order in which a screen reader reads them.
    pub fn elements(&self) -> impl ExactSizeIterator<Item = &AccessibilityElement> {
        self.parts.iter().map(|part| &part.element)
    }

    /// Returns the part with a number, or `None` when the document no longer has it.
    #[must_use]
    pub fn element(&self, number: u32) -> Option<&AccessibilityElement> {
        self.elements().find(|element| element.number == number)
    }

    /// Returns the lists and the tables, where a list comes before those inside it.
    #[must_use]
    pub fn containers(&self) -> &[AccessibilityContainer] {
        &self.containers
    }

    /// Returns the language that the formulas of an element read in.
    ///
    /// The words of the element tell it, or else those of the closest text above, because a table or
    /// a line with a formula has too few. Without any above, the first words of the document do.
    #[must_use]
    pub fn formula_language(&self, fragment: FragmentId) -> FormulaLanguage {
        let index = self.fragments.iter().position(|held| held.id == fragment);
        let above = self.fragments[..index.map_or(0, |index| index + 1)].iter();
        let has_words = |fragment: &&Fragment| !fragment.is_row && !fragment.words.is_empty();
        let words = above.rev().find(has_words);
        let words = words.or_else(|| self.fragments.iter().find(has_words));
        let counts = words.map_or_else(
            || {
                let rows = self.fragments.iter().filter(|fragment| fragment.is_row);
                let mut counts = WordCounts::default();
                for row in rows.take(ROWS_WITH_LANGUAGE) {
                    counts.add(row.words);
                }
                counts
            },
            |fragment| fragment.words,
        );
        counts.language()
    }

    /// Follows the text of a document, and returns the number of the part that has the focus after
    /// the change.
    ///
    /// `blocks` are those that the parser found, and `texts` gives the text of each element. Only
    /// the elements that changed are read again. `focused` is the number of the part that had the
    /// focus. If the document no longer has it, the result is the part in its place, which is the
    /// first one after the closest earlier part that is still there, or the last part of the
    /// document. The result is `None` without a focus and in a document without parts.
    pub fn update<T>(
        &mut self,
        layout: &DocumentLayout<T>,
        blocks: &[CoreBlock],
        texts: &mut dyn LaidOutText,
        focused: Option<u32>,
    ) -> Option<u32> {
        let order: Vec<u32> = self.elements().map(|element| element.number).collect();
        let mut earlier = std::mem::take(&mut self.fragments).into_iter().peekable();
        let mut parts = std::mem::take(&mut self.parts).into_iter();
        let mut gone = Vec::new();
        let mut next = layout.element_beside(None, true);
        while let Some(id) = next {
            next = layout.element_beside(Some(id), true);
            while let Some(left) = earlier.next_if(|held| !layout.has_text_element(held.id)) {
                gone.extend(parts.by_ref().take(left.part_count));
            }
            let known = earlier.next_if(|held| held.id == id);
            let count = known.as_ref().map_or(0, |known| known.part_count);
            let known_parts = parts.by_ref().take(count);
            let serial = layout.fragment(id).map(|place| place.serial);
            let element = layout.element(id);
            match known {
                Some(known)
                    if element.is_some_and(|element| Arc::ptr_eq(&known.element, element))
                        && known.serial == serial =>
                {
                    self.parts.extend(known_parts);
                    self.fragments.push(known);
                }
                _ => {
                    let first = gone.len();
                    gone.extend(known_parts);
                    if let Some(element) = element
                        && let Some(text) = texts.text(id)
                    {
                        self.add_fragment(id, element, serial, &text, &mut gone, first);
                    }
                }
            }
        }
        gone.extend(parts);
        self.find_moved_parts(&gone);
        self.place_in_containers(blocks, &|block| layout.elements_of(block).len());
        self.number_new_parts();
        self.follow_focus(focused?, &order)
    }

    /// Adds an element with its parts, which take the numbers of the earlier ones with the same
    /// names. `gone` holds these from the index `first`, and the element leaves it the others.
    fn add_fragment(
        &mut self,
        id: FragmentId,
        element: &Arc<TextElement>,
        serial: Option<u64>,
        text: &BlockText,
        gone: &mut Vec<NumberedPart>,
        first: usize,
    ) {
        let parts = parts(element, text);
        self.fragments.push(Fragment {
            id,
            element: Arc::clone(element),
            serial,
            words: words_beside_formulas(element, text),
            is_row: !text.cells.is_empty(),
            part_count: parts.len(),
        });
        let mut next = first;
        let mut is_first = true;
        for part in parts {
            let name = Name::new(&part, element, &mut is_first);
            let mut places = (next..gone.len()).chain(first..next);
            let found = places.find(|&place| {
                gone[place].name == name && gone[place].element.number != UNNUMBERED
            });
            let number = found.map_or(UNNUMBERED, |found| {
                next = found + 1;
                std::mem::replace(&mut gone[found].element.number, UNNUMBERED)
            });
            self.parts.push(NumberedPart {
                name,
                text_hash: text_hash(&part, element, text),
                element: AccessibilityElement {
                    number,
                    fragment: id,
                    part,
                    container: None,
                    position: None,
                },
            });
        }
        let left = gone.split_off(first).into_iter();
        gone.extend(left.filter(|part| part.element.number != UNNUMBERED));
    }

    /// Gives the parts without a number those of earlier parts with the same text.
    ///
    /// The parts at the end of the document match first, so an insertion of text that the document
    /// already has moves no number to it.
    fn find_moved_parts(&mut self, gone: &[NumberedPart]) {
        let new = self.parts.iter_mut();
        let mut new: Vec<&mut NumberedPart> = new
            .filter(|part| part.element.number == UNNUMBERED)
            .collect();
        let mut end = gone.len();
        while let Some(part) = new.last_mut()
            && let Some(known) = end.checked_sub(1)
            && gone[known].text_hash == part.text_hash
        {
            part.element.number = gone[known].element.number;
            new.pop();
            end = known;
        }
        if new.is_empty() || end == 0 {
            return;
        }
        let places = Places::new(gone[..end].iter().map(|part| part.text_hash).collect());
        let mut next = 0;
        for part in new {
            let found = places.find(part.text_hash, next);
            if let Some(found) = found {
                part.element.number = gone[found].element.number;
                next = found + 1;
            }
        }
    }

    /// Finds the lists and the tables, and the place of each part in them.
    ///
    /// `row_count` returns the number of rows of the table in a block.
    fn place_in_containers(&mut self, blocks: &[CoreBlock], row_count: &dyn Fn(u64) -> usize) {
        let earlier = std::mem::take(&mut self.containers);
        let mut containers = Containers {
            places: Places::new(earlier.iter().map(|container| container.place).collect()),
            earlier,
            all: Vec::new(),
            next: self.next,
        };
        let mut table = None;
        let mut items = Vec::new();
        let mut block = None;
        let mut blocks = blocks.iter();
        let mut rest = &mut self.parts[..];
        for fragment in &self.fragments {
            let (parts, below) = rest.split_at_mut(fragment.part_count);
            rest = below;
            let FragmentId {
                block: id, version, ..
            } = fragment.id;
            if fragment.is_row {
                if table.is_none_or(|(block, _)| block != id) {
                    let is_cell = |part: &&NumberedPart| {
                        matches!(part.element.part.kind, AccessibilityKind::Cell { .. })
                    };
                    let kind = AccessibilityContainerKind::Table {
                        row_count: narrow(row_count(id)),
                        column_count: narrow(parts.iter().filter(is_cell).count()),
                    };
                    let place = hash(TABLE, &[], &[id, version]);
                    table = Some((id, containers.add(kind, None, place)));
                }
                for part in parts {
                    part.element.container = table.map(|(_, number)| number);
                }
                continue;
            }
            if parts.iter().all(|part| part.element.part.item.is_none()) {
                continue;
            }
            let id = id & ((1 << PART_BLOCK_BITS) - 1);
            if block != Some(id) {
                block = Some(id);
                let found = blocks.find(|block| block.id == id);
                let records = found.map_or(&[][..], |block| &block.records);
                items = containers.add_lists(records, id, version);
            }
            for NumberedPart { element, .. } in parts {
                let item = element.part.item.and_then(|item| {
                    let index = items.binary_search_by_key(&item, |item| item.record);
                    Some(&items[index.ok()?])
                });
                element.container = item.map(|item| item.list);
                let starting = item.filter(|_| element.part.starts_item);
                element.position = starting.map(|item| item.position);
            }
        }
        self.containers = containers.all;
        self.next = containers.next;
    }

    fn number_new_parts(&mut self) {
        for part in &mut self.parts {
            if part.element.number == UNNUMBERED {
                part.element.number = self.next;
                self.next += 1;
            }
        }
    }

    /// Returns the part that takes the focus, given the numbers of all earlier parts in their order.
    fn follow_focus(&self, focused: u32, earlier: &[u32]) -> Option<u32> {
        if self.element(focused).is_some() {
            return Some(focused);
        }
        let place = earlier.iter().position(|&number| number == focused)?;
        let places = Places::new(self.elements().map(|part| part.number.into()).collect());
        let mut above = earlier[..place].iter().rev();
        let above = above.find_map(|&number| places.find(number.into(), 0));
        let next = above.map_or(0, |above| above + 1);
        let taking = self.parts.get(next).or(self.parts.last())?;
        Some(taking.element.number)
    }
}

/// Finds where a value stands in a list.
struct Places {
    values: Vec<u64>,
    /// The lower halves of the values in ascending order, with their indexes. The library sorts such
    /// pairs elsewhere too, and a sort of another type would take thousands of bytes more.
    sorted: Vec<(u32, u32)>,
}

impl Places {
    fn new(values: Vec<u64>) -> Self {
        let halves = values.iter().map(|&value| lower_half(value));
        let mut sorted: Vec<(u32, u32)> = halves.zip(0..).collect();
        sorted.sort_unstable();
        Self { values, sorted }
    }

    /// Returns the first place of a value from an index on.
    fn find(&self, value: u64, from: usize) -> Option<usize> {
        let half = lower_half(value);
        let first = self
            .sorted
            .partition_point(|&known| known < (half, narrow(from)));
        let same = self.sorted[first..]
            .iter()
            .take_while(|(known, _)| *known == half);
        let mut places = same.map(|&(_, place)| place as usize);
        places.find(|&place| self.values[place] == value)
    }
}

fn lower_half(value: u64) -> u32 {
    let [first, second, third, fourth, ..] = value.to_le_bytes();
    u32::from_le_bytes([first, second, third, fourth])
}

/// Collects the containers of a document, which keep the numbers that they had before.
struct Containers {
    earlier: Vec<AccessibilityContainer>,
    /// Where the containers of `earlier` stand by their places.
    places: Places,
    all: Vec<AccessibilityContainer>,
    next: u32,
}

/// The place of a list item.
struct Item {
    /// The index of the item's record in its block.
    record: u32,
    /// The number of its list.
    list: u32,
    position: u32,
}

impl Containers {
    /// Adds a container and returns its number.
    fn add(&mut self, kind: AccessibilityContainerKind, parent: Option<u32>, place: u64) -> u32 {
        let known = self.places.find(place, 0);
        let number = known.map_or(self.next, |known| self.earlier[known].number);
        self.next += u32::from(known.is_none());
        self.all.push(AccessibilityContainer {
            number,
            kind,
            parent,
            place,
        });
        number
    }

    /// Adds the lists of a block, and returns their items in the order of the records.
    fn add_lists(&mut self, records: &[Record], block: u64, version: u64) -> Vec<Item> {
        let mut items: Vec<Item> = Vec::new();
        let mut open: Vec<(usize, usize)> = Vec::new();
        for (index, record) in records.iter().enumerate() {
            while open.pop_if(|(end, _)| *end <= index).is_some() {}
            let list = open.last().map(|&(_, list)| list);
            if record.kind == RecordKind::List {
                let kind = AccessibilityContainerKind::List {
                    item_count: 0,
                    level: narrow(open.len() + 1),
                };
                let parent = list.map(|list| self.all[list].number);
                open.push((index + record.size as usize, self.all.len()));
                let place = hash(LIST, &[], &[block, version, index as u64]);
                self.add(kind, parent, place);
            } else if record.kind == RecordKind::Item
                && let Some(list) = list
                && let AccessibilityContainer { number, kind, .. } = &mut self.all[list]
                && let AccessibilityContainerKind::List { item_count, .. } = kind
            {
                items.push(Item {
                    record: narrow(index),
                    list: *number,
                    position: *item_count,
                });
                *item_count += 1;
            }
        }
        items
    }
}

/// The kinds that a hash tells apart, of parts and then of containers.
const TEXT: u8 = 0;
const FORMULA: u8 = 1;
const LINK: u8 = 2;
const IMAGE: u8 = 3;
const CELL: u8 = 4;
const LIST: u8 = 5;
const TABLE: u8 = 6;

impl Name {
    /// Returns the name of a part, where `is_first` tells whether no text and no formula came
    /// before it.
    fn new(part: &AccessibilityPart, element: &TextElement, is_first: &mut bool) -> Self {
        let mut place = part.range.start;
        let mut address = 0;
        let kind = match part.kind {
            AccessibilityKind::Text => TEXT,
            AccessibilityKind::Formula => FORMULA,
            AccessibilityKind::Link { destination } => {
                address = hash(LINK, address_of(element, Some(destination)), &[]);
                LINK
            }
            AccessibilityKind::Image => IMAGE,
            AccessibilityKind::Cell { column, .. } => {
                place = column;
                CELL
            }
        };
        if kind <= FORMULA && std::mem::replace(is_first, false) {
            place = FIRST;
        }
        Self {
            kind,
            place,
            address,
        }
    }
}

fn address_of(element: &TextElement, destination: Option<u32>) -> &[u8] {
    let address = destination.and_then(|index| element.string(index));
    address.unwrap_or_default().as_bytes()
}

/// Returns a hash of what the part reads and of its kind.
///
/// It leaves out the number of a list item, which changes when an item above it goes.
fn text_hash(part: &AccessibilityPart, element: &TextElement, text: &BlockText) -> u64 {
    let mut units = slice(text, &part.range);
    let words;
    let mut column = 0;
    let (kind, destination) = match part.kind {
        AccessibilityKind::Text => {
            let marker = units.iter().position(|&unit| unit == u16::from(b'\t'));
            if let Some(tab) = marker.filter(|_| part.starts_item && part.task.is_none()) {
                units = &units[tab + 1..];
            }
            (TEXT, None)
        }
        AccessibilityKind::Formula => (FORMULA, None),
        AccessibilityKind::Link { destination } => (LINK, Some(destination)),
        AccessibilityKind::Image => {
            let images = &text.attachments;
            let image = images.partition_point(|image| image.offset < part.range.start);
            if let Some(image) = images.get(image) {
                words = SelectedText::whole(element, text).alternative_text(image);
                units = &words;
            }
            (IMAGE, None)
        }
        AccessibilityKind::Cell {
            column: index,
            destination,
        } => {
            column = index;
            (CELL, destination)
        }
    };
    let words = String::from_utf16_lossy(units);
    let address = address_of(element, destination);
    let numbers = [column.into(), hash(kind, address, &[])];
    hash(kind, words.as_bytes(), &numbers)
}

fn hash(kind: u8, text: &[u8], numbers: &[u64]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write_u8(kind);
    hasher.write(text);
    for &number in numbers {
        hasher.write_u64(number);
    }
    hasher.finish()
}

/// Counts the words of a text outside of formulas, or none for code and for the markers beside a
/// card.
fn words_beside_formulas(element: &TextElement, text: &BlockText) -> WordCounts {
    let mut counts = WordCounts::default();
    let is_code = element.records.first().map(|root| root.kind) == Some(RecordKind::Code);
    if is_code || element.content == PartContent::Marker {
        return counts;
    }
    let mut start = 0;
    let ends = text.formulas.iter().map(|formula| &formula.range);
    let end = narrow(text.text.len());
    for formula in ends.chain([&(end..end)]) {
        let before = start..formula.start.max(start);
        counts.add(WordCounts::of(slice(text, &before)));
        start = formula.end;
    }
    counts
}

fn narrow(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}
