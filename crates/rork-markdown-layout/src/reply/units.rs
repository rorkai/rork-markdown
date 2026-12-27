//! Splits blocks and their pieces into the units that lay out on their own.

use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::{Record, RecordKind};

use super::piece::{ContainerPlace, PartContent, Piece, SearchStart};
use super::{
    Block, PartChange, SHOWS_WAITING_TEXT, WAITS, is_numbered, marker_digits, narrow, size,
};
use crate::display_list::WritingDirection;

/// The number of code, math or HTML lines in one unit.
///
/// Laying out a run of this many lines takes a few milliseconds off the main thread, and a long
/// block still splits into units that each fit on a screen.
pub const LINES_PER_UNIT: usize = 32;

/// The most UTF-16 code units in the source of a formula that the layout typesets.
const MAX_FORMULA_LENGTH: u32 = 8_192;

/// The counts of the text of a unit, which estimate its height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct UnitCounts {
    /// The width of the text in half ems.
    pub half_ems: u32,
    /// The number of paragraphs, headings, table rows and lines of code.
    pub paragraphs: u32,
    /// The number of line breaks in the text, hard or soft, with a CRLF as one.
    pub line_breaks: u32,
}

/// A list, an item or a quote around the first record of a unit.
///
/// When a block or a card splits into units, its root is the container of each unit too.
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

/// A list, an item or a quote of which a unit lacks the children before a card or after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct CutContainer {
    /// The index of the container's record in the unit. Its first child in the unit comes right
    /// after it.
    pub record: u32,
    /// The position of that child among all of the container's children.
    ///
    /// An item that is a cut container started above the card, so the unit draws no marker for it.
    pub first_position: u32,
    /// The number of digits that an ordered list keeps room for, or 0 for another container.
    pub marker_digits: u32,
}

/// One part of a block that lays out on its own, with its own copy of the records, the strings and
/// the text that it reads.
///
/// A layout job can read a unit on any thread while the document goes on changing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutUnit {
    /// The id of the block that holds the unit.
    pub block: u64,
    /// What the unit's piece of the block holds.
    pub content: PartContent,
    /// The direction of the text around a card, which decides the side that the card leaves free
    /// and that its markers lie on, or `None` when no text gives one and in a unit of text.
    pub direction: Option<WritingDirection>,
    /// The block's root followed by the records of the unit's children, or every record when the
    /// block is one unit.
    ///
    /// Each record keeps its kind, flags and values, but its size and range cover only the unit, so
    /// the unit stays the same when the block grows after it. A record that references strings
    /// holds their indexes among the unit's [strings](Self::string) at values 0 and 1. Only the
    /// first unit of a code block has its info string, which is empty in the others.
    pub records: Box<[Record]>,
    /// The part of the source that the unit covers, in UTF-16 code units.
    pub text: Box<[u16]>,
    /// The offset of `text` in the source.
    pub text_start: u32,
    /// The positions of the unit's children among the children of the root of the block or of the
    /// card, or `None` when the unit is the whole block or a piece that does not split into its
    /// root's children.
    ///
    /// The first child comes right after the root in `records`.
    pub children: Option<Range<u32>>,
    /// The number of digits that the block's root keeps room for when it is an ordered list, or 0.
    pub marker_digits: u32,
    /// The lists, items and quotes that the unit holds in part, because a card splits them.
    pub cuts: Box<[CutContainer]>,
    /// The quotes that go on below the end of the unit, by the indexes of their records in the
    /// unit.
    ///
    /// Their rules reach the bottom of the unit, where the rules beside the card start.
    pub open_quotes: Box<[u32]>,
    /// The index in the block of the unit's first record that no other unit has.
    pub first_record: u32,
    /// The records that hold the unit's own ones and that other units can share, outermost first.
    ///
    /// Those around a card come first, and `records` lacks them. `records` starts with the others.
    pub containers: Box<[Container]>,
    /// The records of the lists, items and quotes around a card.
    ///
    /// Their sizes and ranges cover only the unit.
    pub card_containers: Box<[Record]>,
    /// The counts of the unit's text.
    pub counts: UnitCounts,
    /// Whether the unit holds an image outside the cells of a table.
    pub has_images: bool,
    strings: Strings,
}

/// The strings that the records of a unit reference, in the order of the records.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Strings {
    text: Box<str>,
    /// The offset in `text` where each string ends and the next one starts.
    ends: Box<[u32]>,
}

/// What a [`LayoutUnit`] copies from its block.
struct Extent<'a> {
    /// The records around the unit's own records, outermost first, or none when the unit's records
    /// start with the root.
    containers: &'a [ContainerPlace],
    records: Range<usize>,
    /// The offset in the source where the unit ends.
    end: u32,
    children: Option<Range<u32>>,
    marker_digits: u32,
}

impl LayoutUnit {
    fn new(block: &Block<'_>, piece: Option<&Piece>, extent: Extent<'_>) -> Self {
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
        let content = piece.map_or(PartContent::Text, |piece| piece.content);
        let around = piece
            .filter(|piece| piece.content == PartContent::Card)
            .map_or(&[][..], |piece| &piece.containers);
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
            direction: piece.and_then(|piece| piece.direction),
            has_images: records
                .first()
                .is_some_and(|root| root.kind != RecordKind::Table)
                && records
                    .iter()
                    .any(|record| record.kind == RecordKind::Image),
            cuts: piece.map_or_else(Box::default, |piece| cuts(piece, places, &own)),
            open_quotes: piece.map_or_else(Box::default, |piece| open_quotes(piece, places, &own)),
            records: records.into(),
            strings,
            text: block.text(range.clone()).encode_utf16().collect(),
            text_start: range.start,
            children,
            marker_digits,
            first_record: narrow(own.start),
            containers: containers(piece, around, places, marker_digits),
            card_containers,
            counts,
        }
    }

    /// Creates the unit of a paragraph that shows the source as it is.
    pub(super) fn plain_text(id: u64, text: &str, start: u32, counts: UnitCounts) -> Self {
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

    /// Returns a string that a record of the unit references, or `None` when no record can.
    #[must_use]
    pub fn string(&self, index: u32) -> Option<&str> {
        let index = index as usize;
        let end = *self.strings.ends.get(index)? as usize;
        let start = index
            .checked_sub(1)
            .map_or(0, |before| self.strings.ends[before] as usize);
        self.strings.text.get(start..end)
    }

    /// Returns the strings that the records reference as one text, and the offset in bytes where
    /// each of them ends.
    #[must_use]
    pub fn strings(&self) -> (&str, &[u32]) {
        (&self.strings.text, &self.strings.ends)
    }

    /// Returns the records of [`records`](Self::records) that no other unit has.
    fn own_records(&self) -> &[Record] {
        let shared = self.containers.len() - self.card_containers.len();
        &self.records[shared..]
    }

    /// Returns the index in the block of the first record that differs from the record at its place
    /// in an earlier unit.
    ///
    /// The sizes and ends of the records around the unit's own ones follow from those, so they do
    /// not count. Another direction changes the root of the card or of the block, and another cut
    /// changes the record that it cuts. Anything else outside the records changes the last own one.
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
    /// in an earlier unit, or `None` when all are the same and hold the same first record.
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
    /// place in an earlier unit with the same containers and the same first record, or of the last
    /// own one when none does.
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
    /// earlier unit with the same containers and the same first record.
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

    /// Returns the index in the block of the container at a level, or of the unit's first own
    /// record below the innermost container.
    fn record_at(&self, level: usize) -> u32 {
        let place = self.containers.get(level);
        place.map_or(self.first_record, |place| place.record)
    }

    /// Returns the records of [`containers`](Self::containers).
    fn records_around(&self) -> impl Iterator<Item = &Record> {
        let shared = self.containers.len() - self.card_containers.len();
        self.card_containers.iter().chain(&self.records[..shared])
    }

    /// Returns whether a record has the kind, flags and values of a record of another unit.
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
/// The first records, as many as `repeated` says, get empty strings, because an earlier unit has
/// theirs. The info string of a code block can be long, and a copy in each unit would take memory
/// that grows with the square of the source.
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

/// Returns the containers around a card, then those that a unit's records start with, the first of
/// which is the root.
fn containers(
    piece: Option<&Piece>,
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
            marker_digits: piece.map_or(0, |piece| piece.marker_digits(place.record as usize)),
        })
        .collect();
    if let Some(root) = containers.get_mut(around.len()) {
        root.marker_digits = root_digits;
    }
    containers
}

fn cuts(piece: &Piece, containers: &[ContainerPlace], own: &Range<usize>) -> Box<[CutContainer]> {
    let mut cuts = Vec::new();
    if piece.content == PartContent::Card {
        return cuts.into();
    }
    if own.start == piece.records.start {
        for (record, container) in (0..).zip(containers) {
            cuts.push(CutContainer {
                record,
                first_position: container.position,
                marker_digits: piece.marker_digits(container.record as usize),
            });
        }
    }
    let lists = piece.numbered_lists.iter();
    for list in lists.filter(|list| own.contains(&list.record)) {
        cuts.push(CutContainer {
            record: narrow(containers.len() + list.record - own.start),
            first_position: 0,
            marker_digits: list.marker_digits,
        });
    }
    cuts.into()
}

fn open_quotes(piece: &Piece, containers: &[ContainerPlace], own: &Range<usize>) -> Box<[u32]> {
    if own.end != piece.records.end {
        return Box::default();
    }
    let quotes = piece.open_quotes.iter();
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
fn counts(block: &Block<'_>, records: &[Record], root: Option<RecordKind>) -> UnitCounts {
    let mut counts = UnitCounts::default();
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

/// What the units of a block share, such as a list's spacing and the room for its numbers.
///
/// If it changes, every unit is made again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Shared {
    kind: Option<RecordKind>,
    flags: u16,
    values: [u32; 4],
    marker_digits: u32,
}

/// The units of a block, or of a piece of one, that a change touched.
#[derive(Clone, Copy, Debug)]
pub(super) struct ChangedUnits {
    /// The index of the first unit that differs, or of the last one if the block only lost units.
    from: usize,
    /// The index in the block of the first record that differs.
    record: usize,
    /// The number of units at the end that are the same as before and have the same indexes.
    pub(super) same_count: usize,
}

impl ChangedUnits {
    pub(super) const fn change(self) -> PartChange {
        PartChange::Units {
            from: self.from,
            record: self.record,
        }
    }
}

/// The units of a block, or of a piece of one, in document order.
///
/// A block that grows at its end is laid out again only from the unit that changed. A list splits
/// into its items, a table into its rows, and code and HTML into runs of whole lines, as does a
/// display formula that is too long to typeset. Every other block is one unit. There is always at
/// least one unit.
#[derive(Clone, Debug)]
pub struct Units {
    shared: Shared,
    piece: Option<Piece>,
    items: Vec<Arc<LayoutUnit>>,
}

impl Units {
    pub(super) fn new(block: &Block<'_>, piece: Option<Piece>) -> Self {
        let mut units = Self {
            shared: Shared::default(),
            piece,
            items: Vec::new(),
        };
        units.build(block, 0);
        units
    }

    /// Creates the units of plain text from the only one.
    pub(super) fn plain_text(unit: LayoutUnit) -> Self {
        Self {
            shared: Shared::default(),
            piece: None,
            items: vec![Arc::new(unit)],
        }
    }

    /// Returns the units in document order.
    #[must_use]
    pub fn units(&self) -> &[Arc<LayoutUnit>] {
        &self.items
    }

    /// Returns the piece of the block that the units belong to, or `None` for a whole block.
    pub(super) fn piece(&self) -> Option<&Piece> {
        self.piece.as_ref()
    }

    /// Makes the units again from the one that holds the record before the first changed record.
    ///
    /// A change at the first record of a unit can also add to the end of the unit before it, so
    /// that unit is made again too. The time this takes grows with the records from that unit to
    /// the end of the block, not with the records before it. The result is `None` when no unit
    /// differs from before.
    pub(super) fn follow(
        &mut self,
        block: &Block<'_>,
        piece: Option<Piece>,
        record: usize,
    ) -> Option<ChangedUnits> {
        self.piece = piece;
        let splits = self
            .items
            .first()
            .is_some_and(|unit| unit.children.is_some());
        let first = if record > 0 && splits {
            self.unit_holding(record - 1)
        } else {
            0
        };
        let (first, earlier) = self.build(block, first);
        self.keep_same(first, &earlier)
    }

    /// Takes a unit in place of the only one, and returns what [`follow`](Self::follow) returns.
    pub(super) fn follow_plain_text(&mut self, unit: LayoutUnit) -> Option<ChangedUnits> {
        let earlier = std::mem::replace(&mut self.items, vec![Arc::new(unit)]);
        self.keep_same(0, &earlier)
    }

    /// Puts back the earlier units from an index on that equal the new ones, up to the first that
    /// does not and, if the number of units stayed the same, from the end up to the last that does
    /// not.
    fn keep_same(&mut self, first: usize, earlier: &[Arc<LayoutUnit>]) -> Option<ChangedUnits> {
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
        Some(ChangedUnits {
            from: (first + same).min(last),
            record: record as usize,
            same_count,
        })
    }

    /// Shows the waiting text that starts at an offset, and returns what [`follow`](Self::follow)
    /// returns.
    pub(super) fn show_wait(&mut self, wait: u32) -> Option<ChangedUnits> {
        let count = self.items.len();
        for (index, unit) in self.items.iter_mut().enumerate().rev() {
            if unit.text_start > wait {
                continue;
            }
            let position = unit.records.iter().position(|record| waits(record, wait))?;
            let shared = unit.containers.len() - unit.card_containers.len();
            let record = (unit.first_record as usize + position).saturating_sub(shared);
            Arc::make_mut(unit).records[position].flags |= SHOWS_WAITING_TEXT;
            return Some(ChangedUnits {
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
    /// The units before the one that holds that record have no card among their records, or the
    /// block would have split there.
    pub(super) fn search_start(&self, record: usize) -> SearchStart {
        let index = self.unit_holding(record);
        let unit = &self.items[index];
        if index > 0
            && self.shared.kind == Some(RecordKind::List)
            && let Some(children) = &unit.children
        {
            return SearchStart {
                record: unit.first_record as usize,
                containers: vec![ContainerPlace {
                    record: 0,
                    position: children.start,
                }],
            };
        }
        self.piece
            .as_ref()
            .map_or_else(SearchStart::default, |piece| SearchStart {
                record: piece.records.start,
                containers: piece.containers.clone(),
            })
    }

    /// Returns the copies of the records around the units' piece, outermost first.
    pub(super) fn container_copies(&self) -> &[Record] {
        let (Some(unit), Some(piece)) = (self.items.first(), &self.piece) else {
            return &[];
        };
        match piece.content {
            PartContent::Card => &unit.card_containers,
            _ => &unit.records[..piece.containers.len()],
        }
    }

    fn unit_holding(&self, record: usize) -> usize {
        self.items
            .partition_point(|unit| unit.first_record as usize <= record)
            .saturating_sub(1)
    }

    /// Makes the units from an index to the end, and returns the index of the first unit it made
    /// with the units that it replaced.
    ///
    /// The units before `first` keep their records, so none of the root's children before the first
    /// record of unit `first` may have changed. If what the units share changes, it makes every
    /// unit.
    fn build(&mut self, block: &Block<'_>, first: usize) -> (usize, Vec<Arc<LayoutUnit>>) {
        let piece = self.piece.clone();
        let piece = piece.as_ref();
        let goes_on = first.checked_sub(1).map(|before| {
            let above = self.items[before].children.as_ref();
            let position = above.map_or(0, |children| children.end);
            (position, self.items[first].first_record as usize)
        });
        let Some(root) = Root::new(block, piece, goes_on) else {
            self.shared = Shared::default();
            let empty = Extent {
                containers: &[],
                records: 0..0,
                end: 0,
                children: None,
                marker_digits: 0,
            };
            let units = vec![Arc::new(LayoutUnit::new(block, None, empty))];
            return (0, std::mem::replace(&mut self.items, units));
        };
        let shared = root.shared(piece);
        if first > 0 && shared != self.shared {
            return self.build(block, 0);
        }
        let marker_digits = shared.marker_digits;
        self.shared = shared;
        let earlier = self.items.split_off(first);
        let starts = root.unit_starts(block, piece);
        if starts.is_empty() && first == 0 {
            let whole = Extent {
                containers: root.containers,
                records: piece.map_or(0..block.records.len(), |piece| piece.records.clone()),
                end: root.source_end,
                children: None,
                marker_digits,
            };
            self.items
                .push(Arc::new(LayoutUnit::new(block, piece, whole)));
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
            let starts_piece = first == 0 && index == 0 && !root.containers.is_empty();
            let part = Extent {
                containers: if starts_piece {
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
                .push(Arc::new(LayoutUnit::new(block, piece, part)));
        }
        (first, earlier)
    }
}

/// The root of a block or of a card, with the part of it that the units to make cover.
struct Root<'a> {
    record: &'a Record,
    /// The index of the root's record in the block.
    index: usize,
    /// The records that start before the piece and hold its first record, outermost first, or none
    /// when the piece starts with the root.
    containers: &'a [ContainerPlace],
    /// The index of the first record after the piece.
    end: usize,
    /// The offset in the source where the piece ends.
    source_end: u32,
    /// The position of the first of `children` among all children of the root.
    first_position: u32,
    /// The index of the first record of each child that the units to make cover, which is not the
    /// child's own one when the child starts above the piece.
    children: Vec<usize>,
}

impl<'a> Root<'a> {
    /// Finds the root of a piece, or of a whole block for `None`, and the children to cover.
    ///
    /// `goes_on` holds the position and the record of the child to start at, or is `None` for the
    /// first one of the piece. A block without records has no root.
    fn new(
        block: &Block<'a>,
        piece: Option<&'a Piece>,
        goes_on: Option<(u32, usize)>,
    ) -> Option<Self> {
        let records = block.records;
        let card = piece.filter(|piece| piece.content == PartContent::Card);
        let index = card.map_or(0, |card| card.records.start);
        let record = records.get(index)?;
        let root_end = (index + size(record)).min(records.len());
        let end = piece.map_or(root_end, |piece| piece.records.end.min(root_end));
        let containers = match (piece, card) {
            (Some(piece), None) => piece.containers.as_slice(),
            _ => &[],
        };
        let (first_position, mut position, mut child) = match (goes_on, containers, piece) {
            (Some((position, record)), ..) => (position, record, record),
            (None, [root, rest @ ..], Some(piece)) => {
                let start = piece.records.start;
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

    fn shared(&self, piece: Option<&Piece>) -> Shared {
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
                let digits = piece.map_or(0, |piece| piece.marker_digits(self.index));
                digits.max(marker_digits(root, count))
            } else {
                0
            },
        }
    }

    /// Returns the indexes of the children that start a unit, or none when the piece is one unit.
    fn unit_starts(&self, block: &Block<'_>, piece: Option<&Piece>) -> Vec<usize> {
        let is_marker = piece.is_some_and(|piece| piece.content == PartContent::Marker);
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

/// Returns the positions among the children that start each run of [`LINES_PER_UNIT`] lines.
///
/// A line can hold more than one segment, such as a tab that indentation took only in part followed
/// by the rest of the line, so a run ends only after a segment that ends a line.
fn line_run_starts(block: &Block<'_>, children: &[usize]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut lines = LINES_PER_UNIT;
    for (position, &index) in children.iter().enumerate() {
        if lines == LINES_PER_UNIT {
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
