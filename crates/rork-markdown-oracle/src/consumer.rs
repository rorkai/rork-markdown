use std::fmt::Write as _;

use crate::decode::{self, Ancestor, Diagnostic, Header, Operation, Record};
use crate::failure::Failure;
use crate::format::{self, CODE, IMAGE, LINK, REPLACED, TEXT};
use crate::text::quote;

#[derive(Clone, Debug)]
struct Block {
    id: u64,
    records: Vec<Record>,
}

impl Block {
    fn range(&self) -> (u32, u32) {
        self.records
            .first()
            .map_or((0, 0), |root| (root.start, root.end))
    }
}

/// What a consumer did with a patch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The patch passed every check and changed the model.
    Applied,
    /// The patch came from an older generation.
    DroppedOlderGeneration,
    /// The patch was a full replacement older than the last applied revision.
    DroppedOlderRevision,
    /// The patch was ordinary and arrived while the consumer waited for a snapshot.
    IgnoredAwaitingSnapshot,
    /// The patch's base revision was not the last applied revision.
    Gap,
    /// The patch failed a check.
    Rejected(Failure),
}

impl Outcome {
    /// Returns the line that a transcript writes for the outcome.
    #[must_use]
    pub fn line(self) -> String {
        match self {
            Self::Applied => "applied".to_owned(),
            Self::DroppedOlderGeneration => "dropped older-generation".to_owned(),
            Self::DroppedOlderRevision => "dropped older-revision".to_owned(),
            Self::IgnoredAwaitingSnapshot => "ignored awaiting-snapshot".to_owned(),
            Self::Gap => "gap".to_owned(),
            Self::Rejected(failure) => format!("rejected {}", failure.code()),
        }
    }
}

/// What happened when a consumer received a patch.
#[derive(Debug)]
pub struct Delivery {
    /// What the consumer did with the patch.
    pub outcome: Outcome,
    /// Whether the consumer now asks the core for a snapshot.
    pub requests_snapshot: bool,
    /// Whether a failed full replacement made the consumer show the document as plain text.
    pub shows_plain_text: bool,
    /// Whether an applied patch says that the core replaced malformed input.
    pub replaced_input: bool,
    /// The diagnostics of an applied patch.
    pub diagnostics: Vec<Diagnostic>,
}

impl Delivery {
    fn of(outcome: Outcome) -> Self {
        Self {
            outcome,
            requests_snapshot: false,
            shows_plain_text: false,
            replaced_input: false,
            diagnostics: Vec::new(),
        }
    }
}

/// The platform side of the format, which holds the source text and the model of one document.
#[derive(Debug)]
pub struct Consumer {
    source: Vec<u16>,
    generation: u64,
    revision: u64,
    blocks: Vec<Block>,
    plain_text_from: Option<u32>,
    awaiting_snapshot: bool,
    plain_text: bool,
}

struct State {
    blocks: Vec<Block>,
    plain_text_from: Option<u32>,
}

impl Default for Consumer {
    fn default() -> Self {
        Self::new()
    }
}

impl Consumer {
    /// Creates a consumer at generation 1 and revision 0, with no source text and no blocks.
    #[must_use]
    pub fn new() -> Self {
        Self {
            source: Vec::new(),
            generation: 1,
            revision: 0,
            blocks: Vec::new(),
            plain_text_from: None,
            awaiting_snapshot: false,
            plain_text: false,
        }
    }

    /// Adds text to the end of the source.
    pub fn append(&mut self, text: &str) {
        self.source.extend(text.encode_utf16());
    }

    /// Replaces the source and makes `generation` the live generation, with an empty model at
    /// revision 0.
    pub fn reset(&mut self, generation: u64, text: &str) {
        *self = Self {
            source: text.encode_utf16().collect(),
            generation,
            ..Self::new()
        };
    }

    /// Takes the core's answer that it has no snapshot to give.
    ///
    /// Returns whether the consumer was waiting for one, in which case it now shows the document as
    /// plain text.
    pub fn no_snapshot(&mut self) -> bool {
        if !self.awaiting_snapshot {
            return false;
        }
        self.awaiting_snapshot = false;
        self.plain_text = true;
        true
    }

    /// Checks a patch in the order that the specification gives and applies it when every check
    /// passes.
    pub fn receive(&mut self, patch: &[u8]) -> Delivery {
        let header = match decode::header(patch) {
            Ok(header) => header,
            Err(failure) => return self.reject(failure, false),
        };
        let full = header.is_full_replacement();
        if header.generation < self.generation {
            return Delivery::of(Outcome::DroppedOlderGeneration);
        }
        if header.generation > self.generation {
            return self.reject(Failure::Generation, full);
        }
        if full && header.new_revision < self.revision {
            return Delivery::of(Outcome::DroppedOlderRevision);
        }
        if !full {
            if self.awaiting_snapshot {
                return Delivery::of(Outcome::IgnoredAwaitingSnapshot);
            }
            if self.plain_text {
                self.awaiting_snapshot = true;
                return Delivery {
                    requests_snapshot: true,
                    ..Delivery::of(Outcome::IgnoredAwaitingSnapshot)
                };
            }
            if header.base_revision != self.revision {
                self.awaiting_snapshot = true;
                return Delivery {
                    requests_snapshot: true,
                    ..Delivery::of(Outcome::Gap)
                };
            }
            if header.new_revision <= header.base_revision {
                return self.reject(Failure::Revision, false);
            }
        }
        match decode::body(patch, header).and_then(|body| {
            let state = self.apply(header, &body.operations)?;
            Ok((state, body.diagnostics))
        }) {
            Ok((state, diagnostics)) => self.commit(header, state, diagnostics),
            Err(failure) => self.reject(failure, full),
        }
    }

    fn commit(&mut self, header: Header, state: State, diagnostics: Vec<Diagnostic>) -> Delivery {
        self.blocks = state.blocks;
        self.plain_text_from = state.plain_text_from;
        self.revision = header.new_revision;
        if header.is_full_replacement() {
            self.awaiting_snapshot = false;
            self.plain_text = false;
        }
        Delivery {
            replaced_input: header.replaced_input(),
            diagnostics,
            ..Delivery::of(Outcome::Applied)
        }
    }

    fn reject(&mut self, failure: Failure, full: bool) -> Delivery {
        let mut delivery = Delivery::of(Outcome::Rejected(failure));
        if full {
            self.awaiting_snapshot = false;
            self.plain_text = true;
            delivery.shows_plain_text = true;
        } else {
            delivery.requests_snapshot = true;
            self.awaiting_snapshot = true;
        }
        delivery
    }

    fn apply(&self, header: Header, operations: &[Operation]) -> Result<State, Failure> {
        let mut state = if header.is_full_replacement() {
            State {
                blocks: Vec::new(),
                plain_text_from: None,
            }
        } else {
            State {
                blocks: self.blocks.clone(),
                plain_text_from: self.plain_text_from,
            }
        };
        for operation in operations {
            match operation {
                Operation::Insert {
                    block,
                    after,
                    records,
                } => self.insert(&mut state, *block, *after, records)?,
                Operation::Replace {
                    block,
                    start,
                    removed,
                    records,
                    ancestors,
                } => self.replace(
                    &mut state,
                    *block,
                    &Run {
                        start: *start,
                        removed: *removed,
                        records,
                        ancestors,
                    },
                )?,
                Operation::Update {
                    block,
                    index,
                    kind,
                    flags,
                    values,
                    strings,
                } => update(
                    &mut state,
                    *block,
                    *index,
                    (*kind, *flags, *values, strings),
                )?,
                Operation::Remove { block } => {
                    let position = position(&state.blocks, *block)?;
                    state.blocks.remove(position);
                }
                Operation::PlainText { offset } => {
                    self.plain_text_from_here(&mut state, *offset)?;
                }
            }
        }
        Ok(state)
    }

    fn insert(
        &self,
        state: &mut State,
        id: u64,
        after: u64,
        records: &[Record],
    ) -> Result<(), Failure> {
        let at = if after == 0 {
            0
        } else {
            position(&state.blocks, after)? + 1
        };
        if id == 0 || state.blocks.iter().any(|block| block.id == id) {
            return Err(Failure::DuplicateBlock);
        }
        let block = Block {
            id,
            records: records.to_vec(),
        };
        check_neighbors(&state.blocks, at, block.range(), None)?;
        if records
            .iter()
            .any(|record| !self.holds(record.start, record.end))
        {
            return Err(Failure::SourceRange);
        }
        check_plain_text(state.plain_text_from, block.range().1)?;
        state.blocks.insert(at, block);
        Ok(())
    }

    fn replace(&self, state: &mut State, id: u64, run: &Run<'_>) -> Result<(), Failure> {
        let at = position(&state.blocks, id)?;
        let records = &state.blocks[at].records;
        check_run_indexes(records, run)?;
        check_ancestors(records, run)?;
        if run
            .ancestors
            .last()
            .and_then(|parent| records.get(to_usize(parent.index)))
            .is_some_and(|parent| format::is_segment(parent.kind))
        {
            return Err(Failure::Segment);
        }
        let start = to_usize(run.start);
        let mut updated = records[..start].to_vec();
        updated.extend_from_slice(run.records);
        updated.extend_from_slice(&records[start + to_usize(run.removed)..]);
        for ancestor in run.ancestors {
            let record = &mut updated[to_usize(ancestor.index)];
            record.size = ancestor.size;
            record.end = ancestor.end;
        }
        if !ranges_nest(&updated) {
            return Err(Failure::Range);
        }
        let root = updated
            .first()
            .map_or((0, 0), |root| (root.start, root.end));
        check_neighbors(&state.blocks, at, root, Some(at))?;
        let changed_inside_source = run
            .records
            .iter()
            .map(|record| (record.start, record.end))
            .chain(
                run.ancestors
                    .iter()
                    .map(|ancestor| (ancestor.end, ancestor.end)),
            )
            .all(|(start, end)| self.holds(start, end));
        if !changed_inside_source {
            return Err(Failure::SourceRange);
        }
        check_plain_text(state.plain_text_from, root.1)?;
        state.blocks[at].records = updated;
        Ok(())
    }

    fn plain_text_from_here(&self, state: &mut State, offset: u32) -> Result<(), Failure> {
        let last_end = state.blocks.last().map_or(0, |block| block.range().1);
        if state.plain_text_from.is_some() || offset < last_end || !self.holds(offset, offset) {
            return Err(Failure::PlainTextOffset);
        }
        state.plain_text_from = Some(offset);
        Ok(())
    }

    fn holds(&self, start: u32, end: u32) -> bool {
        let length = self.source.len();
        let splits = |offset: u32| {
            let offset = to_usize(offset);
            offset > 0
                && offset < length
                && (0xD800..0xDC00).contains(&self.source[offset - 1])
                && (0xDC00..0xE000).contains(&self.source[offset])
        };
        to_usize(end) <= length && !splits(start) && !splits(end)
    }

    /// Returns the blocks of the model in order, each as its id and its records in preorder.
    pub fn blocks(&self) -> impl Iterator<Item = (u64, &[Record])> {
        self.blocks
            .iter()
            .map(|block| (block.id, block.records.as_slice()))
    }

    /// Returns the UTF-16 offset of the model's Plain text from here, if it has one.
    #[must_use]
    pub fn plain_text_from(&self) -> Option<u32> {
        self.plain_text_from
    }

    /// Returns the model in the form that the fixtures' transcripts use.
    #[must_use]
    pub fn model(&self) -> String {
        let mut text = format!(
            "model generation={} revision={}",
            self.generation, self.revision
        );
        if let Some(offset) = self.plain_text_from {
            let _ = write!(text, " plain-text-from={offset}");
        }
        if self.awaiting_snapshot {
            text.push_str(" awaiting-snapshot");
        }
        if self.plain_text {
            text.push_str(" plain-text");
        }
        text.push('\n');
        for block in &self.blocks {
            let _ = writeln!(text, "block {}", block.id);
            let mut index = 0;
            while let Some(record) = block.records.get(index) {
                let indent = "  ".repeat(usize::from(record.depth) + 1);
                let _ = writeln!(text, "{indent}{}", self.record_line(record));
                index += if format::kind_name(record.kind).is_some() {
                    1
                } else {
                    to_usize(record.size)
                };
            }
        }
        text
    }

    fn record_line(&self, record: &Record) -> String {
        let source = || {
            let start = to_usize(record.start).min(self.source.len());
            let end = to_usize(record.end).min(self.source.len()).max(start);
            quote(&String::from_utf16_lossy(&self.source[start..end]))
        };
        let Some(name) = format::kind_name(record.kind) else {
            return format!(
                "unknown kind={} {}..{} {}",
                record.kind,
                record.start,
                record.end,
                source()
            );
        };
        let mut line = format!("{name} {}..{}", record.start, record.end);
        if record.flags != 0 {
            let _ = write!(line, " flags={}", record.flags);
        }
        let string = |index: usize| quote(record.strings.get(index).map_or("", String::as_str));
        match record.kind {
            TEXT => {
                let _ = write!(line, " {}", source());
            }
            REPLACED => {
                let _ = write!(line, " {}", string(0));
            }
            CODE => {
                let _ = write!(line, " info={}", string(0));
            }
            LINK | IMAGE => {
                let _ = write!(line, " destination={} title={}", string(0), string(1));
            }
            _ if record.values != [0; 4] => {
                let [a, b, c, d] = record.values;
                let _ = write!(line, " values={a},{b},{c},{d}");
            }
            _ => {}
        }
        line
    }
}

struct Run<'a> {
    start: u32,
    removed: u32,
    records: &'a [Record],
    ancestors: &'a [Ancestor],
}

fn to_usize(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

fn position(blocks: &[Block], id: u64) -> Result<usize, Failure> {
    blocks
        .iter()
        .position(|block| block.id == id)
        .ok_or(Failure::MissingBlock)
}

fn check_neighbors(
    blocks: &[Block],
    at: usize,
    (start, end): (u32, u32),
    replacing: Option<usize>,
) -> Result<(), Failure> {
    let next = replacing.map_or(at, |index| index + 1);
    let after_previous = at == 0 || blocks[at - 1].range().1 <= start;
    let before_next = blocks.get(next).is_none_or(|block| end <= block.range().0);
    if after_previous && before_next {
        Ok(())
    } else {
        Err(Failure::Range)
    }
}

fn check_plain_text(plain_text_from: Option<u32>, end: u32) -> Result<(), Failure> {
    if plain_text_from.is_some_and(|offset| end > offset) {
        Err(Failure::PlainTextOffset)
    } else {
        Ok(())
    }
}

fn check_run_indexes(records: &[Record], run: &Run<'_>) -> Result<(), Failure> {
    let length = u64::try_from(records.len()).unwrap_or(u64::MAX);
    let start = u64::from(run.start);
    if start == 0 || start > length || start + u64::from(run.removed) > length {
        return Err(Failure::RecordIndex);
    }
    Ok(())
}

fn check_ancestors(records: &[Record], run: &Run<'_>) -> Result<(), Failure> {
    let depth = |index: u64| {
        usize::try_from(index)
            .ok()
            .and_then(|index| records.get(index))
            .map(|record| u32::from(record.depth))
    };
    let subtree_end = |index: u32| {
        u64::from(index)
            + records
                .get(to_usize(index))
                .map_or(0, |record| u64::from(record.size))
    };
    let chain_holds = run.ancestors.first().is_some_and(|root| root.index == 0)
        && run.ancestors.windows(2).all(|pair| {
            let (parent, child) = (pair[0].index, pair[1].index);
            child > parent
                && u64::from(child) < subtree_end(parent)
                && depth(u64::from(child)) == depth(u64::from(parent)).map(|depth| depth + 1)
        });
    let Some(parent) = run.ancestors.last().filter(|_| chain_holds) else {
        return Err(Failure::Ancestor);
    };
    let child_depth = depth(u64::from(parent.index)).map(|depth| depth + 1);
    let parent_end = subtree_end(parent.index);
    let start = u64::from(run.start);
    let end = start + u64::from(run.removed);
    let boundary = |index: u64| index == parent_end || depth(index) == child_depth;
    let run_holds = start > u64::from(parent.index)
        && end <= parent_end
        && boundary(start)
        && boundary(end)
        && run
            .records
            .first()
            .is_none_or(|first| Some(u32::from(first.depth)) == child_depth);
    let inserted = u64::try_from(run.records.len()).unwrap_or(u64::MAX);
    let sizes_hold = run.ancestors.iter().all(|ancestor| {
        let old = subtree_end(ancestor.index) - u64::from(ancestor.index);
        old + inserted == u64::from(ancestor.size) + u64::from(run.removed)
    });
    if run_holds && sizes_hold {
        Ok(())
    } else {
        Err(Failure::Ancestor)
    }
}

fn update(
    state: &mut State,
    id: u64,
    index: u32,
    (kind, flags, values, strings): (u16, u16, [u32; 4], &[String]),
) -> Result<(), Failure> {
    let at = position(&state.blocks, id)?;
    let record = state.blocks[at]
        .records
        .get_mut(to_usize(index))
        .ok_or(Failure::RecordIndex)?;
    if format::is_segment(kind) && record.size != 1 {
        return Err(Failure::Segment);
    }
    record.kind = kind;
    record.flags = flags;
    record.values = values;
    record.strings = strings.to_vec();
    Ok(())
}

/// Returns whether every range in a block lies inside its parent's range and after its previous
/// sibling's range, given subtree sizes that are already consistent.
fn ranges_nest(records: &[Record]) -> bool {
    let mut open: Vec<(usize, u32, u32, u32)> = Vec::new();
    for (index, record) in records.iter().enumerate() {
        while open.last().is_some_and(|parent| parent.0 <= index) {
            open.pop();
        }
        if record.start > record.end {
            return false;
        }
        if let Some(parent) = open.last_mut() {
            if record.start < parent.1 || record.end > parent.2 || record.start < parent.3 {
                return false;
            }
            parent.3 = record.end;
        }
        open.push((
            index + to_usize(record.size),
            record.start,
            record.end,
            record.start,
        ));
    }
    true
}
