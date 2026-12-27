//! The document that the parser shows, which grows only at its right edge while the text streams
//! in.

use std::ops::Range;

use crate::characters;
use crate::document::{Block, Document, Record, RecordKind, Strings};
use crate::math::MathDelimiters;
use crate::memory;
use crate::source::{Position, Source};
use crate::writer::RecordPosition;

/// The deepest that a record may sit below its block's root, so that the 64 ancestor entries of a
/// Replace reach every record.
pub const DEPTH_LIMIT: usize = 63;

/// The most records that [`Model::character_before`] reads back from the end of a block in search
/// of a segment.
const SEGMENT_SEARCH: usize = 64;

/// The document that the parser shows, with what changed in it since the last write.
///
/// The records of the last block that are still open form its right edge. A new record always
/// becomes the last child of the innermost open one, so the records stay in preorder, and each
/// open record's size and end grow with the records below it.
#[derive(Clone, Debug)]
pub struct Model {
    /// The TeX delimiters that the parser reads as math.
    pub math: MathDelimiters,
    document: Document,
    next_id: u64,
    changed: Option<RecordPosition>,
    /// The id, root start and root kind of the last block, once [`Model::drop_open`] drops it,
    /// until a block opens or the writer takes the changes.
    dropped: Option<(u64, u32, RecordKind)>,
    /// The indices of the open records of the last block, from its root down.
    path: Vec<usize>,
    /// Buffers that [`Model::wrap`] empties and reuses, so wrapping allocates only as it grows.
    stream: Vec<Record>,
    opened: Vec<(usize, Wrap)>,
    /// The counts of the text segments of the last block that [`Model::measure_segments`]
    /// counted, in the order of their starts, and the id of that block.
    counted: (Vec<SegmentCounts>, u64),
    /// The counts of the current pass of [`Model::measure_segments`] in the last block, which
    /// replace those in `counted` from the first segment that the pass counts on.
    counting: Vec<SegmentCounts>,
    /// The counts of the source before each checkpoint that [`prefix_counts`] has set, about
    /// every [`PREFIX_STRIDE`] bytes.
    prefix: Vec<PrefixCounts>,
}

/// The byte distance between two checkpoints of the counts of the source.
const PREFIX_STRIDE: usize = 1024;

/// The width in half ems and the line endings of the source before a byte offset.
#[derive(Clone, Copy, Debug, Default)]
struct PrefixCounts {
    byte: usize,
    half_ems: usize,
    line_endings: usize,
}

/// The width in half ems and the line endings of a text segment, with the range of the source
/// that they count.
#[derive(Clone, Copy, Debug)]
struct SegmentCounts {
    start: u32,
    end: Position,
    half_ems: u32,
    line_endings: u32,
}

/// Returns the width of text in half ems, at most `u32::MAX`.
fn half_ems_of(text: &[u8]) -> u32 {
    u32::try_from(characters::width_in_half_ems(text)).unwrap_or(u32::MAX)
}

/// Returns the width in half ems and the line endings of the text between two byte offsets of the
/// source.
///
/// A range longer than two checkpoints counts as the difference of the counts before its ends,
/// so it costs at most two scans of [`PREFIX_STRIDE`] bytes after the checkpoints that
/// `prefix` has. A text segment that a patch changes in any way then costs no more than that.
fn counts_between(
    prefix: &mut Vec<PrefixCounts>,
    text: &str,
    range: Range<usize>,
    ascii: bool,
) -> (usize, usize) {
    let bytes = text.as_bytes();
    if range.len() <= 2 * PREFIX_STRIDE {
        let counted = bytes.get(range.clone()).unwrap_or_default();
        let half_ems = if ascii {
            counted.len()
        } else {
            characters::width_in_half_ems(counted)
        };
        return (half_ems, line_endings_in(counted));
    }
    let before_end = prefix_counts(prefix, text, range.end);
    let before_start = prefix_counts(prefix, text, range.start);
    let split = range
        .start
        .checked_sub(1)
        .and_then(|before| bytes.get(before..=range.start))
        == Some(b"\r\n");
    (
        before_end.half_ems.saturating_sub(before_start.half_ems),
        (before_end.line_endings + usize::from(split)).saturating_sub(before_start.line_endings),
    )
}

/// Returns the counts of the source before a character boundary, and first sets the checkpoints
/// up to it that `prefix` lacks.
///
/// Each checkpoint lies on the first character boundary at least [`PREFIX_STRIDE`] bytes after
/// the one before that does not fall between a CR and an LF.
fn prefix_counts(prefix: &mut Vec<PrefixCounts>, text: &str, place: usize) -> PrefixCounts {
    let bytes = text.as_bytes();
    let count = |from: PrefixCounts, to: usize| {
        let counted = bytes.get(from.byte..to).unwrap_or_default();
        PrefixCounts {
            byte: to,
            half_ems: from.half_ems + characters::width_in_half_ems(counted),
            line_endings: from.line_endings + line_endings_in(counted),
        }
    };
    loop {
        let last = prefix.last().copied().unwrap_or_default();
        let mut next = last.byte + PREFIX_STRIDE;
        if next > place {
            break;
        }
        while !text.is_char_boundary(next) || bytes.get(next - 1..=next) == Some(b"\r\n") {
            next += 1;
        }
        prefix.push(count(last, next));
    }
    let checkpoint = prefix.partition_point(|counts| counts.byte <= place);
    let from = checkpoint
        .checked_sub(1)
        .and_then(|index| prefix.get(index))
        .copied()
        .unwrap_or_default();
    count(from, place)
}

/// Returns the number of line endings in text, with a CRLF as one.
fn line_endings_in(text: &[u8]) -> usize {
    let (mut feeds, mut returns) = (0_usize, 0_usize);
    for chunk in text.chunks(usize::from(u8::MAX)) {
        let (chunk_feeds, chunk_returns) =
            chunk.iter().fold((0_u8, 0_u8), |(feeds, returns), &byte| {
                (
                    feeds + u8::from(byte == b'\n'),
                    returns + u8::from(byte == b'\r'),
                )
            });
        feeds += usize::from(chunk_feeds);
        returns += usize::from(chunk_returns);
    }
    let pairs = if returns == 0 {
        0
    } else {
        text.windows(2).filter(|pair| pair == b"\r\n").count()
    };
    feeds + returns - pairs
}

/// The state of a [`Model`] that [`Model::rewind`] restores, which drops every record added
/// since and undoes the growth of the records that were open.
#[derive(Clone, Debug)]
pub struct Checkpoint {
    blocks: usize,
    records: usize,
    next_id: u64,
    /// The indices of the open records, from the root down, with each record as it was.
    path: Vec<(usize, Record)>,
}

impl Checkpoint {
    /// Returns the bytes that the checkpoint reserves on the heap.
    pub fn memory(&self) -> usize {
        memory::reserved(&self.path)
    }
}

/// A position in the indentation of a line, which may lie inside a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub offset: usize,
    pub column: usize,
    /// Whether the byte at `offset` is a tab whose columns before `column` belong to a container.
    pub split: bool,
}

/// The part of a line that the model shows so far, in segments that follow one another.
#[derive(Clone, Copy, Debug)]
pub struct Run {
    /// The end of the bytes that the segments show.
    pub end: usize,
    /// The index of the last segment while it is a text segment that more bytes can extend.
    pub segment: Option<usize>,
}

/// A container that [`Model::wrap`] puts around part of the content of the innermost open record.
#[derive(Clone, Copy, Debug)]
pub struct Wrap {
    /// The container. Its range runs from the start of its opening delimiter to the end of its
    /// closing one, and its size and depth are set by the wrap.
    pub record: Record,
    /// Where the content between the delimiters starts.
    pub content_start: u32,
    /// Where the content between the delimiters ends.
    pub content_end: u32,
}

/// The last records of the innermost open record, which [`Model::restore`] puts back.
#[derive(Clone, Debug)]
pub struct SavedRecords {
    index: usize,
    records: Vec<Record>,
}

impl SavedRecords {
    /// Returns the bytes that the records reserve on the heap.
    pub fn memory(&self) -> usize {
        memory::reserved(&self.records)
    }
}

impl Model {
    pub fn new() -> Self {
        Self {
            math: MathDelimiters::default(),
            document: Document::default(),
            next_id: 1,
            changed: None,
            dropped: None,
            path: Vec::new(),
            stream: Vec::new(),
            opened: Vec::new(),
            counted: (Vec::new(), 0),
            counting: Vec::new(),
            prefix: Vec::new(),
        }
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// Sets value 2 of each `text` and `replaced` segment from `from` on to the width of the text
    /// that the segment shows, in half ems, and value 3 of each `text` segment to the number of
    /// line endings in it, with a CRLF as one.
    ///
    /// The parser calls this before each patch from the first record that changed, so every
    /// segment that a patch carries has its counts, and the records before `from` kept theirs.
    ///
    /// A text segment shows its range of the source, and the source only grows. The model keeps
    /// the counts of the text segments of the last block, which is the block that appends
    /// extend. If a segment of that block starts where a counted one starts and ends no earlier,
    /// its counts are those counts plus the counts of the text after it. A patch that extends a
    /// paragraph then costs only the text that it adds. Any other segment counts from checkpoints
    /// of the source, so a pending `$` formula that shortens or splits a long segment costs at
    /// most two scans of [`PREFIX_STRIDE`] bytes. The source holds back a CR at its end until it
    /// knows whether an LF follows, so a CRLF never falls across the place where a count stopped.
    pub fn measure_segments(&mut self, from: RecordPosition, source: &Source) {
        let Document {
            blocks, strings, ..
        } = &mut self.document;
        let text = source.text();
        let prefix = &mut self.prefix;
        let mut position = Position::default();
        let last_block = blocks.len().checked_sub(1);
        let last_id = blocks.last().map_or(0, |block| block.id);
        let (counted, counted_id) = &mut self.counted;
        if *counted_id != last_id {
            counted.clear();
            *counted_id = last_id;
        }
        let counting = &mut self.counting;
        counting.clear();
        for (index, block) in blocks.iter_mut().enumerate().skip(from.block) {
            let first = if index == from.block { from.record } else { 0 };
            let in_last_block = Some(index) == last_block;
            for record in block.records.iter_mut().skip(first) {
                match record.kind {
                    RecordKind::Text => {
                        let end = record.end as usize;
                        let ascii = end <= source.ascii_prefix();
                        let earlier = in_last_block
                            .then(|| {
                                let index = counted
                                    .binary_search_by_key(&record.start, |counts| counts.start)
                                    .ok()?;
                                counted.get(index).copied()
                            })
                            .flatten()
                            .filter(|counts| counts.end.units <= end);
                        let counted = match earlier {
                            Some(counts) => counts,
                            None => SegmentCounts {
                                start: record.start,
                                end: if ascii {
                                    Position {
                                        byte: record.start as usize,
                                        units: record.start as usize,
                                    }
                                } else {
                                    source.position(position, record.start as usize)
                                },
                                half_ems: 0,
                                line_endings: 0,
                            },
                        };
                        position = if ascii {
                            Position {
                                byte: end,
                                units: end,
                            }
                        } else {
                            source.position(counted.end, end)
                        };
                        let (added_half_ems, added_line_endings) =
                            counts_between(prefix, text, counted.end.byte..position.byte, ascii);
                        let counts = SegmentCounts {
                            start: record.start,
                            end: position,
                            half_ems: counted
                                .half_ems
                                .saturating_add(u32::try_from(added_half_ems).unwrap_or(u32::MAX)),
                            line_endings: counted.line_endings.saturating_add(
                                u32::try_from(added_line_endings).unwrap_or(u32::MAX),
                            ),
                        };
                        record.values[2] = counts.half_ems;
                        record.values[3] = counts.line_endings;
                        if in_last_block {
                            counting.push(counts);
                        }
                    }
                    RecordKind::Replaced => {
                        record.values[2] = half_ems_of(
                            strings.get(record.values[0]).map_or_default(str::as_bytes),
                        );
                    }
                    _ => {}
                }
            }
        }
        if let Some(first) = counting.first() {
            let kept = counted.partition_point(|counts| counts.start < first.start);
            counted.truncate(kept);
            counted.append(counting);
        }
    }

    /// Returns the bytes that the document and the open records reserve on the heap.
    pub fn memory(&self) -> usize {
        self.document.memory()
            + memory::reserved(&self.path)
            + memory::reserved(&self.stream)
            + memory::reserved(&self.opened)
            + memory::reserved(&self.counted.0)
            + memory::reserved(&self.counting)
            + memory::reserved(&self.prefix)
    }

    /// Returns the first record that changed since the last call, if any changed.
    pub fn take_changed(&mut self) -> Option<RecordPosition> {
        self.dropped = None;
        self.changed.take()
    }

    /// Notes that a record of the last block changed, so that the next write starts there.
    fn touch(&mut self, record: usize) {
        let block = self.document.blocks.len().saturating_sub(1);
        self.note(RecordPosition { block, record });
    }

    fn note(&mut self, position: RecordPosition) {
        self.changed = Some(match self.changed {
            Some(changed)
                if (changed.block, changed.record) <= (position.block, position.record) =>
            {
                changed
            }
            _ => position,
        });
    }

    /// Opens a record as the last child of the innermost open record, or as the root of a new
    /// block when no record is open, and returns its index.
    ///
    /// A new block takes the id of the block that [`Model::drop_open`] dropped last when its root
    /// starts where that block's root started and has the same kind, as long as no block opened
    /// and no write happened since. The writer then sends only what differs between the two,
    /// such as the last line that a table takes from a paragraph, instead of the whole block.
    pub fn open(&mut self, record: Record) -> usize {
        if self.path.is_empty() {
            let id = match self.dropped.take() {
                Some((id, start, kind)) if start == record.start && kind == record.kind => id,
                _ => {
                    self.next_id += 1;
                    self.next_id - 1
                }
            };
            let mut records = Vec::with_capacity(2);
            records.push(record);
            self.document.blocks.push(Block { id, records });
            self.path.push(0);
            self.touch(0);
            return 0;
        }
        let index = self.push(record);
        self.path.push(index);
        index
    }

    /// Opens again the record at `index` of the last block, which must be the last child of the
    /// innermost open record, so that its subtree grows.
    pub fn reopen(&mut self, index: usize) {
        self.path.push(index);
    }

    /// Returns the state that [`Model::rewind`] restores.
    ///
    /// The work grows with the number of open records, which is at most [`DEPTH_LIMIT`] plus one.
    pub fn checkpoint(&self) -> Checkpoint {
        let block = self.document.blocks.last();
        Checkpoint {
            blocks: self.document.blocks.len(),
            records: block.map_or(0, |block| block.records.len()),
            next_id: self.next_id,
            path: self
                .path
                .iter()
                .filter_map(|&index| Some((index, *block?.records.get(index)?)))
                .collect(),
        }
    }

    /// Restores the state of a checkpoint that this model took, as long as no record that was
    /// not open then has changed since.
    ///
    /// The blocks that opened since then are dropped, and the next block takes the id that the
    /// first of them took, so that the ids never depend on how the text arrived. The work grows
    /// with the records that were added since the checkpoint.
    pub fn rewind(&mut self, checkpoint: &Checkpoint) {
        self.document.blocks.truncate(checkpoint.blocks);
        self.next_id = checkpoint.next_id;
        self.dropped = None;
        self.path.clear();
        if let Some(block) = self.document.blocks.last_mut() {
            block.records.truncate(checkpoint.records);
            for &(index, record) in &checkpoint.path {
                block.records[index] = record;
                self.path.push(index);
            }
        }
        self.note(RecordPosition {
            block: checkpoint.blocks.saturating_sub(1),
            record: checkpoint.records,
        });
    }

    /// Appends a child of the innermost open record and returns its index.
    ///
    /// The record takes the depth below that record, and every open record grows to hold it.
    pub fn push(&mut self, mut record: Record) -> usize {
        let Some(block) = self.document.blocks.last_mut() else {
            return 0;
        };
        record.depth = u16::try_from(self.path.len()).unwrap_or(u16::MAX);
        block.records.push(record);
        let index = block.records.len() - 1;
        for &open in &self.path {
            let parent = &mut block.records[open];
            parent.size += 1;
            parent.end = parent.end.max(record.end);
        }
        self.touch(index);
        index
    }

    /// Closes the open records from depth `depth` on.
    pub fn close(&mut self, depth: usize) {
        self.path.truncate(depth);
    }

    /// Returns the number of open records.
    pub fn depth(&self) -> usize {
        self.path.len()
    }

    /// Drops the content of the innermost open record from `from` on.
    ///
    /// A text segment that starts before `from` and ends after it keeps its part before `from`.
    /// Every record that starts at `from` or later must lie below the innermost open record.
    pub fn cut(&mut self, from: u32) {
        let (Some(&parent), Some(block)) = (self.path.last(), self.document.blocks.last_mut())
        else {
            return;
        };
        let first = parent + 1;
        let index = first + block.records[first..].partition_point(|record| record.start < from);
        let removed = count(block.records.len() - index);
        block.records.truncate(index);
        for &open in &self.path {
            block.records[open].size -= removed;
        }
        let mut changed = (removed > 0).then_some(index);
        if index > first {
            let last = &mut block.records[index - 1];
            if last.kind == RecordKind::Text
                && usize::from(last.depth) == self.path.len()
                && last.end > from
            {
                last.end = from;
                changed = Some(index - 1);
            }
        }
        if let Some(record) = changed {
            self.touch(record);
        }
    }

    /// Drops the open record at `depth` with its subtree, and with its block when `depth` is 0.
    /// The next block to open may take the dropped block's id, as [`Model::open`] describes.
    ///
    /// The record's subtree must be the last one of the last block, as it is for every open
    /// record.
    pub fn drop_open(&mut self, depth: usize) {
        let Some(&index) = self.path.get(depth) else {
            return;
        };
        self.path.truncate(depth);
        if depth == 0 {
            let block = self.document.blocks.pop();
            self.dropped = block.and_then(|block| {
                let root = block.records.first()?;
                Some((block.id, root.start, root.kind))
            });
            let block = self.document.blocks.len();
            self.note(RecordPosition { block, record: 0 });
            return;
        }
        let Some(block) = self.document.blocks.last_mut() else {
            return;
        };
        let removed = count(block.records.len() - index);
        block.records.truncate(index);
        for &open in &self.path {
            block.records[open].size -= removed;
        }
        self.touch(index);
    }

    /// Puts containers around parts of the content of the innermost open record.
    ///
    /// The records in a wrap's content move one level deeper, into the wrap's record. The text of
    /// its delimiters shows nothing, so a text segment that holds part of a delimiter splits
    /// around it. Two wraps either follow one another or nest, one inside the content of the
    /// other. A wrap's delimiters lie in text segments right below the innermost open record, and
    /// no wrap crosses a record other than such a segment.
    pub fn wrap(&mut self, wraps: &mut [Wrap]) {
        wraps.sort_unstable_by_key(|wrap| wrap.record.start);
        let Some(from) = wraps.first().map(|wrap| wrap.record.start) else {
            return;
        };
        let (Some(&parent), Some(block)) = (self.path.last(), self.document.blocks.last_mut())
        else {
            return;
        };
        let base = self.path.len();
        let first = parent + 1;
        let index = first + block.records[first..].partition_point(|record| record.start < from);
        let removed = count(block.records.len() - index);
        let stream = &mut self.stream;
        stream.clear();
        let mut changed = index;
        if index > first {
            let last = &mut block.records[index - 1];
            if last.kind == RecordKind::Text && usize::from(last.depth) == base && last.end > from {
                let mut rest = *last;
                rest.start = from;
                last.end = from;
                stream.push(rest);
                changed = index - 1;
            }
        }
        stream.extend(block.records.drain(index..));
        self.opened.clear();
        let mut replay = Replay {
            records: &mut block.records,
            wraps,
            base,
            next: 0,
            opened: &mut self.opened,
            skip: 0,
        };
        let mut position = 0;
        while let Some(&record) = stream.get(position) {
            let size = (record.size as usize).max(1);
            if record.kind == RecordKind::Text && usize::from(record.depth) == base {
                replay.text(record);
            } else {
                replay.events_until(record.start);
                let shift = u16::try_from(replay.opened.len()).unwrap_or(u16::MAX);
                for &inner in &stream[position..(position + size).min(stream.len())] {
                    let mut inner = inner;
                    inner.depth = inner.depth.saturating_add(shift);
                    replay.records.push(inner);
                }
            }
            position += size;
        }
        replay.events_until(u32::MAX);
        let added = count(block.records.len() - index);
        for &open in &self.path {
            let record = &mut block.records[open];
            record.size = record.size - removed + added;
        }
        self.touch(changed);
    }

    /// Copies the records that a wrap from `from` on may change, or returns `None` when there are
    /// more than `most` of them or their strings hold more than `most_bytes` bytes.
    pub fn keep_from(&self, from: u32, most: usize, most_bytes: usize) -> Option<SavedRecords> {
        let first = self.path.last()? + 1;
        let records = &self.document.blocks.last()?.records;
        let mut index = first + records[first..].partition_point(|record| record.start < from);
        if index > first
            && let last = records[index - 1]
            && last.kind == RecordKind::Text
            && usize::from(last.depth) == self.path.len()
            && last.end > from
        {
            index -= 1;
        }
        let kept = &records[index..];
        if kept.len() > most {
            return None;
        }
        let strings = kept
            .iter()
            .flat_map(|record| &record.values[..record.kind.string_count()]);
        let bytes: usize = strings
            .filter_map(|&id| self.document.strings.get(id))
            .map(str::len)
            .sum();
        (bytes <= most_bytes).then(|| SavedRecords {
            index,
            records: kept.to_vec(),
        })
    }

    /// Puts back the records that the model kept, as long as the same records are open as when the
    /// model kept them.
    pub fn restore(&mut self, kept: SavedRecords) {
        let Some(block) = self.document.blocks.last_mut() else {
            return;
        };
        let removed = count(block.records.len() - kept.index);
        let added = count(kept.records.len());
        block.records.truncate(kept.index);
        block.records.extend(kept.records);
        for &open in &self.path {
            let record = &mut block.records[open];
            record.size = record.size - removed + added;
        }
        self.touch(kept.index);
    }

    /// Returns the open record at `depth`.
    pub fn open_record(&self, depth: usize) -> Option<&Record> {
        let block = self.document.blocks.last()?;
        block.records.get(*self.path.get(depth)?)
    }

    /// Closes the innermost open record, whose range ends at `end`.
    pub fn close_at(&mut self, end: u32) {
        let (Some(index), Some(block)) = (self.path.pop(), self.document.blocks.last_mut()) else {
            return;
        };
        let length = block.records.len();
        block.records[index].end = end;
        self.touch(length);
        self.raise(end);
    }

    /// Takes the open records from `depth` on away and leaves their content in the record above
    /// them, with their opening delimiters in front of it as text.
    ///
    /// Those records are the styles that one run of delimiters opened, so each is the first child
    /// of the one before it, and the run ends at `content`. `joined` says that the text of the run
    /// continues the segment before it. The text after the run always continues the run's.
    pub fn unwrap(&mut self, depth: usize, content: u32, joined: bool) {
        let levels = self.path.len().saturating_sub(depth);
        let (Some(&first), Some(&last), Some(block)) = (
            self.path.get(depth),
            self.path.last(),
            self.document.blocks.last_mut(),
        ) else {
            return;
        };
        self.path.truncate(depth);
        let records = &mut block.records;
        let from = records[first].start;
        let place = first - usize::from(joined);
        let mut segment = if joined {
            records[place]
        } else {
            Record {
                depth: self::depth(depth),
                ..record(RecordKind::Text, from, content)
            }
        };
        segment.end = content;
        let mut rest = last + 1;
        if let Some(next) = records.get(rest)
            && next.kind == RecordKind::Text
            && next.start == content
        {
            segment.end = next.end;
            rest += 1;
        }
        for inner in &mut records[rest..] {
            inner.depth -= self::depth(levels);
        }
        let removed = count(rest - place - 1);
        records.splice(place..rest, [segment]);
        for &open in &self.path {
            records[open].size -= removed;
        }
        self.touch(place);
    }

    /// Returns the index of the last record of the last block when it is a text segment right
    /// below the innermost open record that ends at `end`.
    pub fn last_segment(&self, end: u32) -> Option<usize> {
        let block = self.document.blocks.last()?;
        let index = block.records.len().checked_sub(1)?;
        let record = block.records[index];
        (self.path.last().is_some_and(|&parent| parent < index)
            && record.kind == RecordKind::Text
            && usize::from(record.depth) == self.path.len()
            && record.end == end)
            .then_some(index)
    }

    /// Returns the last character that the segments of the innermost open record show before the
    /// byte `end` of the source.
    ///
    /// The records after the last segment are containers without content, such as empty links,
    /// and segments that the inline scanner shows ahead of the cursor while a construct waits.
    /// The search steps over at most [`SEGMENT_SEARCH`] records, so it costs the same however
    /// many came before, and it gives `None` past them as it does without a segment.
    pub fn character_before(&self, source: &Source, end: usize) -> Option<char> {
        let block = self.document.blocks.last()?;
        let parent = *self.path.last()?;
        let end_units = at(source, end);
        let segment = block.records[parent + 1..]
            .iter()
            .rev()
            .take(SEGMENT_SEARCH)
            .find(|record| {
                record.start < end_units
                    && matches!(record.kind, RecordKind::Text | RecordKind::Replaced)
            })?;
        if segment.kind == RecordKind::Replaced {
            return self
                .document
                .strings
                .get(segment.values[0])?
                .chars()
                .next_back();
        }
        let byte = source.byte_offset(usize::try_from(segment.end).ok()?);
        source.text()[..byte].chars().next_back()
    }

    /// Moves the end of a segment in the last block, and the ends of the open records that hold
    /// it.
    pub fn set_end(&mut self, index: usize, end: u32) {
        let Some(record) = self
            .document
            .blocks
            .last_mut()
            .and_then(|block| block.records.get_mut(index))
        else {
            return;
        };
        if record.end != end {
            record.end = end;
            self.touch(index);
        }
        self.raise(end);
    }

    /// Moves the end of every open record to at least `end`.
    pub fn raise(&mut self, end: u32) {
        self.raise_to(self.path.len(), end);
    }

    /// Moves the end of each of the outermost `depth` open records to at least `end`.
    pub fn raise_to(&mut self, depth: usize, end: u32) {
        let Some(block) = self.document.blocks.last_mut() else {
            return;
        };
        let length = block.records.len();
        let mut changed = false;
        for &open in &self.path[..depth.min(self.path.len())] {
            let record = &mut block.records[open];
            if record.end < end {
                record.end = end;
                changed = true;
            }
        }
        if changed {
            self.touch(length);
        }
    }

    /// Returns whether the open record at `depth` holds any record.
    pub fn has_children(&self, depth: usize) -> bool {
        let Some(&index) = self.path.get(depth) else {
            return false;
        };
        self.document
            .blocks
            .last()
            .is_some_and(|block| block.records[index].size > 1)
    }

    /// Returns the flags of the open record at `depth`, or 0 when no record is open there.
    pub fn flags(&self, depth: usize) -> u16 {
        let Some(&index) = self.path.get(depth) else {
            return 0;
        };
        self.document
            .blocks
            .last()
            .map_or(0, |block| block.records[index].flags)
    }

    /// Returns whether the last record of the last block is a thematic break at `depth`.
    pub fn last_is_rule(&self, depth: usize) -> bool {
        self.document
            .blocks
            .last()
            .and_then(|block| block.records.last())
            .is_some_and(|record| {
                record.kind == RecordKind::ThematicBreak && usize::from(record.depth) == depth
            })
    }

    /// Changes the open record at `depth` in a way that keeps its start, its depth and its
    /// subtree.
    pub fn change(&mut self, depth: usize, change: impl FnOnce(&mut Record)) {
        let Some(&index) = self.path.get(depth) else {
            return;
        };
        let Some(block) = self.document.blocks.last_mut() else {
            return;
        };
        let length = block.records.len();
        change(&mut block.records[index]);
        self.touch(length);
    }

    /// Shows the rest of the text from `offset` on as plain text.
    pub fn plain_text(&mut self, offset: u32) {
        self.path.clear();
        self.document.plain_text_from = Some(offset);
        self.note(RecordPosition {
            block: self.document.blocks.len(),
            record: 0,
        });
    }

    /// Shows the bytes from the end of `run` up to `to` in segments that continue it.
    ///
    /// A NUL reads as U+FFFD, as the Markdown spec asks, so each NUL shows as a replaced segment
    /// with U+FFFD, and the bytes around it show in text segments.
    pub fn show(&mut self, source: &Source, run: &mut Run, to: usize) {
        let bytes = source.text().as_bytes();
        while run.end < to {
            let nul = bytes[run.end..to]
                .iter()
                .position(|&byte| byte == 0)
                .map_or(to, |index| run.end + index);
            if run.end < nul {
                match run.segment {
                    Some(index) => self.set_end(index, at(source, nul)),
                    None => run.segment = Some(self.push(text(source, run.end, nul))),
                }
                run.end = nul;
            }
            if nul < to {
                let mut replaced =
                    record(RecordKind::Replaced, at(source, nul), at(source, nul + 1));
                replaced.values[0] = self.document.strings.intern("\u{FFFD}");
                self.push(replaced);
                run.end = nul + 1;
                run.segment = None;
            }
        }
    }

    /// Strips the indentation of a line from `from` up to column `target` and returns where the
    /// line's content starts.
    ///
    /// A tab that loses at least one column to the stripping or to a container and keeps at least
    /// one becomes a replaced segment that shows the columns it keeps as spaces.
    pub fn strip(&mut self, source: &Source, from: Cursor, target: usize) -> usize {
        let bytes = source.text().as_bytes();
        let Cursor {
            mut offset,
            mut column,
            mut split,
        } = from;
        loop {
            match bytes.get(offset) {
                Some(b' ') if column < target => column += 1,
                Some(b'\t') => {
                    let stop = next_stop(column);
                    if stop > target {
                        if split || column < target {
                            let spaces = " ".repeat(stop - column.max(target));
                            let mut replaced = record(
                                RecordKind::Replaced,
                                at(source, offset),
                                at(source, offset + 1),
                            );
                            replaced.values[0] = self.document.strings.intern(&spaces);
                            self.push(replaced);
                            return offset + 1;
                        }
                        return offset;
                    }
                    column = stop;
                }
                _ => return offset,
            }
            offset += 1;
            split = false;
        }
    }

    /// Interns a string that is final.
    pub fn intern(&mut self, text: &str) -> u32 {
        self.document.strings.intern(text)
    }

    /// Takes the table of strings, which leaves the model with one that holds only the empty
    /// string.
    pub fn take_strings(&mut self) -> Strings {
        std::mem::take(&mut self.document.strings)
    }

    /// Replaces the table of strings and notes that every block may have changed.
    ///
    /// A model that reads the text again takes the table of the model it replaces, so that each
    /// string id that the writer kept still names the same string.
    pub fn reuse_strings(&mut self, strings: Strings) {
        self.document.strings = strings;
        self.note(RecordPosition {
            block: 0,
            record: 0,
        });
    }
}

/// The state of one call to [`Model::wrap`] while it puts records back.
struct Replay<'a> {
    records: &'a mut Vec<Record>,
    wraps: &'a [Wrap],
    /// The depth of the records right below the innermost open record.
    base: usize,
    /// The first wrap that is not open yet.
    next: usize,
    /// The index of each open wrap's record, with the wrap.
    opened: &'a mut Vec<(usize, Wrap)>,
    /// Text before this offset belongs to a delimiter and shows nothing.
    skip: u32,
}

impl Replay<'_> {
    /// Puts back a text segment right below the innermost open record, split around the
    /// delimiters of the wraps that start or end inside it.
    fn text(&mut self, segment: Record) {
        let mut start = segment.start;
        while let Some((at, open)) = self.event()
            && at < segment.end
        {
            self.segment(segment, start, at);
            self.apply(open);
            start = start.max(at);
        }
        self.segment(segment, start, segment.end);
    }

    /// Opens and closes the wraps whose events lie at or before `offset`.
    fn events_until(&mut self, offset: u32) {
        while let Some((at, open)) = self.event()
            && at <= offset
        {
            self.apply(open);
        }
    }

    /// Returns where the next wrap opens or the innermost open wrap's content ends, whichever
    /// comes first, and whether it is an opening.
    fn event(&self) -> Option<(u32, bool)> {
        let open = self.wraps.get(self.next).map(|wrap| wrap.record.start);
        let close = self.opened.last().map(|(_, wrap)| wrap.content_end);
        match (open, close) {
            (Some(open), Some(close)) if open < close => Some((open, true)),
            (_, Some(close)) => Some((close, false)),
            (Some(open), None) => Some((open, true)),
            (None, None) => None,
        }
    }

    fn apply(&mut self, open: bool) {
        if open {
            let wrap = self.wraps[self.next];
            self.next += 1;
            let mut record = wrap.record;
            record.depth = depth(self.base + self.opened.len());
            record.size = 1;
            self.opened.push((self.records.len(), wrap));
            self.records.push(record);
            self.skip = self.skip.max(wrap.content_start);
        } else if let Some((index, wrap)) = self.opened.pop() {
            self.records[index].size = count(self.records.len() - index);
            self.skip = self.skip.max(wrap.record.end);
        }
    }

    /// Puts back the part of a text segment from `start` to `end` that no delimiter holds.
    fn segment(&mut self, segment: Record, start: u32, end: u32) {
        let start = start.max(self.skip);
        if start < end {
            self.records.push(Record {
                start,
                end,
                depth: depth(self.base + self.opened.len()),
                size: 1,
                ..segment
            });
        }
    }
}

/// Converts a depth to the width that records use.
fn depth(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

impl Run {
    pub fn new(start: usize) -> Self {
        Self {
            end: start,
            segment: None,
        }
    }
}

/// Returns the column after a tab at `column`.
pub fn next_stop(column: usize) -> usize {
    (column / 4 + 1) * 4
}

/// Returns the UTF-16 offset of a byte offset.
pub fn at(source: &Source, byte: usize) -> u32 {
    count(source.utf16_offset(byte))
}

/// Converts a count to the width that records use, saturating at the largest one.
pub fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Returns a record without children, whose depth [`Model::push`] and [`Model::open`] set.
pub fn record(kind: RecordKind, start: u32, end: u32) -> Record {
    Record {
        kind,
        flags: 0,
        depth: 0,
        size: 1,
        start,
        end,
        values: [0; 4],
    }
}

/// Returns a text segment for the bytes from `start` to `end`.
pub fn text(source: &Source, start: usize, end: usize) -> Record {
    record(RecordKind::Text, at(source, start), at(source, end))
}
