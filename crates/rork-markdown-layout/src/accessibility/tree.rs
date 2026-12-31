//! Numbers the parts of a document that a screen reader reads, while the text changes.

use std::hash::{DefaultHasher, Hasher};
use std::sync::Arc;

use rork_markdown_core::{Block as CoreBlock, Record, RecordKind};

use super::marks::images_in;
use super::parts::{
    AccessibilityKind, AccessibilityPart, characters, code_view, is_line_end, parts, slice, trimmed,
};
use super::words::{FormulaLanguage, WordCounts};
use crate::block_text::BlockText;
use crate::content::{PART_BLOCK_BITS, PartContent, TextElement};
use crate::document::{DocumentLayout, FragmentId, LaidOutText, TextVersion};
use crate::excerpt::{SelectedText, source_offsets};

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
/// before keep their numbers, also in another place, unless several parts read the same and nobody
/// can tell which is which. Every other part gets a new one. A paragraph that turned into a table,
/// or that an edit changed, is therefore gone with its number.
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
    /// How many changes of the document the tree has followed.
    change_count: u64,
    /// Whether the style of the document had a row above code at the latest of them.
    has_code_rows: bool,
}

/// An element of the document.
#[derive(Clone, Debug)]
struct Fragment {
    id: FragmentId,
    element: Arc<TextElement>,
    /// The [version](DocumentLayout::text_version) of the text that the parts come from.
    version: TextVersion,
    /// The words of the text outside of formulas, or none for code.
    words: WordCounts,
    /// A hash of the text with all its spaces, or `None` for anything but code.
    code_hash: Option<u64>,
    is_row: bool,
    part_count: usize,
    /// How many containers come with the element, which is the first one of a table or of a block with
    /// lists.
    container_count: usize,
}

#[derive(Clone, Debug)]
struct NumberedPart {
    element: AccessibilityElement,
    /// A hash of what tells the part from the others of its fragment while text arrives.
    ///
    /// That is its kind and its place in the source, which no text behind it can move. The place in
    /// the shown text can move, because the definition of a link makes the text of the link shorter.
    /// A text has the place where its paragraph starts or where the formula before it ends, because
    /// the marks at its own start can still turn into formatting or a link. A cell has its column,
    /// and a link also has its address.
    name: u64,
    /// A hash of the address that a cell opens, or `None` when its text is not one link.
    ///
    /// It is no part of the name, because text can still arrive after the link.
    cell_address: Option<u64>,
    /// A hash of the text and the kind, which finds the part after a text that starts over.
    ///
    /// For a button, the text is all code of its block, because the button is the same as before only
    /// when it copies the same code. So it is for a view of the app.
    text_hash: u64,
}

/// The number of a part until it gets its own.
const UNNUMBERED: u32 = u32::MAX;

impl AccessibilityTree {
    /// Creates the tree of an empty document.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the parts in the order in which a screen reader reads them, also those that it leaves
    /// out because they are [silent](AccessibilityPart::is_silent).
    pub fn elements(
        &self,
    ) -> impl DoubleEndedIterator<Item = &AccessibilityElement> + ExactSizeIterator {
        self.parts.iter().map(|part| &part.element)
    }

    /// Returns the part at an index of [`elements`](Self::elements), or `None` past the last one.
    ///
    /// It takes the same time in a document of any length, unlike [`element`](Self::element).
    #[must_use]
    pub fn element_at(&self, index: usize) -> Option<&AccessibilityElement> {
        self.parts.get(index).map(|part| &part.element)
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

    /// Follows the text of a document, and returns the numbers of the parts that have a focus after
    /// the change.
    ///
    /// `blocks` are those that the parser found, and `texts` gives the text of each element. The
    /// update leaves the blocks above the first change alone, and below it reads only the elements
    /// that changed. `focused` has the numbers of the parts of the tree that have a focus, such as
    /// that of a screen reader and that of a keyboard. If the document no longer has one of them, its
    /// result is the part in its place, which is the first one after the closest earlier part that is
    /// still there, or the last part of the document. The result is `None` without a focus and in a
    /// document without parts.
    ///
    /// A document whose text changes in any other way than by more text at its end or by other task
    /// boxes has to [start over](DocumentLayout::apply). Its blocks could otherwise keep their ids
    /// with other words, and a part would keep its number with them.
    pub fn update<T, const N: usize>(
        &mut self,
        layout: &DocumentLayout<T>,
        blocks: &[CoreBlock],
        texts: &mut dyn LaidOutText,
        focused: [Option<u32>; N],
    ) -> [Option<u32>; N] {
        let has_code_rows = layout.has_code_headers();
        let are_rows_known = has_code_rows == self.has_code_rows;
        self.has_code_rows = has_code_rows;
        let unchanged = layout.unchanged_block_count(self.change_count);
        let unchanged = if are_rows_known { unchanged } else { 0 };
        self.change_count = layout.change_count();
        let mut above = self.fragments.iter();
        let above = above.rposition(|held| layout.is_among_first(held.id.block, unchanged));
        let above = above.map_or(0, |last| last + 1);
        let earlier = self.fragments.split_off(above);
        let count = earlier.iter().map(|held| held.part_count).sum::<usize>();
        let first_part = self.parts.len() - count;
        let parts = self.parts.split_off(first_part);
        let count = earlier
            .iter()
            .map(|held| held.container_count)
            .sum::<usize>();
        let containers = self.containers.split_off(self.containers.len() - count);
        let order: Vec<u32> = parts.iter().map(|part| part.element.number).collect();
        let mut earlier = earlier.into_iter().peekable();
        let mut parts = parts.into_iter();
        let mut gone = Vec::new();
        let last = self.fragments.last().map(|held| held.id);
        let mut next = layout.read_below(last);
        while let Some(id) = next {
            next = layout.read_below(Some(id));
            while let Some(left) = earlier.next_if(|held| !layout.is_read(held.id)) {
                gone.extend(parts.by_ref().take(left.part_count));
            }
            let known = earlier.next_if(|held| held.id == id);
            let count = known.as_ref().map_or(0, |known| known.part_count);
            let known_parts = parts.by_ref().take(count);
            let version = layout.text_version(id);
            let element = layout.element(id);
            match known {
                Some(known)
                    if element.is_some_and(|element| Arc::ptr_eq(&known.element, element))
                        && known.version == version
                        && (are_rows_known || !starts_code(id, &known.element)) =>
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
                        self.add_fragment(id, element, version, &text, &mut gone, first);
                        if version.has_view
                            && let Some(view) = self.parts.last_mut()
                        {
                            let code = layout.code(id.block).unwrap_or_default();
                            let code = String::from_utf16_lossy(&code);
                            view.text_hash = hash(CODE_VIEW, code.as_bytes(), &[]);
                        }
                    }
                }
            }
        }
        gone.extend(parts);
        self.hash_copied_code(above, first_part);
        find_moved_parts(&gone, &mut self.parts[first_part..]);
        let row_count = |block| layout.elements_of(block).len();
        self.place_in_containers(above, first_part, containers, blocks, &row_count);
        for part in &mut self.parts[first_part..] {
            if part.element.number == UNNUMBERED {
                part.element.number = self.next;
                self.next += 1;
            }
        }
        focused.map(|focused| self.follow_focus(focused?, &order, first_part))
    }

    /// Adds an element with its parts, which take the numbers of the earlier ones with the same
    /// names. `gone` holds these from the index `first`, and the element leaves it the others.
    fn add_fragment(
        &mut self,
        id: FragmentId,
        element: &Arc<TextElement>,
        version: TextVersion,
        text: &BlockText,
        gone: &mut Vec<NumberedPart>,
        first: usize,
    ) {
        let parts = if version.has_view {
            vec![code_view(element, text)]
        } else {
            let has_code_row = self.has_code_rows && starts_code(id, element);
            parts(element, text, has_code_row)
        };
        self.fragments.push(Fragment {
            id,
            element: Arc::clone(element),
            version,
            words: words_beside_formulas(element, text),
            code_hash: is_code(element).then(|| {
                let code = String::from_utf16_lossy(&text.text);
                hash(COPY_BUTTON, code.as_bytes(), &[])
            }),
            is_row: !text.cells.is_empty(),
            part_count: parts.len(),
            container_count: 0,
        });
        let known = Places::new(gone[first..].iter().map(|part| part.name).collect());
        let whole = SelectedText::whole(element, text);
        let sources = source_offsets(&whole);
        let mut previous = None;
        for part in parts {
            let name = name(&part, element, &sources, &mut previous);
            let cell_address = match part.kind {
                AccessibilityKind::Cell { destination, .. } => {
                    destination.map(|_| hash(CELL, address_of(element, destination), &[]))
                }
                _ => None,
            };
            let opens_other = |found: usize| {
                let earlier = gone[found].cell_address;
                earlier.is_some() && cell_address.is_some() && earlier != cell_address
            };
            let found = known.find(name, 0).map(|found| first + found);
            let found = found.filter(|&found| !opens_other(found));
            let number = found.map_or(UNNUMBERED, |found| {
                std::mem::replace(&mut gone[found].element.number, UNNUMBERED)
            });
            self.parts.push(NumberedPart {
                name,
                cell_address,
                text_hash: text_hash(&part, &whole),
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

    /// Gives each button of the elements from an index on the hash of the code that it copies, which
    /// a long block has in several elements.
    ///
    /// `first_part` is the index of the first part of these elements.
    fn hash_copied_code(&mut self, first: usize, first_part: usize) {
        let mut button = None;
        let mut rest = &mut self.parts[first_part..];
        for fragment in &self.fragments[first..] {
            let (parts, below) = rest.split_at_mut(fragment.part_count);
            rest = below;
            let block = fragment.id.block;
            if fragment.id.element == 0 {
                let is_button = |part: &&mut NumberedPart| {
                    part.element.part.kind == AccessibilityKind::CopyButton
                };
                let found = parts.iter_mut().find(is_button);
                button = found.map(|part| {
                    part.text_hash = 0;
                    (block, &mut part.text_hash)
                });
            }
            if let Some((around, text_hash)) = &mut button
                && let Some(code) = fragment.code_hash
                && *around == block
            {
                **text_hash = hash(COPY_BUTTON, &[], &[**text_hash, code]);
            }
        }
    }

    /// Finds the lists and the tables of the elements from an index on, and the place of each part
    /// in them.
    ///
    /// `first_part` is the index of the first part of these elements, `earlier` the containers that
    /// they had, and `row_count` returns the number of rows of the table in a block.
    fn place_in_containers(
        &mut self,
        first: usize,
        first_part: usize,
        earlier: Vec<AccessibilityContainer>,
        blocks: &[CoreBlock],
        row_count: &dyn Fn(u64) -> usize,
    ) {
        let mut containers = Containers {
            places: Places::new(earlier.iter().map(|container| container.place).collect()),
            earlier,
            all: std::mem::take(&mut self.containers),
            next: self.next,
        };
        let mut table = None;
        let mut items = Vec::new();
        let mut block = None;
        let mut found: Option<usize> = None;
        let mut rest = &mut self.parts[first_part..];
        for fragment in &mut self.fragments[first..] {
            let count = containers.all.len();
            fragment.container_count = 0;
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
                    fragment.container_count = 1;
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
                let has_id = |block: &CoreBlock| block.id == id;
                found = match found {
                    Some(above) => {
                        let below = blocks[above..].iter().position(has_id);
                        below.map(|distance| above + distance)
                    }
                    None => blocks.iter().rposition(has_id),
                };
                let records = found.map_or(&[][..], |index| &blocks[index].records);
                items = containers.add_lists(records, id, version);
                fragment.container_count = containers.all.len() - count;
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

    /// Returns the part that takes the focus. `earlier` has the numbers that the parts from the
    /// index `first` on had before the change, in their order.
    fn follow_focus(&self, focused: u32, earlier: &[u32], first: usize) -> Option<u32> {
        let Some(place) = earlier.iter().position(|&number| number == focused) else {
            return Some(focused);
        };
        let now = self.parts[first..].iter();
        let places = Places::new(now.map(|part| part.element.number.into()).collect());
        if places.find(focused.into(), 0).is_some() {
            return Some(focused);
        }
        let mut above = earlier[..place].iter().rev();
        let above = above.find_map(|&number| places.find(number.into(), 0));
        let next = first + above.map_or(0, |above| above + 1);
        let taking = self.parts.get(next).or(self.parts.last())?;
        Some(taking.element.number)
    }
}

/// Gives the parts without a number those of the parts in `gone` with the same text.
///
/// A text that comes only once before and only once now is the same part. One that comes more often
/// is known by the parts beside it, such as a task by the heading above it or by the item below it.
/// It gets a new number when no side knows it, when the two sides name different parts, or when two
/// parts would be the same one. Nobody can tell then which of the parts it was, and with a new number
/// a screen reader has it read.
fn find_moved_parts(gone: &[NumberedPart], parts: &mut [NumberedPart]) {
    let is_known = |part: &NumberedPart| part.element.number != UNNUMBERED;
    let gone: Vec<&NumberedPart> = gone.iter().filter(|part| is_known(part)).collect();
    let new = parts.iter_mut();
    let mut new: Vec<&mut NumberedPart> = new.filter(|part| !is_known(part)).collect();
    if new.is_empty() || gone.is_empty() {
        return;
    }
    let before = Places::new(gone.iter().map(|part| part.text_hash).collect());
    let now = Places::new(new.iter().map(|part| part.text_hash).collect());
    let above = same_places(&before, &now, true);
    let below = same_places(&before, &now, false);
    let mut claims = vec![0_u8; gone.len()];
    let sides: Vec<_> = above.into_iter().zip(below).collect();
    for &(above, below) in &sides {
        let other = below.filter(|_| above != below);
        for found in above.into_iter().chain(other) {
            claims[found] = claims[found].saturating_add(1);
        }
    }
    for (part, (above, below)) in new.iter_mut().zip(sides) {
        let is_clear = above.is_none() || below.is_none() || above == below;
        let found = above
            .or(below)
            .filter(|&found| is_clear && claims[found] == 1);
        if let Some(found) = found {
            part.element.number = gone[found].element.number;
        }
    }
}

/// Returns the place that each value of `now` had in `before`, as far as the values on one side of
/// it tell, which are those above it when the search goes down.
///
/// The search starts at an end of both lists, and again at each value that both have only once.
fn same_places(before: &Places, now: &Places, goes_down: bool) -> Vec<Option<usize>> {
    let count = now.values.len();
    let mut places = vec![None; count];
    let mut next = Some(if goes_down {
        0
    } else {
        before.values.len() - 1
    });
    for step in 0..count {
        let place = if goes_down { step } else { count - 1 - step };
        let value = now.values[place];
        let only = before.only(value).filter(|_| now.only(value).is_some());
        let beside = next.filter(|&next| before.values.get(next) == Some(&value));
        places[place] = only.or(beside);
        next = places[place].and_then(|found| {
            if goes_down {
                found.checked_add(1)
            } else {
                found.checked_sub(1)
            }
        });
    }
    places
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

    /// Returns the place of a value that stands in the list only once.
    fn only(&self, value: u64) -> Option<usize> {
        let place = self.find(value, 0)?;
        self.find(value, place + 1).is_none().then_some(place)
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
/// The marker beside a card, which stands where the paragraph stood that turned into the card.
const MARKER: u8 = 7;
const CODE_LANGUAGE: u8 = 8;
const COPY_BUTTON: u8 = 9;
const CODE_VIEW: u8 = 10;

/// The markers that a hash tells apart in the text of a list item.
const BULLET: u8 = 1;
const NUMBER: u8 = 2;

/// Returns the [`name`](NumberedPart::name) of a part.
///
/// `sources` are the places in the source of each code unit of the text. `previous` has the start of
/// the paragraph of the text or the formula before the part, and the end of that text or formula.
///
/// A link or an image that is all of a task has the box of the task. Once the task gets text, the
/// box goes to the text, so the link or the image gets another name and the focus stays with the
/// box.
fn name(
    part: &AccessibilityPart,
    element: &TextElement,
    sources: &[i64],
    previous: &mut Option<(u32, u32)>,
) -> u64 {
    let source_at = |offset: u32| sources.get(offset as usize).copied().unwrap_or(0);
    let mut place = source_at(part.range.start);
    let mut destination = None;
    let kind = match part.kind {
        AccessibilityKind::Text | AccessibilityKind::Formula => {
            let start = part.copied.as_ref().map_or(0, |copied| copied.start);
            let previous = previous.replace((start, part.range.end));
            if part.kind == AccessibilityKind::Text {
                let end = previous.filter(|&(paragraph, _)| paragraph == start);
                let boundary = end.map_or(start, |(_, end)| end);
                let before = boundary.checked_sub(1);
                let before = before.map(|before| source_at(before) + 1);
                place = before.unwrap_or_else(|| element.text_start.into());
            }
            if part.kind == AccessibilityKind::Formula {
                FORMULA
            } else if element.content == PartContent::Marker {
                MARKER
            } else {
                TEXT
            }
        }
        AccessibilityKind::Link { destination: link } => {
            destination = Some(link);
            LINK
        }
        AccessibilityKind::Image => IMAGE,
        AccessibilityKind::Cell { column, .. } => {
            place = column.into();
            CELL
        }
        AccessibilityKind::CodeLanguage => {
            place = 0;
            CODE_LANGUAGE
        }
        AccessibilityKind::CopyButton => {
            place = 0;
            COPY_BUTTON
        }
        AccessibilityKind::CodeView => {
            place = 0;
            CODE_VIEW
        }
    };
    let has_box = matches!(kind, LINK | IMAGE) && part.task.is_some();
    hash(
        kind,
        address_of(element, destination),
        &[place.cast_unsigned(), has_box.into()],
    )
}

fn address_of(element: &TextElement, destination: Option<u32>) -> &[u8] {
    let address = destination.and_then(|index| element.string(index));
    address.unwrap_or_default().as_bytes()
}

/// Returns a hash of what the part reads and of its kind.
///
/// It leaves out the number of a list item, which changes when an item above it goes, the column of
/// a cell, which changes when an edit adds one before it, whether a task is done, and the line end
/// that the last link of a paragraph takes in when another paragraph comes below.
fn text_hash(part: &AccessibilityPart, whole: &SelectedText<'_>) -> u64 {
    let mut units = slice(whole.text, &trimmed(whole.text, &part.range, is_line_end));
    let mut marker = 0;
    let (kind, destination) = match part.kind {
        AccessibilityKind::Text => {
            let tab = units.iter().position(|&unit| unit == u16::from(b'\t'));
            if let Some(tab) = tab.filter(|_| part.starts_item && part.task.is_none()) {
                marker = if characters(units).next().is_some_and(char::is_numeric) {
                    NUMBER
                } else {
                    BULLET
                };
                units = &units[tab + 1..];
            }
            (TEXT, None)
        }
        AccessibilityKind::Formula => (FORMULA, None),
        AccessibilityKind::Link { destination } => (LINK, Some(destination)),
        AccessibilityKind::Image => (IMAGE, None),
        AccessibilityKind::Cell { destination, .. } => (CELL, destination),
        AccessibilityKind::CodeLanguage => (CODE_LANGUAGE, None),
        AccessibilityKind::CopyButton => (COPY_BUTTON, None),
        AccessibilityKind::CodeView => (CODE_VIEW, None),
    };
    let mut images = 0;
    for image in &whole.text.attachments[images_in(whole.text, &part.range)] {
        let words = String::from_utf16_lossy(&whole.alternative_text(image));
        images = hash(IMAGE, words.as_bytes(), &[images]);
    }
    let address = if part.kind == AccessibilityKind::CodeLanguage {
        let name = whole.element.code_language_name();
        name.unwrap_or_default().as_bytes()
    } else {
        address_of(whole.element, destination)
    };
    hash(
        kind,
        String::from_utf16_lossy(units).as_bytes(),
        &[
            part.starts_item.into(),
            marker.into(),
            part.starts_quote.into(),
            part.heading_level.is_some().into(),
            part.task.is_some().into(),
            images,
            hash(kind, address, &[]),
        ],
    )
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

/// Returns whether an element is the first one of a code block.
fn starts_code(id: FragmentId, element: &TextElement) -> bool {
    id.element == 0 && element.content != PartContent::Marker && is_code(element)
}

fn is_code(element: &TextElement) -> bool {
    element.records.first().map(|root| root.kind) == Some(RecordKind::Code)
}

/// Counts the words of a text outside of formulas, or none for code and for the markers beside a
/// card.
fn words_beside_formulas(element: &TextElement, text: &BlockText) -> WordCounts {
    let mut counts = WordCounts::default();
    if is_code(element) || element.content == PartContent::Marker {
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
