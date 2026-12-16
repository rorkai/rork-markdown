//! Checks that the oracle's consumer, fed every patch the writer returns, ends up with the model
//! that the writer was given.
//!
//! Each run starts from an empty document and changes it at random for a number of steps. Nearly
//! half of the changes grow the end of the last block, as streaming does. The others reach the
//! rest of the model.
//!
//! - Records anywhere in a block change their kind, flags, values or range.
//! - Records appear, disappear, wrap their siblings or hand their children to their parent.
//! - Blocks appear, disappear and move.
//! - A Plain text from here appears, moves or goes away.
//!
//! A quarter of the steps make two or three changes at once. The writer usually gets the latest
//! hint that the changes allow. On about a fifth of the steps it gets an earlier record of the
//! same block instead, and on about a tenth the start of an earlier block, and it must handle
//! those just as well. The consumer must apply each patch and hold the same model, and the patch
//! must keep to the writer rules that a reader cannot check, such as the cap of eight Replaces for
//! one block. Now and then the writer also serves a snapshot or starts a new generation, and the
//! consumer must rebuild the same model from it.

use rork_markdown_core::{Block, Document, Record, RecordKind, RecordPosition, Strings, Writer};
use rork_markdown_oracle::{Consumer, Operation, Outcome};

const RUNS: u64 = 300;
const STEPS: usize = 60;
const MAX_DEPTH: usize = 8;

/// A small deterministic generator, so that every run repeats exactly.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        let bound = u64::try_from(bound.max(1)).unwrap_or(u64::MAX);
        usize::try_from(self.next() % bound).unwrap_or_default()
    }

    fn small(&mut self, bound: u32) -> u32 {
        u32::try_from(self.next() % u64::from(bound.max(1))).unwrap_or_default()
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

const CONTAINERS: [RecordKind; 20] = [
    RecordKind::Paragraph,
    RecordKind::Heading,
    RecordKind::Quote,
    RecordKind::List,
    RecordKind::Item,
    RecordKind::Code,
    RecordKind::Math,
    RecordKind::Table,
    RecordKind::Row,
    RecordKind::Cell,
    RecordKind::ThematicBreak,
    RecordKind::Html,
    RecordKind::Emphasis,
    RecordKind::Strong,
    RecordKind::Strikethrough,
    RecordKind::CodeSpan,
    RecordKind::Link,
    RecordKind::Image,
    RecordKind::InlineMath,
    RecordKind::InlineHtml,
];

const SEGMENTS: [RecordKind; 2] = [RecordKind::Text, RecordKind::Replaced];

/// A record of the generated tree, placed by the gaps around it instead of by offsets, so that
/// any change to the tree keeps every range valid.
#[derive(Clone, Debug)]
struct Node {
    kind: RecordKind,
    flags: u16,
    values: [u32; 4],
    lead: u32,
    open: u32,
    tail: u32,
    children: Vec<Node>,
}

#[derive(Clone, Debug)]
struct GeneratedBlock {
    id: u64,
    root: Node,
}

struct Generator {
    random: Random,
    next_id: u64,
    blocks: Vec<GeneratedBlock>,
    plain_text_from: Option<u32>,
    strings: Strings,
}

impl Generator {
    fn values(&mut self, kind: RecordKind) -> [u32; 4] {
        let mut string = |random: &mut Random| {
            let text = ["", "a", "https://example.com", "Acme", "&", "\n", "  "][random.below(7)];
            self.strings.intern(text)
        };
        match kind.string_count() {
            0 if self.random.chance(30) => [self.random.small(4), 0, 0, 0],
            0 => [0; 4],
            1 => [string(&mut self.random), 0, 0, 0],
            _ => [string(&mut self.random), string(&mut self.random), 0, 0],
        }
    }

    fn node(&mut self, depth: usize) -> Node {
        let segment = depth >= 1 && (depth >= MAX_DEPTH || self.random.chance(55));
        let kind = if segment {
            SEGMENTS[self.random.below(SEGMENTS.len())]
        } else {
            CONTAINERS[self.random.below(CONTAINERS.len())]
        };
        let children = if segment { 0 } else { self.random.below(4) };
        Node {
            kind,
            flags: if self.random.chance(20) {
                u16::try_from(self.random.below(4)).unwrap_or_default()
            } else {
                0
            },
            values: self.values(kind),
            lead: self.random.small(3),
            open: if segment {
                self.random.small(6)
            } else {
                self.random.small(3)
            },
            tail: self.random.small(2),
            children: (0..children).map(|_| self.node(depth + 1)).collect(),
        }
    }

    fn new_block(&mut self) -> GeneratedBlock {
        self.next_id += 1;
        GeneratedBlock {
            id: self.next_id,
            root: self.node(0),
        }
    }

    /// Returns the child indices that lead from a block's root to a random node, through the
    /// last child at each level when `spine` is set.
    fn random_path(&mut self, root: &Node, spine: bool) -> Vec<usize> {
        let mut path = Vec::new();
        let mut node = root;
        while !node.children.is_empty() && self.random.chance(70) {
            let index = if spine {
                node.children.len() - 1
            } else {
                self.random.below(node.children.len())
            };
            path.push(index);
            node = &node.children[index];
        }
        path
    }

    fn step(&mut self) {
        if self.blocks.is_empty() || self.random.chance(8) {
            let at = self.random.below(self.blocks.len() + 1);
            let block = self.new_block();
            self.blocks.insert(at, block);
            return;
        }
        let at = self.random.below(self.blocks.len());
        match self.random.below(100) {
            0..45 => self.grow(),
            45..50 if self.blocks.len() > 1 => {
                self.blocks.remove(at);
            }
            45..55 => {
                let lead = self.blocks[at].root.lead;
                self.blocks[at].root.lead = (lead + 3).saturating_sub(self.random.small(6));
            }
            55..65 => {
                let mut root = self.blocks[at].root.clone();
                self.scatter(&mut root);
                self.blocks[at].root = root;
            }
            65..70 => {
                self.plain_text_from = match self.plain_text_from {
                    None => Some(self.end() + self.random.small(40)),
                    Some(_) if self.random.chance(20) => None,
                    Some(offset) if self.random.chance(20) => Some(offset + 1),
                    kept => kept,
                };
            }
            _ => self.edit(at),
        }
    }

    /// Grows the end of the last block, as streamed text does, by lengthening a record on its
    /// last line of descent or by giving one a new last child.
    fn grow(&mut self) {
        let last = self.blocks.len() - 1;
        let root = self.blocks[last].root.clone();
        let path = self.random_path(&root, true);
        let depth = path.len();
        let child = (self.random.chance(30) && depth < MAX_DEPTH).then(|| self.node(depth + 1));
        let amount = 1 + self.random.small(4);
        let node = node_at(&mut self.blocks[last].root, &path);
        match child {
            Some(child) if !node.kind.is_segment() => node.children.push(child),
            _ if node.kind.is_segment() => node.open += amount,
            _ => node.tail += amount,
        }
    }

    /// Makes one random change to a random record of a block.
    fn edit(&mut self, at: usize) {
        let root = self.blocks[at].root.clone();
        let path = self.random_path(&root, false);
        let edit = self.random.below(8);
        let replacement = self.node(path.len().max(1));
        let kind = if replacement.kind.is_segment() {
            CONTAINERS[self.random.below(CONTAINERS.len())]
        } else {
            replacement.kind
        };
        let wrapper = Node {
            kind,
            flags: 0,
            values: self.values(kind),
            lead: 0,
            open: 0,
            tail: 0,
            children: Vec::new(),
        };
        let amount = self.random.small(4);
        let position = self.random.below(4);
        let span = 1 + self.random.below(3);
        let depth_left = MAX_DEPTH.saturating_sub(path.len() + 1);
        let node = node_at(&mut self.blocks[at].root, &path);
        match edit {
            0 => {
                let pool: &[RecordKind] = if node.kind.is_segment() {
                    &SEGMENTS
                } else {
                    &CONTAINERS
                };
                node.kind = pool[position % pool.len()];
                node.values = [0; 4];
                node.flags = u16::try_from(position).unwrap_or_default();
            }
            1 => node.lead = (node.lead + 2).saturating_sub(amount),
            2 => node.open = (node.open + 2).saturating_sub(amount),
            3 if !node.kind.is_segment() => {
                let index = position.min(node.children.len());
                node.children.insert(index, replacement);
            }
            4 if !node.children.is_empty() => {
                let index = position % node.children.len();
                node.children.remove(index);
            }
            5 if !node.children.is_empty() && depth_left > subtree_depth(node) => {
                let start = position % node.children.len();
                let end = (start + span).min(node.children.len());
                let children = node.children.drain(start..end).collect();
                node.children.insert(
                    start,
                    Node {
                        children,
                        ..wrapper
                    },
                );
            }
            6 if !node.children.is_empty() => {
                let index = position % node.children.len();
                if !node.children[index].kind.is_segment() {
                    let child = node.children.remove(index);
                    for (offset, grandchild) in child.children.into_iter().enumerate() {
                        node.children.insert(index + offset, grandchild);
                    }
                }
            }
            7 if node.children.is_empty() && !path.is_empty() => {
                node.kind = if node.kind.is_segment() {
                    kind
                } else {
                    SEGMENTS[position % SEGMENTS.len()]
                };
                node.values = [0; 4];
                node.flags = 0;
            }
            _ => node.tail = (node.tail + 1).saturating_sub(amount),
        }
        let kind = node.kind;
        let fresh = self.values(kind);
        let node = node_at(&mut self.blocks[at].root, &path);
        if node.kind.string_count() > 0 || node.values == [0; 4] {
            node.values = fresh;
        }
    }

    /// Wraps some segments in a link of the same range and unwraps some links that hold one
    /// segment of the same range, as a late link definition does. Neither moves any range, so
    /// each change needs a run of its own.
    fn scatter(&mut self, node: &mut Node) {
        for index in 0..node.children.len() {
            let child = &node.children[index];
            let unwraps = child.kind == RecordKind::Link
                && child.open == 0
                && child.tail == 0
                && child.children.len() == 1
                && child.children[0].kind.is_segment()
                && child.children[0].lead == 0;
            if child.kind.is_segment() && self.random.chance(40) {
                let segment = node.children[index].clone();
                let values = self.values(RecordKind::Link);
                node.children[index] = Node {
                    kind: RecordKind::Link,
                    flags: 0,
                    values,
                    lead: segment.lead,
                    open: 0,
                    tail: 0,
                    children: vec![Node { lead: 0, ..segment }],
                };
            } else if unwraps && self.random.chance(40) {
                let link = node.children[index].clone();
                node.children[index] = Node {
                    lead: link.lead,
                    ..link.children[0].clone()
                };
            } else {
                let mut child = node.children[index].clone();
                self.scatter(&mut child);
                node.children[index] = child;
            }
        }
    }

    fn blocks(&self) -> Vec<Block> {
        let mut blocks = Vec::new();
        let mut cursor = 0;
        for block in &self.blocks {
            let mut records = Vec::new();
            cursor = flatten(&block.root, cursor + block.root.lead, 0, &mut records);
            blocks.push(Block {
                id: block.id,
                records,
            });
        }
        blocks
    }

    fn end(&self) -> u32 {
        self.blocks()
            .last()
            .and_then(|block| block.records.first())
            .map_or(0, |root| root.end)
    }

    /// Returns the document, moving the Plain text from here to the end of the last block if the
    /// blocks grew past it.
    fn document(&mut self) -> Document {
        let blocks = self.blocks();
        let end = blocks
            .last()
            .and_then(|block| block.records.first())
            .map_or(0, |root| root.end);
        self.plain_text_from = self.plain_text_from.map(|offset| offset.max(end));
        Document {
            blocks,
            plain_text_from: self.plain_text_from,
            strings: self.strings.clone(),
        }
    }
}

fn node_at<'a>(root: &'a mut Node, path: &[usize]) -> &'a mut Node {
    path.iter()
        .fold(root, |node, &index| &mut node.children[index])
}

fn subtree_depth(node: &Node) -> usize {
    node.children
        .iter()
        .map(|child| 1 + subtree_depth(child))
        .max()
        .unwrap_or(0)
}

/// Appends a node's records in preorder and returns the end of its range.
fn flatten(node: &Node, start: u32, depth: u16, records: &mut Vec<Record>) -> u32 {
    let index = records.len();
    records.push(Record {
        kind: node.kind,
        flags: node.flags,
        depth,
        size: 1,
        start,
        end: start,
        values: node.values,
    });
    let mut cursor = start + node.open;
    for child in &node.children {
        cursor = flatten(child, cursor + child.lead, depth + 1, records);
    }
    let end = if node.kind.is_segment() {
        cursor
    } else {
        cursor + node.tail
    };
    records[index].size = u32::try_from(records.len() - index).unwrap_or(u32::MAX);
    records[index].end = end;
    end
}

/// Returns the latest position that meets the conditions of `Writer::write` for this change.
///
/// Every record before the position must keep its start and depth, and a record that changes in
/// any other way must have a subtree that reaches the position.
fn latest_hint(old: &[Block], new: &[Block]) -> RecordPosition {
    let block = old
        .iter()
        .zip(new)
        .take_while(|(old, new)| old == new)
        .count();
    let (Some(old), Some(new)) = (old.get(block), new.get(block)) else {
        return RecordPosition { block, record: 0 };
    };
    if old.id != new.id {
        return RecordPosition { block, record: 0 };
    }
    let mut record = old
        .records
        .iter()
        .zip(&new.records)
        .take_while(|(old, new)| old.start == new.start && old.depth == new.depth)
        .count();
    let mut index = 0;
    while index < record {
        if old.records[index] != new.records[index] {
            record = record.min(index + old.records[index].size as usize);
        }
        index += 1;
    }
    RecordPosition { block, record }
}

type Key = (u16, u16, u16, u32, u32, u32, [u32; 4], Vec<String>);

fn document_keys(document: &Document) -> Vec<(u64, Vec<Key>)> {
    document
        .blocks
        .iter()
        .map(|block| {
            let records = block
                .records
                .iter()
                .map(|record| {
                    let count = record.kind.string_count();
                    let strings = record.values[..count]
                        .iter()
                        .map(|&id| document.strings.get(id).unwrap_or_default().to_owned())
                        .collect();
                    let values = if count == 0 { record.values } else { [0; 4] };
                    (
                        u16::from(record.kind),
                        record.flags,
                        record.depth,
                        record.size,
                        record.start,
                        record.end,
                        values,
                        strings,
                    )
                })
                .collect();
            (block.id, records)
        })
        .collect()
}

fn consumer_keys(consumer: &Consumer) -> Vec<(u64, Vec<Key>)> {
    consumer
        .blocks()
        .map(|(id, records)| {
            let records = records
                .iter()
                .map(|record| {
                    let values = if record.strings.is_empty() {
                        record.values
                    } else {
                        [0; 4]
                    };
                    (
                        record.kind,
                        record.flags,
                        record.depth,
                        record.size,
                        record.start,
                        record.end,
                        values,
                        record.strings.clone(),
                    )
                })
                .collect();
            (id, records)
        })
        .collect()
}

/// The indices that one Replace names, as the patch gives them.
struct Splice {
    start: u32,
    removed: u32,
    inserted: u32,
    ancestors: Vec<u32>,
}

/// Checks the writer rules that a reader does not check.
fn check_rules(patch: &[u8], context: &str) {
    let decoded = rork_markdown_oracle::operations(patch);
    assert!(decoded.is_ok(), "{context}: the patch does not decode");
    let operations = decoded.unwrap_or_default();
    let mut replaces: Vec<(u64, Vec<Splice>)> = Vec::new();
    let mut updates: Vec<(u64, u32)> = Vec::new();
    for operation in &operations {
        match operation {
            Operation::Replace {
                block,
                start,
                removed,
                records,
                ancestors,
            } => {
                let splice = Splice {
                    start: *start,
                    removed: *removed,
                    inserted: u32::try_from(records.len()).unwrap_or(u32::MAX),
                    ancestors: ancestors.iter().map(|ancestor| ancestor.index).collect(),
                };
                match replaces.iter_mut().find(|(id, _)| id == block) {
                    Some((_, splices)) => splices.push(splice),
                    None => replaces.push((*block, vec![splice])),
                }
            }
            Operation::Update { block, index, .. } => {
                assert!(
                    replaces.iter().all(|(id, _)| id != block),
                    "{context}: an Update follows a Replace of its block"
                );
                updates.push((*block, *index));
            }
            _ => {}
        }
    }
    for (block, splices) in &replaces {
        assert!(
            splices.len() <= 8,
            "{context}: block {block} got {} Replaces",
            splices.len()
        );
        let mut shift = 0_i64;
        for (index, splice) in splices.iter().enumerate() {
            for earlier in &splices[..index] {
                let sent = earlier.start..earlier.start + earlier.inserted;
                assert!(
                    splice.start >= sent.end,
                    "{context}: the Replaces of block {block} are out of document order"
                );
                assert!(
                    splice
                        .ancestors
                        .iter()
                        .all(|ancestor| !sent.contains(ancestor)),
                    "{context}: a Replace of block {block} changes records that an earlier one sent"
                );
            }
            let old_start = i64::from(splice.start) - shift;
            let old_end = old_start + i64::from(splice.removed);
            assert!(
                updates
                    .iter()
                    .filter(|(id, _)| id == block)
                    .all(|&(_, index)| !(old_start..old_end).contains(&i64::from(index))),
                "{context}: an Update changes a record that a Replace sends again"
            );
            shift += i64::from(splice.inserted) - i64::from(splice.removed);
        }
    }
}

struct Run {
    seed: u64,
    generator: Generator,
    writer: Writer,
    consumer: Consumer,
    emitted: Document,
    source_length: u32,
    served: Option<(u64, u64)>,
}

impl Run {
    fn new(seed: u64) -> Self {
        Self {
            seed,
            generator: Generator {
                random: Random(seed),
                next_id: 0,
                blocks: Vec::new(),
                plain_text_from: None,
                strings: Strings::new(),
            },
            writer: Writer::new(),
            consumer: Consumer::new(),
            emitted: Document::default(),
            source_length: 0,
            served: None,
        }
    }

    fn cover_source(&mut self, document: &Document) {
        let end = document
            .blocks
            .last()
            .and_then(|block| block.records.first())
            .map_or(0, |root| root.end)
            .max(document.plain_text_from.unwrap_or(0));
        if end > self.source_length {
            self.consumer
                .append(&"x".repeat((end - self.source_length) as usize));
            self.source_length = end;
        }
    }

    fn deliver(&mut self, patch: &[u8], document: &Document, context: &str) {
        self.cover_source(document);
        let delivery = self.consumer.receive(patch);
        assert_eq!(
            delivery.outcome,
            Outcome::Applied,
            "{context}: the consumer did not apply the patch {:#?}",
            rork_markdown_oracle::operations(patch)
        );
        assert_eq!(
            consumer_keys(&self.consumer),
            document_keys(document),
            "{context}: the consumer holds another model"
        );
        assert_eq!(
            self.consumer.plain_text_from(),
            document.plain_text_from,
            "{context}: the consumer holds another Plain text from here"
        );
    }

    fn step(&mut self, step: usize) {
        let context = format!("seed {} step {step}", self.seed);
        let changes = if self.generator.random.chance(25) {
            2 + self.generator.random.below(2)
        } else {
            1
        };
        for _ in 0..changes {
            self.generator.step();
        }
        let document = self.generator.document();
        let mut changed_from = latest_hint(&self.emitted.blocks, &document.blocks);
        if self.generator.random.chance(20) {
            changed_from.record = self.generator.random.below(changed_from.record + 1);
        }
        if self.generator.random.chance(10) {
            changed_from = RecordPosition {
                block: self.generator.random.below(changed_from.block + 1),
                record: 0,
            };
        }
        if let Some(patch) = self.writer.write(&document, changed_from) {
            check_rules(&patch, &context);
            self.deliver(&patch, &document, &context);
        } else {
            assert_eq!(
                (document_keys(&document), document.plain_text_from),
                (document_keys(&self.emitted), self.emitted.plain_text_from),
                "{context}: the writer missed a change"
            );
        }
        self.emitted = document;
        if self.generator.random.chance(5) {
            let snapshot = self.writer.snapshot(&self.emitted.strings);
            let revision = (self.writer.generation(), self.writer.revision());
            assert_eq!(
                snapshot.is_some(),
                self.served != Some(revision),
                "{context}: the writer serves one snapshot for each revision"
            );
            if let Some(snapshot) = snapshot {
                let emitted = self.emitted.clone();
                self.deliver(&snapshot, &emitted, &format!("{context} snapshot"));
                self.served = Some(revision);
            }
        }
        if self.generator.random.chance(2) {
            let generation = self.writer.generation() + 1;
            self.writer.reset(generation);
            self.consumer
                .reset(generation, &"x".repeat(self.source_length as usize));
            let patch = self.writer.replace(&self.emitted);
            let emitted = self.emitted.clone();
            self.deliver(&patch, &emitted, &format!("{context} reset"));
        }
    }
}

#[test]
fn the_consumer_rebuilds_every_document_from_the_patches() {
    for seed in 0..RUNS {
        let mut run = Run::new(seed);
        for step in 0..STEPS {
            run.step(step);
        }
    }
}

#[test]
fn records_63_levels_deep_change_through_64_ancestors() {
    let chain = |deepest_end| -> Vec<Record> {
        (0..64_u16)
            .map(|depth| Record {
                kind: if depth == 0 {
                    RecordKind::Quote
                } else {
                    RecordKind::Emphasis
                },
                flags: 0,
                depth,
                size: 64 - u32::from(depth),
                start: u32::from(depth),
                end: if depth == 63 {
                    deepest_end
                } else {
                    deepest_end + 1
                },
                values: [0; 4],
            })
            .collect()
    };
    let mut document = Document {
        blocks: vec![Block {
            id: 1,
            records: chain(70),
        }],
        ..Document::default()
    };
    let mut writer = Writer::new();
    let mut consumer = Consumer::new();
    consumer.append(&"x".repeat(100));
    for (end, changed_from) in [
        (70, RecordPosition::START),
        (80, RecordPosition::START),
        (
            90,
            RecordPosition {
                block: 0,
                record: 63,
            },
        ),
    ] {
        document.blocks[0].records = chain(end);
        let patch = writer
            .write(&document, changed_from)
            .expect("the deepest record grows");
        assert_eq!(consumer.receive(&patch).outcome, Outcome::Applied);
        assert_eq!(consumer_keys(&consumer), document_keys(&document));
    }
}

#[test]
fn a_run_that_the_cap_merges_widens_its_parent_before_a_later_run() {
    let record = |kind, depth, size, start, end| Record {
        kind,
        flags: 0,
        depth,
        size,
        start,
        end,
        values: [0; 4],
    };
    let list = |grown: bool| -> Document {
        let mut records = vec![record(
            RecordKind::List,
            0,
            1,
            0,
            if grown { 90 } else { 75 },
        )];
        for item in 0..8 {
            let start = item * 10;
            let size = if item < 6 { 2 } else { 1 };
            records.push(record(
                RecordKind::Item,
                1,
                size,
                start,
                start + 5 + u32::from(grown),
            ));
            if item < 6 {
                records.push(record(RecordKind::Paragraph, 2, 1, start + 2, start + 4));
            }
        }
        if grown {
            records.extend([
                record(RecordKind::Item, 1, 3, 80, 90),
                record(RecordKind::Paragraph, 2, 2, 82, 90),
                record(RecordKind::Text, 3, 1, 82, 90),
            ]);
        }
        records[0].size = u32::try_from(records.len()).unwrap_or_default();
        Document {
            blocks: vec![Block { id: 1, records }],
            ..Document::default()
        }
    };
    let mut writer = Writer::new();
    let mut consumer = Consumer::new();
    consumer.append(&"x".repeat(90));
    for grown in [false, true] {
        let document = list(grown);
        let patch = writer
            .write(&document, RecordPosition::START)
            .expect("the list changed");
        check_rules(&patch, "a growing list");
        assert_eq!(consumer.receive(&patch).outcome, Outcome::Applied);
        assert_eq!(consumer_keys(&consumer), document_keys(&document));
    }
}

#[test]
fn a_hinted_record_that_pairs_with_a_new_sibling_compares_all_its_children() {
    let record = |kind, depth, size, start, end| Record {
        kind,
        flags: 0,
        depth,
        size,
        start,
        end,
        values: [0; 4],
    };
    for new_text in [false, true] {
        let quote = |records: Vec<Record>| Document {
            blocks: vec![Block {
                id: 1,
                records: [
                    vec![record(
                        RecordKind::Quote,
                        0,
                        u32::try_from(records.len() + 1).unwrap_or_default(),
                        0,
                        1,
                    )],
                    records,
                ]
                .concat(),
            }],
            ..Document::default()
        };
        let before = quote(vec![
            record(RecordKind::Paragraph, 1, 3, 0, 1),
            record(RecordKind::Text, 2, 1, 0, 0),
            record(RecordKind::Text, 2, 1, 0, 1),
        ]);
        let mut after = vec![
            record(RecordKind::Paragraph, 1, 3, 0, 0),
            record(RecordKind::Text, 2, 1, 0, 0),
            record(RecordKind::Text, 2, 1, 0, 0),
            record(RecordKind::Paragraph, 1, 1, 0, 1),
        ];
        if new_text {
            after[3].size = 2;
            after.push(record(RecordKind::Text, 2, 1, 0, 1));
        }
        let after = quote(after);
        let mut writer = Writer::new();
        let mut consumer = Consumer::new();
        consumer.append("x");
        for (document, changed_from) in [
            (&before, RecordPosition::START),
            (
                &after,
                RecordPosition {
                    block: 0,
                    record: 4,
                },
            ),
        ] {
            let patch = writer
                .write(document, changed_from)
                .expect("the quote changed");
            assert_eq!(consumer.receive(&patch).outcome, Outcome::Applied);
            assert_eq!(consumer_keys(&consumer), document_keys(document));
        }
    }
}
