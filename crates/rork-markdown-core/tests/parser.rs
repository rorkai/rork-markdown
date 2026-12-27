//! Checks what the platform sees while a reply streams through the parser.
//!
//! A comparison of finished blocks cannot see the model between chunks. A line stays out of the
//! model until more text can no longer change its kind, and a part of a block that later text
//! decides waits for that text.

use rork_markdown_core::{MathDelimiters, Parser, RecordKind};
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

/// Returns a parser that read `text` in one push.
fn streamed(text: &str) -> Parser {
    let mut parser = Parser::new();
    let _ = parser.push(text.as_bytes());
    parser
}

/// Returns a parser that read all of a reply that is `text`.
fn finished(text: &str) -> Parser {
    let mut parser = streamed(text);
    let _ = parser.finish();
    parser
}

/// Returns each UTF-16 unit of the text that shows, with the kinds of the records that hold it.
fn styled(parser: &Parser) -> Vec<(u16, Vec<RecordKind>)> {
    let source: Vec<u16> = parser.text().encode_utf16().collect();
    let document = parser.document();
    let mut shown = Vec::new();
    for block in &document.blocks {
        let mut kinds = Vec::new();
        for record in &block.records {
            kinds.truncate(usize::from(record.depth));
            if record.kind.is_segment() {
                let units = if record.kind == RecordKind::Replaced {
                    let text = document.strings.get(record.values[0]).unwrap_or_default();
                    text.encode_utf16().collect()
                } else {
                    source[record.start as usize..record.end as usize].to_vec()
                };
                shown.extend(units.into_iter().map(|unit| (unit, kinds.clone())));
            }
            kinds.push(record.kind);
        }
    }
    shown
}

/// Returns the text of the reply that shows.
fn visible(parser: &Parser) -> String {
    let units: Vec<u16> = styled(parser).into_iter().map(|(unit, _)| unit).collect();
    String::from_utf16_lossy(&units)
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

/// A paragraph that starts with a long text in brackets shows while the text could still be the
/// label of a definition, and goes if it turns out to be one.
#[test]
fn a_long_text_in_brackets_shows_before_its_end_at_the_start_of_a_paragraph() {
    let label = format!("[{}words", "word ".repeat(12));
    assert_eq!(label.len(), 66);
    let short = &label[..65];
    for spaces in ["", " ", "   \t"] {
        assert_eq!(parsed(&format!("{short}{spaces}"), false), "");
    }
    assert_eq!(visible(&streamed(&label)), label);
    let two_lines = format!("{}\n{}", &label[..40], &label[41..]);
    assert_eq!(visible(&streamed(&two_lines)), two_lines);

    for (start, before) in [("", ""), ("> ", ""), ("- ", ""), ("- a\n\n  ", "a")] {
        let mut parser = streamed(&format!("{start}{label}"));
        assert_eq!(visible(&parser), format!("{before}{label}"));
        let _ = parser.push(b"]");
        assert_eq!(visible(&parser), format!("{before}{label}"));
        let _ = parser.push(b": ");
        assert_eq!(visible(&parser), before);
        let _ = parser.push(b"/url");
        assert_eq!(visible(&parser), before);
        let _ = parser.push(b" and text");
        assert_eq!(visible(&parser), format!("{before}{label}]: /url and text"));
    }
}

/// A definition whose label showed for a while leaves its item as a short one does, so it counts
/// as no block, which would make the list loose, and a task list marker may follow it.
#[test]
fn a_definition_that_showed_for_a_while_leaves_its_item_unchanged() {
    let label = "word ".repeat(13);
    for text in [
        format!("- [{label}]: /url\n\n  b\n- c"),
        format!("- b\n\n  [{label}]: /url\n- c"),
        format!("- [{label}]: /url\n\n- c"),
        format!("- [{label}] b\n\n  c"),
        format!("- b\n\n  [{label}] c"),
        format!("- [{label}]: /url\n  [x] c"),
    ] {
        let mut parser = Parser::new();
        for byte in text.as_bytes() {
            let _ = parser.push(&[*byte]);
        }
        let _ = parser.finish();
        let short = finished(&text.replace(&label, "word"));
        assert_eq!(list_flags(&parser), list_flags(&short), "{text:?}");
    }
}

/// Returns the flags of each list and item.
fn list_flags(parser: &Parser) -> Vec<(RecordKind, u16)> {
    parser
        .document()
        .blocks
        .iter()
        .flat_map(|block| &block.records)
        .filter(|record| matches!(record.kind, RecordKind::List | RecordKind::Item))
        .map(|record| (record.kind, record.flags))
        .collect()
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
            "block 1\n  paragraph 0..9\n    text 0..3 \"one\"\n    replaced 5..6 \"\\n\"\n    text 6..9 \"two\"\n",
        ]
    );
}

#[test]
fn a_construct_without_a_style_shows_as_text_until_its_last_byte_arrives() {
    assert_eq!(
        shown(&["x <a href=", "'x'>b"]),
        [
            "block 1\n  paragraph 0..10\n    text 0..10 \"x <a href=\"\n",
            "block 1\n  paragraph 0..15\n    text 0..2 \"x \"\n    inline-html 2..14\n      text 2..14 \"<a href='x'>\"\n    text 14..15 \"b\"\n",
        ]
    );
}

#[test]
fn a_style_shows_from_its_first_character_and_nothing_that_shows_changes_later() {
    for text in [
        "a **bold** b",
        "*it* is",
        "~~old~~ new",
        "call `f(x)` now",
        "***both*** and",
        "***a** b* c",
        "a *b **c*** d",
        "**use `f(x)` and *this* here** now",
        "**two\nlines** and `two\nlines` end",
        "这是**重点**内容,「**重点**」",
        "**نص عريض** عادي",
        "**عريض و *مائل* هنا** عادي",
        "- **item** text",
        "# A **bold** title",
        "| a | b |\n| - | - |\n| **x** | `y\\|z` |",
        "\\*a\\* b\\\nc",
        "**a** (*b*) \"`c`\" —**d**",
        "see [the docs](https://example.com/a_b?c=*d*) now",
        "**bold [link](u) text** and [**bold** `code`](u) end",
        "[![logo](u)](v) \\[a\\] b",
        "- [محتوى](u) هنا\n- 见[文档](u)。",
        "| [a](u) |\n| - |\n| [b\\|c](u) d |",
    ] {
        let expected = styled(&finished(text));
        let mut parser = Parser::new();
        for (start, character) in text.char_indices() {
            let end = start + character.len_utf8();
            let _ = parser.push(&text.as_bytes()[start..end]);
            let now = styled(&parser);
            assert!(
                expected.starts_with(&now),
                "{:?} shows {now:?}, and all of it shows {expected:?}",
                &text[..end]
            );
        }
    }
}

#[test]
fn a_link_in_bold_text_keeps_the_style_around_it() {
    assert_eq!(
        shown(&["**see [do", "cs](u) now", "** end"]),
        [
            "block 1\n  paragraph 0..9\n    strong 0..9\n      text 2..6 \"see \"\n",
            "block 1\n  paragraph 0..19\n    strong 0..19\n      text 2..6 \"see \"\n      link 6..15 destination=\"u\" title=\"\"\n        text 7..11 \"docs\"\n      text 15..19 \" now\"\n",
            "block 1\n  paragraph 0..25\n    strong 0..21\n      text 2..6 \"see \"\n      link 6..15 destination=\"u\" title=\"\"\n        text 7..11 \"docs\"\n      text 15..19 \" now\"\n    text 21..25 \" end\"\n",
        ]
    );
}

#[test]
fn a_link_without_its_address_shows_its_text_with_an_empty_destination() {
    assert_eq!(
        shown(&["a [b *c*](htt", "ps://example.com", ") d"]),
        [
            "block 1\n  paragraph 0..13\n    text 0..2 \"a \"\n    link 2..10 destination=\"\" title=\"\"\n      text 3..5 \"b \"\n      emphasis 5..8\n        text 6..7 \"c\"\n",
            "block 1\n  paragraph 0..29\n    text 0..2 \"a \"\n    link 2..10 destination=\"\" title=\"\"\n      text 3..5 \"b \"\n      emphasis 5..8\n        text 6..7 \"c\"\n",
            "block 1\n  paragraph 0..32\n    text 0..2 \"a \"\n    link 2..30 destination=\"https://example.com\" title=\"\"\n      text 3..5 \"b \"\n      emphasis 5..8\n        text 6..7 \"c\"\n    text 30..32 \" d\"\n",
        ]
    );
}

#[test]
fn text_in_brackets_shows_once_it_can_no_longer_start_a_link_soon() {
    let long = format!("a [{}", "中".repeat(64));
    let longer = format!("{long}b");
    let nested = format!("a [b [{}", "中".repeat(62));
    let label = format!("a [1][{}", "中".repeat(65));
    for (text, shows) in [
        ("a [", "a "),
        ("a [1]", "a "),
        ("a [1] ", "a [1]"),
        ("a [1],", "a [1],"),
        ("a [1\n", "a [1"),
        ("a [1][2", "a [1]"),
        ("a [1][2]", "a [1]"),
        ("a [1][2].", "a [1][2]."),
        ("a [1][2\n", "a [1][2"),
        (&label, &label),
        ("a [b [c] d](u", "a b [c] d"),
        ("a [b](c d", "a [b](c d"),
        ("a [b \\] c", "a "),
        ("a [b \\] c](u", "a b ] c"),
        ("a!", "a!"),
        ("a![", "a"),
        ("a![b](", "ab"),
        (&long, "a "),
        (&longer, &longer),
        (&nested, &nested),
    ] {
        assert_eq!(visible(&streamed(text)), shows, "{text:?}");
    }
}

#[test]
fn a_style_that_opens_once_a_dollar_sign_is_text_holds_the_link_after_it() {
    let mut parser = Parser::with_math(MathDelimiters::DOLLAR);
    let patch = parser.push(b"It costs $5 at **[Acme](x)\n");
    assert_eq!(
        deliver(&mut Consumer::new(), &parser, &mut 0, patch.as_deref()),
        "block 1\n  paragraph 0..26\n    text 0..15 \"It costs $5 at \"\n    strong 15..26\n      link 17..26 destination=\"x\" title=\"\"\n        text 18..22 \"Acme\"\n"
    );
}

#[test]
fn a_run_that_never_closes_shows_once_its_paragraph_ends() {
    let after = "block 2\n  paragraph 9..10\n    text 9..10 \"d\"\n";
    assert_eq!(
        shown(&["a **b", " c\n", "\nd"]),
        [
            "block 1\n  paragraph 0..5\n    text 0..2 \"a \"\n    strong 2..5\n      text 4..5 \"b\"\n".to_owned(),
            "block 1\n  paragraph 0..7\n    text 0..2 \"a \"\n    strong 2..7\n      text 4..7 \"b c\"\n".to_owned(),
            format!("block 1\n  paragraph 0..7\n    text 0..7 \"a **b c\"\n{after}"),
        ]
    );
}

#[test]
fn a_run_that_more_likely_stands_for_itself_shows_at_once() {
    for text in [
        "2*x",
        "2 * x",
        "f(*)",
        "*\u{FE0F}\u{20E3} b",
        "*\u{20E3} b",
        "*\u{FE0E} b",
        "*\u{338} b",
        "a *\u{64E}b",
        "a `\u{301}b",
        "用（*）标",
        "all *.txt files",
        "press “*” to",
        "press \"**\" to",
        "👋*🏽 b",
        "a _b",
        "5 ~6",
        "``a",
        "` a",
        "a ~~~b",
        "x [a\n**a",
        "****a",
    ] {
        let parser = streamed(text);
        assert_eq!(visible(&parser), text);
    }
    assert_eq!(visible(&streamed("*a *b")), "a *b");
}

#[test]
fn a_run_or_a_backslash_waits_for_the_character_after_it() {
    for (text, shows) in [
        ("a *", "a "),
        ("a **", "a "),
        ("**b*", "b"),
        ("`b`", "b"),
        ("a \\", "a "),
        ("|a|\n|-|\n|`b\\", "ab"),
        ("|a|\n|-|\n|`b\\`", "ab\\"),
        ("**https://example.com**", "https://example.com"),
        ("(**https://example.com**).", "(https://example.com"),
        ("**https://example.com**;", "https://example.com"),
        ("https://example.com.", "https://example.com."),
        ("*a@example.com*", "a@example.com"),
        ("https://example.com/a_", "https://example.com/a"),
        ("5 * ", "5 *"),
        ("5 *\n", "5 *"),
    ] {
        assert_eq!(visible(&streamed(text)), shows, "{text:?}");
    }
}

#[test]
fn styles_that_are_still_open_nest_no_deeper_than_records_may() {
    for text in [
        "***a `b` ~~_c `d` _e *f* g_ h_~~ i*** ~~***`j",
        "***~~[_a **b** c_](u) d~~ ![*e*](u",
    ] {
        for quotes in 55..=61 {
            let mut parser = streamed(&"> ".repeat(quotes));
            for character in text.chars() {
                let _ = parser.push(character.to_string().as_bytes());
                let records = parser
                    .document()
                    .blocks
                    .iter()
                    .flat_map(|block| &block.records);
                let deepest = records.map(|record| record.depth).max();
                assert!(deepest <= Some(63), "{quotes} quotes: {}", parser.text());
            }
        }
    }
}

#[test]
fn a_space_after_an_inline_construct_settles_it_before_more_text_arrives() {
    assert_eq!(
        [
            "a *b* ",
            "a `b` ",
            "x <`b` ",
            "x https://a.b/c ",
            "x a@b.c\t"
        ]
        .map(|text| parsed(text, false)),
        [
            "block 1\n  paragraph 0..6\n    text 0..2 \"a \"\n    emphasis 2..5\n      text 3..4 \"b\"\n",
            "block 1\n  paragraph 0..6\n    text 0..2 \"a \"\n    code-span 2..5\n      text 3..4 \"b\"\n",
            "block 1\n  paragraph 0..7\n    text 0..3 \"x <\"\n    code-span 3..6\n      text 4..5 \"b\"\n",
            "block 1\n  paragraph 0..16\n    text 0..2 \"x \"\n    link 2..15 flags=1 destination=\"https://a.b/c\" title=\"\"\n      text 2..15 \"https://a.b/c\"\n",
            "block 1\n  paragraph 0..8\n    text 0..2 \"x \"\n    link 2..7 flags=1 destination=\"mailto:a@b.c\" title=\"\"\n      text 2..7 \"a@b.c\"\n",
        ]
    );
}

#[test]
fn tildes_strike_through_only_between_runs_of_one_length() {
    assert_eq!(
        parsed("~~a~~ ~b~ ~~~c~~~", true),
        "block 1\n  paragraph 0..17\n    strikethrough 0..5\n      text 2..3 \"a\"\n    text 5..6 \" \"\n    strikethrough 6..9\n      text 7..8 \"b\"\n    text 9..17 \" ~~~c~~~\"\n"
    );
    assert_eq!(
        parsed("~a ~~b~ c", true),
        "block 1\n  paragraph 0..9\n    text 0..9 \"~a ~~b~ c\"\n"
    );
}

#[test]
fn tildes_next_to_emphasis_delimiters_do_not_decide_whether_they_open_or_close() {
    assert_eq!(
        parsed("*a~*b", true),
        "block 1\n  paragraph 0..5\n    emphasis 0..4\n      text 1..3 \"a~\"\n    text 4..5 \"b\"\n"
    );
    assert_eq!(
        parsed("a~_z_", true),
        "block 1\n  paragraph 0..5\n    text 0..5 \"a~_z_\"\n"
    );
}

#[test]
fn a_bare_url_or_email_address_shows_as_a_link_once_the_byte_after_it_arrives() {
    assert_eq!(
        shown(&["x www.a", ".b", "/c). y"]),
        [
            "block 1\n  paragraph 0..7\n    text 0..7 \"x www.a\"\n",
            "block 1\n  paragraph 0..9\n    text 0..9 \"x www.a.b\"\n",
            "block 1\n  paragraph 0..15\n    text 0..2 \"x \"\n    link 2..11 flags=1 destination=\"http://www.a.b/c\" title=\"\"\n      text 2..11 \"www.a.b/c\"\n    text 11..15 \"). y\"\n",
        ]
    );
    assert_eq!(
        shown(&["x a.b", "@c", ".d", " y"]),
        [
            "block 1\n  paragraph 0..5\n    text 0..5 \"x a.b\"\n",
            "block 1\n  paragraph 0..7\n    text 0..7 \"x a.b@c\"\n",
            "block 1\n  paragraph 0..9\n    text 0..9 \"x a.b@c.d\"\n",
            "block 1\n  paragraph 0..11\n    text 0..2 \"x \"\n    link 2..9 flags=1 destination=\"mailto:a.b@c.d\" title=\"\"\n      text 2..9 \"a.b@c.d\"\n    text 9..11 \" y\"\n",
        ]
    );
    assert_eq!(
        parsed("_a@b.c_", true),
        "block 1\n  paragraph 0..7\n    emphasis 0..7\n      link 1..6 flags=1 destination=\"mailto:a@b.c\" title=\"\"\n        text 1..6 \"a@b.c\"\n"
    );
}

#[test]
fn an_address_that_the_text_shown_next_to_it_would_continue_shows_as_text() {
    for text in [
        "first._last@example.com",
        "_alerts@example.com",
        "first\\+tag@example.com",
        "first&#43;tag@example.com",
        "first@example.com\\.uk",
        "first@example.com&#46;uk",
        "tést@example.com",
        "first@example.cafe\u{301}",
        "t&eacute;st@example.com",
        "first@example.&#99;om",
        "o'brien@example.com",
        "ops&amp;alerts@example.com",
        "ops+_alerts@example.com_",
        "user@sub.example\\.&#99;om",
        "ops&#43;_alerts@example.com_",
        "**ops**+alerts@example.com",
        "_user@example.com_.uk",
        "**ops**&alerts@example.com",
        "&#111;'brien@example.com",
        "é'brien@example.com",
        "user@sub.example\\.**com**",
        "_**alerts@example.com**",
        "first`+`tag@example.com",
        "first+tag@example.org`.uk`",
        "[first](https://example.com)+tag@example.com",
        "ops@sub.example[](https://example.com).com",
        "ops@sub.example![](https://example.com/a.png).com",
        "ops@sub.example` .com `",
        "_alerts_team@example.com",
        "first&#43;last_name@example.com",
        "_**_ops@example.com_**",
        "first` +\r\n`tag@example.com",
        "> first` +\n> `tag@example.com",
        "first&zwj;last@example.com",
        "user@sub.example&zwj;.com",
        "t\u{483}est@example.com",
        "\u{1C5}uro@example.com",
        "ops\u{FF12}team@example.com",
        "ops@sub.example.\u{6D4B}\u{8BD5}",
        "ops@sub.example\\.\u{6D4B}\u{8BD5}",
        "ops@sub.example\u{FF0E}com",
        "ops@sub.example&#xFF0E;com",
    ] {
        assert!(!parsed(text, true).contains("mailto:"), "{text}");
    }
    assert!(!parsed("<mailto:first&#43;>tag@example.com", true).contains("mailto:tag@"));
    assert!(parsed("_alerts@example.com_", true).contains("link 1..19"));
    assert!(parsed("请联系a@example.com", true).contains("link 3..16"));
    assert!(parsed("a@example.com\u{3002}谢谢", true).contains("link 0..13"));
    assert!(parsed("'a@example.com'", true).contains("link 1..14"));
    assert!(parsed("|**a@example.com**|\n|-|\n", true).contains("link 3..16"));
    assert!(parsed("a@example.com...then", true).contains("link 0..13"));
    assert!(parsed("**_a@example.com_**", true).contains("link 3..16"));
}

#[test]
fn a_task_marker_flags_its_item_until_an_underline_or_a_later_definition_takes_it_back() {
    assert_eq!(
        shown(&["- [", "x]", " a\n", "  ---\n"]),
        [
            "block 1\n  list 0..3\n    item 0..3\n",
            "block 1\n  list 0..5\n    item 0..5\n",
            "block 1\n  list 0..7\n    item 0..7 flags=3 values=2,0,0,0\n      paragraph 6..7\n        text 6..7 \"a\"\n",
            "block 1\n  list 0..13\n    item 0..13\n      heading 2..13 flags=1 values=2,0,0,0\n        text 2..7 \"[x] a\"\n",
        ]
    );
    let text = "- [x] a\n\n[x]: /u\n";
    assert!(parsed(text, false).contains("item 0..7 flags=3 values=2,0,0,0\n"));
    assert!(parsed(text, true).contains("item 0..7\n      paragraph 2..7\n        link 2..5"));
}

#[test]
fn a_task_says_where_its_marker_starts_in_the_source() {
    let text = "\u{1f600}\r\n\r\n- a\r\n  1. [ ] b\r\n  2. [d]: /u\r\n     [X] c\r\n";
    let blocks = parsed(text, true);
    let place = |marker: &str| {
        let start = text.find(marker).unwrap_or(text.len());
        text[..start].encode_utf16().count()
    };
    let [open, done] = ["[ ]", "[X]"].map(place);
    assert!(blocks.contains(&format!(" flags=1 values={open},0,0,0\n")));
    assert!(blocks.contains(&format!(" flags=3 values={done},0,0,0\n")));
}

#[test]
fn a_table_shows_once_its_delimiter_row_ends_and_a_cell_as_soon_as_its_bytes_arrive() {
    let header = "    row 0..9 flags=1\n      cell 1..4\n        text 2..3 \"a\"\n      cell 5..8\n        text 6..7 \"b\"\n";
    assert_eq!(
        shown(&[
            "| a |", " b |\n", "|--", "-|---|\n", "| c", " | d", " | e |\n"
        ]),
        [
            String::new(),
            String::new(),
            String::new(),
            format!("block 1\n  table 0..19 values=2,0,0,0\n{header}"),
            format!(
                "block 1\n  table 0..23 values=2,0,0,0\n{header}    row 20..23\n      cell 21..23\n        text 22..23 \"c\"\n"
            ),
            format!(
                "block 1\n  table 0..27 values=2,0,0,0\n{header}    row 20..27\n      cell 21..24\n        text 22..23 \"c\"\n      cell 25..27\n        text 26..27 \"d\"\n"
            ),
            format!(
                "block 1\n  table 0..33 values=2,0,0,0\n{header}    row 20..33\n      cell 21..24\n        text 22..23 \"c\"\n      cell 25..28\n        text 26..27 \"d\"\n"
            ),
        ]
    );
    assert_eq!(
        parsed("*a\nb|c*\n-|-\n", true),
        "block 1\n  paragraph 0..2\n    text 0..2 \"*a\"\nblock 2\n  table 3..11 values=2,0,0,0\n    row 3..7 flags=1\n      cell 3..4\n        text 3..4 \"b\"\n      cell 5..7\n        text 5..7 \"c*\"\n"
    );
}

#[test]
fn short_table_rows_add_at_most_as_many_empty_cells_as_the_reply_has_bytes_or_10_000() {
    let columns = "|a".repeat(1000) + "\n" + &"|-".repeat(1000);
    let text = columns + "\n" + &"x\n".repeat(20);
    let blocks = parsed(&text, true);
    assert_eq!(blocks.matches("cell ").count(), 1000 + 10 * 1000 + 10);
}

#[test]
fn a_link_to_a_definition_later_in_the_reply_shows_at_the_finish() {
    let text = "[a]\n\n[a]: /u\n";
    assert_eq!(
        parsed(text, false),
        "block 1\n  paragraph 0..3\n    text 0..3 \"[a]\"\n"
    );
    assert_eq!(
        parsed(text, true),
        "block 1\n  paragraph 0..3\n    link 0..3 destination=\"/u\" title=\"\"\n      text 1..2 \"a\"\n"
    );
}

#[test]
fn reference_links_copy_at_most_as_much_text_as_the_reply_holds_or_100_000_bytes() {
    let text = format!("[a]: /{}\n\nx [a] [a]\n", "d".repeat(60_000));
    let blocks = parsed(&text, true);
    assert_eq!(blocks.matches("link ").count(), 1);
    assert!(blocks.ends_with("text 60013..60017 \" [a]\"\n"));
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
    let link = parsed("[b]: /\0\n[a]: x\0y '\0'\n\n[a]", true);
    assert!(link.contains("\"x\u{FFFD}y\""), "{link}");
    assert!(link.contains("\"\u{FFFD}\""), "{link}");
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
fn a_list_marker_shows_once_its_line_cannot_be_anything_else() {
    assert_eq!(
        shown(&["- ", "a"]),
        [
            "",
            "block 1\n  list 0..3\n    item 0..3\n      paragraph 2..3\n        text 2..3 \"a\"\n"
        ]
    );
    assert_eq!(
        shown(&["* * ", "*", "\n"]),
        ["", "", "block 1\n  thematic-break 0..5\n"]
    );
    assert_eq!(
        shown(&["1.", " a"]),
        [
            "",
            "block 1\n  list 0..4 flags=1 values=1,46,0,0\n    item 0..4\n      paragraph 3..4\n        \
             text 3..4 \"a\"\n"
        ]
    );
}

#[test]
fn a_list_that_showed_turns_loose_once_a_blank_line_separates_its_items() {
    assert_eq!(
        shown(&["- a\n\n", "- b"]),
        [
            "block 1\n  list 0..3\n    item 0..3\n      paragraph 2..3\n        text 2..3 \"a\"\n",
            "block 1\n  list 0..8 flags=2\n    item 0..3\n      paragraph 2..3\n        text 2..3 \
             \"a\"\n    item 5..8\n      paragraph 7..8\n        text 7..8 \"b\"\n",
        ]
    );
}

/// A blank line counts against the block before it, except a thematic break, and against the
/// item itself. A paragraph of definitions never shows, so the item has no block before the next
/// one, but the blank line after the item still counts.
#[test]
fn a_blank_line_turns_a_list_loose_only_after_a_block_it_counts_against() {
    assert_eq!(
        parsed("* ---\n\n* b\n", false),
        "block 1\n  list 0..10\n    item 0..5\n      thematic-break 2..5\n    item 7..10\n      \
         paragraph 9..10\n        text 9..10 \"b\"\n"
    );
    assert_eq!(
        parsed("- # h\n\n  b\n", false),
        "block 1\n  list 0..10 flags=2\n    item 0..10\n      heading 2..5 values=1,0,0,0\n        \
         text 4..5 \"h\"\n      paragraph 9..10\n        text 9..10 \"b\"\n"
    );
    assert_eq!(
        parsed("- [a]: /x\n\n  b\n", false),
        "block 1\n  list 0..14\n    item 0..14\n      paragraph 13..14\n        text 13..14 \"b\"\n"
    );
    assert_eq!(
        parsed("- [a]: /x\n\n- b\n", false),
        "block 1\n  list 0..14 flags=2\n    item 0..9\n    item 11..14\n      paragraph 13..14\n        \
         text 13..14 \"b\"\n"
    );
}

#[test]
fn an_ordered_marker_that_starts_no_item_keeps_its_columns() {
    assert_eq!(
        parsed("1. >\t1.x\n", false),
        "block 1\n  list 0..8 flags=1 values=1,46,0,0\n    item 0..8\n      quote 3..8\n        \
         paragraph 5..8\n          text 5..8 \"1.x\"\n"
    );
}

#[test]
fn a_number_that_ends_a_line_inside_a_container_reads_as_text_once() {
    assert_eq!(
        parsed("- 1\n", false),
        "block 1\n  list 0..3\n    item 0..3\n      paragraph 2..3\n        text 2..3 \"1\"\n"
    );
    assert_eq!(
        parsed("> 1\n", false),
        "block 1\n  quote 0..3\n    paragraph 2..3\n      text 2..3 \"1\"\n"
    );
}

#[test]
fn a_reply_that_nests_too_deep_shows_as_plain_text_from_that_line() {
    let header = |text: &str| {
        let mut parser = Parser::new();
        let mut consumer = Consumer::new();
        let mut length = 0;
        let patch = parser.push(text.as_bytes());
        deliver(&mut consumer, &parser, &mut length, patch.as_deref());
        consumer
            .model()
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned()
    };
    let shown = "model generation=1 revision=1";
    assert_eq!(header(&format!("a\n{} b\n", ">".repeat(61))), shown);
    assert_eq!(
        header(&format!("a\n{} b\n", ">".repeat(62))),
        format!("{shown} plain-text-from=2")
    );
    assert_eq!(header(&format!("a\n{}b\n", "- ".repeat(30))), shown);
    assert_eq!(
        header(&format!("a\n{}b\n", "- ".repeat(31))),
        format!("{shown} plain-text-from=2")
    );
}

#[test]
fn every_byte_shows_what_one_push_of_the_text_so_far_shows() {
    let text = "# No\0tes\n\nSome\0\0text\nwith two lines.  \nSetext\n---\n\n    indented\n\n\n    \
                code\n\n~~~ sh\nls\0-l\n~~~\n\n<div>\nblock\n</div>\n\n[ref]: https://example.com \
                'Title'\n***\n> Quoted\nlazy\n>\n> - item\n>   - nested\n\n1. one\n2) two\n\n   \
                text\n- [a]: /x\n- * * *\n-\n\n  \tcode\nEnd\r\nof text\r\r\
                *a [b\n[c](d e](f) [g](h i* [j](k\n";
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

#[test]
fn each_segment_carries_the_width_and_line_endings_of_its_text_after_every_byte_and_a_reset() {
    let text = "日本語の*文章*と English,\r\nﾊﾝｶｸ\r한국어\nＡ🍰 &amp; α\\\nβ &#x4E00; 価格 $5 から $6 へ\n\n- 項目\n";
    let mut parser = Parser::with_math(MathDelimiters::DOLLAR);
    let mut consumer = Consumer::new();
    let mut length = 0;
    for end in 1..=text.len() {
        let patch = parser.push(&text.as_bytes()[end - 1..end]);
        deliver(&mut consumer, &parser, &mut length, patch.as_deref());
        assert_eq!(
            miscounted(&consumer, parser.text()),
            Vec::new(),
            "after {end} bytes"
        );
    }
    let reset = parser.reset(2, text.as_bytes()).unwrap();
    let mut consumer = Consumer::new();
    consumer.reset(2, text);
    consumer.receive(&reset);
    assert_eq!(miscounted(&consumer, text), Vec::new(), "after the reset");
    let segments = consumer
        .blocks()
        .flat_map(|(_, records)| records)
        .filter(|record| record.kind == 32 || record.kind == 33)
        .count();
    assert!(segments > 8, "{segments}");
}

#[test]
fn long_segments_keep_their_counts_while_dollar_signs_open_and_close_formulas() {
    let wide = "本".repeat(63);
    let patterns = [
        vec!["東京都の価格が変わります $5".to_owned()],
        vec!["本日の価格は $5".to_owned(), " です".to_owned()],
        vec!["$".to_owned(), format!("5{wide}")],
    ];
    for (pattern, pieces) in patterns.iter().enumerate() {
        let mut parser = Parser::with_math(MathDelimiters::DOLLAR);
        let mut consumer = Consumer::new();
        let mut length = 0;
        let patch = parser.push("価格".as_bytes());
        deliver(&mut consumer, &parser, &mut length, patch.as_deref());
        let mut appends = 0;
        while parser.text().len() < 6 * 1024 {
            for piece in pieces {
                let patch = parser.push(piece.as_bytes());
                deliver(&mut consumer, &parser, &mut length, patch.as_deref());
                appends += 1;
                assert_eq!(
                    miscounted(&consumer, parser.text()),
                    Vec::new(),
                    "pattern {pattern} after {appends} appends"
                );
            }
        }
    }
}

#[test]
fn segment_counts_match_a_recount_after_every_append_of_random_formulas_and_line_endings() {
    const PIECES: [&str; 13] = [
        "$", "$", "$$", "5", " ", "x", "本", "かな", "word ", "\n", "\r\n", "\r", "\n\n",
    ];
    let crlf_at_checkpoint = format!("{}\r\n{}", "x".repeat(2047), "本".repeat(700));
    recount_while_streaming(&crlf_at_checkpoint, &mut |_| 4, "a CRLF at byte 2,047");
    for seed in 0..8_u64 {
        let mut random = seed;
        let mut next = move |bound: usize| {
            random = random.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut value = random;
            value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            usize::try_from((value ^ (value >> 31)) % u64::try_from(bound).unwrap_or(1))
                .unwrap_or_default()
        };
        let mut text = String::new();
        while text.len() < 6 * 1024 {
            if next(40) == 0 {
                text.push_str(&"本".repeat(700 + next(200)));
            } else {
                text.push_str(PIECES[next(PIECES.len())]);
            }
        }
        recount_while_streaming(&text, &mut |_| 1 + next(12), &format!("seed {seed}"));
    }
}

/// Checks the counts of every segment of text with single and double dollar math after one
/// append of the whole text, then streams it in appends of the sizes that `size` returns and
/// checks them after each append and after the finish.
fn recount_while_streaming(text: &str, size: &mut dyn FnMut(usize) -> usize, context: &str) {
    let math = MathDelimiters::DOLLAR | MathDelimiters::DOUBLE_DOLLAR;
    let mut parser = Parser::with_math(math);
    let mut consumer = Consumer::new();
    let mut length = 0;
    let patch = parser.push(text.as_bytes());
    deliver(&mut consumer, &parser, &mut length, patch.as_deref());
    assert_eq!(
        miscounted(&consumer, parser.text()),
        Vec::new(),
        "{context} in one append"
    );
    let mut parser = Parser::with_math(math);
    let mut consumer = Consumer::new();
    let mut length = 0;
    let mut end = 0;
    while end < text.len() {
        let start = end;
        end = (end + size(end)).min(text.len());
        let patch = parser.push(&text.as_bytes()[start..end]);
        deliver(&mut consumer, &parser, &mut length, patch.as_deref());
        assert_eq!(
            miscounted(&consumer, parser.text()),
            Vec::new(),
            "{context} after {end} bytes"
        );
    }
    let patch = parser.finish();
    deliver(&mut consumer, &parser, &mut length, patch.as_deref());
    assert_eq!(
        miscounted(&consumer, parser.text()),
        Vec::new(),
        "{context} finished"
    );
}

/// Returns each segment of the consumer's model whose value 2 is not the width of the text it
/// shows in half ems, or whose value 3 is not the number of line endings in it, with the values
/// it carries and the values it should carry.
///
/// The characters of the test's text whose `East_Asian_Width` is Wide or Fullwidth are kana,
/// ideographs, Hangul syllables, the fullwidth Ａ and 🍰. Halfwidth katakana and Greek are not.
fn miscounted(consumer: &Consumer, text: &str) -> Vec<(String, [u32; 2], [u32; 2])> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let width = |shown: &str| {
        shown
            .chars()
            .map(|character| {
                let wide = matches!(
                    character,
                    '\u{3040}'..='\u{30FF}'
                        | '\u{4E00}'..='\u{9FFF}'
                        | '\u{AC00}'..='\u{D7A3}'
                        | 'Ａ'
                        | '🍰'
                );
                1 + u32::from(wide)
            })
            .sum::<u32>()
    };
    consumer
        .blocks()
        .flat_map(|(_, records)| records)
        .filter_map(|record| {
            let (shown, carried) = match record.kind {
                32 => (
                    String::from_utf16_lossy(&units[record.start as usize..record.end as usize]),
                    [record.values[2], record.values[3]],
                ),
                33 => (record.strings.first()?.clone(), [record.values[2], 0]),
                _ => return None,
            };
            let line_endings = if record.kind == 32 {
                shown
                    .replace("\r\n", "\n")
                    .chars()
                    .map(|character| u32::from(matches!(character, '\n' | '\r')))
                    .sum()
            } else {
                0
            };
            let expected = [width(&shown), line_endings];
            (carried != expected).then_some((shown, carried, expected))
        })
        .collect()
}

#[test]
fn a_reset_shows_what_a_new_parser_shows_and_takes_more_text_after_a_finish() {
    let mut parser = Parser::new();
    let _ = parser.push(b"- old\n> reply\n");
    let _ = parser.finish();
    let text = "# New\n\n- a\n- b";
    let mut consumer = Consumer::new();
    consumer.reset(2, text);
    let mut length = text.len();
    let reset = parser.reset(2, text.as_bytes()).unwrap();
    let blocks = deliver(&mut consumer, &parser, &mut length, Some(&reset));
    assert_eq!(blocks, parsed(text, false));
    let patch = parser.push(b"\n- c\n");
    let blocks = deliver(&mut consumer, &parser, &mut length, patch.as_deref());
    assert_eq!(blocks, parsed("# New\n\n- a\n- b\n- c\n", false));
}

#[test]
fn a_paragraph_read_again_charges_its_reference_links_once() {
    let definition = format!("[r]: /{}\n\n", "a".repeat(60_000));
    for text in ["[r] | B\n--|--\n", "- [x] [r]\n  ---\n"] {
        assert!(
            parsed(&format!("{definition}{text}"), true).contains("link "),
            "{text:?}"
        );
    }
    let mut parser = Parser::new();
    let _ = parser.push(definition.replace("[r]", "[a|b]").as_bytes());
    let sent: Vec<usize> = (0..3)
        .map(|_| {
            let line = parser.push(b"x [a|b] y\n").map_or(0, |patch| patch.len());
            let _ = parser.push(b"--|--\n\n");
            line
        })
        .collect();
    assert!(
        sent[0] > 60_000 && sent[1..].iter().all(|&bytes| bytes < 1_000),
        "{sent:?}"
    );
    let mut parser = Parser::new();
    let _ = parser.push(format!("[a|b]: /{0}\n[c|d]: /{0}\n\n", "a".repeat(40_000)).as_bytes());
    let _ = parser.push(b"x [a|b] [c\\|d]\n");
    let _ = parser.push(b"--|--\n\n");
    let last = parser.push(b"[a|b]\n\n").map_or(0, |patch| patch.len());
    assert!(last < 1_000, "{last} bytes");
}

#[test]
fn a_character_reference_in_a_bare_url_shows_and_links_as_the_text_it_stands_for() {
    assert_eq!(
        parsed("https://example.com/?a=1&amp;b=2", true),
        "block 1\n  paragraph 0..32\n    link 0..32 flags=1 destination=\"https://example.com/?a=1&b=2\" title=\"\"\n      text 0..24 \"https://example.com/?a=1\"\n      replaced 24..29 \"&\"\n      text 29..32 \"b=2\"\n"
    );
    assert!(
        parsed("|www.example.com/?a=&#92;&#124;\\|b|\n|-|\n", true)
            .contains("destination=\"http://www.example.com/?a=\\\\||b\"")
    );
}

#[test]
fn a_table_sends_only_the_line_it_takes_from_a_paragraph() {
    let paragraph = "A line of a paragraph with *emphasis* and `code`.\n".repeat(20);
    let mut parser = Parser::new();
    let mut consumer = Consumer::new();
    let mut length = 0;
    let patch = parser.push(format!("{paragraph}a | b\n").as_bytes());
    deliver(&mut consumer, &parser, &mut length, patch.as_deref());
    let patch = parser.push(b"--|--\n");
    let sent = patch.as_ref().map_or(0, Vec::len);
    let blocks = deliver(&mut consumer, &parser, &mut length, patch.as_deref());
    assert_eq!(blocks, parsed(&format!("{paragraph}a | b\n--|--\n"), false));
    assert!(sent < paragraph.len() / 2, "{sent} bytes");
}
