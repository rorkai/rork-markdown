//! Checks the core parser against the examples of the `CommonMark` spec.
//!
//! The spec is not part of the repository, so `make check-spec` downloads a pinned copy first.
//! Each example goes through two checks.
//!
//! - Its blocks must match the blocks that comrak finds, one for one, with the quotes, lists and
//!   list items that hold them.
//! - It must stream. At every byte the reference consumer applies the patch, and its model equals
//!   a fresh parse of the text so far. A parse that splits the text in two at any byte ends with
//!   the model that one push gives, and after the finish with a one-shot parse.

use std::fmt::Write as _;

use comrak::nodes::{AstNode, ListDelimType, ListType, NodeValue};
use comrak::{Arena, Options, parse_document};
use rork_markdown_core::{Document, Kind, Parser};
use rork_markdown_oracle::{Consumer, Outcome};

/// The fence line that opens and closes each example in the spec.
const FENCE: &str = "````````````````````````````````";

/// The examples of the pinned spec whose blocks differ from comrak's for a known reason, with
/// that reason. The check fails once one of them matches, so that the list stays current.
const KNOWN: [(usize, &str); 1] = [(
    34,
    "The parser does not decode named character references in info strings yet.",
)];

/// One example of the spec.
pub struct Example {
    pub number: usize,
    pub section: String,
    pub markdown: String,
}

/// What the check found for the examples.
#[derive(Default)]
pub struct Report {
    pub problems: Vec<String>,
    pub known: Vec<String>,
    pub compared: usize,
    pub streamed: usize,
}

/// Reads the examples from the text of a spec.
pub fn examples(spec: &str) -> Vec<Example> {
    let mut examples = Vec::new();
    let mut section = String::new();
    let mut lines = spec.lines();
    while let Some(line) = lines.next() {
        if let Some(heading) = line.strip_prefix("## ").or_else(|| line.strip_prefix("# ")) {
            heading.clone_into(&mut section);
        } else if line == format!("{FENCE} example") {
            let mut markdown = String::new();
            for line in lines.by_ref() {
                if line == "." {
                    break;
                }
                markdown.push_str(&line.replace('→', "\t"));
                markdown.push('\n');
            }
            lines.by_ref().find(|line| *line == FENCE);
            examples.push(Example {
                number: examples.len() + 1,
                section: section.clone(),
                markdown,
            });
        }
    }
    examples
}

/// Runs both checks on every example.
pub fn check(examples: &[Example]) -> Report {
    let mut report = Report::default();
    for example in examples {
        let context = format!("Example {} ({})", example.number, example.section);
        let expected = expected_blocks(&example.markdown);
        report.compared += 1;
        let found = blocks(&one_shot(&example.markdown), &example.markdown);
        let known = KNOWN
            .iter()
            .find(|(number, _)| *number == example.number)
            .map(|(_, reason)| *reason);
        match (found == expected, known) {
            (true, None) => {}
            (true, Some(_)) => report.problems.push(format!(
                "{context} now has the blocks that comrak finds. Remove it from the known differences."
            )),
            (false, Some(reason)) => report.known.push(format!("{context} differs. {reason}")),
            (false, None) => report.problems.push(format!(
                "{context} has other blocks than comrak finds.\n  comrak: {}\n  parser: {}",
                expected.join("\n          "),
                found.join("\n          ")
            )),
        }
        if let Err(problem) = stream(&example.markdown) {
            report.problems.push(format!("{context} {problem}"));
        } else {
            report.streamed += 1;
        }
    }
    report
}

/// Parses a text with one push and a finish.
fn one_shot(text: &str) -> Document {
    let mut parser = Parser::new();
    parser.push(text.as_bytes());
    parser.finish();
    parser.document().clone()
}

/// Returns the document that one push of `bytes` gives, without a finish.
fn fresh(bytes: &[u8]) -> Parser {
    let mut parser = Parser::new();
    parser.push(bytes);
    parser
}

/// Streams a text one byte at a time and splits it in two at every byte.
fn stream(text: &str) -> Result<(), String> {
    let bytes = text.as_bytes();
    let mut parser = Parser::new();
    let mut consumer = Consumer::new();
    let mut shown = 0;
    for end in 1..=bytes.len() {
        let patch = parser.push(&bytes[end - 1..end]);
        deliver(&mut consumer, &parser, &mut shown, patch.as_deref())
            .map_err(|problem| format!("fails after {end} bytes: {problem}"))?;
        let expected = model(fresh(&bytes[..end]).document());
        if consumer_model(&consumer) != expected {
            return Err(format!(
                "streams into another model after {end} bytes than one push gives.\n  streamed: {}\n  one push: {expected}",
                consumer_model(&consumer)
            ));
        }
    }
    let patch = parser.finish();
    deliver(&mut consumer, &parser, &mut shown, patch.as_deref())
        .map_err(|problem| format!("fails at the finish: {problem}"))?;
    let finished = model(&one_shot(text));
    if consumer_model(&consumer) != finished {
        return Err(format!(
            "streams into another model at the finish than a one-shot parse.\n  streamed: {}\n  one shot: {finished}",
            consumer_model(&consumer)
        ));
    }
    let whole = model(fresh(bytes).document());
    for split in 1..bytes.len() {
        let mut parser = fresh(&bytes[..split]);
        parser.push(&bytes[split..]);
        if model(parser.document()) != whole {
            return Err(format!(
                "ends in another model when split after {split} bytes than one push gives"
            ));
        }
        parser.finish();
        if model(parser.document()) != finished {
            return Err(format!(
                "finishes in another model when split after {split} bytes than a one-shot parse"
            ));
        }
    }
    Ok(())
}

/// Hands the consumer the text it lacks and the patch, if any.
fn deliver(
    consumer: &mut Consumer,
    parser: &Parser,
    shown: &mut usize,
    patch: Option<&[u8]>,
) -> Result<(), String> {
    let text = parser.text();
    consumer.append(&text[*shown..]);
    *shown = text.len();
    let Some(patch) = patch else {
        return Ok(());
    };
    let delivery = consumer.receive(patch);
    if delivery.outcome == Outcome::Applied {
        Ok(())
    } else {
        Err(format!(
            "the consumer rejects the patch with {}",
            delivery.outcome.line()
        ))
    }
}

/// Describes a document's blocks and records, with the strings they reference.
fn model(document: &Document) -> String {
    let mut text = String::new();
    for block in &document.blocks {
        let _ = write!(text, "[block {}", block.id);
        for record in &block.records {
            let count = record.kind.string_count();
            let strings: Vec<&str> = record.values[..count]
                .iter()
                .map(|&id| document.strings.get(id))
                .collect();
            let values = if count == 0 { record.values } else { [0; 4] };
            let _ = write!(
                text,
                " ({} {} {} {} {}..{} {values:?} {strings:?})",
                record.kind as u16,
                record.flags,
                record.depth,
                record.size,
                record.start,
                record.end,
            );
        }
        text.push(']');
    }
    text
}

/// Describes the consumer's model in the form that [`model`] uses.
fn consumer_model(consumer: &Consumer) -> String {
    let mut text = String::new();
    for (id, records) in consumer.blocks() {
        let _ = write!(text, "[block {id}");
        for record in records {
            let values = if record.strings.is_empty() {
                record.values
            } else {
                [0; 4]
            };
            let strings: Vec<&str> = record.strings.iter().map(String::as_str).collect();
            let _ = write!(
                text,
                " ({} {} {} {} {}..{} {values:?} {strings:?})",
                record.kind, record.flags, record.depth, record.size, record.start, record.end,
            );
        }
        text.push(']');
    }
    text
}

/// Describes the blocks that the parser found, in the form that [`expected_blocks`] uses.
fn blocks(document: &Document, text: &str) -> Vec<String> {
    let offsets = Utf16::new(text);
    let mut described = Vec::new();
    for block in &document.blocks {
        if block.records.is_empty() {
            described.push(String::from("empty block"));
        }
        for (index, record) in block.records.iter().enumerate() {
            if record.kind.is_segment() {
                continue;
            }
            let subtree = &block.records[index + 1..index + record.size as usize];
            let mut shown = String::new();
            for segment in subtree {
                match segment.kind {
                    Kind::Replaced => shown.push_str(document.strings.get(segment.values[0])),
                    _ => shown.push_str(offsets.slice(segment.start, segment.end)),
                }
            }
            let mut start = record.start;
            if matches!(record.kind, Kind::Code | Kind::Html) && record.flags & 1 == 0 {
                start += offsets.blank_units(record.start, record.end);
            }
            let range = format!("{start}..{}", record.end);
            let description = match record.kind {
                Kind::Paragraph => format!("paragraph {range}"),
                Kind::Heading => format!(
                    "heading level={} setext={} {range}",
                    record.values[0],
                    record.flags & 1 == 1
                ),
                Kind::ThematicBreak => format!("thematic-break {range}"),
                Kind::Code => format!(
                    "code fenced={} info={:?} {range} {:?}",
                    record.flags & 1 == 1,
                    document.strings.get(record.values[0]),
                    literal(&shown)
                ),
                Kind::Html => format!("html {range} {:?}", literal(&shown)),
                Kind::Quote => format!("quote {range}"),
                Kind::List if record.flags & 1 == 1 => format!(
                    "list ordered start={} delimiter={:?} loose={} {range}",
                    record.values[0],
                    char::from_u32(record.values[1]).unwrap_or('?'),
                    record.flags & 2 == 2
                ),
                Kind::List => format!("list bullet loose={} {range}", record.flags & 2 == 2),
                Kind::Item => format!("item {range}"),
                kind => format!("{kind:?} {range}"),
            };
            described.push(format!(
                "{}{description}",
                "  ".repeat(usize::from(record.depth))
            ));
        }
    }
    described
}

/// Writes the text of a code or HTML block as comrak gives it, with each line ended by LF.
fn literal(shown: &str) -> String {
    let mut text = shown.replace("\r\n", "\n").replace('\r', "\n");
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// Describes the blocks that comrak finds, with a line for each block and for each block inside
/// a container, indented by its depth.
///
/// The ranges follow the parser's conventions, which differ from comrak's source positions in
/// three ways.
///
/// - Indented code and HTML blocks start at their first byte that is not a space or a tab on
///   both sides, because the parser's segments cover the indentation that they keep.
/// - A code or HTML block whose last line is a content line also covers that line's line ending,
///   because the line's segment does. When the reply ends such a block, comrak's range stops
///   before the blank lines at its end, though its text holds them, so the range covers them.
/// - A container ends no earlier than the last block inside it.
fn expected_blocks(text: &str) -> Vec<String> {
    let arena = Arena::new();
    let root = parse_document(&arena, text, &Options::default());
    let lines = Lines::new(text);
    let offsets = Utf16::new(text);
    let mut described = Vec::new();
    for node in root.children() {
        expected_block(node, 0, &lines, &offsets, &mut described);
    }
    described
}

/// Describes a block and the blocks inside it, and returns the end of its range.
fn expected_block<'a>(
    node: &'a AstNode<'a>,
    depth: usize,
    lines: &Lines,
    offsets: &Utf16,
    described: &mut Vec<String>,
) -> usize {
    let data = node.data.borrow();
    let position = data.sourcepos;
    let mut start = lines.offset(position.start.line, position.start.column);
    let mut end = lines.end(position.end.line, position.end.column);
    let index = described.len();
    described.push(String::new());
    let range =
        |start: usize, end: usize| format!("{}..{}", offsets.units(start), offsets.units(end));
    let description = match &data.value {
        NodeValue::Paragraph => format!("paragraph {}", range(start, end)),
        NodeValue::Heading(heading) => format!(
            "heading level={} setext={} {}",
            heading.level,
            heading.setext,
            range(start, end)
        ),
        NodeValue::ThematicBreak(_) => format!("thematic-break {}", range(start, end)),
        NodeValue::CodeBlock(code) => {
            if !code.fenced {
                start = lines.after_blanks(start);
            }
            let open = !code.fenced || !code.closed;
            if open && !code.literal.is_empty() {
                end = lines.after_ending(end);
            }
            if code.fenced && !code.closed {
                end = lines.after_lines(end, trailing_blank_lines(&code.literal));
            }
            format!(
                "code fenced={} info={:?} {} {:?}",
                code.fenced,
                code.info,
                range(start, end),
                code.literal
            )
        }
        NodeValue::HtmlBlock(html) => {
            end = lines.after_ending(end);
            end = lines.after_lines(end, trailing_blank_lines(&html.literal));
            format!(
                "html {} {:?}",
                range(lines.after_blanks(start), end),
                html.literal
            )
        }
        NodeValue::BlockQuote | NodeValue::List(_) | NodeValue::Item(_) => {
            for child in node.children() {
                end = end.max(expected_block(child, depth + 1, lines, offsets, described));
            }
            match &data.value {
                NodeValue::List(list) if list.list_type == ListType::Ordered => format!(
                    "list ordered start={} delimiter={:?} loose={} {}",
                    list.start,
                    match list.delimiter {
                        ListDelimType::Period => '.',
                        ListDelimType::Paren => ')',
                    },
                    !list.tight,
                    range(start, end)
                ),
                NodeValue::List(list) => {
                    format!("list bullet loose={} {}", !list.tight, range(start, end))
                }
                NodeValue::Item(_) => format!("item {}", range(start, end)),
                _ => format!("quote {}", range(start, end)),
            }
        }
        value => format!("{value:?} {}", range(start, end)),
    };
    described[index] = format!("{}{description}", "  ".repeat(depth));
    end
}

/// Counts the lines at the end of a literal that hold only spaces and tabs.
fn trailing_blank_lines(literal: &str) -> usize {
    let Some(lines) = literal.strip_suffix('\n') else {
        return 0;
    };
    lines
        .rsplit('\n')
        .take_while(|line| line.bytes().all(|byte| byte == b' ' || byte == b'\t'))
        .count()
}

/// The byte offset of each line of a text, which turns comrak's source positions into offsets.
struct Lines<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        let bytes = text.as_bytes();
        let mut starts = vec![0];
        let mut index = 0;
        while index < bytes.len() {
            match bytes[index] {
                b'\r' if bytes.get(index + 1) == Some(&b'\n') => {
                    index += 2;
                    starts.push(index);
                }
                b'\n' | b'\r' => {
                    index += 1;
                    starts.push(index);
                }
                _ => index += 1,
            }
        }
        Self { text, starts }
    }

    /// Returns the offset of a 1-based line and byte column.
    fn offset(&self, line: usize, column: usize) -> usize {
        let start = self
            .starts
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or(self.text.len());
        (start + column.saturating_sub(1)).min(self.text.len())
    }

    /// Returns the end of the character at a 1-based line and byte column, which comrak gives as
    /// the last position of a range.
    fn end(&self, line: usize, column: usize) -> usize {
        if column == 0 {
            return self.offset(line, 1);
        }
        let mut end = self.offset(line, column) + 1;
        while end < self.text.len() && !self.text.is_char_boundary(end) {
            end += 1;
        }
        end.min(self.text.len())
    }

    /// Returns the offset of the first byte from `offset` on that is not a space or a tab.
    fn after_blanks(&self, offset: usize) -> usize {
        let rest = &self.text.as_bytes()[offset..];
        offset
            + rest
                .iter()
                .take_while(|&&byte| byte == b' ' || byte == b'\t')
                .count()
    }

    /// Returns the offset after `count` more lines, from the start of a line at `offset`.
    fn after_lines(&self, offset: usize, count: usize) -> usize {
        let line = self.starts.partition_point(|&start| start <= offset);
        self.starts
            .get(line - 1 + count)
            .copied()
            .unwrap_or(self.text.len())
            .max(offset)
    }

    /// Returns the offset after the line ending at `offset`, or `offset` when none starts there.
    fn after_ending(&self, offset: usize) -> usize {
        let rest = &self.text.as_bytes()[offset..];
        offset
            + match rest {
                [b'\r', b'\n', ..] => 2,
                [b'\n' | b'\r', ..] => 1,
                _ => 0,
            }
    }
}

/// Converts the byte offsets of a text into UTF-16 offsets and back.
struct Utf16<'a> {
    text: &'a str,
}

impl<'a> Utf16<'a> {
    fn new(text: &'a str) -> Self {
        Self { text }
    }

    fn units(&self, byte: usize) -> usize {
        self.text[..byte].encode_utf16().count()
    }

    /// Returns the number of spaces and tabs that start the text from `start` to `end`.
    fn blank_units(&self, start: u32, end: u32) -> u32 {
        let blanks = self
            .slice(start, end)
            .bytes()
            .take_while(|&byte| byte == b' ' || byte == b'\t')
            .count();
        u32::try_from(blanks).unwrap_or(u32::MAX)
    }

    fn slice(&self, start: u32, end: u32) -> &'a str {
        let byte = |units: u32| {
            let mut count = 0;
            for (index, character) in self.text.char_indices() {
                if count >= units as usize {
                    return index;
                }
                count += character.len_utf16();
            }
            self.text.len()
        };
        &self.text[byte(start)..byte(end)]
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::{check, examples};

    fn spec(examples: &[&str]) -> String {
        let mut spec = String::from("# Leaf blocks\n\n## Samples\n\n");
        for example in examples {
            let _ = write!(
                spec,
                "{0} example\n{example}.\n<p>…</p>\n{0}\n\n",
                super::FENCE
            );
        }
        spec
    }

    #[test]
    fn reads_each_example_with_its_section_and_its_tabs() {
        let examples = examples(&spec(&["→code\n", "# Title\n"]));
        assert_eq!(examples.len(), 2);
        assert_eq!(examples[0].number, 1);
        assert_eq!(examples[0].section, "Samples");
        assert_eq!(examples[0].markdown, "\tcode\n");
        assert_eq!(examples[1].markdown, "# Title\n");
    }

    #[test]
    fn accepts_blocks_that_match_comrak() {
        let report = check(&examples(&spec(&[
            "Title\n===\n\n    code\n\n~~~ sh\nls\n~~~\n<div>\n\n[a]: /b\n***\n",
            "> quoted\nlazy\n\n1) one\n\n2) two\n   - nested\n",
        ])));
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        assert_eq!((report.compared, report.streamed), (2, 2));
    }

    /// The parser does not decode entities yet, so an info string that holds one differs.
    #[test]
    fn reports_blocks_that_differ_from_comrak() {
        let report = check(&examples(&spec(&["``` f&ouml;\nfoo\n```\n"])));
        assert_eq!(report.problems.len(), 1);
        assert!(
            report.problems[0]
                .starts_with("Example 1 (Samples) has other blocks than comrak finds."),
            "{}",
            report.problems[0]
        );
    }

    #[test]
    fn reports_a_known_difference_that_no_longer_differs() {
        let mut samples = vec!["text\n"; 33];
        samples.push("now the same\n");
        let report = check(&examples(&spec(&samples)));
        assert_eq!(report.problems.len(), 1);
        assert!(
            report.problems[0].starts_with("Example 34 (Samples) now has the blocks"),
            "{}",
            report.problems[0]
        );
    }
}
