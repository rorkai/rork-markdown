//! Checks that the writer reproduces the golden patches in `fixtures/patches` byte for byte.
//!
//! Each case here builds the documents that the fixture's patches describe, in the same order,
//! and compares every patch the writer returns with the committed file. The fixtures were written
//! by hand to show the smallest patch that the format allows, so a writer that matches them
//! places its runs as deep and as late as the specification asks.

use std::fs;
use std::path::Path;

use rork_markdown_core::{Block, Document, Record, RecordKind, RecordPosition, Writer};

fn rec(kind: RecordKind, depth: u16, size: u32, start: u32, end: u32) -> Record {
    Record {
        kind,
        flags: 0,
        depth,
        size,
        start,
        end,
        values: [0; 4],
    }
}

fn with_flags(record: Record, flags: u16) -> Record {
    Record { flags, ..record }
}

fn with_values(record: Record, values: [u32; 4]) -> Record {
    Record { values, ..record }
}

fn block(id: u64, records: &[Record]) -> Block {
    Block {
        id,
        records: records.to_vec(),
    }
}

fn paragraph(start: u32, end: u32) -> [Record; 2] {
    [
        rec(RecordKind::Paragraph, 0, 2, start, end),
        rec(RecordKind::Text, 1, 1, start, end),
    ]
}

/// Runs the documents of one fixture case through a writer.
struct Case {
    name: &'static str,
    writer: Writer,
    document: Document,
    patches: usize,
}

impl Case {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            writer: Writer::new(),
            document: Document::default(),
            patches: 0,
        }
    }

    fn write(&mut self, blocks: Vec<Block>, changed_from: RecordPosition) -> &mut Self {
        self.document.blocks = blocks;
        let patch = self.writer.write(&self.document, changed_from);
        self.expect(patch.as_deref())
    }

    fn plain_text_from(&mut self, offset: u32) -> &mut Self {
        self.document.plain_text_from = Some(offset);
        let changed_from = RecordPosition {
            block: self.document.blocks.len(),
            record: 0,
        };
        let patch = self.writer.write(&self.document, changed_from);
        self.expect(patch.as_deref())
    }

    fn snapshot(&mut self) -> &mut Self {
        let patch = self.writer.snapshot(&self.document.strings);
        self.expect(patch.as_deref())
    }

    fn expect(&mut self, patch: Option<&[u8]>) -> &mut Self {
        self.patches += 1;
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/patches")
            .join(self.name)
            .join(format!("{}.bin", self.patches));
        let expected = fs::read(&file).ok();
        assert!(
            expected.is_some() && patch == expected.as_deref(),
            "patch {} of {} differs from {}",
            self.patches,
            self.name,
            file.display()
        );
        self
    }
}

#[test]
fn a_streaming_paragraph_replaces_only_its_last_segments() {
    Case::new("streaming-paragraph")
        .write(vec![block(1, &paragraph(0, 3))], RecordPosition::START)
        .write(
            vec![block(1, &paragraph(0, 10))],
            RecordPosition {
                block: 0,
                record: 1,
            },
        )
        .write(
            vec![block(
                1,
                &[
                    rec(RecordKind::Paragraph, 0, 4, 0, 19),
                    rec(RecordKind::Text, 1, 1, 0, 13),
                    rec(RecordKind::Strong, 1, 2, 13, 19),
                    rec(RecordKind::Text, 2, 1, 15, 17),
                ],
            )],
            RecordPosition {
                block: 0,
                record: 1,
            },
        );
}

#[test]
fn a_list_that_turns_loose_takes_an_update_and_a_run_at_its_end() {
    let item = |start, end| {
        [
            rec(RecordKind::Item, 1, 3, start, end),
            rec(RecordKind::Paragraph, 2, 2, start + 2, end),
            rec(RecordKind::Text, 3, 1, start + 2, end),
        ]
    };
    let tight = [
        &[rec(RecordKind::List, 0, 7, 0, 7)][..],
        &item(0, 3),
        &item(4, 7),
    ]
    .concat();
    let loose = [
        &[with_flags(rec(RecordKind::List, 0, 10, 0, 13), 2)][..],
        &item(0, 3),
        &item(4, 7),
        &[
            rec(RecordKind::Item, 1, 3, 9, 13),
            rec(RecordKind::Paragraph, 2, 2, 11, 13),
            rec(RecordKind::Text, 3, 1, 12, 13),
        ],
    ]
    .concat();
    let emphasis = [
        &[with_flags(rec(RecordKind::List, 0, 11, 0, 14), 2)][..],
        &item(0, 3),
        &item(4, 7),
        &[
            rec(RecordKind::Item, 1, 4, 9, 14),
            rec(RecordKind::Paragraph, 2, 3, 11, 14),
            rec(RecordKind::Emphasis, 3, 2, 11, 14),
            rec(RecordKind::Text, 4, 1, 12, 13),
        ],
    ]
    .concat();
    Case::new("loose-list")
        .write(vec![block(1, &tight)], RecordPosition::START)
        .write(
            vec![block(1, &loose)],
            RecordPosition {
                block: 0,
                record: 4,
            },
        )
        .write(
            vec![block(1, &emphasis)],
            RecordPosition {
                block: 0,
                record: 7,
            },
        );
}

#[test]
fn a_setext_underline_updates_the_root_and_moves_its_end() {
    let heading = with_values(
        with_flags(rec(RecordKind::Heading, 0, 2, 0, 9), 1),
        [1, 0, 0, 0],
    );
    Case::new("setext-heading")
        .write(vec![block(1, &paragraph(0, 5))], RecordPosition::START)
        .write(
            vec![block(1, &[heading, rec(RecordKind::Text, 1, 1, 0, 5)])],
            RecordPosition::START,
        );
}

#[test]
fn ends_that_no_run_holds_move_in_a_run_of_their_own() {
    let heading = with_values(
        with_flags(rec(RecordKind::Heading, 2, 2, 2, 13), 1),
        [1, 0, 0, 0],
    );
    Case::new("item-grows-before-new-item")
        .write(
            vec![block(
                1,
                &[
                    rec(RecordKind::List, 0, 4, 0, 7),
                    rec(RecordKind::Item, 1, 3, 0, 7),
                    rec(RecordKind::Paragraph, 2, 2, 2, 7),
                    rec(RecordKind::Text, 3, 1, 2, 7),
                ],
            )],
            RecordPosition::START,
        )
        .write(
            vec![block(
                1,
                &[
                    rec(RecordKind::List, 0, 7, 0, 20),
                    rec(RecordKind::Item, 1, 3, 0, 13),
                    heading,
                    rec(RecordKind::Text, 3, 1, 2, 7),
                    rec(RecordKind::Item, 1, 3, 14, 20),
                    rec(RecordKind::Paragraph, 2, 2, 16, 20),
                    rec(RecordKind::Text, 3, 1, 16, 20),
                ],
            )],
            RecordPosition {
                block: 0,
                record: 2,
            },
        );
}

#[test]
fn records_reference_their_strings_in_the_pool() {
    let mut case = Case::new("strings");
    let strings = &mut case.document.strings;
    let destination = strings.intern("https://example.com");
    let title = strings.intern("Docs");
    let entity = strings.intern("&");
    let info = strings.intern("rust");
    case.write(
        vec![
            block(
                1,
                &[
                    rec(RecordKind::Paragraph, 0, 9, 0, 51),
                    rec(RecordKind::Text, 1, 1, 0, 4),
                    with_values(
                        rec(RecordKind::Link, 1, 2, 4, 38),
                        [destination, title, 0, 0],
                    ),
                    rec(RecordKind::Text, 2, 1, 5, 9),
                    rec(RecordKind::Text, 1, 1, 38, 39),
                    with_values(rec(RecordKind::Replaced, 1, 1, 39, 44), [entity, 0, 0, 0]),
                    rec(RecordKind::Text, 1, 1, 44, 45),
                    rec(RecordKind::CodeSpan, 1, 2, 45, 51),
                    rec(RecordKind::Text, 2, 1, 46, 50),
                ],
            ),
            block(
                2,
                &[
                    with_values(
                        with_flags(rec(RecordKind::Code, 0, 2, 53, 75), 1),
                        [info, 0, 0, 0],
                    ),
                    rec(RecordKind::Text, 1, 1, 61, 72),
                ],
            ),
        ],
        RecordPosition::START,
    );
}

#[test]
fn line_endings_and_partly_stripped_tabs_keep_their_segments() {
    let mut case = Case::new("line-breaks");
    let line_ending = case.document.strings.intern("\n");
    let hard_break = |start, end| {
        with_values(
            rec(RecordKind::Replaced, 2, 1, start, end),
            [line_ending, 0, 0, 0],
        )
    };
    case.write(
        vec![block(
            1,
            &[
                rec(RecordKind::Quote, 0, 8, 0, 32),
                rec(RecordKind::Paragraph, 1, 7, 2, 32),
                rec(RecordKind::Text, 2, 1, 2, 7),
                rec(RecordKind::Text, 2, 1, 11, 14),
                hard_break(16, 18),
                rec(RecordKind::Text, 2, 1, 20, 25),
                hard_break(26, 28),
                rec(RecordKind::Text, 2, 1, 28, 32),
            ],
        )],
        RecordPosition::START,
    );

    let mut case = Case::new("code-lines");
    let kept_columns = case.document.strings.intern("  ");
    let code = |second_line_end| {
        block(
            1,
            &[
                rec(RecordKind::Code, 0, 3, 0, second_line_end),
                rec(RecordKind::Text, 1, 1, 4, 9),
                rec(RecordKind::Text, 1, 1, 13, second_line_end),
            ],
        )
    };
    case.write(vec![code(15)], RecordPosition::START)
        .write(
            vec![code(17)],
            RecordPosition {
                block: 0,
                record: 2,
            },
        )
        .write(
            vec![
                code(17),
                block(
                    2,
                    &[
                        rec(RecordKind::List, 0, 5, 18, 33),
                        rec(RecordKind::Item, 1, 4, 18, 33),
                        with_flags(rec(RecordKind::Code, 2, 3, 20, 33), 1),
                        with_values(
                            rec(RecordKind::Replaced, 3, 1, 25, 26),
                            [kept_columns, 0, 0, 0],
                        ),
                        rec(RecordKind::Text, 3, 1, 26, 28),
                    ],
                ),
            ],
            RecordPosition {
                block: 1,
                record: 0,
            },
        );
}

#[test]
fn a_formula_that_closes_takes_an_update_of_its_flags() {
    let mut case = Case::new("streaming-formulas");
    let isolate = case.document.strings.intern("\u{2066}");
    let pop = case.document.strings.intern("\u{2069}");
    let inline_math = |size, end, flags| {
        with_flags(
            with_values(rec(RecordKind::InlineMath, 1, size, 4, end), [1, 0, 0, 0]),
            flags,
        )
    };
    let closed = [
        rec(RecordKind::Paragraph, 0, 7, 0, 11),
        rec(RecordKind::Text, 1, 1, 0, 4),
        inline_math(4, 7, 0),
        with_values(rec(RecordKind::Replaced, 2, 1, 4, 5), [isolate, 0, 0, 0]),
        rec(RecordKind::Text, 2, 1, 5, 6),
        with_values(rec(RecordKind::Replaced, 2, 1, 6, 7), [pop, 0, 0, 0]),
        rec(RecordKind::Text, 1, 1, 7, 11),
    ];
    let math = |end, flags, text_end| {
        block(
            2,
            &[
                with_flags(
                    with_values(rec(RecordKind::Math, 0, 2, 13, end), [2, 0, 0, 0]),
                    flags,
                ),
                rec(RecordKind::Text, 1, 1, 16, text_end),
            ],
        )
    };
    case.write(
        vec![block(
            1,
            &[
                rec(RecordKind::Paragraph, 0, 4, 0, 6),
                rec(RecordKind::Text, 1, 1, 0, 4),
                inline_math(2, 6, 2),
                rec(RecordKind::Text, 2, 1, 4, 6),
            ],
        )],
        RecordPosition::START,
    )
    .write(
        vec![block(1, &closed), math(19, 1, 19)],
        RecordPosition {
            block: 0,
            record: 2,
        },
    )
    .write(
        vec![block(1, &closed), math(22, 0, 20)],
        RecordPosition {
            block: 1,
            record: 0,
        },
    );
}

#[test]
fn blocks_go_in_after_the_block_before_them() {
    let heading = |level| {
        [
            with_values(rec(RecordKind::Heading, 0, 2, 7, 14), [level, 0, 0, 0]),
            rec(RecordKind::Text, 1, 1, 9, 14),
        ]
    };
    Case::new("insert-and-remove")
        .write(vec![block(1, &paragraph(16, 21))], RecordPosition::START)
        .write(
            vec![block(2, &heading(1)), block(1, &paragraph(16, 21))],
            RecordPosition::START,
        )
        .write(
            vec![
                block(3, &paragraph(0, 5)),
                block(2, &heading(1)),
                block(1, &paragraph(16, 21)),
            ],
            RecordPosition::START,
        )
        .write(
            vec![block(3, &paragraph(0, 5)), block(1, &paragraph(16, 21))],
            RecordPosition {
                block: 1,
                record: 0,
            },
        )
        .write(
            vec![
                block(3, &paragraph(0, 5)),
                block(4, &heading(2)),
                block(1, &paragraph(16, 21)),
            ],
            RecordPosition {
                block: 1,
                record: 0,
            },
        );

    Case::new("thematic-break-and-html").write(
        vec![
            block(
                1,
                &[
                    rec(RecordKind::Paragraph, 0, 8, 0, 26),
                    rec(RecordKind::Text, 1, 1, 0, 6),
                    rec(RecordKind::InlineHtml, 1, 2, 6, 11),
                    rec(RecordKind::Text, 2, 1, 6, 11),
                    rec(RecordKind::Text, 1, 1, 11, 16),
                    rec(RecordKind::InlineHtml, 1, 2, 16, 22),
                    rec(RecordKind::Text, 2, 1, 16, 22),
                    rec(RecordKind::Text, 1, 1, 22, 26),
                ],
            ),
            block(2, &[rec(RecordKind::ThematicBreak, 0, 1, 28, 31)]),
            block(
                3,
                &[
                    rec(RecordKind::Html, 0, 4, 33, 49),
                    rec(RecordKind::Text, 1, 1, 33, 39),
                    rec(RecordKind::Text, 1, 1, 39, 42),
                    rec(RecordKind::Text, 1, 1, 42, 49),
                ],
            ),
        ],
        RecordPosition::START,
    );
}

#[test]
fn plain_text_from_here_ends_a_patch_and_a_snapshot() {
    Case::new("plain-text-from-here")
        .write(vec![block(1, &paragraph(0, 4))], RecordPosition::START)
        .plain_text_from(6)
        .snapshot();
}
