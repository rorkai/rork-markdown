//! Checks what the platform sees while a reply streams through the parser.
//!
//! A comparison of finished blocks cannot see the model between chunks. A line stays out of the
//! model until more text can no longer change its kind, and a part of a block that later text
//! decides waits for that text.

use rork_markdown_core::Parser;
use rork_markdown_oracle::{Consumer, Outcome};

/// Streams chunks through a parser into the reference consumer and returns the consumer's blocks
/// after each chunk, in the transcript form of the fixtures.
fn shown(chunks: &[&str]) -> Vec<String> {
    let mut parser = Parser::new();
    let mut consumer = Consumer::new();
    let mut length = 0;
    chunks
        .iter()
        .map(|chunk| {
            let patch = parser.push(chunk.as_bytes());
            deliver(&mut consumer, &parser, &mut length, patch.as_deref())
        })
        .collect()
}

/// Hands the consumer the text it lacks and the patch, and returns its blocks.
fn deliver(
    consumer: &mut Consumer,
    parser: &Parser,
    length: &mut usize,
    patch: Option<&[u8]>,
) -> String {
    consumer.append(&parser.text()[*length..]);
    *length = parser.text().len();
    if let Some(patch) = patch {
        let outcome = consumer.receive(patch).outcome;
        if outcome != Outcome::Applied {
            return format!("rejected with {}", outcome.line());
        }
    }
    let model = consumer.model();
    model
        .split_once('\n')
        .map_or_else(String::new, |(_, blocks)| blocks.to_owned())
}

/// Returns the blocks that one push of `text` shows, or that a finish after it shows.
fn parsed(text: &str, finish: bool) -> String {
    let mut parser = Parser::new();
    let mut consumer = Consumer::new();
    let mut length = 0;
    let mut blocks = String::new();
    if let Some(patch) = parser.push(text.as_bytes()) {
        blocks = deliver(&mut consumer, &parser, &mut length, Some(&patch));
    }
    if finish && let Some(patch) = parser.finish() {
        blocks = deliver(&mut consumer, &parser, &mut length, Some(&patch));
    }
    blocks
}

#[test]
fn a_line_shows_once_more_text_cannot_change_its_kind() {
    let intro = "block 1\n  paragraph 0..5\n    text 0..5 \"Intro\"\n";
    assert_eq!(
        shown(&["Intro\n#", " Ti"]),
        [
            intro.to_owned(),
            format!("{intro}block 2\n  heading 6..10 values=1,0,0,0\n    text 8..10 \"Ti\"\n"),
        ]
    );
    assert_eq!(
        shown(&["<div", ">"]),
        ["", "block 1\n  html 0..5\n    text 0..5 \"<div>\"\n"]
    );
}

#[test]
fn a_line_that_only_its_end_settles_waits_for_its_line_ending() {
    assert_eq!(
        shown(&["Title\n==", "\n"]),
        [
            "block 1\n  paragraph 0..5\n    text 0..5 \"Title\"\n",
            "block 1\n  heading 0..8 flags=1 values=1,0,0,0\n    text 0..5 \"Title\"\n",
        ]
    );
    let intro = "block 1\n  paragraph 0..5\n    text 0..5 \"Intro\"\n";
    assert_eq!(
        shown(&["Intro\n\n---", "\n"]),
        [
            intro.to_owned(),
            format!("{intro}block 2\n  thematic-break 7..10\n"),
        ]
    );
    assert_eq!(
        shown(&["```py", "\nx = 1\n```", "\n"]),
        [
            "",
            "block 1\n  code 0..12 flags=1 info=\"py\"\n    text 6..12 \"x = 1\\n\"\n",
            "block 1\n  code 0..15 flags=1 info=\"py\"\n    text 6..12 \"x = 1\\n\"\n",
        ]
    );
}

#[test]
fn a_definition_stays_hidden_until_the_text_after_it_settles_it() {
    assert_eq!(
        shown(&["[a]: /x", " 't", "' y"]),
        [
            "",
            "",
            "block 1\n  paragraph 0..13\n    text 0..13 \"[a]: /x 't' y\"\n",
        ]
    );
    assert_eq!(
        shown(&["[a]: /x", "\nb"]),
        ["", "block 1\n  paragraph 8..9\n    text 8..9 \"b\"\n"]
    );
}

#[test]
fn what_only_the_next_line_decides_waits_for_that_line() {
    assert_eq!(
        shown(&["    a\n\n", "    b"]),
        [
            "block 1\n  code 0..6 info=\"\"\n    text 4..6 \"a\\n\"\n",
            "block 1\n  code 0..12 info=\"\"\n    text 4..6 \"a\\n\"\n    text 6..7 \"\\n\"\n    text 11..12 \"b\"\n",
        ]
    );
    assert_eq!(
        shown(&["one  ", "\ntwo"]),
        [
            "block 1\n  paragraph 0..5\n    text 0..3 \"one\"\n",
            "block 1\n  paragraph 0..9\n    text 0..3 \"one\"\n    text 5..6 \"\\n\"\n    text 6..9 \"two\"\n",
        ]
    );
}

#[test]
fn a_tab_that_code_strips_in_part_shows_the_columns_it_keeps() {
    assert_eq!(
        shown(&["  ```\n\tx\n"]),
        [
            "block 1\n  code 2..9 flags=1 info=\"\"\n    replaced 6..7 \"  \"\n    text 7..9 \"x\\n\"\n"
        ]
    );
}

#[test]
fn a_backslash_that_an_escape_shows_escapes_nothing_after_it() {
    assert_eq!(
        parsed("~~~a\\\\*b\n", false),
        "block 1\n  code 0..8 flags=1 info=\"a\\\\*b\"\n"
    );
}

#[test]
fn a_nul_reads_and_shows_as_the_replacement_character() {
    assert_eq!(
        parsed("[a]: x\0y\nb\0\n", true),
        "block 1\n  paragraph 9..11\n    text 9..10 \"b\"\n    replaced 10..11 \"\u{FFFD}\"\n"
    );
    assert_eq!(
        parsed("~~~a\0\n\0x\n", false),
        "block 1\n  code 0..9 flags=1 info=\"a\u{FFFD}\"\n    replaced 6..7 \"\u{FFFD}\"\n    text \
         7..9 \"x\\n\"\n"
    );
}

#[test]
fn a_link_label_holds_at_most_999_characters() {
    let shows_label = |length: usize| {
        let text = format!("[{}]: /x\nb\n", "a".repeat(length));
        parsed(&text, true).contains("paragraph 0..")
    };
    assert!(!shows_label(999));
    assert!(shows_label(1000));
}

#[test]
fn every_byte_shows_what_one_push_of_the_text_so_far_shows() {
    let text = "# No\0tes\n\nSome\0\0text\nwith two lines.  \nSetext\n---\n\n    indented\n\n\n    \
                code\n\n~~~ sh\nls\0-l\n~~~\n\n<div>\nblock\n</div>\n\n[ref]: https://example.com \
                'Title'\n***\nEnd\r\nof text\r";
    let mut parser = Parser::new();
    let mut consumer = Consumer::new();
    let mut length = 0;
    for end in 1..=text.len() {
        let patch = parser.push(&text.as_bytes()[end - 1..end]);
        let blocks = deliver(&mut consumer, &parser, &mut length, patch.as_deref());
        assert_eq!(blocks, parsed(&text[..end], false), "after {end} bytes");
    }
    let patch = parser.finish();
    let blocks = deliver(&mut consumer, &parser, &mut length, patch.as_deref());
    assert_eq!(blocks, parsed(text, true));
}
