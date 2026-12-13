//! The document that the parser shows, which grows only at its right edge while a reply streams
//! in.

use crate::document::{Block, Document, Kind, Record};
use crate::memory;
use crate::source::Source;
use crate::writer::Position;

/// The deepest that a record may sit below its block's root, so that the 64 ancestor entries of a
/// Replace reach every record.
pub const DEPTH_LIMIT: usize = 63;

/// The document that the parser shows, with what changed in it since the last write.
///
/// The records of the last block that are still open form its right edge. A new record always
/// becomes the last child of the innermost open one, so the records stay in preorder, and each
/// open record's size and end grow with the records below it.
#[derive(Clone, Debug)]
pub struct Model {
    document: Document,
    next_id: u64,
    changed: Option<Position>,
    /// The indices of the open records of the last block, from its root down.
    path: Vec<usize>,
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

/// The right edge of the last block at one moment, which [`Model::restore`] can return to.
#[derive(Clone, Copy, Debug)]
pub struct Checkpoint {
    /// The number of records that the last block held.
    length: usize,
    /// The run that showed the text up to that moment.
    pub run: Run,
}

impl Model {
    pub fn new() -> Self {
        Self {
            document: Document::default(),
            next_id: 1,
            changed: None,
            path: Vec::new(),
        }
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// Returns the bytes that the document and the open records reserve on the heap.
    pub fn memory(&self) -> usize {
        self.document.memory() + memory::reserved(&self.path)
    }

    /// Returns the first record that changed since the last call, if any changed.
    pub fn take_changed(&mut self) -> Option<Position> {
        self.changed.take()
    }

    /// Notes that a record of the last block changed, so that the next write starts there.
    fn touch(&mut self, record: usize) {
        let block = self.document.blocks.len().saturating_sub(1);
        self.note(Position { block, record });
    }

    fn note(&mut self, position: Position) {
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
    pub fn open(&mut self, record: Record) -> usize {
        if self.path.is_empty() {
            self.document.blocks.push(Block {
                id: self.next_id,
                records: vec![record],
            });
            self.next_id += 1;
            self.path.push(0);
            self.touch(0);
            return 0;
        }
        let index = self.push(record);
        self.path.push(index);
        index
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

    /// Returns the right edge of the last block as it is now, with the run that shows its text.
    pub fn checkpoint(&self, run: Run) -> Checkpoint {
        Checkpoint {
            length: self
                .document
                .blocks
                .last()
                .map_or(0, |block| block.records.len()),
            run,
        }
    }

    /// Takes the last block back to a checkpoint, which drops the records added since and moves
    /// the end of the segment that the checkpoint's run extends back to where it was.
    ///
    /// The records added since must all lie inside the innermost open record, and that record
    /// must have been open at the checkpoint.
    pub fn restore(&mut self, source: &Source, checkpoint: Checkpoint) {
        let end = at(source, checkpoint.run.end);
        let Some(block) = self.document.blocks.last_mut() else {
            return;
        };
        let removed = count(block.records.len().saturating_sub(checkpoint.length));
        block.records.truncate(checkpoint.length);
        for &open in &self.path {
            let record = &mut block.records[open];
            record.size = record.size.saturating_sub(removed);
        }
        if let Some(segment) = checkpoint
            .run
            .segment
            .and_then(|index| block.records.get_mut(index))
        {
            segment.end = end;
        }
        self.touch(checkpoint.length);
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

    /// Returns whether the last record of the last block is a thematic break at `depth`.
    pub fn last_is_rule(&self, depth: usize) -> bool {
        self.document
            .blocks
            .last()
            .and_then(|block| block.records.last())
            .is_some_and(|record| {
                record.kind == Kind::ThematicBreak && usize::from(record.depth) == depth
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

    /// Shows the rest of the reply from `offset` on as plain text.
    pub fn plain_text(&mut self, offset: u32) {
        self.path.clear();
        self.document.plain_text_from = Some(offset);
        self.note(Position {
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
                let mut replaced = record(Kind::Replaced, at(source, nul), at(source, nul + 1));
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
                            let mut replaced =
                                record(Kind::Replaced, at(source, offset), at(source, offset + 1));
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
    count(source.utf16(byte))
}

/// Converts a count to the width that records use, saturating at the largest one.
pub fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Returns a record without children, whose depth [`Model::push`] and [`Model::open`] set.
pub fn record(kind: Kind, start: u32, end: u32) -> Record {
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
    record(Kind::Text, at(source, start), at(source, end))
}
