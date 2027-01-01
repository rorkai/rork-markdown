//! Splits blocks and their parts into the elements that lay out on their own.

use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::{Record, RecordKind};

use super::part::{ContainerPlace, Part, PartContent, SearchStart};
use super::{
    Block, PartChange, SHOWS_WAITING_TEXT, WAITS, is_numbered, marker_digits, narrow, size,
};
use crate::code_header::language_name;
use crate::display_list::WritingDirection;

/// The number of code, math or HTML lines in one element.
///
/// Laying out a run of this many lines takes a few milliseconds off the main thread, and a long
/// block still splits into elements that each fit on a screen.
pub const LINES_PER_ELEMENT: usize = 32;

/// The most UTF-16 code units in the source of a formula that the layout typesets.
const MAX_FORMULA_LENGTH: u32 = 8_192;

/// The counts of the text of an element, which estimate its height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct ElementCounts {
    /// The width of the text in half ems.
    pub half_ems: u32,
    /// The number of paragraphs, headings, table rows and lines of code.
    pub paragraphs: u32,
    /// The number of line breaks in the text, hard or soft, with a CRLF as one.
    pub line_breaks: u32,
}

/// A list, an item or a quote around the first record of an element.
///
/// When a block or a card splits into elements, its root is the container of each element too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Container {
    /// The index of the container's record in the block.
    pub record: u32,
    /// The position among the container's children of the child that holds the first record.
    pub position: u32,
    /// The number of digits that an ordered list keeps room for, or 0 for another container.
    pub marker_digits: u32,
}

/// A list, an item or a quote of which an element lacks the children before a card or after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct CutContainer {
    /// The index of the container's record in the element. Its first child in the element comes
    /// right after it.
    pub record: u32,
    /// The position of that child among all of the container's children.
    ///
    /// An item that is a cut container started above the card, so the element draws no marker for
    /// it.
    pub first_position: u32,
    /// The number of digits that an ordered list keeps room for, or 0 for another container.
    pub marker_digits: u32,
}

/// One part of a block that lays out on its own, with its own copy of the records, the strings and
/// the text that it reads.
///
/// A layout job can read an element on any thread while the document goes on changing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextElement {
    /// The id of the block that holds the element.
    pub block: u64,
    /// What the element's part of the block holds.
    pub content: PartContent,
    /// The direction of the text around a card, which decides the side that the card leaves free
    /// and that its markers lie on, or `None` when no text gives one and in an element of text.
    pub direction: Option<WritingDirection>,
    /// The block's root followed by the records of the element's children, or every record when the
    /// block is one element.
    ///
    /// Each record keeps its kind, flags and values, but its size and range cover only the element,
    /// so the element stays the same when the block grows after it. A record that references
    /// strings holds their indexes among the element's [strings](Self::string) at values 0 and 1.
    /// Only the first element of a code block has its info string, which is empty in the others.
    pub records: Box<[Record]>,
    /// The part of the source that the element covers, in UTF-16 code units.
    pub text: Box<[u16]>,
    /// The offset of `text` in the source.
    pub text_start: u32,
    /// The positions of the element's children among the children of the root of the block or of
    /// the card, or `None` when the element is the whole block or a part that does not split into
    /// its root's children.
    ///
    /// The first child comes right after the root in `records`.
    pub children: Option<Range<u32>>,
    /// The number of digits that the block's root keeps room for when it is an ordered list, or 0.
    pub marker_digits: u32,
    /// The lists, items and quotes that the element holds in part, because a card splits them.
    pub cuts: Box<[CutContainer]>,
    /// The quotes that go on below the end of the element, by the indexes of their records in the
    /// element.
    ///
    /// Their rules reach the bottom of the element, where the rules beside the card start.
    pub open_quotes: Box<[u32]>,
    /// The index in the block of the element's first record that no other element has.
    pub first_record: u32,
    /// The records that hold the element's own ones and that other elements can share, outermost
    /// first.
    ///
    /// Those around a card come first, and `records` lacks them. `records` starts with the others.
    pub containers: Box<[Container]>,
    /// The records of the lists, items and quotes around a card.
    ///
    /// Their sizes and ranges cover only the element.
    pub card_containers: Box<[Record]>,
    /// The counts of the element's text.
    pub counts: ElementCounts,
    /// Whether the element holds an image.
    pub has_images: bool,
    strings: Strings,
}

/// The strings that the records of an element reference, in the order of the records.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Strings {
    text: Box<str>,
    /// The offset in `text` where each string ends and the next one starts.
    ends: Box<[u32]>,
}

/// What a [`TextElement`] copies from its block.
struct Extent<'a> {
    /// The records around the element's own records, outermost first, or none when the element's
    /// records start with the root.
    containers: &'a [ContainerPlace],
    records: Range<usize>,
    /// The offset in the source where the element ends.
    end: u32,
    children: Option<Range<u32>>,
    marker_digits: u32,
}

impl TextElement {
    /// Returns about how many bytes of memory the element takes.
    pub(crate) fn byte_count(&self) -> usize {
        size_of::<Self>()
            + size_of_val(&*self.records)
            + size_of_val(&*self.text)
            + size_of_val(&*self.cuts)
            + size_of_val(&*self.open_quotes)
            + size_of_val(&*self.containers)
            + size_of_val(&*self.card_containers)
            + size_of_val(&*self.strings.text)
            + size_of_val(&*self.strings.ends)
    }

    fn new(block: &Block<'_>, part: Option<&Part>, extent: Extent<'_>) -> Self {
        let Extent {
            containers: places,
            records: own,
            end,
            children,
            marker_digits,
        } = extent;
        let start = block.records.get(own.start).map_or(0, |first| first.start);
        let start = if own.is_empty() { 0 } else { start };
        let range = start..end.max(start);
        let mut records = Vec::with_capacity(places.len() + own.len());
        for (level, place) in places.iter().enumerate() {
            let index = place.record as usize;
            let record = block.records[index];
            let end = (index + size(&record)).min(own.end);
            records.push(Record {
                size: narrow(places.len() - level + end - own.start),
                start: range.start,
                end: record.end.min(range.end),
                ..record
            });
        }
        records.extend(own.clone().map(|index| {
            let record = block.records[index];
            Record {
                size: record.size.min(narrow(own.end - index)),
                end: record.end.min(range.end),
                ..record
            }
        }));
        let counts = counts(
            block,
            &block.records[own.clone()],
            records.first().map(|root| root.kind),
        );
        if let Some(wait) = block.shown_wait {
            for record in records.iter_mut().filter(|record| waits(record, wait)) {
                record.flags |= SHOWS_WAITING_TEXT;
            }
        }
        let repeated = match &children {
            Some(children) if children.start > 0 => places.len(),
            _ => 0,
        };
        let strings = take_strings(block, &mut records, repeated);
        let content = part.map_or(PartContent::Text, |part| part.content);
        let around = part
            .filter(|part| part.content == PartContent::Card)
            .map_or(&[][..], |part| &part.containers);
        let card_containers = around
            .iter()
            .enumerate()
            .map(|(level, container)| Record {
                size: narrow(around.len() - level + records.len()),
                start: range.start,
                end: range.end,
                ..block.records[container.record as usize]
            })
            .collect();
        Self {
            block: block.id,
            content,
            direction: part.and_then(|part| part.direction),
            has_images: records
                .iter()
                .any(|record| record.kind == RecordKind::Image),
            cuts: part.map_or_else(Box::default, |part| cuts(part, places, &own)),
            open_quotes: part.map_or_else(Box::default, |part| open_quotes(part, places, &own)),
            records: records.into(),
            strings,
            text: block.text(range.clone()).encode_utf16().collect(),
            text_start: range.start,
            children,
            marker_digits,
            first_record: narrow(own.start),
            containers: containers(part, around, places, marker_digits),
            card_containers,
            counts,
        }
    }

    /// Creates the element of a paragraph that shows the source as it is.
    pub(super) fn plain_text(id: u64, text: &str, start: u32, counts: ElementCounts) -> Self {
        let text: Box<[u16]> = text.encode_utf16().collect();
        let paragraph = Record {
            kind: RecordKind::Paragraph,
            flags: 0,
            depth: 0,
            size: 2,
            start,
            end: start + narrow(text.len()),
            values: [0; 4],
        };
        let segment = Record {
            kind: RecordKind::Text,
            depth: 1,
            size: 1,
            values: [0, 0, counts.half_ems, counts.line_breaks],
            ..paragraph
        };
        Self {
            block: id,
            content: PartContent::Text,
            direction: None,
            records: Box::new([paragraph, segment]),
            text,
            text_start: start,
            children: None,
            marker_digits: 0,
            cuts: Box::default(),
            open_quotes: Box::default(),
            first_record: 0,
            containers: Box::default(),
            card_containers: Box::default(),
            counts,
            has_images: false,
            strings: Strings::default(),
        }
    }

    /// Returns whether the element holds an image and is no row of a table.
    #[must_use]
    pub fn has_images_outside_tables(&self) -> bool {
        let root = self.records.first();
        self.has_images && root.is_some_and(|root| root.kind != RecordKind::Table)
    }

    /// Returns a string that a record of the element references, or `None` when no record can.
    #[must_use]
    pub fn string(&self, index: u32) -> Option<&str> {
        let index = index as usize;
        let end = *self.strings.ends.get(index)? as usize;
        let start = index
            .checked_sub(1)
            .map_or(0, |before| self.strings.ends[before] as usize);
        self.strings.text.get(start..end)
    }

    /// Returns the word that names the language of a code block, which is the first one after its
    /// fence, or `None` without one and in an element that does not start such a block.
    #[must_use]
    pub fn code_language(&self) -> Option<&str> {
        let root = self.records.first()?;
        if root.kind != RecordKind::Code {
            return None;
        }
        let info = self.string(root.values[0])?;
        let word = info.split(char::is_whitespace).next()?;
        (!word.is_empty()).then_some(word)
    }

    /// Returns the name of the language of a code block that the row above the code shows, which is
    /// the [word](Self::code_language) itself when the core knows no name for it.
    #[must_use]
    pub fn code_language_name(&self) -> Option<&str> {
        let word = self.code_language()?;
        Some(language_name(word).unwrap_or(word))
    }

    /// Returns the strings that the records reference as one text, and the offset in bytes where
    /// each of them ends.
    #[must_use]
    pub fn strings(&self) -> (&str, &[u32]) {
        (&self.strings.text, &self.strings.ends)
    }

    /// Returns the records of [`records`](Self::records) that no other element has.
    fn own_records(&self) -> &[Record] {
        let shared = self.containers.len() - self.card_containers.len();
        &self.records[shared..]
    }

    /// Returns the index in the block of the first record that differs from the record at its place
    /// in an earlier element.
    ///
    /// The sizes and ends of the records around the element's own ones follow from those, so they
    /// do not count. Another direction changes the root of the card or of the block, and another
    /// cut changes the record that it cuts. Anything else outside the records changes the last own
    /// one.
    fn first_difference(&self, earlier: &Self) -> u32 {
        let changed = match self.first_changed_container(earlier) {
            Some(container) => container,
            None => self.first_changed_record(earlier),
        };
        if self.direction == earlier.direction {
            return changed;
        }
        changed.min(self.record_at(self.card_containers.len()))
    }

    /// Returns the index in the block of the first container that differs from the one at its level
    /// in an earlier element, or `None` when all are the same and hold the same first record.
    fn first_changed_container(&self, earlier: &Self) -> Option<u32> {
        let around = self.containers.iter().zip(self.records_around());
        let around_before = earlier.containers.iter().zip(earlier.records_around());
        for ((place, now), (place_before, before)) in around.zip(around_before) {
            if place != place_before || !self.says_the_same(now, earlier, before) {
                return Some(place.record.min(place_before.record));
            }
        }
        let level = self.containers.len().min(earlier.containers.len());
        let (next, next_before) = (self.record_at(level), earlier.record_at(level));
        let same = self.containers.len() == earlier.containers.len() && next == next_before;
        (!same).then_some(next.min(next_before))
    }

    /// Returns the index in the block of the first own record that differs from the one at its
    /// place in an earlier element with the same containers and the same first record, or of the
    /// last own one when none does.
    fn first_changed_record(&self, earlier: &Self) -> u32 {
        let (now, before) = (self.own_records(), earlier.own_records());
        let same = now
            .iter()
            .zip(before)
            .take_while(|(now, before)| {
                (now.depth, now.size, now.start, now.end)
                    == (before.depth, before.size, before.start, before.end)
                    && self.says_the_same(now, earlier, before)
                    && (now.size > 1 || self.text_of(now) == earlier.text_of(before))
            })
            .count();
        let first = self.first_record + narrow(same.min(now.len().saturating_sub(1)));
        let cut = self.first_changed_cut(earlier);
        cut.map_or(first, |cut| cut.min(first))
    }

    /// Returns the index in the block of the first record that is cut in another way than in an
    /// earlier element with the same containers and the same first record.
    fn first_changed_cut(&self, earlier: &Self) -> Option<u32> {
        let cuts = self.cuts.iter().zip(&earlier.cuts);
        let same = cuts.take_while(|(now, before)| now == before).count();
        let changed = self.cuts.get(same).into_iter();
        let index = changed
            .chain(earlier.cuts.get(same))
            .map(|cut| cut.record)
            .min()?;
        let shared = narrow(self.containers.len() - self.card_containers.len());
        Some(match index.checked_sub(shared) {
            Some(own) => self.first_record + own,
            None => self.record_at(self.card_containers.len() + index as usize),
        })
    }

    /// Returns the index in the block of the container at a level, or of the element's first own
    /// record below the innermost container.
    fn record_at(&self, level: usize) -> u32 {
        let place = self.containers.get(level);
        place.map_or(self.first_record, |place| place.record)
    }

    /// Returns the index in the block of one of the element's [records](Self::records).
    pub(crate) fn index_in_block(&self, record: usize) -> u32 {
        let around = self.card_containers.len();
        let shared = self.containers.len() - around;
        match record.checked_sub(shared) {
            Some(own) => self.first_record + narrow(own),
            None => self.containers[around + record].record,
        }
    }

    /// Returns the records of [`containers`](Self::containers).
    fn records_around(&self) -> impl Iterator<Item = &Record> {
        let shared = self.containers.len() - self.card_containers.len();
        self.card_containers.iter().chain(&self.records[..shared])
    }

    /// Returns whether a record has the kind, flags and values of a record of another element.
    fn says_the_same(&self, record: &Record, other: &Self, theirs: &Record) -> bool {
        let count = record.kind.string_count();
        let (strings, values) = record.values.split_at(count);
        let (their_strings, their_values) = theirs.values.split_at(count);
        (record.kind, record.flags) == (theirs.kind, theirs.flags)
            && values == their_values
            && strings
                .iter()
                .zip(their_strings)
                .all(|(&ours, &theirs)| self.string(ours) == other.string(theirs))
    }

    fn text_of(&self, record: &Record) -> Option<&[u16]> {
        let start = record.start.checked_sub(self.text_start)? as usize;
        let end = record.end.checked_sub(self.text_start)? as usize;
        self.text.get(start..end)
    }
}

/// Returns whether a record is a waiting text that starts at an offset.
fn waits(record: &Record, start: u32) -> bool {
    record.kind == RecordKind::InlineMath && record.flags & WAITS != 0 && record.start == start
}

/// Copies the strings that some records reference and points the records at the copies.
///
/// The first records, as many as `repeated` says, get empty strings, because an earlier element has
/// theirs. The info string of a code block can be long, and a copy in each element would take
/// memory that grows with the square of the source.
fn take_strings(block: &Block<'_>, records: &mut [Record], repeated: usize) -> Strings {
    let mut text = String::new();
    let mut ends = Vec::new();
    for (index, record) in records.iter_mut().enumerate() {
        for value in &mut record.values[..record.kind.string_count()] {
            if index >= repeated {
                text.push_str(block.string(*value));
            }
            *value = narrow(ends.len());
            ends.push(narrow(text.len()));
        }
    }
    Strings {
        text: text.into(),
        ends: ends.into(),
    }
}

/// Returns the containers around a card, then those that an element's records start with, the first
/// of which is the root.
fn containers(
    part: Option<&Part>,
    around: &[ContainerPlace],
    places: &[ContainerPlace],
    root_digits: u32,
) -> Box<[Container]> {
    let mut containers: Box<[Container]> = around
        .iter()
        .chain(places)
        .map(|place| Container {
            record: place.record,
            position: place.position,
            marker_digits: part.map_or(0, |part| part.marker_digits(place.record as usize)),
        })
        .collect();
    if let Some(root) = containers.get_mut(around.len()) {
        root.marker_digits = root_digits;
    }
    containers
}

fn cuts(part: &Part, containers: &[ContainerPlace], own: &Range<usize>) -> Box<[CutContainer]> {
    let mut cuts = Vec::new();
    if part.content == PartContent::Card {
        return cuts.into();
    }
    if own.start == part.records.start {
        for (record, container) in (0..).zip(containers) {
            cuts.push(CutContainer {
                record,
                first_position: container.position,
                marker_digits: part.marker_digits(container.record as usize),
            });
        }
    }
    let lists = part.numbered_lists.iter();
    for list in lists.filter(|list| own.contains(&list.record)) {
        cuts.push(CutContainer {
            record: narrow(containers.len() + list.record - own.start),
            first_position: 0,
            marker_digits: list.marker_digits,
        });
    }
    cuts.into()
}

fn open_quotes(part: &Part, containers: &[ContainerPlace], own: &Range<usize>) -> Box<[u32]> {
    if own.end != part.records.end {
        return Box::default();
    }
    let quotes = part.open_quotes.iter();
    quotes
        .map(|&quote| {
            let container = containers
                .iter()
                .position(|container| container.record as usize == quote);
            narrow(container.unwrap_or_else(|| containers.len() + quote - own.start))
        })
        .collect()
}

/// Counts the text of some records.
///
/// A line break counts at each line ending that a text segment keeps outside code, because the
/// renderer starts a line there as it does at a hard line break.
fn counts(block: &Block<'_>, records: &[Record], root: Option<RecordKind>) -> ElementCounts {
    let mut counts = ElementCounts::default();
    for record in records {
        match record.kind {
            RecordKind::Text => {
                counts.half_ems += record.values[2];
                if root == Some(RecordKind::Code) {
                    counts.paragraphs += 1;
                } else {
                    counts.line_breaks += record.values[3];
                }
            }
            RecordKind::Replaced => {
                counts.half_ems += record.values[2];
                counts.line_breaks += u32::from(block.string(record.values[0]) == "\n");
            }
            RecordKind::Paragraph | RecordKind::Heading | RecordKind::Row => {
                counts.paragraphs += 1;
            }
            _ => {}
        }
    }
    counts
}

/// What the elements of a block share, such as a list's spacing and the room for its numbers.
///
/// If it changes, every element is made again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Shared {
    kind: Option<RecordKind>,
    flags: u16,
    values: [u32; 4],
    marker_digits: u32,
}

/// The elements of a block, or of a part of one, that a change touched.
#[derive(Clone, Copy, Debug)]
pub(super) struct ChangedElements {
    /// The index of the first element that differs, or of the last one if the block only lost
    /// elements.
    from: usize,
    /// The index in the block of the first record that differs.
    record: usize,
    /// The number of elements at the end that are the same as before and have the same indexes.
    pub(super) same_count: usize,
}

impl ChangedElements {
    pub(super) const fn change(self) -> PartChange {
        PartChange::Elements {
            from: self.from,
            record: self.record,
        }
    }
}

/// The elements of a block, or of a part of one, in document order.
///
/// A block that grows at its end is laid out again only from the element that changed. A list
/// splits into its items, a table into its rows, and code and HTML into runs of whole lines, as
/// does a display formula that is too long to typeset. Every other block is one element. There is
/// always at least one element.
#[derive(Clone, Debug)]
pub struct TextElements {
    shared: Shared,
    part: Option<Part>,
    items: Vec<Arc<TextElement>>,
}

impl TextElements {
    pub(super) fn new(block: &Block<'_>, part: Option<Part>) -> Self {
        let mut elements = Self {
            shared: Shared::default(),
            part,
            items: Vec::new(),
        };
        elements.build(block, 0);
        elements
    }

    /// Creates the elements of plain text from the only one.
    pub(super) fn plain_text(element: TextElement) -> Self {
        Self {
            shared: Shared::default(),
            part: None,
            items: vec![Arc::new(element)],
        }
    }

    /// Returns the elements in document order.
    #[must_use]
    pub fn elements(&self) -> &[Arc<TextElement>] {
        &self.items
    }

    /// Returns the part of the block that the elements belong to, or `None` for a whole block.
    pub(super) fn part(&self) -> Option<&Part> {
        self.part.as_ref()
    }

    /// Makes the elements again from the one that holds the record before the first changed record.
    ///
    /// A change at the first record of an element can also add to the end of the element before it,
    /// so that element is made again too. The time this takes grows with the records from that
    /// element to the end of the block, not with the records before it. The result is `None` when
    /// no element differs from before.
    pub(super) fn follow(
        &mut self,
        block: &Block<'_>,
        part: Option<Part>,
        record: usize,
    ) -> Option<ChangedElements> {
        self.part = part;
        let splits = self
            .items
            .first()
            .is_some_and(|element| element.children.is_some());
        let first = if record > 0 && splits {
            self.element_holding(record - 1)
        } else {
            0
        };
        let (first, earlier) = self.build(block, first);
        self.keep_same(first, &earlier)
    }

    /// Takes an element in place of the only one, and returns what [`follow`](Self::follow)
    /// returns.
    pub(super) fn follow_plain_text(&mut self, element: TextElement) -> Option<ChangedElements> {
        let earlier = std::mem::replace(&mut self.items, vec![Arc::new(element)]);
        self.keep_same(0, &earlier)
    }

    /// Puts back the earlier elements from an index on that equal the new ones, up to the first
    /// that does not and, if the number of elements stayed the same, from the end up to the last
    /// that does not.
    fn keep_same(&mut self, first: usize, earlier: &[Arc<TextElement>]) -> Option<ChangedElements> {
        let mut same = 0;
        for (now, before) in self.items[first..].iter_mut().zip(earlier) {
            if now != before {
                break;
            }
            *now = Arc::clone(before);
            same += 1;
        }
        let record = match (self.items.get(first + same), earlier.get(same)) {
            (Some(now), Some(before)) => now.first_difference(before),
            (Some(only), None) | (None, Some(only)) => only.first_record,
            (None, None) => return None,
        };
        let last = self.items.len().saturating_sub(1);
        let mut same_count = 0;
        if self.items.len() == first + earlier.len() {
            let now = self.items[first + same + 1..].iter_mut().rev();
            for (now, before) in now.zip(earlier.iter().rev()) {
                if now != before {
                    break;
                }
                *now = Arc::clone(before);
                same_count += 1;
            }
        }
        Some(ChangedElements {
            from: (first + same).min(last),
            record: record as usize,
            same_count,
        })
    }

    /// Shows the waiting text that starts at an offset, and returns what [`follow`](Self::follow)
    /// returns.
    pub(super) fn show_wait(&mut self, wait: u32) -> Option<ChangedElements> {
        let count = self.items.len();
        for (index, element) in self.items.iter_mut().enumerate().rev() {
            if element.text_start > wait {
                continue;
            }
            let position = element
                .records
                .iter()
                .position(|record| waits(record, wait))?;
            let shared = element.containers.len() - element.card_containers.len();
            let record = (element.first_record as usize + position).saturating_sub(shared);
            Arc::make_mut(element).records[position].flags |= SHOWS_WAITING_TEXT;
            return Some(ChangedElements {
                from: index,
                record,
                same_count: count - index - 1,
            });
        }
        None
    }

    /// Returns where the search for code blocks and tables inside the block goes on after a change,
    /// given the last record that stayed as it was.
    ///
    /// The elements before the one that holds that record have no card among their records, or the
    /// block would have split there.
    pub(super) fn search_start(&self, record: usize) -> SearchStart {
        let index = self.element_holding(record);
        let element = &self.items[index];
        if index > 0
            && self.shared.kind == Some(RecordKind::List)
            && let Some(children) = &element.children
        {
            return SearchStart {
                record: element.first_record as usize,
                containers: vec![ContainerPlace {
                    record: 0,
                    position: children.start,
                }],
            };
        }
        self.part
            .as_ref()
            .map_or_else(SearchStart::default, |part| SearchStart {
                record: part.records.start,
                containers: part.containers.clone(),
            })
    }

    /// Returns the copies of the records around the elements' part, outermost first.
    pub(super) fn container_copies(&self) -> &[Record] {
        let (Some(element), Some(part)) = (self.items.first(), &self.part) else {
            return &[];
        };
        match part.content {
            PartContent::Card => &element.card_containers,
            _ => &element.records[..part.containers.len()],
        }
    }

    fn element_holding(&self, record: usize) -> usize {
        self.items
            .partition_point(|element| element.first_record as usize <= record)
            .saturating_sub(1)
    }

    /// Makes the elements from an index to the end, and returns the index of the first element it
    /// made with the elements that it replaced.
    ///
    /// The elements before `first` keep their records, so none of the root's children before the
    /// first record of element `first` may have changed. If what the elements share changes, it
    /// makes every element.
    fn build(&mut self, block: &Block<'_>, first: usize) -> (usize, Vec<Arc<TextElement>>) {
        let part = self.part.clone();
        let part = part.as_ref();
        let goes_on = first.checked_sub(1).map(|before| {
            let above = self.items[before].children.as_ref();
            let position = above.map_or(0, |children| children.end);
            (position, self.items[first].first_record as usize)
        });
        let Some(root) = Root::new(block, part, goes_on) else {
            self.shared = Shared::default();
            let empty = Extent {
                containers: &[],
                records: 0..0,
                end: 0,
                children: None,
                marker_digits: 0,
            };
            let elements = vec![Arc::new(TextElement::new(block, None, empty))];
            return (0, std::mem::replace(&mut self.items, elements));
        };
        let shared = root.shared(part);
        if first > 0 && shared != self.shared {
            return self.build(block, 0);
        }
        let marker_digits = shared.marker_digits;
        self.shared = shared;
        let earlier = self.items.split_off(first);
        let starts = root.element_starts(block, part);
        if starts.is_empty() && first == 0 {
            let whole = Extent {
                containers: root.containers,
                records: part.map_or(0..block.records.len(), |part| part.records.clone()),
                end: root.source_end,
                children: None,
                marker_digits,
            };
            self.items
                .push(Arc::new(TextElement::new(block, part, whole)));
        }
        self.items.reserve(starts.len());
        for (index, &start) in starts.iter().enumerate() {
            let next = starts.get(index + 1).copied();
            let first_child = root.first_position + narrow(start);
            let end_child = root.first_position + narrow(next.unwrap_or(root.children.len()));
            let around = [ContainerPlace {
                record: narrow(root.index),
                position: first_child,
            }];
            let starts_part = first == 0 && index == 0 && !root.containers.is_empty();
            let extent = Extent {
                containers: if starts_part {
                    root.containers
                } else {
                    &around
                },
                records: root.children[start]..next.map_or(root.end, |next| root.children[next]),
                end: next.map_or(root.source_end, |next| {
                    block.records[root.children[next]].start
                }),
                children: Some(first_child..end_child),
                marker_digits,
            };
            self.items
                .push(Arc::new(TextElement::new(block, part, extent)));
        }
        (first, earlier)
    }
}

/// The root of a block or of a card, with the part of it that the elements to make cover.
struct Root<'a> {
    record: &'a Record,
    /// The index of the root's record in the block.
    index: usize,
    /// The records that start before the part and hold its first record, outermost first, or none
    /// when the part starts with the root.
    containers: &'a [ContainerPlace],
    /// The index of the first record after the part.
    end: usize,
    /// The offset in the source where the part ends.
    source_end: u32,
    /// The position of the first of `children` among all children of the root.
    first_position: u32,
    /// The index of the first record of each child that the elements to make cover, which is not
    /// the child's own one when the child starts above the part.
    children: Vec<usize>,
}

impl<'a> Root<'a> {
    /// Finds the root of a part, or of a whole block for `None`, and the children to cover.
    ///
    /// `goes_on` holds the position and the record of the child to start at, or is `None` for the
    /// first one of the part. A block without records has no root.
    fn new(
        block: &Block<'a>,
        part: Option<&'a Part>,
        goes_on: Option<(u32, usize)>,
    ) -> Option<Self> {
        let records = block.records;
        let card = part.filter(|part| part.content == PartContent::Card);
        let index = card.map_or(0, |card| card.records.start);
        let record = records.get(index)?;
        let root_end = (index + size(record)).min(records.len());
        let end = part.map_or(root_end, |part| part.records.end.min(root_end));
        let containers = match (part, card) {
            (Some(part), None) => part.containers.as_slice(),
            _ => &[],
        };
        let (first_position, mut position, mut child) = match (goes_on, containers, part) {
            (Some((position, record)), ..) => (position, record, record),
            (None, [root, rest @ ..], Some(part)) => {
                let start = part.records.start;
                let child = rest.first().map_or(start, |child| child.record as usize);
                (root.position, start, child)
            }
            _ => (0, index + 1, index + 1),
        };
        let mut children = Vec::new();
        while position < end {
            children.push(position);
            position = child + size(&records[child]);
            child = position;
        }
        Some(Self {
            record,
            index,
            containers,
            end,
            source_end: if end < root_end {
                records[end].start
            } else {
                record.end
            },
            first_position,
            children,
        })
    }

    fn shared(&self, part: Option<&Part>) -> Shared {
        let root = self.record;
        let count = self.first_position as usize + self.children.len();
        Shared {
            kind: Some(root.kind),
            flags: root.flags,
            values: if root.kind.string_count() > 0 {
                [0, 0, root.values[2], root.values[3]]
            } else {
                root.values
            },
            marker_digits: if is_numbered(root) {
                let digits = part.map_or(0, |part| part.marker_digits(self.index));
                digits.max(marker_digits(root, count))
            } else {
                0
            },
        }
    }

    /// Returns the indexes of the children that start an element, or none when the part is one
    /// element.
    fn element_starts(&self, block: &Block<'_>, part: Option<&Part>) -> Vec<usize> {
        let is_marker = part.is_some_and(|part| part.content == PartContent::Marker);
        let root = self.record;
        match root.kind {
            RecordKind::List if is_marker => Vec::new(),
            RecordKind::List | RecordKind::Table => (0..self.children.len()).collect(),
            RecordKind::Math if root.end - root.start <= MAX_FORMULA_LENGTH => Vec::new(),
            RecordKind::Code | RecordKind::Math | RecordKind::Html => {
                line_run_starts(block, &self.children)
            }
            _ => Vec::new(),
        }
    }
}

/// Returns the positions among the children that start each run of [`LINES_PER_ELEMENT`] lines.
///
/// A line can hold more than one segment, such as a tab that indentation took only in part followed
/// by the rest of the line, so a run ends only after a segment that ends a line.
fn line_run_starts(block: &Block<'_>, children: &[usize]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut lines = LINES_PER_ELEMENT;
    for (position, &index) in children.iter().enumerate() {
        if lines == LINES_PER_ELEMENT {
            starts.push(position);
            lines = 0;
        }
        lines += usize::from(ends_line(block, &block.records[index]));
    }
    starts
}

fn ends_line(block: &Block<'_>, segment: &Record) -> bool {
    let text = match segment.kind {
        RecordKind::Text => block.text(segment.start..segment.end),
        RecordKind::Replaced => block.string(segment.values[0]),
        _ => "",
    };
    text.ends_with(['\n', '\r'])
}
