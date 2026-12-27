//! Checks the core parser against the examples of the `CommonMark` spec and the examples of the
//! extensions in the `GitHub` Flavored Markdown spec.
//!
//! The specs are not part of the repository, so `make check-spec` downloads pinned copies first.
//! comrak reads each example with the tables, task lists, strikethrough and bare-URL autolinks of
//! `GitHub` Flavored Markdown turned on. Each example goes through these checks.
//!
//! - Its blocks must match the blocks that comrak finds, one for one, with the quotes, lists and
//!   list items that hold them.
//! - When its blocks match and comrak finds no inline construct that the parser does not read
//!   yet, such as emphasis or a link that is not an autolink, the inline content of each
//!   paragraph and heading must match too.
//! - It must stream. At every byte the reference consumer applies the patch, and its model equals
//!   a fresh parse of the text so far. A parse that splits the text in two at any byte ends with
//!   the model that one push gives, and after the finish with a one-shot parse.

use comrak::nodes::{AstNode, ListDelimType, ListType, NodeValue, TableAlignment};
use comrak::{Arena, Options, parse_document};
use rork_markdown_core::Record;
use rork_markdown_core::{Document, Parser, RecordKind};
use rork_markdown_oracle::Consumer;

use crate::stream::{consumer_model, deliver, fresh, model, one_shot};

/// The most levels below the root of a block that a text compared with comrak may nest.
///
/// Records may nest three levels deeper. The parser gives a code span a text child and keeps
/// levels free for inline content, and comrak's tree shows neither.
const COMPARED_DEPTH: usize = 60;

/// The fence line that opens and closes each example in the spec.
const FENCE: &str = "````````````````````````````````";

/// The examples of the pinned `CommonMark` spec that differ from what comrak finds for a known
/// reason, with that reason. The check fails once one of them matches, so that the list stays
/// current.
pub const COMMONMARK_KNOWN: &[(usize, &str)] = &[(
    34,
    "The parser does not decode named character references in info strings yet.",
)];

/// The extension examples of the pinned `GitHub` Flavored Markdown spec that differ from what
/// comrak finds for a known reason, in the form of [`COMMONMARK_KNOWN`].
pub const GFM_KNOWN: &[(usize, &str)] = &[];

/// One example of a spec.
pub struct Example {
    pub number: usize,
    pub section: String,
    pub markdown: String,
    /// The name of the extension that the example shows, such as `table`, or `None` for an
    /// example of `CommonMark` itself.
    pub extension: Option<String>,
}

/// What the check found for the examples.
#[derive(Default)]
pub struct Report {
    pub problems: Vec<String>,
    pub known: Vec<String>,
    pub compared: usize,
    /// The examples whose inline content was compared.
    pub inlines: usize,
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
        } else if let Some(name) = line
            .strip_prefix(FENCE)
            .and_then(|rest| rest.strip_prefix(" example"))
        {
            let mut markdown = String::new();
            for line in lines.by_ref() {
                if line == "." {
                    break;
                }
                markdown.push_str(&line.replace('→', "\t"));
                markdown.push('\n');
            }
            lines.by_ref().find(|line| *line == FENCE);
            let name = name.trim();
            examples.push(Example {
                number: examples.len() + 1,
                section: section.clone(),
                markdown,
                extension: (!name.is_empty()).then(|| name.to_owned()),
            });
        }
    }
    examples
}

/// Runs both checks on every example, where `known` lists the examples that differ from comrak
/// for a known reason.
pub fn check(examples: &[Example], known: &[(usize, &str)]) -> Report {
    let mut report = Report::default();
    for example in examples {
        let context = format!("Example {} ({})", example.number, example.section);
        let expected = expected_blocks(&example.markdown);
        report.compared += 1;
        let parsed = one_shot(example.markdown.as_bytes());
        let found = blocks(parsed.document(), &example.markdown);
        let known = known
            .iter()
            .find(|(number, _)| *number == example.number)
            .map(|(_, reason)| *reason);
        let mut same = found == expected;
        if same && let Some(expected) = expected_inlines(&example.markdown) {
            report.inlines += 1;
            let found = inlines(parsed.document(), &example.markdown);
            if found != expected {
                same = false;
                if known.is_none() {
                    report.problems.push(format!(
                        "{context} has other inline content than comrak finds.\n  comrak: {}\n  parser: {}",
                        expected.join("\n          "),
                        found.join("\n          ")
                    ));
                }
            }
        } else if !same && known.is_none() {
            report.problems.push(format!(
                "{context} has other blocks than comrak finds.\n  comrak: {}\n  parser: {}",
                expected.join("\n          "),
                found.join("\n          ")
            ));
        }
        match (same, known) {
            (true, Some(_)) => report.problems.push(format!(
                "{context} now matches what comrak finds. Remove it from the known differences."
            )),
            (false, Some(reason)) => report.known.push(format!("{context} differs. {reason}")),
            (_, None) => {}
        }
        if let Err(problem) = stream(&example.markdown) {
            report.problems.push(format!("{context} {problem}"));
        } else {
            report.streamed += 1;
        }
    }
    report
}

/// Compares the blocks and the inline content of a finished document of `text` with what comrak
/// finds, and returns an error that shows both when they differ.
///
/// A text that comrak nests deeper than [`COMPARED_DEPTH`] passes without a comparison, because
/// the parser shows marks as text where records would nest too deep.
pub fn matches_comrak(document: &Document, text: &str) -> Result<(), String> {
    if depth_in_comrak(text) > COMPARED_DEPTH {
        return Ok(());
    }
    let mut expected = expected_blocks(text);
    let mut found = blocks(document, text);
    if expected == found
        && let Some(inline) = expected_inlines(text)
    {
        expected = inline;
        found = inlines(document, text);
    }
    if expected == found {
        return Ok(());
    }
    Err(format!(
        "the finished document holds other content than comrak finds\n  comrak: {}\n  parser: {}",
        expected.join("\n          "),
        found.join("\n          ")
    ))
}

/// Returns how many levels below the root of its block the deepest node of comrak's tree is.
fn depth_in_comrak(text: &str) -> usize {
    let arena = Arena::new();
    let root = parse_document(&arena, text, &options());
    root.descendants()
        .map(|node| node.ancestors().count().saturating_sub(2))
        .max()
        .unwrap_or_default()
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
    let finished = model(one_shot(bytes).document());
    if consumer_model(&consumer) != finished {
        return Err(format!(
            "streams into another model at the finish than a one-shot parse.\n  streamed: {}\n  one shot: {finished}",
            consumer_model(&consumer)
        ));
    }
    let whole = model(fresh(bytes).document());
    for split in 1..bytes.len() {
        let mut parser = fresh(&bytes[..split]);
        let _ = parser.push(&bytes[split..]);
        if model(parser.document()) != whole {
            return Err(format!(
                "ends in another model when split after {split} bytes than one push gives"
            ));
        }
        let _ = parser.finish();
        if model(parser.document()) != finished {
            return Err(format!(
                "finishes in another model when split after {split} bytes than a one-shot parse"
            ));
        }
    }
    Ok(())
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
            if is_inline(record.kind) {
                continue;
            }
            let subtree = &block.records[index + 1..index + record.size as usize];
            let mut shown = String::new();
            for segment in subtree {
                match segment.kind {
                    RecordKind::Replaced => {
                        shown.push_str(document.strings.get(segment.values[0]).unwrap_or_default());
                    }
                    _ => shown.push_str(offsets.slice(segment.start, segment.end)),
                }
            }
            let mut start = record.start;
            if matches!(record.kind, RecordKind::Code | RecordKind::Html) && record.flags & 1 == 0 {
                start += offsets.blank_units(record.start, record.end);
            }
            let range = format!("{start}..{}", record.end);
            let description = match record.kind {
                RecordKind::Paragraph => format!("paragraph {range}"),
                RecordKind::Heading => format!(
                    "heading level={} setext={} {range}",
                    record.values[0],
                    record.flags & 1 == 1
                ),
                RecordKind::ThematicBreak => format!("thematic-break {range}"),
                RecordKind::Code => format!(
                    "code fenced={} info={:?} {range} {:?}",
                    record.flags & 1 == 1,
                    document.strings.get(record.values[0]).unwrap_or_default(),
                    literal(&shown)
                ),
                RecordKind::Html => format!("html {range} {:?}", literal(&shown)),
                RecordKind::Quote => format!("quote {range}"),
                RecordKind::List if record.flags & 1 == 1 => format!(
                    "list ordered start={} delimiter={:?} loose={} {range}",
                    record.values[0],
                    char::from_u32(record.values[1]).unwrap_or('?'),
                    record.flags & 2 == 2
                ),
                RecordKind::List => format!("list bullet loose={} {range}", record.flags & 2 == 2),
                RecordKind::Item if record.flags & 1 == 1 => {
                    format!("item task checked={} {range}", record.flags & 2 == 2)
                }
                RecordKind::Item => format!("item {range}"),
                RecordKind::Table => format!("table columns={} {range}", record.values[0]),
                RecordKind::Row => format!("row header={} {range}", record.flags & 1 == 1),
                RecordKind::Cell => format!("cell align={} {range}", record.values[0]),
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

/// Returns whether records of a kind sit inside a paragraph or a heading.
fn is_inline(kind: RecordKind) -> bool {
    matches!(
        kind,
        RecordKind::Text
            | RecordKind::Replaced
            | RecordKind::Emphasis
            | RecordKind::Strong
            | RecordKind::Strikethrough
            | RecordKind::CodeSpan
            | RecordKind::Link
            | RecordKind::Image
            | RecordKind::InlineMath
            | RecordKind::InlineHtml
    )
}

/// Describes the inline content of each paragraph, heading and table cell that the parser found,
/// in the form that [`expected_inlines`] uses.
///
/// A line ending in a text segment is a soft break, and a replaced segment that covers a line
/// ending and shows one is a hard break.
fn inlines(document: &Document, text: &str) -> Vec<String> {
    let offsets = Utf16::new(text);
    let mut described = Vec::new();
    for block in &document.blocks {
        for (index, record) in block.records.iter().enumerate() {
            if matches!(
                record.kind,
                RecordKind::Paragraph | RecordKind::Heading | RecordKind::Cell
            ) {
                let end = index + record.size as usize;
                described.push(describe(document, &offsets, &block.records[index + 1..end]));
            }
        }
    }
    described
}

/// Describes records that follow one another, each with the records inside it.
fn describe(document: &Document, offsets: &Utf16<'_>, records: &[Record]) -> String {
    let shown = |records: &[Record]| -> String {
        records
            .iter()
            .map(|segment| match segment.kind {
                RecordKind::Replaced => document.strings.get(segment.values[0]).unwrap_or_default(),
                _ => offsets.slice(segment.start, segment.end),
            })
            .collect()
    };
    let mut tokens = Tokens::default();
    let mut child = 0;
    while child < records.len() {
        let node = records[child];
        let size = (node.size as usize).max(1);
        let inside = &records[child + 1..(child + size).min(records.len())];
        let strings = |index: usize| document.strings.get(node.values[index]).unwrap_or_default();
        match node.kind {
            RecordKind::Text => tokens.text_with_breaks(offsets.slice(node.start, node.end)),
            RecordKind::Replaced
                if strings(0) == "\n"
                    && matches!(offsets.slice(node.start, node.end), "\n" | "\r\n" | "\r") =>
            {
                tokens.push("hard".to_owned());
            }
            RecordKind::Replaced => tokens.text(strings(0)),
            RecordKind::CodeSpan => tokens.push(format!("code {:?}", shown(inside))),
            RecordKind::InlineHtml => tokens.push(format!("html {:?}", shown(inside))),
            RecordKind::Link if node.flags & 1 == 1 => {
                tokens.push(format!("autolink {:?} {:?}", strings(0), shown(inside)));
            }
            RecordKind::Link | RecordKind::Image => tokens.push(format!(
                "{} {:?} {:?} ({})",
                if node.kind == RecordKind::Link {
                    "link"
                } else {
                    "image"
                },
                strings(0),
                strings(1),
                describe(document, offsets, inside)
            )),
            RecordKind::Emphasis => {
                tokens.push(format!("em({})", describe(document, offsets, inside)));
            }
            RecordKind::Strong => {
                tokens.push(format!("strong({})", describe(document, offsets, inside)));
            }
            RecordKind::Strikethrough => {
                tokens.push(format!("strike({})", describe(document, offsets, inside)));
            }
            kind => tokens.push(format!("{kind:?}")),
        }
        child += size;
    }
    tokens.finish()
}

/// Describes the inline content of each paragraph and heading that comrak finds, with one line
/// for each, or returns `None` when comrak finds a construct that the parser does not read yet.
fn expected_inlines(text: &str) -> Option<Vec<String>> {
    let arena = Arena::new();
    let root = parse_document(&arena, text, &options());
    let lines = Lines::new(text);
    let mut described = Vec::new();
    for node in root.descendants() {
        if matches!(
            node.data.borrow().value,
            NodeValue::Paragraph | NodeValue::Heading(_) | NodeValue::TableCell
        ) {
            described.push(expected_children(node, text, &lines)?);
        }
    }
    Some(described)
}

/// Describes the inline nodes inside a comrak node, or returns `None` for a construct that the
/// parser does not read yet.
fn expected_children<'a>(node: &'a AstNode<'a>, text: &str, lines: &Lines<'_>) -> Option<String> {
    let mut tokens = Tokens::default();
    for child in node.children() {
        let data = child.data.borrow();
        match &data.value {
            NodeValue::Text(text) => tokens.text(text),
            NodeValue::SoftBreak => tokens.push("soft".to_owned()),
            NodeValue::LineBreak => tokens.push("hard".to_owned()),
            NodeValue::Code(code) => tokens.push(format!("code {:?}", code.literal)),
            NodeValue::HtmlInline(html) => tokens.push(format!("html {html:?}")),
            NodeValue::Link(link)
                if text
                    .as_bytes()
                    .get(lines.offset(data.sourcepos.start.line, data.sourcepos.start.column))
                    != Some(&b'[') =>
            {
                let mut label = String::new();
                for part in child.descendants().skip(1) {
                    if let NodeValue::Text(text) = &part.data.borrow().value {
                        label.push_str(text);
                    }
                }
                tokens.push(format!("autolink {:?} {label:?}", link.url));
            }
            NodeValue::Link(link) | NodeValue::Image(link) => tokens.push(format!(
                "{} {:?} {:?} ({})",
                if matches!(data.value, NodeValue::Link(_)) {
                    "link"
                } else {
                    "image"
                },
                link.url,
                link.title,
                expected_children(child, text, lines)?
            )),
            NodeValue::Emph(_) => {
                tokens.push(format!("em({})", expected_children(child, text, lines)?));
            }
            NodeValue::Strong(_) => {
                tokens.push(format!(
                    "strong({})",
                    expected_children(child, text, lines)?
                ));
            }
            NodeValue::Strikethrough(_) => {
                tokens.push(format!(
                    "strike({})",
                    expected_children(child, text, lines)?
                ));
            }
            _ => return None,
        }
    }
    Some(tokens.finish())
}

/// Builds the description of one paragraph or heading, joining the text that follows other
/// text.
#[derive(Default)]
struct Tokens {
    tokens: Vec<String>,
    text: String,
}

impl Tokens {
    fn text(&mut self, text: &str) {
        self.text.push_str(text);
    }

    /// Adds text in which each line ending is a soft break.
    fn text_with_breaks(&mut self, text: &str) {
        let mut rest = text;
        while let Some(index) = rest.find(['\n', '\r']) {
            self.text(&rest[..index]);
            self.push("soft".to_owned());
            let length = if rest[index..].starts_with("\r\n") {
                2
            } else {
                1
            };
            rest = &rest[index + length..];
        }
        self.text(rest);
    }

    fn push(&mut self, token: String) {
        if !self.text.is_empty() {
            self.tokens
                .push(format!("text {:?}", std::mem::take(&mut self.text)));
        }
        self.tokens.push(token);
    }

    fn finish(mut self) -> String {
        if !self.text.is_empty() {
            self.tokens
                .push(format!("text {:?}", std::mem::take(&mut self.text)));
        }
        self.tokens.join(" ")
    }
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
///   because the line's segment does. When the document ends such a block, comrak's range stops
///   before the blank lines at its end, though its text holds them, so the range covers them.
/// - A container ends no earlier than the last block inside it.
fn expected_blocks(text: &str) -> Vec<String> {
    let arena = Arena::new();
    let root = parse_document(&arena, text, &options());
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
        NodeValue::BlockQuote
        | NodeValue::List(_)
        | NodeValue::Item(_)
        | NodeValue::TaskItem(_) => {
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
                NodeValue::TaskItem(task) => format!(
                    "item task checked={} {}",
                    task.symbol.is_some(),
                    range(start, end)
                ),
                _ => format!("quote {}", range(start, end)),
            }
        }
        NodeValue::Table(_) | NodeValue::TableRow(_) => {
            for child in node.children() {
                expected_block(child, depth + 1, lines, offsets, described);
            }
            format!("{} {}", table_part(node, &data.value), range(start, end))
        }
        NodeValue::TableCell => format!("{} {}", table_part(node, &data.value), range(start, end)),
        value => format!("{value:?} {}", range(start, end)),
    };
    described[index] = format!("{}{description}", "  ".repeat(depth));
    end
}

/// Describes a table, a table row or a table cell without its range.
fn table_part<'a>(node: &'a AstNode<'a>, value: &NodeValue) -> String {
    match value {
        NodeValue::Table(table) => format!("table columns={}", table.num_columns),
        NodeValue::TableRow(row) => format!("row header={}", row.header),
        _ => {
            let column = node.preceding_siblings().skip(1).count();
            let alignment = node
                .parent()
                .and_then(AstNode::parent)
                .and_then(|table| match &table.data.borrow().value {
                    NodeValue::Table(table) => table.alignments.get(column).copied(),
                    _ => None,
                });
            let align = match alignment {
                Some(TableAlignment::Left) => 1,
                Some(TableAlignment::Center) => 2,
                Some(TableAlignment::Right) => 3,
                _ => 0,
            };
            format!("cell align={align}")
        }
    }
}

/// Returns comrak's options with the tables, task lists, strikethrough and bare-URL autolinks of
/// `GitHub` Flavored Markdown turned on.
fn options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.table = true;
    options.extension.tasklist = true;
    options.extension.strikethrough = true;
    options.extension.autolink = true;
    options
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

    use super::{COMMONMARK_KNOWN, check, examples, matches_comrak};
    use crate::stream::one_shot;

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
        let report = check(
            &examples(&spec(&[
                "Title\n===\n\n    code\n\n~~~ sh\nls\n~~~\n<div>\n\n[a]: /b\n***\n",
                "> quoted\nlazy\n\n1) one\n\n2) two\n   - nested\n",
            ])),
            &[],
        );
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        assert_eq!((report.compared, report.streamed), (2, 2));
    }

    /// The parser does not decode entities yet, so an info string that holds one differs.
    #[test]
    fn reports_blocks_that_differ_from_comrak() {
        let report = check(&examples(&spec(&["``` f&ouml;\nfoo\n```\n"])), &[]);
        assert_eq!(report.problems.len(), 1);
        assert!(
            report.problems[0]
                .starts_with("Example 1 (Samples) has other blocks than comrak finds."),
            "{}",
            report.problems[0]
        );
    }

    #[test]
    fn compares_nested_text_with_comrak_until_it_nests_too_deep() {
        for level in 1..=140 {
            let marks = "*".repeat(level);
            for text in [
                format!("{marks}x{marks}"),
                format!("{marks}`x`{marks}"),
                format!("{}**x**", "- ".repeat(level)),
            ] {
                let found = matches_comrak(one_shot(text.as_bytes()).document(), &text);
                assert_eq!(found, Ok(()), "{text}");
            }
        }
        assert!(matches_comrak(one_shot(b"**x**").document(), "*x*").is_err());
    }

    #[test]
    fn reports_a_known_difference_that_no_longer_differs() {
        let mut samples = vec!["text\n"; 33];
        samples.push("now the same\n");
        let report = check(&examples(&spec(&samples)), COMMONMARK_KNOWN);
        assert_eq!(report.problems.len(), 1);
        assert!(
            report.problems[0].starts_with("Example 34 (Samples) now matches what comrak finds"),
            "{}",
            report.problems[0]
        );
    }
}
