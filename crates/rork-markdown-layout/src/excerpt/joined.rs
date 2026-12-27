//! The records of some elements of one block, joined into one tree again.

use std::ops::Range;

use rork_markdown_core::{Record, RecordKind};

use crate::block_text::{children, descendants, size, source};
use crate::content::TextElement;

/// The records of some elements of one block, with each list, item and quote once.
///
/// A block can be laid out in several elements, and a card splits the lists and quotes around it,
/// so each element repeats the containers that it lies in. Joining the elements puts the records of
/// all of them into one tree again.
pub(super) struct JoinedRecords<'a> {
    /// The records in document order.
    ///
    /// The source of a container goes from its start in the first element that holds it to its end
    /// in the last one.
    records: Vec<Record>,
    /// The containers that start above the elements, by their indexes in `records`, each with the
    /// position among all of its children of the first one that the elements hold.
    first_positions: Vec<(usize, u32)>,
    /// The elements, each with the index in `records` of the first record that came with it.
    elements: Vec<(usize, &'a TextElement)>,
}

/// A container that the next element can go on with.
struct OpenContainer {
    /// The index of its record in the block.
    record: u32,
    /// The index of its record among the joined ones.
    index: usize,
}

impl<'a> JoinedRecords<'a> {
    /// Joins elements of one block, which come in the order of the document.
    pub(super) fn new(elements: &[&'a TextElement]) -> Self {
        let mut joined = Self {
            records: Vec::new(),
            first_positions: Vec::new(),
            elements: Vec::with_capacity(elements.len()),
        };
        let mut open = Vec::new();
        for element in elements {
            joined.append(element, &mut open);
        }
        joined
    }

    /// Adds the next element, whose records go into the containers that it shares with the elements
    /// above.
    ///
    /// `open` holds the containers that the last record lies in, outermost first.
    fn append(&mut self, element: &'a TextElement, open: &mut Vec<OpenContainer>) {
        let containers = &element.containers;
        let mut records = element.card_containers.iter().chain(&element.records);
        let shared = open
            .iter()
            .zip(containers)
            .take_while(|(open, container)| open.record == container.record)
            .count();
        open.truncate(shared);
        for (level, (open, record)) in open.iter().zip(records.by_ref()).enumerate() {
            let known = &mut self.records[open.index];
            let new = size(record).saturating_sub(shared - level);
            known.size = known.size.saturating_add(narrow(new));
            known.end = record.end;
        }
        let first_new = self.records.len();
        self.elements.push((first_new, element));
        for (index, container) in (first_new..).zip(&containers[shared..]) {
            self.first_positions.push((index, container.position));
            open.push(OpenContainer {
                record: container.record,
                index,
            });
        }
        self.records.extend(records);
        let end = self.records.len();
        open.retain(|open| open.index + size(&self.records[open.index]) >= end);
        let first_own = first_new + containers.len() - shared;
        self.open_last_containers(first_own, element.first_record, open);
    }

    /// Finds the lists, items and quotes that the last record lies in and that a later element can
    /// go on with.
    ///
    /// A record can count more records than the element holds, because a card splits it. This
    /// counts those only when their element comes. `first` is the index of the first record of the
    /// last element's own, and `record` is the index of that record in the block.
    fn open_last_containers(&mut self, first: usize, record: u32, open: &mut Vec<OpenContainer>) {
        let end = self.records.len();
        let mut index = first;
        while index < end {
            let next = index + size(&self.records[index]);
            if next < end {
                index = next;
                continue;
            }
            self.records[index].size = narrow(end - index);
            let kind = self.records[index].kind;
            if !matches!(
                kind,
                RecordKind::List | RecordKind::Item | RecordKind::Quote
            ) {
                return;
            }
            open.push(OpenContainer {
                record: record + narrow(index - first),
                index,
            });
            index += 1;
        }
    }

    pub(super) fn records(&self) -> &[Record] {
        &self.records
    }

    /// Returns the indexes of the children of a record.
    pub(super) fn children(&self, index: usize) -> impl Iterator<Item = usize> + Clone + '_ {
        children(&self.records, index)
    }

    /// Returns the indexes of the records under a record.
    pub(super) fn descendants(&self, index: usize) -> Range<usize> {
        descendants(&self.records, index)
    }

    /// Returns the element that a record came with, which holds its text and its strings.
    pub(super) fn element(&self, index: usize) -> &'a TextElement {
        self.elements[self.elements.partition_point(|(first, _)| *first <= index) - 1].1
    }

    /// Returns a string of a record, or an empty one when the record has none.
    ///
    /// `position` is the place of the string among the values of the record.
    pub(super) fn string(&self, index: usize, position: usize) -> &'a str {
        let value = self.records[index].values[position];
        self.element(index).string(value).unwrap_or("")
    }

    /// Returns the part of the source text in a range that the element of a record holds.
    pub(super) fn source(&self, index: usize, range: Range<u32>) -> &'a [u16] {
        source(self.element(index), range)
    }

    /// Returns the number that the document shows for an item of an ordered list, also when the
    /// list starts above the elements.
    ///
    /// `position` is the place of the item among the children of the list in the elements.
    pub(super) fn number(&self, position: usize, list: usize) -> u64 {
        let above = self.first_position(list).unwrap_or(0);
        u64::from(self.records[list].values[0]) + u64::from(above) + position as u64
    }

    /// Returns whether an item starts in the elements, and not above them.
    ///
    /// The document shows no marker beside the rest of an item that starts above.
    pub(super) fn has_marker(&self, item: usize) -> bool {
        self.first_position(item).is_none()
    }

    fn first_position(&self, container: usize) -> Option<u32> {
        let found = self
            .first_positions
            .binary_search_by_key(&container, |(index, _)| *index);
        found.ok().map(|found| self.first_positions[found].1)
    }
}

/// Returns a number of records in the 32 bits that sizes have.
fn narrow(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}
