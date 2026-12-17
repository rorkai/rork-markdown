use std::fmt::Write as _;

use crate::builder::{PatchBuilder, Rec, overwrite, rec};
use crate::consumer::{Consumer, Outcome};
use crate::format::{
    CODE, CODE_SPAN, DIAGNOSTIC_REPLACED_INPUT, EMPHASIS, FLAG_REPLACED_INPUT, HEADING, HTML,
    INLINE_HTML, INLINE_MATH, ITEM, LINK, LIST, MATH, OP_INSERT, PARAGRAPH, QUOTE, REPLACED,
    STRONG, TEXT, THEMATIC_BREAK,
};
use crate::text::{quote, unquote};

/// One file of a fixture case, with its path relative to `fixtures/patches`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixtureFile {
    /// The path, such as `loose-list/2.bin`.
    pub path: String,
    /// The contents of the file.
    pub bytes: Vec<u8>,
}

enum Step {
    Append(String),
    Reset(u64, String),
    Patch(Vec<u8>, &'static str),
    NoSnapshot,
}

struct Case {
    name: &'static str,
    steps: Vec<Step>,
}

impl Case {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            steps: Vec::new(),
        }
    }

    fn append(&mut self, text: &str) -> &mut Self {
        self.steps.push(Step::Append(text.to_owned()));
        self
    }

    fn reset(&mut self, generation: u64, text: &str) -> &mut Self {
        self.steps.push(Step::Reset(generation, text.to_owned()));
        self
    }

    fn no_snapshot(&mut self) -> &mut Self {
        self.steps.push(Step::NoSnapshot);
        self
    }

    fn patch(&mut self, patch: &PatchBuilder, expected: &'static str) -> &mut Self {
        self.bytes(patch.build(), expected)
    }

    fn bytes(&mut self, bytes: Vec<u8>, expected: &'static str) -> &mut Self {
        self.steps.push(Step::Patch(bytes, expected));
        self
    }

    fn files(&self) -> Result<Vec<FixtureFile>, String> {
        let mut input = String::new();
        let mut patches = Vec::new();
        let mut expected = Vec::new();
        for step in &self.steps {
            match step {
                Step::Append(text) => {
                    let _ = writeln!(input, "append {}", quote(text));
                }
                Step::Reset(generation, text) => {
                    let _ = writeln!(input, "reset {generation} {}", quote(text));
                }
                Step::Patch(bytes, outcome) => {
                    let name = format!("{}.bin", patches.len() + 1);
                    let _ = writeln!(input, "patch {name}");
                    patches.push((name, bytes.clone()));
                    expected.push(*outcome);
                }
                Step::NoSnapshot => input.push_str("no-snapshot\n"),
            }
        }
        let (transcript, outcomes) = run(&input, |name| {
            patches
                .iter()
                .find(|(file, _)| file == name)
                .map(|(_, bytes)| bytes.clone())
        })?;
        for (index, (outcome, wanted)) in outcomes.iter().zip(&expected).enumerate() {
            if outcome != wanted {
                return Err(format!(
                    "{}: patch {} gave `{outcome}` instead of `{wanted}`",
                    self.name,
                    index + 1
                ));
            }
        }
        let mut files = vec![FixtureFile {
            path: format!("{}/input.txt", self.name),
            bytes: input.into_bytes(),
        }];
        files.extend(patches.into_iter().map(|(name, bytes)| FixtureFile {
            path: format!("{}/{name}", self.name),
            bytes,
        }));
        files.push(FixtureFile {
            path: format!("{}/expected.txt", self.name),
            bytes: transcript.into_bytes(),
        });
        Ok(files)
    }
}

/// Runs the steps of a case and returns its transcript.
///
/// # Errors
///
/// Returns a message when a step cannot be read or names a patch that `patch` cannot find.
pub fn replay(input: &str, patch: impl FnMut(&str) -> Option<Vec<u8>>) -> Result<String, String> {
    run(input, patch).map(|(transcript, _)| transcript)
}

fn run(
    input: &str,
    mut patch: impl FnMut(&str) -> Option<Vec<u8>>,
) -> Result<(String, Vec<String>), String> {
    let mut consumer = Consumer::new();
    let mut transcript = String::new();
    let mut outcomes = Vec::new();
    for line in input.lines() {
        let _ = writeln!(transcript, "> {line}");
        let unreadable = || format!("cannot read the step `{line}`");
        if let Some(rest) = line.strip_prefix("append ") {
            let (text, tail) = unquote(rest).ok_or_else(unreadable)?;
            if !tail.is_empty() {
                return Err(unreadable());
            }
            consumer.append(&text);
        } else if let Some(rest) = line.strip_prefix("reset ") {
            let (generation, quoted) = rest.split_once(' ').ok_or_else(unreadable)?;
            let generation = generation.parse().map_err(|_| unreadable())?;
            let (text, tail) = unquote(quoted).ok_or_else(unreadable)?;
            if !tail.is_empty() {
                return Err(unreadable());
            }
            consumer.reset(generation, &text);
            transcript.push_str(&consumer.model());
        } else if line == "no-snapshot" {
            if consumer.no_snapshot() {
                transcript.push_str("plain text\n");
            }
            transcript.push_str(&consumer.model());
        } else if let Some(name) = line.strip_prefix("patch ") {
            let bytes = patch(name).ok_or_else(|| format!("cannot find the patch {name}"))?;
            let delivery = consumer.receive(&bytes);
            let outcome = delivery.outcome.line();
            let _ = writeln!(transcript, "{outcome}");
            outcomes.push(outcome);
            if delivery.requests_snapshot {
                transcript.push_str("request snapshot\n");
            }
            if delivery.shows_plain_text {
                transcript.push_str("plain text\n");
            }
            if delivery.outcome == Outcome::Applied {
                if delivery.replaced_input {
                    transcript.push_str("replaced-input\n");
                }
                for diagnostic in &delivery.diagnostics {
                    if diagnostic.code == DIAGNOSTIC_REPLACED_INPUT {
                        let _ = writeln!(
                            transcript,
                            "diagnostic replaced-input {}..{} value={}",
                            diagnostic.start, diagnostic.end, diagnostic.value
                        );
                    }
                }
            }
            transcript.push_str(&consumer.model());
        } else {
            return Err(unreadable());
        }
    }
    Ok((transcript, outcomes))
}

/// Returns every file of every fixture case.
///
/// # Errors
///
/// Returns a message when a patch of a case gives a different outcome than the case expects.
pub fn fixture_files() -> Result<Vec<FixtureFile>, String> {
    let mut cases = golden_cases();
    cases.extend(malformed_cases());
    let mut files = Vec::new();
    for case in cases {
        files.extend(case.files()?);
    }
    Ok(files)
}

fn paragraph(start: u32, end: u32) -> [Rec; 2] {
    [
        rec(PARAGRAPH, 0, 2, start, end),
        rec(TEXT, 1, 1, start, end),
    ]
}

fn patch(base: u64, new: u64) -> PatchBuilder {
    PatchBuilder::new(1, base, new)
}

fn with(mut builder: PatchBuilder, build: impl FnOnce(&mut PatchBuilder)) -> PatchBuilder {
    build(&mut builder);
    builder
}

fn golden_cases() -> Vec<Case> {
    vec![
        insert_and_remove(),
        streaming_paragraph(),
        loose_list(),
        setext_heading(),
        snapshot_replaces_the_model(),
        plain_text_from_here(),
        unknown_section_and_kind(),
        strings(),
        thematic_break_and_html(),
        line_breaks(),
        code_lines(),
        streaming_formulas(),
        item_grows_before_new_item(),
        generations(),
        revision_gap(),
        rejection_recovery(),
        damaged_snapshot(),
        diagnostics(),
        atomic_patch(),
    ]
}

fn insert_and_remove() -> Case {
    let heading = |id| {
        [
            rec(HEADING, 0, 2, 7, 14).values([id, 0, 0, 0]),
            rec(TEXT, 1, 1, 9, 14),
        ]
    };
    let mut case = Case::new("insert-and-remove");
    case.append("Intro\n\n# Title\n\nHello\n")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(16, 21));
            }),
            "applied",
        )
        .patch(
            &with(patch(1, 2), |p| {
                p.insert(2, 0, &heading(1));
            }),
            "applied",
        )
        .patch(
            &with(patch(2, 3), |p| {
                p.insert(3, 0, &paragraph(0, 5));
            }),
            "applied",
        )
        .patch(
            &with(patch(3, 4), |p| {
                p.remove(2);
            }),
            "applied",
        )
        .patch(
            &with(patch(4, 5), |p| {
                p.insert(4, 3, &heading(2));
            }),
            "applied",
        );
    case
}

fn streaming_paragraph() -> Case {
    let mut case = Case::new("streaming-paragraph");
    case.append("Hel")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 3));
            }),
            "applied",
        )
        .append("lo, wor")
        .patch(
            &with(patch(1, 2), |p| {
                p.replace(1, 1, 1, &[rec(TEXT, 1, 1, 0, 10)], &[[0, 2, 10]]);
            }),
            "applied",
        )
        .append("ld **ok**")
        .patch(
            &with(patch(2, 3), |p| {
                p.replace(
                    1,
                    1,
                    1,
                    &[
                        rec(TEXT, 1, 1, 0, 13),
                        rec(STRONG, 1, 2, 13, 19),
                        rec(TEXT, 2, 1, 15, 17),
                    ],
                    &[[0, 4, 19]],
                );
            }),
            "applied",
        );
    case
}

fn tight_list() -> [Rec; 7] {
    [
        rec(LIST, 0, 7, 0, 7),
        rec(ITEM, 1, 3, 0, 3),
        rec(PARAGRAPH, 2, 2, 2, 3),
        rec(TEXT, 3, 1, 2, 3),
        rec(ITEM, 1, 3, 4, 7),
        rec(PARAGRAPH, 2, 2, 6, 7),
        rec(TEXT, 3, 1, 6, 7),
    ]
}

fn loose_list() -> Case {
    let mut case = Case::new("loose-list");
    case.append("- a\n- b\n")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(1, 0, &tight_list());
            }),
            "applied",
        )
        .append("\n- *c")
        .patch(
            &with(patch(1, 2), |p| {
                p.update(1, 0, rec(LIST, 0, 0, 0, 0).flags(2));
                p.replace(
                    1,
                    7,
                    0,
                    &[
                        rec(ITEM, 1, 3, 9, 13),
                        rec(PARAGRAPH, 2, 2, 11, 13),
                        rec(TEXT, 3, 1, 12, 13),
                    ],
                    &[[0, 10, 13]],
                );
            }),
            "applied",
        )
        .append("*\n")
        .patch(
            &with(patch(2, 3), |p| {
                p.replace(
                    1,
                    9,
                    1,
                    &[rec(EMPHASIS, 3, 2, 11, 14), rec(TEXT, 4, 1, 12, 13)],
                    &[[0, 11, 14], [7, 4, 14], [8, 3, 14]],
                );
            }),
            "applied",
        );
    case
}

fn setext_heading() -> Case {
    let mut case = Case::new("setext-heading");
    case.append("Title")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 5));
            }),
            "applied",
        )
        .append("\n===")
        .patch(
            &with(patch(1, 2), |p| {
                p.update(1, 0, rec(HEADING, 0, 0, 0, 0).flags(1).values([1, 0, 0, 0]));
                p.replace(1, 2, 0, &[], &[[0, 2, 9]]);
            }),
            "applied",
        );
    case
}

fn snapshot_replaces_the_model() -> Case {
    let mut snapshot = PatchBuilder::snapshot(1, 2);
    snapshot.insert(1, 0, &paragraph(0, 3)).insert(
        2,
        1,
        &[
            rec(HEADING, 0, 2, 5, 8).values([2, 0, 0, 0]),
            rec(TEXT, 1, 1, 5, 8),
        ],
    );
    let mut case = Case::new("snapshot-replaces-the-model");
    case.append("One\n\nTwo\n")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 3));
            }),
            "applied",
        )
        .patch(
            &with(patch(1, 2), |p| {
                p.insert(2, 1, &paragraph(5, 8));
            }),
            "applied",
        )
        .patch(&snapshot, "applied")
        .patch(
            &with(patch(2, 3), |p| {
                p.remove(1);
            }),
            "applied",
        )
        .patch(&snapshot, "dropped older-revision");
    case
}

fn plain_text_from_here() -> Case {
    let mut snapshot = PatchBuilder::snapshot(1, 2);
    snapshot.insert(1, 0, &paragraph(0, 4)).plain_text(6);
    let mut case = Case::new("plain-text-from-here");
    case.append("Para\n\ntail")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 4));
            }),
            "applied",
        )
        .patch(
            &with(patch(1, 2), |p| {
                p.plain_text(6);
            }),
            "applied",
        )
        .append(" that the platform shows as it is")
        .patch(&snapshot, "applied");
    case
}

fn unknown_section_and_kind() -> Case {
    let mut builder = patch(0, 1);
    builder.minor = 7;
    builder.flags = 1 << 5;
    builder
        .insert(
            1,
            0,
            &[
                rec(PARAGRAPH, 0, 4, 0, 11),
                rec(TEXT, 1, 1, 0, 6),
                rec(200, 1, 2, 6, 11).flags(3).values([9, 9, 9, 9]),
                rec(TEXT, 2, 1, 6, 11),
            ],
        )
        .diagnostic(77, 5, 0, 1)
        .section(9, &[1, 2, 3]);
    let mut case = Case::new("unknown-section-and-kind");
    case.append("Hello world").patch(&builder, "applied");
    case
}

fn strings() -> Case {
    let mut builder = patch(0, 1);
    let destination = builder.string("https://example.com");
    let title = builder.string("Docs");
    let entity = builder.string("&");
    let info = builder.string("rust");
    builder
        .insert(
            1,
            0,
            &[
                rec(PARAGRAPH, 0, 9, 0, 51),
                rec(TEXT, 1, 1, 0, 4),
                rec(LINK, 1, 2, 4, 38).values([destination[0], destination[1], title[0], title[1]]),
                rec(TEXT, 2, 1, 5, 9),
                rec(TEXT, 1, 1, 38, 39),
                rec(REPLACED, 1, 1, 39, 44).values([entity[0], entity[1], 0, 0]),
                rec(TEXT, 1, 1, 44, 45),
                rec(CODE_SPAN, 1, 2, 45, 51),
                rec(TEXT, 2, 1, 46, 50),
            ],
        )
        .insert(
            2,
            1,
            &[
                rec(CODE, 0, 2, 53, 75)
                    .flags(1)
                    .values([info[0], info[1], 0, 0]),
                rec(TEXT, 1, 1, 61, 72),
            ],
        );
    let mut case = Case::new("strings");
    case.append(
        "See [docs](https://example.com \"Docs\") &amp; `code`\n\n```rust\nlet x = 1;\n```\n",
    )
    .patch(&builder, "applied");
    case
}

fn thematic_break_and_html() -> Case {
    let mut case = Case::new("thematic-break-and-html");
    case.append("Press <kbd>Enter</kbd> now\n\n---\n\n<div>\nhi\n</div>\n")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(
                    1,
                    0,
                    &[
                        rec(PARAGRAPH, 0, 8, 0, 26),
                        rec(TEXT, 1, 1, 0, 6),
                        rec(INLINE_HTML, 1, 2, 6, 11),
                        rec(TEXT, 2, 1, 6, 11),
                        rec(TEXT, 1, 1, 11, 16),
                        rec(INLINE_HTML, 1, 2, 16, 22),
                        rec(TEXT, 2, 1, 16, 22),
                        rec(TEXT, 1, 1, 22, 26),
                    ],
                )
                .insert(2, 1, &[rec(THEMATIC_BREAK, 0, 1, 28, 31)])
                .insert(
                    3,
                    2,
                    &[
                        rec(HTML, 0, 4, 33, 49),
                        rec(TEXT, 1, 1, 33, 39),
                        rec(TEXT, 1, 1, 39, 42),
                        rec(TEXT, 1, 1, 42, 49),
                    ],
                );
            }),
            "applied",
        );
    case
}

fn line_breaks() -> Case {
    let mut builder = patch(0, 1);
    let line_ending = builder.string("\n");
    let hard_break =
        |start, end| rec(REPLACED, 2, 1, start, end).values([line_ending[0], line_ending[1], 0, 0]);
    builder.insert(
        1,
        0,
        &[
            rec(QUOTE, 0, 8, 0, 32),
            rec(PARAGRAPH, 1, 7, 2, 32),
            rec(TEXT, 2, 1, 2, 7),
            rec(TEXT, 2, 1, 11, 14),
            hard_break(16, 18),
            rec(TEXT, 2, 1, 20, 25),
            hard_break(26, 28),
            rec(TEXT, 2, 1, 28, 32),
        ],
    );
    let mut case = Case::new("line-breaks");
    case.append("> one\r\n>   two  \r\n> three\\\r\nfour\n")
        .patch(&builder, "applied");
    case
}

fn code_lines() -> Case {
    let mut list = patch(2, 3);
    let kept_columns = list.string("  ");
    list.insert(
        2,
        1,
        &[
            rec(LIST, 0, 5, 18, 33),
            rec(ITEM, 1, 4, 18, 33),
            rec(CODE, 2, 3, 20, 33).flags(1),
            rec(REPLACED, 3, 1, 25, 26).values([kept_columns[0], kept_columns[1], 0, 0]),
            rec(TEXT, 3, 1, 26, 28),
        ],
    );
    let mut case = Case::new("code-lines");
    case.append("    one\r\n    tw")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(
                    1,
                    0,
                    &[
                        rec(CODE, 0, 3, 0, 15),
                        rec(TEXT, 1, 1, 4, 9),
                        rec(TEXT, 1, 1, 13, 15),
                    ],
                );
            }),
            "applied",
        )
        .append("o\n")
        .patch(
            &with(patch(1, 2), |p| {
                p.replace(1, 2, 1, &[rec(TEXT, 1, 1, 13, 17)], &[[0, 3, 17]]);
            }),
            "applied",
        )
        .append("\n- ```\n \tx\n  ```\n")
        .patch(&list, "applied");
    case
}

fn streaming_formulas() -> Case {
    let mut closes = patch(1, 2);
    let isolate = closes.string("\u{2066}");
    let pop = closes.string("\u{2069}");
    closes
        .update(1, 2, rec(INLINE_MATH, 0, 0, 0, 0).values([1, 0, 0, 0]))
        .replace(
            1,
            3,
            1,
            &[
                rec(REPLACED, 2, 1, 4, 5).values([isolate[0], isolate[1], 0, 0]),
                rec(TEXT, 2, 1, 5, 6),
                rec(REPLACED, 2, 1, 6, 7).values([pop[0], pop[1], 0, 0]),
            ],
            &[[0, 6, 7], [2, 4, 7]],
        )
        .replace(1, 6, 0, &[rec(TEXT, 1, 1, 7, 11)], &[[0, 7, 11]])
        .insert(
            2,
            1,
            &[
                rec(MATH, 0, 2, 13, 19).flags(1).values([2, 0, 0, 0]),
                rec(TEXT, 1, 1, 16, 19),
            ],
        );
    let mut case = Case::new("streaming-formulas");
    case.append("Pay $5")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(
                    1,
                    0,
                    &[
                        rec(PARAGRAPH, 0, 4, 0, 6),
                        rec(TEXT, 1, 1, 0, 4),
                        rec(INLINE_MATH, 1, 2, 4, 6).flags(2).values([1, 0, 0, 0]),
                        rec(TEXT, 2, 1, 4, 6),
                    ],
                );
            }),
            "applied",
        )
        .append("$ now\n\n$$\nx^2")
        .patch(&closes, "applied")
        .append("\n$$\n")
        .patch(
            &with(patch(2, 3), |p| {
                p.update(2, 0, rec(MATH, 0, 0, 0, 0).values([2, 0, 0, 0]))
                    .replace(2, 1, 1, &[rec(TEXT, 1, 1, 16, 20)], &[[0, 2, 22]]);
            }),
            "applied",
        );
    case
}

fn item_grows_before_new_item() -> Case {
    let mut case = Case::new("item-grows-before-new-item");
    case.append("- Title")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(
                    1,
                    0,
                    &[
                        rec(LIST, 0, 4, 0, 7),
                        rec(ITEM, 1, 3, 0, 7),
                        rec(PARAGRAPH, 2, 2, 2, 7),
                        rec(TEXT, 3, 1, 2, 7),
                    ],
                );
            }),
            "applied",
        )
        .append("\n  ===\n- next")
        .patch(
            &with(patch(1, 2), |p| {
                p.update(1, 2, rec(HEADING, 0, 0, 0, 0).flags(1).values([1, 0, 0, 0]));
                p.replace(1, 4, 0, &[], &[[0, 4, 13], [1, 3, 13], [2, 2, 13]]);
                p.replace(
                    1,
                    4,
                    0,
                    &[
                        rec(ITEM, 1, 3, 14, 20),
                        rec(PARAGRAPH, 2, 2, 16, 20),
                        rec(TEXT, 3, 1, 16, 20),
                    ],
                    &[[0, 7, 20]],
                );
            }),
            "applied",
        );
    case
}

fn generations() -> Case {
    let mut snapshot = PatchBuilder::snapshot(2, 1);
    snapshot.insert(1, 0, &paragraph(0, 8));
    let mut case = Case::new("generations");
    case.append("Old")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 3));
            }),
            "applied",
        )
        .reset(2, "New text")
        .patch(
            &with(patch(1, 2), |p| {
                p.remove(1);
            }),
            "dropped older-generation",
        )
        .patch(
            &with(PatchBuilder::new(2, 0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 8));
            }),
            "applied",
        )
        .patch(
            &with(PatchBuilder::new(3, 1, 2), |p| {
                p.remove(1);
            }),
            "rejected generation",
        )
        .patch(&snapshot, "applied");
    case
}

fn revision_gap() -> Case {
    let mut snapshot = PatchBuilder::snapshot(1, 5);
    snapshot
        .insert(1, 0, &paragraph(0, 1))
        .insert(2, 1, &paragraph(3, 4))
        .insert(3, 2, &paragraph(6, 7))
        .insert(4, 3, &paragraph(9, 10))
        .insert(5, 4, &paragraph(12, 13));
    let mut case = Case::new("revision-gap");
    case.append("A\n\nB\n\nC\n\nD")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 1));
            }),
            "applied",
        )
        .patch(
            &with(patch(1, 2), |p| {
                p.insert(2, 1, &paragraph(3, 4));
            }),
            "applied",
        )
        .patch(
            &with(patch(3, 4), |p| {
                p.insert(4, 3, &paragraph(9, 10));
            }),
            "gap",
        )
        .append("\n\nE")
        .patch(
            &with(patch(4, 5), |p| {
                p.insert(5, 4, &paragraph(12, 13));
            }),
            "ignored awaiting-snapshot",
        )
        .patch(&snapshot, "applied")
        .append("\n\nF")
        .patch(
            &with(patch(5, 6), |p| {
                p.insert(6, 5, &paragraph(15, 16));
            }),
            "applied",
        )
        .patch(&PatchBuilder::snapshot(1, 4), "dropped older-revision");
    case
}

fn rejection_recovery() -> Case {
    let mut broken = PatchBuilder::snapshot(1, 3);
    broken.insert(0, 0, &paragraph(0, 3));
    let mut snapshot = PatchBuilder::snapshot(1, 4);
    snapshot
        .insert(1, 0, &paragraph(0, 3))
        .insert(2, 1, &paragraph(5, 8))
        .insert(3, 2, &paragraph(10, 15))
        .insert(4, 3, &paragraph(17, 21));
    let mut case = Case::new("rejection-recovery");
    case.append("One")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 3));
            }),
            "applied",
        )
        .append("\n\nTwo")
        .patch(
            &with(patch(1, 2), |p| {
                p.insert(2, 9, &paragraph(5, 8));
            }),
            "rejected missing-block",
        )
        .append("\n\nThree")
        .patch(
            &with(patch(2, 3), |p| {
                p.insert(3, 2, &paragraph(10, 15));
            }),
            "ignored awaiting-snapshot",
        )
        .patch(&broken, "rejected duplicate-block")
        .append("\n\nFour")
        .patch(
            &with(patch(3, 4), |p| {
                p.insert(4, 3, &paragraph(17, 21));
            }),
            "ignored awaiting-snapshot",
        )
        .patch(&snapshot, "applied")
        .append("\n\nFive")
        .patch(
            &with(patch(4, 5), |p| {
                p.insert(5, 4, &paragraph(23, 27));
            }),
            "applied",
        );
    case
}

fn damaged_snapshot() -> Case {
    let mut damaged = PatchBuilder::snapshot(1, 3);
    damaged
        .insert(1, 0, &paragraph(0, 1))
        .insert(2, 1, &paragraph(3, 4))
        .insert(3, 2, &paragraph(6, 7));
    let damaged = damaged.build()[..40].to_vec();
    let mut snapshot = PatchBuilder::snapshot(1, 4);
    snapshot
        .insert(1, 0, &paragraph(0, 1))
        .insert(2, 1, &paragraph(3, 4))
        .insert(3, 2, &paragraph(6, 7))
        .insert(4, 3, &paragraph(9, 10));
    let mut case = Case::new("damaged-snapshot");
    case.append("A\n\nB\n\nC")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 1));
            }),
            "applied",
        )
        .patch(
            &with(patch(2, 3), |p| {
                p.insert(3, 2, &paragraph(6, 7));
            }),
            "gap",
        )
        .bytes(damaged, "rejected truncated")
        .no_snapshot()
        .append("\n\nD")
        .patch(
            &with(patch(3, 4), |p| {
                p.insert(4, 3, &paragraph(9, 10));
            }),
            "ignored awaiting-snapshot",
        )
        .patch(&snapshot, "applied")
        .append("\n\nE")
        .patch(
            &with(patch(4, 5), |p| {
                p.insert(5, 4, &paragraph(12, 13));
            }),
            "applied",
        );
    case
}

fn diagnostics() -> Case {
    let mut builder = patch(0, 1);
    builder.flags = FLAG_REPLACED_INPUT;
    builder
        .insert(1, 0, &paragraph(0, 3))
        .diagnostic(DIAGNOSTIC_REPLACED_INPUT, 0, 1, 2)
        .diagnostic(77, 5, 0, 1);
    let mut case = Case::new("diagnostics");
    case.append("a\u{FFFD}b").patch(&builder, "applied");
    case
}

fn atomic_patch() -> Case {
    let mut case = Case::new("atomic-patch");
    case.append("One\n\nTwo")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 3));
            }),
            "applied",
        )
        .patch(
            &with(patch(1, 2), |p| {
                p.insert(2, 1, &paragraph(5, 8)).remove(7);
            }),
            "rejected missing-block",
        );
    case
}

fn valid() -> Vec<u8> {
    with(patch(0, 1), |p| {
        p.insert(1, 0, &paragraph(0, 5));
    })
    .build()
}

fn malformed(name: &'static str, bytes: Vec<u8>, expected: &'static str) -> Case {
    let mut case = Case::new(name);
    case.append("Hello").bytes(bytes, expected);
    case
}

fn after_setup(
    name: &'static str,
    source: &str,
    build: impl FnOnce(&mut PatchBuilder),
    expected: &'static str,
) -> Case {
    let mut case = Case::new(name);
    case.append(source)
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 5));
            }),
            "applied",
        )
        .patch(&with(patch(1, 2), build), expected);
    case
}

fn malformed_cases() -> Vec<Case> {
    let mut cases = header_and_section_cases();
    cases.extend(operation_cases());
    cases.extend(record_cases());
    cases.extend(model_cases());
    cases
}

fn header_and_section_cases() -> Vec<Case> {
    let length = u32::try_from(valid().len()).unwrap_or(u32::MAX);
    vec![
        malformed(
            "malformed-truncated",
            valid()[..40].to_vec(),
            "rejected truncated",
        ),
        malformed(
            "malformed-magic",
            overwrite(valid(), 0, b"RMDX"),
            "rejected magic",
        ),
        malformed(
            "malformed-major-version",
            overwrite(valid(), 4, &2_u16.to_le_bytes()),
            "rejected major-version",
        ),
        malformed(
            "malformed-header-length",
            overwrite(valid(), 8, &40_u32.to_le_bytes()),
            "rejected header-length",
        ),
        malformed(
            "malformed-patch-length",
            overwrite(valid(), 12, &(length + 1).to_le_bytes()),
            "rejected patch-length",
        ),
        malformed(
            "malformed-generation",
            with(PatchBuilder::new(2, 0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 5));
            })
            .build(),
            "rejected generation",
        ),
        malformed(
            "malformed-revision",
            with(patch(0, 0), |p| {
                p.insert(1, 0, &paragraph(0, 5));
            })
            .build(),
            "rejected revision",
        ),
        malformed(
            "malformed-section-table",
            overwrite(valid(), 20, &100_u32.to_le_bytes()),
            "rejected section-table",
        ),
        malformed(
            "malformed-section-bounds",
            overwrite(valid(), 56, &60_u32.to_le_bytes()),
            "rejected section-bounds",
        ),
        malformed(
            "malformed-section-overlap",
            overwrite(valid(), 72, &100_u32.to_le_bytes()),
            "rejected section-overlap",
        ),
        malformed(
            "malformed-duplicate-section",
            overwrite(valid(), 64, &1_u32.to_le_bytes()),
            "rejected duplicate-section",
        ),
        malformed(
            "malformed-records",
            overwrite(valid(), 76, &71_u32.to_le_bytes()),
            "rejected records",
        ),
        malformed(
            "malformed-diagnostics",
            with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 5)).section(4, &[0; 15]);
            })
            .build(),
            "rejected diagnostics",
        ),
    ]
}

fn operation_cases() -> Vec<Case> {
    let mut full = PatchBuilder::snapshot(1, 1);
    full.insert(1, 0, &paragraph(0, 5)).remove(1);
    let ancestors = vec![[0, 2, 5]; 65];
    vec![
        malformed(
            "malformed-opcode",
            with(patch(0, 1), |p| {
                p.u16(9).u16(0).u32(0);
            })
            .build(),
            "rejected opcode",
        ),
        malformed(
            "malformed-opcode-in-snapshot",
            full.build(),
            "rejected opcode",
        ),
        malformed(
            "malformed-plain-text-position",
            with(patch(0, 1), |p| {
                p.plain_text(5).insert(1, 0, &paragraph(0, 5));
            })
            .build(),
            "rejected plain-text-position",
        ),
        malformed(
            "malformed-ancestor-count",
            with(patch(0, 1), |p| {
                p.replace(1, 1, 1, &[rec(TEXT, 1, 1, 0, 5)], &[]);
            })
            .build(),
            "rejected ancestor-count",
        ),
        malformed(
            "malformed-ancestor-count-65",
            with(patch(0, 1), |p| {
                p.replace(1, 1, 1, &[rec(TEXT, 1, 1, 0, 5)], &ancestors);
            })
            .build(),
            "rejected ancestor-count",
        ),
        malformed(
            "malformed-operation-bounds",
            with(patch(0, 1), |p| {
                p.u16(OP_INSERT).u16(0).u32(2).u64(1);
            })
            .build(),
            "rejected operation-bounds",
        ),
        malformed(
            "malformed-record-reference",
            with(patch(0, 1), |p| {
                p.records(&paragraph(0, 5));
                p.insert_raw(1, 0, 1, 2);
            })
            .build(),
            "rejected record-reference",
        ),
        malformed(
            "malformed-record-reference-empty",
            with(patch(0, 1), |p| {
                p.insert(1, 0, &[]);
            })
            .build(),
            "rejected record-reference",
        ),
    ]
}

fn record_cases() -> Vec<Case> {
    let insert = |records: Vec<Rec>| {
        with(patch(0, 1), |p| {
            p.insert(1, 0, &records);
        })
        .build()
    };
    let mut bad_string = patch(0, 1);
    let utf8 = bad_string.raw_string(&[0xFF, 0xFE]);
    bad_string.insert(
        1,
        0,
        &[
            rec(PARAGRAPH, 0, 2, 0, 5),
            rec(REPLACED, 1, 1, 0, 5).values([utf8[0], utf8[1], 0, 0]),
        ],
    );
    vec![
        malformed(
            "malformed-subtree-zero",
            insert(vec![rec(PARAGRAPH, 0, 0, 0, 5)]),
            "rejected subtree",
        ),
        malformed(
            "malformed-subtree-root",
            insert(vec![rec(PARAGRAPH, 0, 1, 0, 5), rec(TEXT, 1, 1, 0, 5)]),
            "rejected subtree",
        ),
        malformed(
            "malformed-subtree-segment",
            insert(vec![
                rec(PARAGRAPH, 0, 3, 0, 5),
                rec(TEXT, 1, 2, 0, 5),
                rec(TEXT, 2, 1, 0, 5),
            ]),
            "rejected subtree",
        ),
        malformed(
            "malformed-depth",
            insert(vec![rec(PARAGRAPH, 0, 2, 0, 5), rec(TEXT, 2, 1, 0, 5)]),
            "rejected depth",
        ),
        malformed(
            "malformed-range-reversed",
            insert(vec![rec(PARAGRAPH, 0, 2, 0, 5), rec(TEXT, 1, 1, 5, 0)]),
            "rejected range",
        ),
        malformed(
            "malformed-range-outside-parent",
            insert(vec![rec(PARAGRAPH, 0, 2, 0, 3), rec(TEXT, 1, 1, 0, 5)]),
            "rejected range",
        ),
        malformed(
            "malformed-range-siblings",
            insert(vec![
                rec(PARAGRAPH, 0, 3, 0, 5),
                rec(TEXT, 1, 1, 0, 3),
                rec(TEXT, 1, 1, 2, 5),
            ]),
            "rejected range",
        ),
        malformed(
            "malformed-string-reference",
            insert(vec![
                rec(PARAGRAPH, 0, 2, 0, 5),
                rec(REPLACED, 1, 1, 0, 5).values([0, 10, 0, 0]),
            ]),
            "rejected string-reference",
        ),
        malformed("malformed-utf8", bad_string.build(), "rejected utf8"),
        malformed(
            "malformed-string-order",
            with(patch(0, 1), |p| {
                let destination = p.raw_string(&[0xFF]);
                p.insert(
                    1,
                    0,
                    &[
                        rec(PARAGRAPH, 0, 2, 0, 5),
                        rec(LINK, 1, 1, 0, 5).values([destination[0], destination[1], 0, 99]),
                    ],
                );
            })
            .build(),
            "rejected string-reference",
        ),
        malformed(
            "malformed-record-order",
            insert(vec![rec(PARAGRAPH, 1, 2, 0, 5), rec(TEXT, 1, 0, 0, 5)]),
            "rejected depth",
        ),
    ]
}

fn model_cases() -> Vec<Case> {
    let mut cases = block_cases();
    cases.extend(tree_cases());
    cases
}

fn block_cases() -> Vec<Case> {
    vec![
        after_setup(
            "malformed-missing-block",
            "Hello",
            |p| {
                p.remove(9);
            },
            "rejected missing-block",
        ),
        after_setup(
            "malformed-missing-block-after",
            "Hello",
            |p| {
                p.insert(2, 9, &paragraph(0, 5));
            },
            "rejected missing-block",
        ),
        after_setup(
            "malformed-duplicate-block",
            "Hello",
            |p| {
                p.insert(1, 1, &paragraph(5, 5));
            },
            "rejected duplicate-block",
        ),
        after_setup(
            "malformed-duplicate-block-zero",
            "Hello",
            |p| {
                p.insert(0, 1, &paragraph(5, 5));
            },
            "rejected duplicate-block",
        ),
        after_setup(
            "malformed-record-index",
            "Hello",
            |p| {
                p.update(1, 5, rec(TEXT, 0, 0, 0, 0));
            },
            "rejected record-index",
        ),
        after_setup(
            "malformed-record-index-root",
            "Hello",
            |p| {
                p.replace(1, 0, 1, &paragraph(0, 5), &[[0, 2, 5]]);
            },
            "rejected record-index",
        ),
        after_setup(
            "malformed-segment",
            "Hello",
            |p| {
                p.update(1, 0, rec(TEXT, 0, 0, 0, 0));
            },
            "rejected segment",
        ),
        after_setup(
            "malformed-segment-parent",
            "Hello",
            |p| {
                p.replace(1, 2, 0, &[rec(TEXT, 2, 1, 0, 5)], &[[0, 3, 5], [1, 2, 5]]);
            },
            "rejected segment",
        ),
    ]
}

fn tree_cases() -> Vec<Case> {
    let mut cases = ancestor_cases();
    cases.extend(range_cases());
    cases
}

fn ancestor_cases() -> Vec<Case> {
    let list = |name, build: fn(&mut PatchBuilder), expected| {
        let mut case = Case::new(name);
        case.append("- a\n- b\n")
            .patch(
                &with(patch(0, 1), |p| {
                    p.insert(1, 0, &tight_list());
                }),
                "applied",
            )
            .patch(&with(patch(1, 2), build), expected);
        case
    };
    vec![
        after_setup(
            "malformed-ancestor-chain",
            "Hello",
            |p| {
                p.replace(1, 1, 1, &[rec(TEXT, 1, 1, 0, 5)], &[[1, 2, 5]]);
            },
            "rejected ancestor",
        ),
        after_setup(
            "malformed-ancestor-size",
            "Hello",
            |p| {
                p.replace(1, 1, 1, &[rec(TEXT, 1, 1, 0, 5)], &[[0, 3, 5]]);
            },
            "rejected ancestor",
        ),
        list(
            "malformed-ancestor-run",
            |p| {
                p.replace(
                    1,
                    2,
                    1,
                    &[rec(PARAGRAPH, 2, 1, 2, 3)],
                    &[[0, 7, 7], [1, 3, 3]],
                );
            },
            "rejected ancestor",
        ),
        list(
            "malformed-ancestor-depth",
            |p| {
                p.replace(1, 4, 3, &[rec(ITEM, 2, 1, 4, 7)], &[[0, 5, 7]]);
            },
            "rejected ancestor",
        ),
    ]
}

fn range_cases() -> Vec<Case> {
    let mut twice = Case::new("malformed-plain-text-twice");
    twice
        .append("Hello world")
        .patch(
            &with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 5)).plain_text(5);
            }),
            "applied",
        )
        .patch(
            &with(patch(1, 2), |p| {
                p.plain_text(6);
            }),
            "rejected plain-text-offset",
        );
    vec![
        after_setup(
            "malformed-range-ancestor-end",
            "Hello",
            |p| {
                p.replace(1, 1, 1, &[rec(TEXT, 1, 1, 0, 5)], &[[0, 2, 4]]);
            },
            "rejected range",
        ),
        after_setup(
            "malformed-range-blocks",
            "Hello",
            |p| {
                p.insert(2, 1, &paragraph(2, 5));
            },
            "rejected range",
        ),
        malformed(
            "malformed-source-range",
            with(patch(0, 1), |p| {
                p.insert(1, 0, &paragraph(0, 9));
            })
            .build(),
            "rejected source-range",
        ),
        {
            let mut case = Case::new("malformed-source-range-surrogate");
            case.append("a\u{1F600}b").patch(
                &with(patch(0, 1), |p| {
                    p.insert(1, 0, &paragraph(0, 2));
                }),
                "rejected source-range",
            );
            case
        },
        after_setup(
            "malformed-plain-text-offset",
            "Hello world",
            |p| {
                p.plain_text(3);
            },
            "rejected plain-text-offset",
        ),
        twice,
    ]
}
