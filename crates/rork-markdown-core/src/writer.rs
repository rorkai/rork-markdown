use std::cmp::Ordering;
use std::ops::Range;

use crate::document::{Block, Document, Record, Strings};
use crate::memory;
use crate::patch::{
    DIAGNOSTIC_REPLACED_INPUT, Encoder, FLAG_FULL_REPLACEMENT, FLAG_REPLACED_INPUT, Header,
};
use crate::plan;

/// A record in a document, given by the index of its block and its index in that block.
///
/// A writer takes one to learn where a document's changes begin, as [`Writer::write`] describes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RecordPosition {
    /// The index of the block in the document.
    pub block: usize,
    /// The index of the record in the block.
    pub record: usize,
}

impl RecordPosition {
    /// The first record of the first block, which says that anything may have changed.
    pub const START: Self = Self {
        block: 0,
        record: 0,
    };
}

/// Writes the patches that keep the platform's model of a document equal to a [`Document`].
///
/// The writer keeps a copy of the document as its last patch left it, which is the model the
/// platform holds at the writer's revision. Each patch that [`write`](Self::write) returns
/// describes what changed since then, as `docs/PatchFormat.md` specifies, and raises the revision
/// by one. A writer starts at generation 1 and revision 0 with an empty model.
///
/// # Example
///
/// ```
/// use rork_markdown_core::{Parser, RecordPosition, Writer};
///
/// let mut parser = Parser::new();
/// let _ = parser.push(b"Hello\n\n");
///
/// let mut writer = Writer::new();
/// let patch = writer.write(parser.document(), RecordPosition::START);
/// assert!(patch.is_some());
/// assert_eq!(writer.revision(), 1);
/// assert!(writer.write(parser.document(), RecordPosition::START).is_none());
/// ```
#[derive(Clone, Debug)]
pub struct Writer {
    generation: u64,
    revision: u64,
    served: Option<u64>,
    blocks: Vec<Block>,
    /// The parent of each record in `blocks`, block by block, which lets a write reach the
    /// records above its hint without walking their siblings.
    parents: Vec<Vec<usize>>,
    plain_text_from: Option<u32>,
    replaced: Vec<Range<u32>>,
    replaced_input: bool,
}

impl Writer {
    /// Creates a writer at generation 1 and revision 0 with an empty model.
    #[must_use]
    pub fn new() -> Self {
        Self {
            generation: 1,
            revision: 0,
            served: None,
            blocks: Vec::new(),
            parents: Vec::new(),
            plain_text_from: None,
            replaced: Vec::new(),
            replaced_input: false,
        }
    }

    /// Returns the bytes that the copy of the platform's model reserves on the heap.
    pub(crate) fn memory(&self) -> usize {
        memory::blocks(&self.blocks)
            + memory::reserved(&self.parents)
            + self.parents.iter().map(memory::reserved).sum::<usize>()
            + memory::reserved(&self.replaced)
    }

    /// Returns the generation that the writer's patches carry.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Returns the revision of the last patch, or 0 before the first one.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Returns a patch that changes the model the platform holds into `document`, or `None` when
    /// the two are already equal.
    ///
    /// `changed_from` tells the writer where to start comparing. Every block before its block
    /// must be unchanged since the last patch. If its record is above 0, the block it names must
    /// have the same id and root start as before. In that block, the record just before the index
    /// and each of its ancestors must keep their start and depth and may change in any other way,
    /// and every other record before the index must be unchanged. [`RecordPosition::START`] always meets
    /// these conditions. The work for an ordinary patch grows with the records from
    /// `changed_from` to the end of the document, plus the depth of the record that it names,
    /// plus any earlier records that a merged run has to send again.
    ///
    /// The patch is ordinary, unless the document changes or drops the offset of a Plain text from
    /// here that the model already has. An ordinary patch cannot do that, so the writer returns a
    /// full replacement instead, which takes time in proportion to the whole document. Any input
    /// replacements noted since the last patch go into the returned patch as diagnostics.
    ///
    /// The document's [`Strings`] table must only have grown since the last reset, so that every
    /// string id the writer kept from an earlier document still names the same string.
    ///
    /// # Panics
    ///
    /// Debug builds check the conditions for `changed_from`, in time that grows with the records
    /// before it, and panic when the document breaks them. A document that breaks the rules that
    /// [`Document`] lists may make any build panic or write a patch that the platform rejects.
    #[must_use]
    pub fn write(&mut self, document: &Document, changed_from: RecordPosition) -> Option<Vec<u8>> {
        debug_assert!(
            self.unchanged_before(document, changed_from),
            "the document changed before {changed_from:?}"
        );
        if self.plain_text_from.is_some() && document.plain_text_from != self.plain_text_from {
            return Some(self.replace(document));
        }
        let first = changed_from
            .block
            .min(self.blocks.len())
            .min(document.blocks.len());
        let hint = if first == changed_from.block {
            self.hint(document, first, changed_from.record)
        } else {
            0
        };
        let hint_path = if hint > 0 {
            plan::hint_path(&self.parents[first], hint)
        } else {
            Vec::new()
        };
        let mut encoder = Encoder::new(&document.strings);
        self.write_blocks(&mut encoder, &document.blocks, first, &hint_path);
        if let (None, Some(offset)) = (self.plain_text_from, document.plain_text_from) {
            encoder.plain_text(offset);
        }
        if !encoder.has_operations() {
            return None;
        }
        self.revision += 1;
        let flags = self.take_diagnostics(&mut encoder);
        let patch = encoder.finish(Header {
            flags,
            generation: self.generation,
            base_revision: self.revision - 1,
            new_revision: self.revision,
        });
        self.keep(document, first, hint, &hint_path);
        Some(patch)
    }

    /// Returns a full replacement that holds `document`, at a new revision.
    ///
    /// The patch carries the input replacements noted since the last patch, and its flags say
    /// whether the generation replaced input at all.
    #[must_use]
    pub fn replace(&mut self, document: &Document) -> Vec<u8> {
        self.blocks.clone_from(&document.blocks);
        self.parents = self
            .blocks
            .iter()
            .map(|block| parents(&block.records))
            .collect();
        self.plain_text_from = document.plain_text_from;
        self.revision += 1;
        self.full(&document.strings)
    }

    /// Returns a full replacement of the model at the current revision, or `None` if the writer
    /// already returned one at this revision.
    ///
    /// The platform asks for one when it misses or rejects a patch. `strings` is the table that
    /// the last written document referenced. Like [`replace`](Self::replace), the patch carries
    /// the input replacements noted since the last patch.
    #[must_use]
    pub fn snapshot(&mut self, strings: &Strings) -> Option<Vec<u8>> {
        if self.served == Some(self.revision) {
            return None;
        }
        self.served = Some(self.revision);
        Some(self.full(strings))
    }

    /// Starts a new generation at revision 0 with an empty model.
    ///
    /// The caller checks that `generation` is newer than the current one. Input replacements that
    /// were noted and not yet sent are dropped with the old generation.
    pub fn reset(&mut self, generation: u64) {
        *self = Self {
            generation,
            ..Self::new()
        };
    }

    /// Notes a UTF-16 range of the source where U+FFFD replaced malformed input.
    ///
    /// The next patch reports the range in a diagnostic and sets its replaced-input flag. A range
    /// that starts where the last noted one ends extends it, and an empty range is ignored.
    pub fn note_replaced_input(&mut self, range: Range<u32>) {
        if range.is_empty() {
            return;
        }
        self.replaced_input = true;
        match self.replaced.last_mut() {
            Some(last) if last.end == range.start => last.end = range.end,
            _ => self.replaced.push(range),
        }
    }

    /// Returns the record index below which the block at `first` needs no comparison, or 0 when
    /// the block cannot keep its place.
    fn hint(&self, document: &Document, first: usize, record: usize) -> usize {
        let (Some(old), Some(new)) = (self.blocks.get(first), document.blocks.get(first)) else {
            return 0;
        };
        match (old.records.first(), new.records.first()) {
            (Some(old_root), Some(new_root))
                if old.id == new.id
                    && old_root.start == new_root.start
                    && plan::compatible(old_root, new_root) =>
            {
                record.min(old.records.len()).min(new.records.len())
            }
            _ => 0,
        }
    }

    /// Writes the operations for the blocks from `first` on.
    ///
    /// Blocks pair up by start and id. Several blocks can share a start, and all but the last of
    /// them are empty, so empty blocks sort before the block that is not. A block whose root
    /// moves, or that cannot keep its root, is removed and inserted again. Removes come first,
    /// and the other operations follow in document order, so each Insert follows a block that
    /// already exists.
    fn write_blocks(
        &self,
        encoder: &mut Encoder<'_>,
        new: &[Block],
        first: usize,
        hint_path: &[usize],
    ) {
        enum Step {
            Insert(usize),
            Keep(usize, usize),
        }
        let old = &self.blocks;
        let mut steps = Vec::new();
        let (mut i, mut j) = (first, first);
        loop {
            match (old.get(i), new.get(j)) {
                (None, None) => break,
                (Some(before), None) => {
                    encoder.remove(before.id);
                    i += 1;
                }
                (None, Some(_)) => {
                    steps.push(Step::Insert(j));
                    j += 1;
                }
                (Some(before), Some(after)) => {
                    let (Some(old_root), Some(new_root)) =
                        (before.records.first(), after.records.first())
                    else {
                        encoder.remove(before.id);
                        steps.push(Step::Insert(j));
                        i += 1;
                        j += 1;
                        continue;
                    };
                    let order = |root: &Record| (root.start, root.end > root.start);
                    if before.id == after.id
                        && old_root.start == new_root.start
                        && plan::compatible(old_root, new_root)
                    {
                        steps.push(Step::Keep(i, j));
                        i += 1;
                        j += 1;
                    } else {
                        match order(old_root).cmp(&order(new_root)) {
                            Ordering::Less => {
                                encoder.remove(before.id);
                                i += 1;
                            }
                            Ordering::Greater => {
                                steps.push(Step::Insert(j));
                                j += 1;
                            }
                            Ordering::Equal => {
                                encoder.remove(before.id);
                                steps.push(Step::Insert(j));
                                i += 1;
                                j += 1;
                            }
                        }
                    }
                }
            }
        }
        for step in steps {
            match step {
                Step::Insert(j) => {
                    let after = j.checked_sub(1).map_or(0, |previous| new[previous].id);
                    encoder.insert(new[j].id, after, &new[j].records);
                }
                Step::Keep(i, j) => {
                    let hint_path = if i == first { hint_path } else { &[] };
                    plan::write_block(
                        encoder,
                        new[j].id,
                        &old[i].records,
                        &new[j].records,
                        hint_path,
                    );
                }
            }
        }
    }

    /// Copies the document into the writer's model, touching only what may have changed.
    ///
    /// Before the hint, only the records on `hint_path` can differ from the model.
    fn keep(&mut self, document: &Document, first: usize, hint: usize, hint_path: &[usize]) {
        self.plain_text_from = document.plain_text_from;
        let mut copied = first;
        if hint > 0 {
            let (old, new) = (
                &mut self.blocks[first].records,
                &document.blocks[first].records,
            );
            for &record in hint_path {
                old[record] = new[record];
            }
            old.truncate(hint);
            old.extend_from_slice(&new[hint..]);
            plan::update_parents(&mut self.parents[first], new, hint);
            copied += 1;
        }
        self.blocks.truncate(copied);
        self.blocks.extend_from_slice(&document.blocks[copied..]);
        self.parents.truncate(copied);
        self.parents.extend(
            document.blocks[copied..]
                .iter()
                .map(|block| parents(&block.records)),
        );
    }

    fn full(&mut self, strings: &Strings) -> Vec<u8> {
        let mut encoder = Encoder::new(strings);
        let mut after = 0;
        for block in &self.blocks {
            encoder.insert(block.id, after, &block.records);
            after = block.id;
        }
        if let Some(offset) = self.plain_text_from {
            encoder.plain_text(offset);
        }
        self.take_diagnostics(&mut encoder);
        let mut flags = FLAG_FULL_REPLACEMENT;
        if self.replaced_input {
            flags |= FLAG_REPLACED_INPUT;
        }
        encoder.finish(Header {
            flags,
            generation: self.generation,
            base_revision: self.revision,
            new_revision: self.revision,
        })
    }

    /// Moves the noted replacements into a patch and returns the flag that they set.
    fn take_diagnostics(&mut self, encoder: &mut Encoder<'_>) -> u32 {
        let mut flags = 0;
        for range in self.replaced.drain(..) {
            encoder.diagnostic(DIAGNOSTIC_REPLACED_INPUT, 0, range.start, range.end);
            flags = FLAG_REPLACED_INPUT;
        }
        flags
    }

    /// Returns whether a document meets the conditions that [`write`](Self::write) sets for
    /// `changed_from`.
    fn unchanged_before(&self, document: &Document, changed_from: RecordPosition) -> bool {
        let first = changed_from
            .block
            .min(self.blocks.len())
            .min(document.blocks.len());
        let blocks_before = |blocks: &[Block]| blocks.len().min(changed_from.block);
        if blocks_before(&self.blocks) != blocks_before(&document.blocks)
            || self.blocks[..first] != document.blocks[..first]
        {
            return false;
        }
        if changed_from.record == 0 {
            return true;
        }
        let (Some(old), Some(new)) = (
            self.blocks.get(changed_from.block),
            document.blocks.get(changed_from.block),
        ) else {
            return false;
        };
        let records_before = |block: &Block| block.records.len().min(changed_from.record);
        let hint = records_before(old);
        old.id == new.id
            && hint == records_before(new)
            && old.records[..hint]
                .iter()
                .zip(&new.records)
                .enumerate()
                .all(|(index, (old, new))| {
                    if index + plan::size(old) < hint {
                        old == new
                    } else {
                        old.start == new.start && old.depth == new.depth
                    }
                })
    }
}

/// Returns the parent of each record in a block's tree.
fn parents(records: &[Record]) -> Vec<usize> {
    let mut parents = Vec::with_capacity(records.len());
    plan::update_parents(&mut parents, records, 0);
    parents
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}
