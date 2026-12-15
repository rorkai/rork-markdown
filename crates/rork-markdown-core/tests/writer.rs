//! Checks the revisions, snapshots and diagnostics around the patches that a writer returns, and
//! the operations it picks where a larger patch would apply just as well.

use std::ops::Range;

use rork_markdown_core::{Block, Document, Record, RecordKind, RecordPosition, Writer};
use rork_markdown_oracle::{Consumer, Operation, Outcome};

fn paragraph(id: u64, start: u32, end: u32) -> Block {
    let record = |kind, depth, size| Record {
        kind,
        flags: 0,
        depth,
        size,
        start,
        end,
        values: [0; 4],
    };
    Block {
        id,
        records: vec![
            record(RecordKind::Paragraph, 0, 2),
            record(RecordKind::Text, 1, 1),
        ],
    }
}

fn diagnostics(consumer: &mut Consumer, patch: &[u8]) -> (bool, Vec<[u32; 4]>) {
    let delivery = consumer.receive(patch);
    assert_eq!(delivery.outcome, Outcome::Applied);
    let entries = delivery
        .diagnostics
        .iter()
        .map(|entry| [entry.code, entry.value, entry.start, entry.end])
        .collect();
    (delivery.replaced_input, entries)
}

#[test]
fn replaced_input_goes_out_once_with_the_next_patch() {
    let mut writer = Writer::new();
    let mut consumer = Consumer::new();
    let mut document = Document::default();
    consumer.append("a\u{FFFD}\u{FFFD}b");
    writer.note_replaced_input(1..2);
    writer.note_replaced_input(2..3);
    writer.note_replaced_input(3..3);
    assert!(writer.write(&document, RecordPosition::START).is_none());
    assert_eq!(writer.revision(), 0);

    document.blocks = vec![paragraph(1, 0, 4)];
    let patch = writer
        .write(&document, RecordPosition::START)
        .expect("a block appeared");
    assert_eq!(
        diagnostics(&mut consumer, &patch),
        (true, vec![[1, 0, 1, 3]])
    );

    consumer.append(" c");
    document.blocks = vec![paragraph(1, 0, 6)];
    let patch = writer
        .write(
            &document,
            RecordPosition {
                block: 0,
                record: 1,
            },
        )
        .expect("the paragraph grew");
    assert_eq!(diagnostics(&mut consumer, &patch), (false, Vec::new()));

    let snapshot = writer
        .snapshot(&document.strings)
        .expect("the first snapshot");
    assert_eq!(diagnostics(&mut consumer, &snapshot), (true, Vec::new()));
    assert!(writer.snapshot(&document.strings).is_none());
    assert_eq!(writer.revision(), 2);

    writer.note_replaced_input(5..6);
    writer.reset(2);
    consumer.reset(2, "a\u{FFFD}\u{FFFD}b c");
    let patch = writer.replace(&document);
    assert_eq!(diagnostics(&mut consumer, &patch), (false, Vec::new()));
    assert_eq!((writer.generation(), writer.revision()), (2, 1));
}

#[test]
fn text_that_resolves_into_an_empty_link_changes_through_an_update() {
    let mut writer = Writer::new();
    let mut consumer = Consumer::new();
    let mut document = Document::default();
    consumer.append("[][a]");
    document.blocks = vec![paragraph(1, 0, 5)];
    let patch = writer
        .write(&document, RecordPosition::START)
        .expect("a block appeared");
    assert_eq!(consumer.receive(&patch).outcome, Outcome::Applied);

    let destination = document.strings.intern("https://example.com");
    let link = &mut document.blocks[0].records[1];
    link.kind = RecordKind::Link;
    link.values = [destination, 0, 0, 0];
    let patch = writer
        .write(
            &document,
            RecordPosition {
                block: 0,
                record: 1,
            },
        )
        .expect("the text became a link");
    let operations = rork_markdown_oracle::operations(&patch).expect("a well-formed patch");
    assert!(
        matches!(
            operations.as_slice(),
            [Operation::Update { index: 1, kind, .. }] if *kind == u16::from(RecordKind::Link)
        ),
        "{operations:?}"
    );
    assert_eq!(consumer.receive(&patch).outcome, Outcome::Applied);
}

/// Returns the number of records that each Replace in a patch sends.
fn sent_records(patch: &[u8]) -> Vec<usize> {
    rork_markdown_oracle::operations(patch)
        .unwrap_or_default()
        .iter()
        .filter_map(|operation| match operation {
            Operation::Replace { records, .. } => Some(records.len()),
            _ => None,
        })
        .collect()
}

/// Returns a paragraph one level inside a quote, over `range`, with a one-character text segment
/// at each offset in `texts` and a link around each segment whose offset `linked` holds.
fn quoted_paragraph(
    range: Range<u32>,
    texts: impl IntoIterator<Item = u32>,
    linked: &[u32],
    destination: u32,
) -> Vec<Record> {
    let record = |kind, depth, size, start| Record {
        kind,
        flags: 0,
        depth,
        size,
        start,
        end: start + 1,
        values: [0; 4],
    };
    let mut records = vec![Record {
        end: range.end,
        ..record(RecordKind::Paragraph, 1, 1, range.start)
    }];
    for offset in texts {
        let text = record(RecordKind::Text, 2, 1, offset);
        if linked.contains(&offset) {
            records.push(Record {
                values: [destination, 0, 0, 0],
                ..record(RecordKind::Link, 2, 2, offset)
            });
            records.push(Record { depth: 3, ..text });
        } else {
            records.push(text);
        }
    }
    records[0].size = u32::try_from(records.len()).unwrap_or_default();
    records
}

/// Returns a quote that holds `paragraphs` and spans `end` characters.
fn quote(paragraphs: Vec<Vec<Record>>, end: u32) -> Document {
    let mut records = vec![Record {
        kind: RecordKind::Quote,
        flags: 0,
        depth: 0,
        size: 1,
        start: 0,
        end,
        values: [0; 4],
    }];
    records.extend(paragraphs.into_iter().flatten());
    records[0].size = u32::try_from(records.len()).unwrap_or_default();
    Document {
        blocks: vec![Block { id: 1, records }],
        ..Document::default()
    }
}

#[test]
fn the_cap_merges_the_runs_that_resend_the_fewest_records() {
    let document = |changed: bool| {
        let mut paragraphs: Vec<Vec<Record>> = (0..7)
            .map(|paragraph_index| {
                let start = paragraph_index * 40;
                let texts = if changed { 0..0 } else { start..start + 30 };
                quoted_paragraph(start..start + 30, texts, &[], 0)
            })
            .collect();
        let linked: &[u32] = if changed { &[280, 291] } else { &[] };
        paragraphs.push(quoted_paragraph(280..292, 280..292, linked, 0));
        quote(paragraphs, 292)
    };
    let mut writer = Writer::new();
    let mut consumer = Consumer::new();
    consumer.append(&"x".repeat(292));
    for changed in [false, true] {
        let patch = writer
            .write(&document(changed), RecordPosition::START)
            .expect("the quote changed");
        assert_eq!(consumer.receive(&patch).outcome, Outcome::Applied);
        if changed {
            let sent = sent_records(&patch);
            assert_eq!((sent.len(), sent.iter().sum::<usize>()), (8, 6), "{sent:?}");
        }
    }
}

#[test]
fn the_cap_does_not_count_records_that_a_merge_holds_already() {
    let document = |changed: bool| {
        let first: Vec<u32> = if changed {
            vec![30, 31]
        } else {
            (0..32).collect()
        };
        let links: Vec<u32> = (0..7).map(|link| 50 + link * 11).collect();
        let linked = |offsets: &[u32]| {
            if changed {
                offsets.to_vec()
            } else {
                Vec::new()
            }
        };
        quote(
            vec![
                quoted_paragraph(0..32, first, &linked(&[31]), 0),
                quoted_paragraph(40..42, 40..42, &linked(&[41]), 0),
                quoted_paragraph(50..117, 50..117, &linked(&links), 0),
            ],
            117,
        )
    };
    let mut writer = Writer::new();
    let mut consumer = Consumer::new();
    consumer.append(&"x".repeat(117));
    for changed in [false, true] {
        let patch = writer
            .write(&document(changed), RecordPosition::START)
            .expect("the quote changed");
        assert_eq!(consumer.receive(&patch).outcome, Outcome::Applied);
        if changed {
            let sent = sent_records(&patch);
            assert_eq!(
                (sent.len(), sent.iter().sum::<usize>()),
                (8, 22),
                "{sent:?}"
            );
        }
    }
}

#[test]
fn changes_on_either_side_of_unchanged_text_keep_their_own_runs() {
    let mut writer = Writer::new();
    let mut consumer = Consumer::new();
    consumer.append(&"x".repeat(12));
    let mut document = quote(vec![quoted_paragraph(0..12, 0..12, &[], 0)], 12);
    let patch = writer
        .write(&document, RecordPosition::START)
        .expect("a block appeared");
    assert_eq!(consumer.receive(&patch).outcome, Outcome::Applied);

    let destination = document.strings.intern("https://example.com");
    document.blocks = quote(
        vec![quoted_paragraph(0..12, 0..12, &[0, 11], destination)],
        12,
    )
    .blocks;
    let patch = writer
        .write(&document, RecordPosition::START)
        .expect("two segments became links");
    assert_eq!(consumer.receive(&patch).outcome, Outcome::Applied);
    assert_eq!(sent_records(&patch), [2, 2]);
}

#[test]
fn an_empty_block_goes_in_before_a_block_at_the_same_start() {
    let mut writer = Writer::new();
    let mut consumer = Consumer::new();
    consumer.append(&"x".repeat(10));
    let mut document = Document {
        blocks: vec![paragraph(1, 0, 10)],
        ..Document::default()
    };
    let patch = writer
        .write(&document, RecordPosition::START)
        .expect("a block appeared");
    assert_eq!(consumer.receive(&patch).outcome, Outcome::Applied);

    document.blocks.insert(0, paragraph(2, 0, 0));
    let patch = writer
        .write(&document, RecordPosition::START)
        .expect("an empty block appeared");
    let operations = rork_markdown_oracle::operations(&patch).expect("a well-formed patch");
    assert!(
        matches!(
            operations.as_slice(),
            [Operation::Insert {
                block: 2,
                after: 0,
                ..
            }]
        ),
        "{operations:?}"
    );
    assert_eq!(consumer.receive(&patch).outcome, Outcome::Applied);
}

#[test]
fn an_empty_child_comes_and_goes_without_its_unchanged_sibling() {
    let mut writer = Writer::new();
    let mut consumer = Consumer::new();
    consumer.append(&"x".repeat(12));
    let document = |empty: bool| {
        let mut paragraphs = vec![quoted_paragraph(0..12, 0..12, &[], 0)];
        if empty {
            paragraphs.insert(0, quoted_paragraph(0..0, 0..0, &[], 0));
        }
        quote(paragraphs, 12)
    };
    for (empty, expected) in [(false, None), (true, Some((0, 1))), (false, Some((1, 0)))] {
        let patch = writer
            .write(&document(empty), RecordPosition::START)
            .expect("the quote changed");
        assert_eq!(consumer.receive(&patch).outcome, Outcome::Applied);
        if let Some(expected) = expected {
            let operations = rork_markdown_oracle::operations(&patch).expect("a well-formed patch");
            let replaces: Vec<(u32, usize)> = operations
                .iter()
                .filter_map(|operation| match operation {
                    Operation::Replace {
                        removed, records, ..
                    } => Some((*removed, records.len())),
                    _ => None,
                })
                .collect();
            assert_eq!(replaces, [expected], "{operations:?}");
        }
    }
}

#[test]
fn string_ids_survive_the_start_of_indexing() {
    let mut strings = Document::default().strings;
    let entries = ["a", "b", "c", "d", "e", "f"];
    for (id, entry) in (1..).zip(entries) {
        assert_eq!(strings.intern(entry), id);
        assert_eq!(strings.intern(""), 0);
        for (known, previous) in (1..=id).zip(entries) {
            assert_eq!(strings.intern(previous), known);
            assert_eq!(strings.get(known), Some(previous));
        }
    }
}
