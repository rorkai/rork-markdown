//! Checks the parser with every TeX delimiter turned on against the examples in `math.txt`.
//!
//! The file has the format of the `CommonMark` spec. Each example's text goes to the parser in one
//! push and a finish, and the model that the reference consumer builds from the patches must match
//! the transcript after the example's `.` line, which has the form of the patch fixtures. An
//! `unfinished` example leaves out the line ending of its last line and the finish, so that it
//! shows a formula while the document streams. The isolates around an inline formula show as
//! `<LRI>` and `<PDI>`, the abbreviations that Unicode gives them.
//!
//! Every example also streams. After each byte the consumer's model must equal the model of one
//! push of the text so far, and a parse that splits the text in two at any byte must end with the
//! model of one push, and after a finish with the model of a one-shot parse.

use std::fs;
use std::path::Path;

use rork_markdown_core::{MathDelimiters, Parser, RecordPosition, Writer};
use rork_markdown_oracle::{Consumer, Outcome};

/// The fence line that opens and closes each example.
const FENCE: &str = "````````````````````````````````";

struct Example {
    line: usize,
    markdown: String,
    finished: bool,
    expected: String,
}

/// Reads the examples of a file in the format of the `CommonMark` spec, where `→` stands for a
/// tab.
fn examples(text: &str) -> Vec<Example> {
    let mut examples = Vec::new();
    let mut lines = text.lines().enumerate();
    while let Some((number, line)) = lines.next() {
        let Some(name) = line
            .strip_prefix(FENCE)
            .and_then(|rest| rest.strip_prefix(" example"))
        else {
            continue;
        };
        let finished = name.trim() != "unfinished";
        let mut markdown = String::new();
        for (_, line) in lines.by_ref() {
            if line == "." {
                break;
            }
            markdown.push_str(&line.replace('→', "\t"));
            markdown.push('\n');
        }
        if !finished {
            markdown.pop();
        }
        let mut expected = String::new();
        for (_, line) in lines.by_ref() {
            if line == FENCE {
                break;
            }
            expected.push_str(line);
            expected.push('\n');
        }
        examples.push(Example {
            line: number + 1,
            markdown,
            finished,
            expected,
        });
    }
    examples
}

fn parser() -> Parser {
    Parser::with_math(MathDelimiters::ALL)
}

/// Returns the blocks of the model that a consumer builds from one patch of the parser's whole
/// document.
fn shown(parser: &Parser) -> String {
    let mut consumer = Consumer::new();
    consumer.append(parser.text());
    if let Some(patch) = Writer::new().write(parser.document(), RecordPosition::START) {
        let outcome = consumer.receive(&patch).outcome;
        assert_eq!(outcome, Outcome::Applied, "{}", outcome.line());
    }
    blocks(&consumer)
}

/// Returns the consumer's blocks in the transcript form of the fixtures, with the isolates
/// written out.
fn blocks(consumer: &Consumer) -> String {
    let model = consumer.model();
    let blocks = model.split_once('\n').map_or("", |(_, blocks)| blocks);
    blocks
        .replace('\u{2066}', "<LRI>")
        .replace('\u{2069}', "<PDI>")
}

/// Pushes `text` one byte at a time, and after each byte compares the model that the consumer
/// builds from the patches with one push of the text so far. Returns the consumer's blocks at
/// the end, after a finish when `finish` says so.
fn stream(text: &str, finish: bool) -> Result<String, String> {
    let bytes = text.as_bytes();
    let mut parser = parser();
    let mut consumer = Consumer::new();
    let mut length = 0;
    let mut deliver = |parser: &Parser, patch: Option<Vec<u8>>| -> Result<String, String> {
        consumer.append(&parser.text()[length..]);
        length = parser.text().len();
        if let Some(patch) = patch {
            let outcome = consumer.receive(&patch).outcome;
            if outcome != Outcome::Applied {
                return Err(format!(
                    "the consumer rejects a patch with {}",
                    outcome.line()
                ));
            }
        }
        Ok(blocks(&consumer))
    };
    let mut streamed = String::new();
    for end in 1..=bytes.len() {
        let patch = parser.push(&bytes[end - 1..end]);
        streamed =
            deliver(&parser, patch).map_err(|problem| format!("after {end} bytes {problem}"))?;
        let mut whole = self::parser();
        let _ = whole.push(&bytes[..end]);
        let expected = shown(&whole);
        if streamed != expected {
            return Err(format!(
                "streams into another model after {end} bytes than one push gives.\nstreamed:\n{streamed}one push:\n{expected}"
            ));
        }
    }
    if finish {
        let patch = parser.finish();
        streamed = deliver(&parser, patch).map_err(|problem| format!("at the finish {problem}"))?;
    }
    Ok(streamed)
}

/// Splits `text` in two at every byte and compares the model of the two pushes with the model of
/// one push, and after a finish with the model of a one-shot parse.
fn split(text: &str) -> Result<(), String> {
    let bytes = text.as_bytes();
    let mut whole = parser();
    let _ = whole.push(bytes);
    let pushed = shown(&whole);
    let _ = whole.finish();
    let finished = shown(&whole);
    for at in 1..bytes.len() {
        let mut parser = parser();
        let _ = parser.push(&bytes[..at]);
        let _ = parser.push(&bytes[at..]);
        if shown(&parser) != pushed {
            return Err(format!("ends in another model when split after {at} bytes"));
        }
        let _ = parser.finish();
        if shown(&parser) != finished {
            return Err(format!(
                "finishes in another model when split after {at} bytes"
            ));
        }
    }
    Ok(())
}

#[test]
fn formulas_match_the_examples_and_stream_into_the_same_model() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/math.txt");
    let text = fs::read_to_string(&path).expect("tests/math.txt is readable");
    let examples = examples(&text);
    assert!(!examples.is_empty(), "tests/math.txt holds no examples");
    let mut problems = Vec::new();
    for example in &examples {
        let context = format!("The example at line {}", example.line);
        let result = stream(&example.markdown, example.finished).and_then(|shown| {
            split(&example.markdown)?;
            Ok(shown)
        });
        match result {
            Ok(shown) if shown == example.expected => {}
            Ok(shown) => problems.push(format!(
                "{context} shows another model.\nexpected:\n{}found:\n{shown}",
                example.expected
            )),
            Err(problem) => problems.push(format!("{context} {problem}")),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n\n"));
}
